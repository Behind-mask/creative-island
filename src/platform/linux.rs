//! Linux and BSD on X11 (also XWayland): softbuffer draws into a 32-bit (see-through)
//! window; a separate X connection keeps the window above others on every desktop, reads
//! where the pointer is and whether a full-screen program is in front.

use std::num::NonZeroU32;
use std::sync::{Arc, OnceLock};

use tiny_skia::Pixmap;
use winit::event_loop::EventLoopBuilder;
use winit::platform::x11::{EventLoopBuilderExtX11, WindowAttributesExtX11, WindowType};
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::{Window, WindowAttributes};
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{AtomEnum, ConnectionExt, PropMode, Window as XWindow};
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

struct X {
    conn: RustConnection,
    root: XWindow,
}

fn x() -> Option<&'static X> {
    static X_CONN: OnceLock<Option<X>> = OnceLock::new();
    X_CONN
        .get_or_init(|| {
            std::env::var_os("DISPLAY")?;
            let (conn, screen) = x11rb::connect(None).ok()?;
            let root = conn.setup().roots.get(screen)?.root;
            Some(X { conn, root })
        })
        .as_ref()
}

fn atom(name: &str) -> Option<u32> {
    let x = x()?;
    Some(x.conn.intern_atom(false, name.as_bytes()).ok()?.reply().ok()?.atom)
}

pub fn event_loop_options<T>(b: &mut EventLoopBuilder<T>) {
    // On Wayland, windows can't keep themselves on top or know where the pointer is:
    // use XWayland when it is there.
    if std::env::var_os("DISPLAY").is_some() {
        b.with_x11();
    }
}

pub fn window_attributes(a: WindowAttributes) -> WindowAttributes {
    a.with_transparent(true)
        .with_x11_window_type(vec![WindowType::Notification])
        .with_name("creative-island", "creative-island")
}

fn xid(window: &Window) -> Option<XWindow> {
    match window.window_handle().ok()?.as_raw() {
        RawWindowHandle::Xlib(h) => Some(h.window as XWindow),
        RawWindowHandle::Xcb(h) => Some(h.window.get()),
        _ => None,
    }
}

/// Before the window first shows: above others, on all desktops, not in task bars.
pub fn prepare_window(window: &Window) {
    let (Some(x), Some(id)) = (x(), xid(window)) else { return };
    let names = ["_NET_WM_STATE_ABOVE", "_NET_WM_STATE_STICKY", "_NET_WM_STATE_SKIP_TASKBAR", "_NET_WM_STATE_SKIP_PAGER"];
    let states: Vec<u32> = names.iter().filter_map(|n| atom(n)).collect();
    if let Some(state) = atom("_NET_WM_STATE") {
        let _ = x.conn.change_property32(PropMode::REPLACE, id, state, AtomEnum::ATOM, &states);
    }
    if let Some(desk) = atom("_NET_WM_DESKTOP") {
        let _ = x.conn.change_property32(PropMode::REPLACE, id, desk, AtomEnum::CARDINAL, &[0xFFFF_FFFF]);
    }
    let _ = x.conn.flush();
}

pub fn set_click_through(window: &Window, on: bool) {
    let _ = window.set_cursor_hittest(!on);
}

/// Where the pointer is on the whole screen, in pixels.
pub fn cursor_position(_scale: f64) -> Option<(f64, f64)> {
    let x = x()?;
    let r = x.conn.query_pointer(x.root).ok()?.reply().ok()?;
    Some((r.root_x as f64, r.root_y as f64))
}

/// A full-screen program (a video, a game, a presentation) is the active window.
pub fn fullscreen_app(own: Option<&Window>) -> bool {
    let Some(x) = x() else { return false };
    let (Some(active), Some(state), Some(full)) =
        (atom("_NET_ACTIVE_WINDOW"), atom("_NET_WM_STATE"), atom("_NET_WM_STATE_FULLSCREEN"))
    else {
        return false;
    };
    let Some(win) = x.conn.get_property(false, x.root, active, AtomEnum::WINDOW, 0, 1).ok()
        .and_then(|c| c.reply().ok())
        .and_then(|r| r.value32().and_then(|mut v| v.next()))
    else {
        return false;
    };
    if win == 0 || own.and_then(xid) == Some(win) {
        return false;
    }
    x.conn.get_property(false, win, state, AtomEnum::ATOM, 0, 64).ok()
        .and_then(|c| c.reply().ok())
        .is_some_and(|r| r.value32().is_some_and(|mut v| v.any(|a| a == full)))
}

pub struct Presenter {
    _context: softbuffer::Context<Arc<Window>>,
    surface: softbuffer::Surface<Arc<Window>, Arc<Window>>,
    size: (u32, u32),
}

impl Presenter {
    pub fn new(window: Arc<Window>) -> Option<Presenter> {
        let context = softbuffer::Context::new(window.clone()).ok()?;
        let surface = softbuffer::Surface::new(&context, window).ok()?;
        Some(Presenter { _context: context, surface, size: (0, 0) })
    }

    /// Show a premultiplied RGBA picture the size of the window; only `damage` (pixels: x, y,
    /// width, height) changed since the last time.
    pub fn present(&mut self, pm: &Pixmap, damage: (u32, u32, u32, u32)) {
        let (w, h) = (pm.width(), pm.height());
        if self.size != (w, h) {
            let (Some(nw), Some(nh)) = (NonZeroU32::new(w), NonZeroU32::new(h)) else { return };
            if self.surface.resize(nw, nh).is_err() {
                return;
            }
            self.size = (w, h);
        }
        let Ok(mut buf) = self.surface.buffer_mut() else { return };
        // a fresh buffer needs everything; one we filled before only the changed part
        let (dx, dy, dw, dh) = if buf.age() == 0 { (0, 0, w, h) } else { damage };
        let (x1, y1) = ((dx + dw).min(w), (dy + dh).min(h));
        if dx >= x1 || dy >= y1 {
            return;
        }
        let src = pm.data();
        // 32-bit X visuals take premultiplied ARGB: the alpha byte is used as it is.
        for row in dy..y1 {
            let (a, b) = ((row * w + dx) as usize, (row * w + x1) as usize);
            for (dst, p) in buf[a..b].iter_mut().zip(src[a * 4..b * 4].chunks_exact(4)) {
                *dst = (p[3] as u32) << 24 | (p[0] as u32) << 16 | (p[1] as u32) << 8 | p[2] as u32;
            }
        }
        let rect = softbuffer::Rect {
            x: dx,
            y: dy,
            width: NonZeroU32::new(x1 - dx).unwrap_or(NonZeroU32::MIN),
            height: NonZeroU32::new(y1 - dy).unwrap_or(NonZeroU32::MIN),
        };
        let _ = buf.present_with_damage(&[rect]);
    }
}
