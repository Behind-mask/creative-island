//! Linux and BSD on X11 (also XWayland): softbuffer draws into a 32-bit (see-through)
//! window; a separate X connection keeps the window above others on every desktop, reads
//! where the pointer is and whether a full-screen program is in front.

use std::num::NonZeroU32;
use std::sync::{Arc, Mutex, OnceLock};

use tiny_skia::Pixmap;
use winit::event_loop::EventLoopBuilder;
use winit::platform::x11::{EventLoopBuilderExtX11, WindowAttributesExtX11, WindowType};
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::{Window, WindowAttributes};
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{
    AtomEnum, ChangeWindowAttributesAux, ConfigureWindowAux, ConnectionExt, Gravity, InputFocus, PropMode, Window as XWindow,
};
use x11rb::protocol::shape::{self, ConnectionExt as _};
use x11rb::protocol::xproto::{ClipOrdering, Rectangle};
use x11rb::properties::{WmHints, WmSizeHints, WmSizeHintsSpecification};
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

use crate::surface::Kind;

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

/// X11's keyboard libraries take a language without a character set, like `en_IN`, for an old
/// Latin-1 one even where the system uses UTF-8, and then can't read its table of accents.
/// Give them the full name. Call it first in `main`: it changes the environment.
pub fn name_the_charset() {
    let set = |k: &&str| std::env::var(k).is_ok_and(|v| !v.is_empty());
    let Some(key) = ["LC_ALL", "LC_CTYPE", "LANG"].into_iter().find(set) else { return };
    let Some(full) = std::env::var(key).ok().and_then(|v| with_utf8(&v)) else { return };
    let Ok(name) = std::ffi::CString::new(full.as_str()) else { return };
    // SAFETY: no other thread runs yet, and the strings end in a zero.
    unsafe {
        libc::setlocale(libc::LC_CTYPE, c"".as_ptr());
        let now = std::ffi::CStr::from_ptr(libc::nl_langinfo(libc::CODESET)).to_bytes() == b"UTF-8";
        if now && !libc::setlocale(libc::LC_CTYPE, name.as_ptr()).is_null() {
            // (LC_ALL goes before LC_CTYPE; LANG also decides other things, so leave that)
            std::env::set_var(if key == "LC_ALL" { key } else { "LC_CTYPE" }, &full);
        }
        libc::setlocale(libc::LC_CTYPE, c"C".as_ptr());
    }
}

/// `en_IN` → `en_IN.UTF-8`. None: it names a character set already, or is no language.
fn with_utf8(locale: &str) -> Option<String> {
    if locale.contains(['.', '/']) || !locale.contains('_') {
        return None;
    }
    Some(match locale.split_once('@') {
        Some((l, variant)) => format!("{l}.UTF-8@{variant}"),
        None => format!("{locale}.UTF-8"),
    })
}

#[test]
fn completes_the_language_name() {
    assert_eq!(with_utf8("en_IN").as_deref(), Some("en_IN.UTF-8"));
    assert_eq!(with_utf8("sd_IN@devanagari").as_deref(), Some("sd_IN.UTF-8@devanagari"));
    for l in ["en_IN.UTF-8", "de_DE.ISO-8859-1", "C", "POSIX"] {
        assert_eq!(with_utf8(l), None, "{l}");
    }
}

#[test]
fn widgets_are_below() {
    assert_eq!(states(Kind::Overlay)[0], "_NET_WM_STATE_ABOVE");
    assert_eq!(states(Kind::Desktop)[0], "_NET_WM_STATE_BELOW");
    assert_eq!(states(Kind::Overlay)[1..], states(Kind::Desktop)[1..]);
}

pub fn event_loop_options<T>(b: &mut EventLoopBuilder<T>) {
    // On Wayland, windows can't keep themselves on top or know where the pointer is:
    // use XWayland when it is there.
    if std::env::var_os("DISPLAY").is_some() {
        b.with_x11();
    }
}

pub fn window_attributes(a: WindowAttributes, kind: Kind) -> WindowAttributes {
    if kind == Kind::Ordinary {
        return a.with_name("creative-island", "creative-island");
    }
    // (a notification stays above other windows, whatever else it asks for)
    let what = if kind == Kind::Desktop { WindowType::Utility } else { WindowType::Notification };
    a.with_transparent(true)
        .with_resizable(true) // by us: there is no frame to do it with
        .with_x11_window_type(vec![what])
        .with_name("creative-island", "creative-island")
}

pub(super) fn xid(window: &Window) -> Option<XWindow> {
    match window.window_handle().ok()?.as_raw() {
        RawWindowHandle::Xlib(h) => Some(h.window as XWindow),
        RawWindowHandle::Xcb(h) => Some(h.window.get()),
        _ => None,
    }
}

/// Show or hide an overlay.
pub fn show(window: &Window, on: bool) {
    window.set_visible(on);
}

/// What the window manager is told about a window without a frame.
fn states(kind: Kind) -> [&'static str; 4] {
    let level = if kind == Kind::Desktop { "_NET_WM_STATE_BELOW" } else { "_NET_WM_STATE_ABOVE" };
    [level, "_NET_WM_STATE_STICKY", "_NET_WM_STATE_SKIP_TASKBAR", "_NET_WM_STATE_SKIP_PAGER"]
}

/// Before the window first shows: above others (a widget: below them), on all desktops, not in task bars.
/// The window manager paints the title bar.
pub fn caption(_: &Window, _: Option<[u8; 3]>, _: bool) {}

pub fn prepare_window(window: &Window, kind: Kind) {
    if kind == Kind::Ordinary {
        return;
    }
    let (Some(x), Some(id)) = (x(), xid(window)) else { return };
    let states: Vec<u32> = states(kind).iter().filter_map(|n| atom(n)).collect();
    if let Some(state) = atom("_NET_WM_STATE") {
        let _ = x.conn.change_property32(PropMode::REPLACE, id, state, AtomEnum::ATOM, &states);
    }
    if let Some(desk) = atom("_NET_WM_DESKTOP") {
        let _ = x.conn.change_property32(PropMode::REPLACE, id, desk, AtomEnum::CARDINAL, &[0xFFFF_FFFF]);
    }
    // a click on it must not take the keyboard from the program below: the window manager
    // leaves the focus alone, `take_keyboard` sets it when a field needs it
    if let Some(mut h) = WmHints::get(&x.conn, id).ok().and_then(|c| c.reply().ok()).map(|h| h.unwrap_or_default()) {
        h.input = Some(false);
        let _ = h.set(&x.conn, id);
    }
    // it has the place we give it: without this, a window manager looks for one itself every time
    // the window shows
    if let Some(mut h) = WmSizeHints::get_normal_hints(&x.conn, id).ok().and_then(|c| c.reply().ok()).map(|h| h.unwrap_or_default()) {
        if h.position.is_none() {
            h.position = Some((WmSizeHintsSpecification::UserSpecified, 0, 0)); // (only that there is one counts)
            let _ = h.set_normal_hints(&x.conn, id);
        }
    }
    // a new size leaves the picture where it was: in the middle, at the top
    let _ = x.conn.change_window_attributes(id, &ChangeWindowAttributesAux::new().bit_gravity(Gravity::NORTH));
    let _ = x.conn.flush();
}

/// Leave the window out of pictures of the screen, or no longer.
pub fn leave_out(window: &Window, out: bool) {
    window.set_visible(!out);
    if out {
        if let Some(x) = x() {
            let _ = x.conn.flush();
        }
        std::thread::sleep(std::time::Duration::from_millis(120)); // until the others have painted what was behind it
    }
}

/// The window can be moved and resized in one step, without a flicker.
pub const RESIZES: bool = true;

/// Move and resize the window (pixels).
pub fn set_geometry(window: &Window, x: i32, y: i32, w: u32, h: u32) {
    let (Some(c), Some(id)) = (self::x(), xid(window)) else { return };
    let _ = c.conn.configure_window(id, &ConfigureWindowAux::new().x(x).y(y).width(w).height(h));
    let _ = c.conn.flush();
}

/// Like a panel: below notifications, as which our other windows go, and it may be at an edge that
/// is reserved. (Xfce pushes other windows away from there, but for the one that reserves it.)
pub fn as_panel(window: &Window) {
    let (Some(c), Some(id)) = (self::x(), xid(window)) else { return };
    if let (Some(name), Some(what)) = (atom("_NET_WM_WINDOW_TYPE"), atom("_NET_WM_WINDOW_TYPE_DOCK")) {
        let _ = c.conn.change_property32(PropMode::REPLACE, id, name, AtomEnum::ATOM, &[what]);
        let _ = c.conn.flush();
    }
}

/// A widget comes above all windows while the keyboard is there, or goes back below them.
pub fn lift(window: &Window, on: bool) {
    use x11rb::protocol::xproto::{ClientMessageEvent, EventMask};
    let (Some(c), Some(id)) = (self::x(), xid(window)) else { return };
    let (Some(state), Some(above), Some(below)) = (atom("_NET_WM_STATE"), atom("_NET_WM_STATE_ABOVE"), atom("_NET_WM_STATE_BELOW")) else { return };
    let (gone, new) = if on { (below, above) } else { (above, below) };
    // (0: no longer, 1: from now on; and 2: a pager or the like asks for it)
    for (how, what) in [(0, gone), (1, new)] {
        let ev = ClientMessageEvent::new(32, id, state, [how, what, 0, 2, 0]);
        let _ = c.conn.send_event(false, c.root, EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY, ev);
    }
    let _ = c.conn.flush();
}

/// Above the others that are always on top.
pub fn raise(window: &Window) {
    let (Some(c), Some(id)) = (self::x(), xid(window)) else { return };
    let _ = c.conn.configure_window(id, &ConfigureWindowAux::new().stack_mode(x11rb::protocol::xproto::StackMode::ABOVE));
    let _ = c.conn.flush();
}

/// All screens together, in pixels.
pub(super) fn desktop_size() -> Option<(i32, i32)> {
    let x = x()?;
    let g = x.conn.get_geometry(x.root).ok()?.reply().ok()?;
    Some((g.width as i32, g.height as i32))
}

/// The room at the edges that windows leave free for this one; None: none.
pub(super) fn set_strut(id: XWindow, all: Option<&[u32; 12]>) {
    let (Some(x), Some(part), Some(old)) = (x(), atom("_NET_WM_STRUT_PARTIAL"), atom("_NET_WM_STRUT")) else { return };
    let _ = match all {
        Some(all) => {
            let _ = x.conn.change_property32(PropMode::REPLACE, id, old, AtomEnum::CARDINAL, &all[..4]);
            x.conn.change_property32(PropMode::REPLACE, id, part, AtomEnum::CARDINAL, all).map(|_| ())
        }
        None => {
            let _ = x.conn.delete_property(id, old);
            x.conn.delete_property(id, part).map(|_| ())
        }
    };
    let _ = x.conn.flush();
}

/// The part of a screen (pixels) that panels leave free.
pub fn work_area(screen: crate::shell::Area) -> crate::shell::Area {
    static AREA: OnceLock<Option<u32>> = OnceLock::new();
    let free = || {
        let x = x()?;
        let area = (*AREA.get_or_init(|| atom("_NET_WORKAREA")))?;
        let r = x.conn.get_property(false, x.root, area, AtomEnum::CARDINAL, 0, 4).ok()?.reply().ok()?;
        let v: Vec<i32> = r.value32()?.map(|v| v as i32).collect();
        // (it is one for all screens together: the part on this one)
        let [x, y, w, h] = v[..] else { return None };
        let (left, top) = (x.max(screen.x), y.max(screen.y));
        let (right, end) = ((x + w).min(screen.x + screen.w), (y + h).min(screen.y + screen.h));
        (right > left && end > top).then_some(crate::shell::Area { x: left, y: top, w: right - left, h: end - top })
    };
    free().unwrap_or(screen)
}

/// How many pixels panels keep free at the top of the desktop.
pub fn reserved_top() -> Option<i32> {
    static AREA: OnceLock<Option<u32>> = OnceLock::new();
    let x = x()?;
    let area = (*AREA.get_or_init(|| atom("_NET_WORKAREA")))?;
    let r = x.conn.get_property(false, x.root, area, AtomEnum::CARDINAL, 0, 4).ok()?.reply().ok()?;
    r.value32()?.nth(1).map(|y| y as i32)
}

/// The parts of the window (pixels: x, y, width, height) that take clicks and touches; the rest
/// lets them through. The X server keeps to it by itself, so a finger, which gives no sign before
/// it lands, gets there too.
pub fn set_click_areas(window: &Window, _kind: Kind, areas: &[(i32, i32, u32, u32)], _pointer_beside: bool) {
    let (Some(c), Some(id)) = (self::x(), xid(window)) else {
        let _ = window.set_cursor_hittest(!areas.is_empty());
        return;
    };
    let small = |v: u32| v.min(u16::MAX as u32) as u16;
    let r: Vec<Rectangle> = areas.iter()
        .map(|a| Rectangle { x: a.0 as i16, y: a.1 as i16, width: small(a.2), height: small(a.3) })
        .collect();
    if let Ok(done) = c.conn.shape_rectangles(shape::SO::SET, shape::SK::INPUT, ClipOrdering::UNSORTED, id, 0, 0, &r) {
        done.ignore_error(); // the window may be gone by now
    }
    let _ = c.conn.flush();
}

/// Where the pointer is on the whole screen, in pixels.
pub fn cursor_position(_scale: f64) -> Option<(f64, f64)> {
    let x = x()?;
    let r = x.conn.query_pointer(x.root).ok()?.reply().ok()?;
    Some((r.root_x as f64, r.root_y as f64))
}

/// Whether a button of the mouse is held down.
pub fn button_held() -> bool {
    use x11rb::protocol::xproto::KeyButMask;
    let held = || {
        let x = x()?;
        let r = x.conn.query_pointer(x.root).ok()?.reply().ok()?;
        Some(r.mask.contains(KeyButMask::BUTTON1))
    };
    held().unwrap_or(true)
}

/// A name for a screen that it still has after the next start: that of its connector.
pub fn screen_name(m: &winit::monitor::MonitorHandle) -> String {
    m.name().unwrap_or_default()
}

/// The screens as the X server has them now; those that are known when it does not say.
pub(super) fn screens(known: Vec<super::screens::Screen>) -> Vec<super::screens::Screen> {
    use std::sync::Mutex;
    use std::time::{Duration, Instant};
    use x11rb::protocol::randr::ConnectionExt as _;
    type Now = Vec<(String, crate::shell::Area, bool)>;
    // (asked for with every step of a movement: they do not change that often)
    const LOOK: Duration = Duration::from_millis(500);
    static SEEN: Mutex<Option<(Instant, Now)>> = Mutex::new(None);
    let ask = || -> Option<Now> {
        let x = x()?;
        let all = x.conn.randr_get_monitors(x.root, true).ok()?.reply().ok()?.monitors;
        Some(all.iter().map(|m| {
            let name = x.conn.get_atom_name(m.name).ok().and_then(|c| c.reply().ok()).map_or(String::new(), |r| String::from_utf8_lossy(&r.name).into_owned());
            (name, crate::shell::Area { x: m.x.into(), y: m.y.into(), w: m.width.into(), h: m.height.into() }, m.primary)
        }).collect())
    };
    let Ok(mut seen) = SEEN.lock() else { return known };
    if seen.as_ref().is_none_or(|(t, _)| t.elapsed() >= LOOK) {
        *seen = Some((Instant::now(), ask().unwrap_or_default()));
    }
    let now = seen.as_ref().map(|s| s.1.clone()).unwrap_or_default();
    if now.is_empty() { known } else { super::screens::with_known(now, &known) }
}

/// The pointer does not get past this line, but for the way back. Until it is dropped.
pub struct Stop(u32);

impl Stop {
    /// Along this side of `area`, which it does not leave there.
    pub fn new(area: crate::shell::Area, side: super::reserve::Side) -> Option<Stop> {
        use super::reserve::Side;
        use x11rb::protocol::xfixes::{BarrierDirections as To, ConnectionExt as _};
        static THERE: OnceLock<bool> = OnceLock::new();
        let x = x()?;
        // (they came with version 5)
        if !*THERE.get_or_init(|| x.conn.xfixes_query_version(5, 0).ok().and_then(|c| c.reply().ok()).is_some_and(|v| v.major_version >= 5)) {
            return None;
        }
        let n = |v: i32| v.clamp(0, u16::MAX.into()) as u16;
        let (left, top, right, end) = (n(area.x), n(area.y), n(area.x + area.w), n(area.y + area.h));
        let (from, to, back) = match side {
            Side::Top => ((left, top), (right, top), To::POSITIVE_Y),
            Side::Bottom => ((left, end), (right, end), To::NEGATIVE_Y),
            Side::Left => ((left, top), (left, end), To::POSITIVE_X),
            Side::Right => ((right, top), (right, end), To::NEGATIVE_X),
        };
        let id = x.conn.generate_id().ok()?;
        x.conn.xfixes_create_pointer_barrier(id, x.root, from.0, from.1, to.0, to.1, back, &[]).ok()?.check().ok()?;
        Some(Stop(id))
    }
}

impl Drop for Stop {
    fn drop(&mut self) {
        use x11rb::protocol::xfixes::ConnectionExt as _;
        if let Some(x) = x() {
            if let Ok(done) = x.conn.xfixes_delete_pointer_barrier(self.0) {
                done.ignore_error();
            }
            let _ = x.conn.flush();
        }
    }
}

/// Lay these right below each other: that is up to the window manager here.
pub fn stack(_: &[&Window]) {}

/// The window manager keeps widgets where they belong.
pub fn keep_on_desktop(_: &[&Window]) -> bool {
    false
}

pub fn desktop_in_front() -> bool {
    false
}

/// Who had the keyboard before us.
static BEFORE: Mutex<Option<XWindow>> = Mutex::new(None);
/// The window of ours that took it last. From one of ours to another, who had it before stays the same.
static TAKEN: Mutex<Option<XWindow>> = Mutex::new(None);

fn focused() -> Option<XWindow> {
    Some(x()?.conn.get_input_focus().ok()?.reply().ok()?.focus)
}

fn give_focus(to: XWindow) {
    let Some(x) = x() else { return };
    if let Ok(c) = x.conn.set_input_focus(InputFocus::PARENT, to, x11rb::CURRENT_TIME) {
        c.ignore_error(); // it may be gone by now
    }
    let _ = x.conn.flush();
}

/// The window that has the keyboard, and the one that gets it back from us.
pub fn in_front() -> Option<usize> {
    focused().map(|w| w as usize)
}

pub fn gets_it_back() -> Option<usize> {
    BEFORE.lock().ok()?.map(|w| w as usize)
}

/// Ctrl, Alt, Shift or the Super key is down: with it Ctrl+V would mean something else.
pub fn holds_modifier() -> bool {
    use x11rb::protocol::xproto::KeyButMask as K;
    let mask = || Some(x()?.conn.query_pointer(x()?.root).ok()?.reply().ok()?.mask);
    mask().is_some_and(|m| m.intersects(K::CONTROL | K::MOD1 | K::MOD4 | K::SHIFT))
}

/// In terminals Ctrl+V is something else: there it takes Shift, too.
fn is_terminal(class: &str) -> bool {
    let c = class.to_lowercase();
    ["term", "konsole", "kitty", "alacritty", "tilix", "ghostty", "guake", "yakuake"].iter().any(|n| c.contains(n))
}

/// Ctrl+V, as if somebody pressed it: into the window that has the keyboard. False: that is not possible.
pub fn paste() -> bool {
    use x11rb::protocol::xproto::{KEY_PRESS_EVENT, KEY_RELEASE_EVENT};
    use x11rb::protocol::xtest::ConnectionExt as _;
    const CONTROL: u32 = 0xFFE3;
    const SHIFT: u32 = 0xFFE1;
    let go = || -> Option<()> {
        let x = x()?;
        x.conn.xtest_get_version(2, 2).ok()?.reply().ok()?;
        let setup = x.conn.setup();
        let (from, n) = (setup.min_keycode, setup.max_keycode - setup.min_keycode + 1);
        let map = x.conn.get_keyboard_mapping(from, n).ok()?.reply().ok()?;
        let code = |sym: u32| map.keysyms.chunks(map.keysyms_per_keycode.max(1) as usize).position(|k| k.contains(&sym)).map(|i| from + i as u8);
        // (what has the keyboard is often inside the window that has the name)
        let (mut w, mut terminal) = (focused()?, false);
        for _ in 0..8 {
            let class = x.conn.get_property(false, w, AtomEnum::WM_CLASS, AtomEnum::STRING, 0, 64).ok()?.reply().ok()?.value;
            if !class.is_empty() {
                terminal = is_terminal(&String::from_utf8_lossy(&class));
                break;
            }
            w = x.conn.query_tree(w).ok()?.reply().ok()?.parent;
            if w == x11rb::NONE || w == x.root {
                break;
            }
        }
        let mut keys = vec![code(CONTROL)?];
        if terminal {
            keys.push(code(SHIFT)?);
        }
        keys.push(code(u32::from(b'v'))?);
        let all = keys.iter().map(|k| (KEY_PRESS_EVENT, *k)).chain(keys.iter().rev().map(|k| (KEY_RELEASE_EVENT, *k)));
        for (what, key) in all {
            x.conn.xtest_fake_input(what, key, x11rb::CURRENT_TIME, x.root, 0, 0, 0).ok()?;
        }
        x.conn.flush().ok()
    };
    go().is_some()
}

pub fn take_keyboard(window: &Window) {
    let Some(id) = xid(window) else { return };
    if let (Some(now), Ok(mut before), Ok(mut taken)) = (focused().filter(|f| *f != id), BEFORE.lock(), TAKEN.lock()) {
        if before.is_none() || *taken != Some(now) {
            *before = Some(now);
        }
        *taken = Some(id);
    }
    give_focus(id);
}

pub fn has_keyboard(window: &Window) -> bool {
    xid(window).is_some_and(|id| focused() == Some(id))
}

pub fn release_keyboard(window: &Window) {
    // (another one of ours may have it by now, and gives it back then)
    if TAKEN.lock().is_ok_and(|t| t.is_some() && *t != xid(window)) {
        return;
    }
    let before = BEFORE.lock().ok().and_then(|mut b| b.take());
    if let Some(to) = before.filter(|_| has_keyboard(window)) {
        give_focus(to);
    }
}

/// Tell the app whether the desktop is dark, now and when that changes.
pub fn watch_theme(tx: crate::model::Tx) {
    const NAMESPACE: &str = "org.freedesktop.appearance";
    const KEY: &str = "color-scheme";
    let watch = move || -> zbus::Result<()> {
        use zbus::zvariant::{OwnedValue, Value};
        let conn = zbus::blocking::Connection::session()?;
        let path = "/org/freedesktop/portal/desktop";
        let p = zbus::blocking::Proxy::new(&conn, "org.freedesktop.portal.Desktop", path, "org.freedesktop.portal.Settings")?;
        // 1: dark, 2: light, 0: no preference
        let tell = |v: &Value| {
            let mut v = v;
            while let Value::Value(inner) = v {
                v = inner;
            }
            if let Value::U32(n) = v {
                let _ = tx.send_event(crate::model::AppEvent::SystemTheme { dark: *n != 2 });
            }
        };
        let changes = p.receive_signal("SettingChanged")?;
        let now: OwnedValue = p.call("Read", &(NAMESPACE, KEY))?;
        tell(&now);
        for m in changes {
            let body = m.body();
            if let Ok((n, k, v)) = body.deserialize::<(&str, &str, Value)>() {
                if (n, k) == (NAMESPACE, KEY) {
                    tell(&v);
                }
            }
        }
        Ok(())
    };
    let _ = std::thread::Builder::new().name("theme".into()).spawn(move || {
        if let Err(e) = watch() {
            eprintln!("creative-island: can't tell whether the desktop is dark or light: {e}");
        }
    });
}

/// After closing a window: hand what it used back to the system.
pub fn give_memory_back() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    // SAFETY: it may be called at any time.
    unsafe {
        libc::malloc_trim(0);
    }
}

/// A full-screen program (a video, a game, a presentation) is the active window.
pub fn fullscreen_app(own: Option<&Window>) -> bool {
    fullscreen_window(own).is_some()
}

/// ... and it is on this screen, or nobody knows where.
pub fn fullscreen_on(own: Option<&Window>, screen: crate::shell::Area) -> bool {
    let Some(win) = fullscreen_window(own) else { return false };
    let area = || {
        let x = x()?;
        let size = x.conn.get_geometry(win).ok()?.reply().ok()?;
        let at = x.conn.translate_coordinates(win, x.root, 0, 0).ok()?.reply().ok()?;
        Some(crate::shell::Area { x: at.dst_x.into(), y: at.dst_y.into(), w: size.width.into(), h: size.height.into() })
    };
    area().is_none_or(|a| a.meets(&screen))
}

fn fullscreen_window(own: Option<&Window>) -> Option<u32> {
    let x = x()?;
    let (Some(active), Some(state), Some(full)) =
        (atom("_NET_ACTIVE_WINDOW"), atom("_NET_WM_STATE"), atom("_NET_WM_STATE_FULLSCREEN"))
    else {
        return None;
    };
    let Some(win) = x.conn.get_property(false, x.root, active, AtomEnum::WINDOW, 0, 1).ok()
        .and_then(|c| c.reply().ok())
        .and_then(|r| r.value32().and_then(|mut v| v.next()))
    else {
        return None;
    };
    if win == 0 || own.and_then(xid) == Some(win) {
        return None;
    }
    x.conn.get_property(false, win, state, AtomEnum::ATOM, 0, 64).ok()
        .and_then(|c| c.reply().ok())
        .is_some_and(|r| r.value32().is_some_and(|mut v| v.any(|a| a == full)))
        .then_some(win)
}

/// (a program may not put itself before others here)
pub fn urgent() {}
pub fn hurry(_much: super::Haste) {}

/// There is no simple way to wait for the screen here: the timer has to do.
pub fn next_frame() -> bool {
    false
}

/// ... nor to know when it shows its pictures.
pub fn rhythm() -> Option<crate::rhythm::Rhythm> {
    None
}

/// Desktops have no common switch for this.
pub fn animates() -> bool {
    true
}

/// (what moves goes slower here anyway)
pub fn saves_power() -> bool {
    false
}

pub struct Presenter {
    _context: softbuffer::Context<Arc<Window>>,
    surface: softbuffer::Surface<Arc<Window>, Arc<Window>>,
    size: (u32, u32),
}

impl Presenter {
    pub fn new(window: Arc<Window>, _kind: Kind) -> Option<Presenter> {
        let context = softbuffer::Context::new(window.clone()).ok()?;
        let surface = softbuffer::Surface::new(&context, window).ok()?;
        Some(Presenter { _context: context, surface, size: (0, 0) })
    }

    /// Show a premultiplied RGBA picture the size of the window; only `damage` (pixels: x, y,
    /// width, height) changed since the last time.
    pub fn present(&mut self, pm: &Pixmap, damage: &[(u32, u32, u32, u32)], _at: Option<(i32, i32)>) {
        let (w, h) = (pm.width(), pm.height());
        if self.size != (w, h) {
            let (Some(nw), Some(nh)) = (NonZeroU32::new(w), NonZeroU32::new(h)) else { return };
            if self.surface.resize(nw, nh).is_err() {
                return;
            }
            self.size = (w, h);
        }
        let Ok(mut buf) = self.surface.buffer_mut() else { return };
        // a fresh buffer needs everything; one we filled before only the changed parts
        let all = [(0, 0, w, h)];
        let damage = if buf.age() == 0 { &all } else { damage };
        let src = pm.data();
        let mut rects = Vec::with_capacity(damage.len());
        for &(dx, dy, dw, dh) in damage {
            let (x1, y1) = ((dx + dw).min(w), (dy + dh).min(h));
            let (Some(width), Some(height)) = (x1.checked_sub(dx).and_then(NonZeroU32::new), y1.checked_sub(dy).and_then(NonZeroU32::new)) else { continue };
            // 32-bit X visuals take premultiplied ARGB: the alpha byte is used as it is.
            for row in dy..y1 {
                let (a, b) = ((row * w + dx) as usize, (row * w + x1) as usize);
                for (dst, p) in buf[a..b].iter_mut().zip(src[a * 4..b * 4].chunks_exact(4)) {
                    *dst = (p[3] as u32) << 24 | (p[0] as u32) << 16 | (p[1] as u32) << 8 | p[2] as u32;
                }
            }
            rects.push(softbuffer::Rect { x: dx, y: dy, width, height });
        }
        if !rects.is_empty() {
            let _ = buf.present_with_damage(&rects);
        }
    }
}
