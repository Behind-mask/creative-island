//! Linux and BSD on X11: live pictures of other windows. A compositor keeps each window's picture
//! somewhere of its own, whatever covers it; the X server makes that small (Render) and tells when
//! it changes (Damage), so only small pictures come over to us, and none while nothing moves.
//! Without a compositor there are none: there is no picture of what is covered.

use std::error::Error;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tiny_skia::Pixmap;
use winit::window::Window as Ours;
use x11rb::connection::Connection;
use x11rb::protocol::composite::ConnectionExt as _;
use x11rb::protocol::damage::{self, ConnectionExt as _};
use x11rb::protocol::render::{self, ConnectionExt as _, CreatePictureAux, PictOp, PictType, Repeat, Transform};
use x11rb::protocol::xproto::{AtomEnum, ConnectionExt as _, ImageFormat, ImageOrder, Window};
use x11rb::protocol::Event;
use x11rb::rust_connection::RustConnection;

use crate::model::{AppEvent, Tx};

/// At most this often: enough to follow a film.
const EVERY: Duration = Duration::from_millis(80);

type Res<T> = Result<T, Box<dyn Error>>;

/// Gone when it is dropped.
pub struct Picture {
    /// The room for it, in pixels; None: it is over.
    room: Arc<Mutex<Option<(i32, i32)>>>,
}

impl Picture {
    /// Of the window with this number. It comes as `AppEvent::Thumb` once it has a place.
    pub fn new(_: &Ours, of: u64, tx: &Tx) -> Option<Picture> {
        let room = Arc::new(Mutex::new(Some((0, 0))));
        let (watched, tx) = (room.clone(), tx.clone());
        std::thread::Builder::new().name("preview".into()).spawn(move || {
            // (an error: the window is gone, or nobody keeps pictures of windows; its icon stays)
            let _ = watch(of, &watched, &mut |p| tx.send_event(AppEvent::Thumb(of, Arc::new(p))).is_ok());
        }).ok()?;
        Some(Picture { room })
    }

    /// Only the size counts: we paint it ourselves.
    pub fn place(&mut self, _: i32, _: i32, w: i32, h: i32) {
        *self.room.lock().unwrap_or_else(|e| e.into_inner()) = Some((w, h));
    }
}

impl Drop for Picture {
    fn drop(&mut self) {
        *self.room.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
}

fn watch(of: u64, room: &Mutex<Option<(i32, i32)>>, tell: &mut dyn FnMut(Pixmap) -> bool) -> Res<()> {
    let Some(x) = X::new(of as Window)? else { return Ok(()) };
    let (mut last, mut news) = ((0, 0), true);
    loop {
        while let Some(e) = x.conn.poll_for_event()? {
            news |= matches!(e, Event::DamageNotify(_));
        }
        let Some(now) = *room.lock().unwrap_or_else(|e| e.into_inner()) else { return Ok(()) };
        if now.0 > 0 && now.1 > 0 && (std::mem::take(&mut news) || now != last) {
            last = now;
            // (from here on, changes are told again)
            x.conn.damage_subtract(x.damage, x11rb::NONE, x11rb::NONE)?;
            // (it can't be seen just now: the last one stays)
            if let Ok(p) = x.picture(now) {
                if !tell(p) {
                    return Ok(());
                }
            }
        }
        std::thread::sleep(EVERY);
    }
}

struct X {
    conn: RustConnection,
    window: Window,
    /// The window with what the window manager put around it.
    frame: Window,
    damage: damage::Damage,
    /// How its pixels are kept, and how ours are to be.
    its: render::Pictformat,
    ours: render::Pictformat,
    margins: u32,
}

impl X {
    /// None: there is no compositor.
    fn new(window: Window) -> Res<Option<X>> {
        let (conn, screen) = x11rb::connect(None)?;
        let root = conn.setup().roots[screen].root;
        let atom = |n: &str| -> Res<u32> { Ok(conn.intern_atom(false, n.as_bytes())?.reply()?.atom) };
        let (manager, margins) = (atom(&format!("_NET_WM_CM_S{screen}"))?, atom("_GTK_FRAME_EXTENTS")?);
        if conn.get_selection_owner(manager)?.reply()?.owner == x11rb::NONE || conn.setup().image_byte_order != ImageOrder::LSB_FIRST {
            return Ok(None);
        }
        // (each wants to be asked for its version first)
        conn.composite_query_version(0, 4)?.reply()?;
        conn.damage_query_version(1, 1)?.reply()?;
        conn.render_query_version(0, 11)?.reply()?;
        let mut frame = window;
        loop {
            let up = conn.query_tree(frame)?.reply()?.parent;
            if up == root || up == x11rb::NONE {
                break;
            }
            frame = up;
        }
        let visual = conn.get_window_attributes(frame)?.reply()?.visual;
        let all = conn.render_query_pict_formats()?.reply()?;
        let its = all.screens.iter().flat_map(|s| &s.depths).flat_map(|d| &d.visuals).find(|v| v.visual == visual).ok_or("no format")?.format;
        let argb = |f: &&render::Pictforminfo| {
            let d = f.direct;
            f.type_ == PictType::DIRECT && f.depth == 32 && (d.alpha_shift, d.red_shift, d.green_shift, d.blue_shift) == (24, 16, 8, 0)
                && [d.alpha_mask, d.red_mask, d.green_mask, d.blue_mask] == [255; 4]
        };
        let ours = all.formats.iter().find(argb).ok_or("no format")?.id;
        let damage = conn.generate_id()?;
        conn.damage_create(damage, frame, damage::ReportLevel::NON_EMPTY)?.check()?;
        Ok(Some(X { conn, window, frame, damage, its, ours, margins }))
    }

    /// As large as fits into this room.
    fn picture(&self, room: (i32, i32)) -> Res<Pixmap> {
        let c = &self.conn;
        let g = c.get_geometry(self.frame)?.reply()?;
        let (mut from, mut size) = ((0, 0), (g.width as i32 + 2 * g.border_width as i32, g.height as i32 + 2 * g.border_width as i32));
        // (programs that draw their own frame have a see-through margin for its shadow)
        let m = c.get_property(false, self.window, self.margins, AtomEnum::CARDINAL, 0, 4)?.reply()?;
        if let Some([l, r, t, b]) = m.value32().map(|v| v.map(|v| v.min(1000) as i32).collect::<Vec<_>>()).as_deref() {
            if size.0 > l + r && size.1 > t + b {
                (from, size) = ((*l, *t), (size.0 - l - r, size.1 - t - b));
            }
        }
        let [_, _, w, h] = super::fit(size, (0, 0, room.0, room.1));
        // (the window has a new one after each change of its size)
        let whole = c.generate_id()?;
        c.composite_name_window_pixmap(self.frame, whole)?.check()?;
        let mut rubbish = Rubbish { conn: c, pixmaps: vec![whole], pictures: Vec::new() };
        let mut now = c.generate_id()?;
        c.render_create_picture(now, whole, self.its, &CreatePictureAux::new().repeat(Repeat::PAD))?.check()?;
        rubbish.pictures.push(now);
        // By halves until it is nearly small enough: one pixel of two by two is their middle, but one
        // of ten by ten would be only four of them, and letters would fall apart.
        let mut to = (0, 0);
        while to != (w, h) {
            let half = |a: i32, end: i32| if a > 2 * end { (a + 1) / 2 } else { end };
            to = (half(size.0, w), half(size.1, h));
            let (pixmap, next) = (c.generate_id()?, c.generate_id()?);
            c.create_pixmap(32, pixmap, self.frame, to.0 as u16, to.1 as u16)?;
            rubbish.pixmaps.push(pixmap);
            c.render_create_picture(next, pixmap, self.ours, &CreatePictureAux::new().repeat(Repeat::PAD))?;
            rubbish.pictures.push(next);
            c.render_set_picture_transform(now, larger(size, to, from))?;
            c.render_set_picture_filter(now, b"bilinear", &[])?;
            c.render_composite(PictOp::SRC, now, x11rb::NONE, next, 0, 0, 0, 0, 0, 0, to.0 as u16, to.1 as u16)?;
            (now, size, from) = (next, to, (0, 0));
        }
        let last = *rubbish.pixmaps.last().ok_or("no picture")?;
        let data = c.get_image(ImageFormat::Z_PIXMAP, last, 0, 0, w as u16, h as u16, !0)?.reply()?.data;
        let mut pm = Pixmap::new(w as u32, h as u32).ok_or("no size")?;
        if data.len() != pm.data().len() {
            return Err("not 32 bits for a pixel".into());
        }
        for (to, c) in pm.data_mut().chunks_exact_mut(4).zip(data.chunks_exact(4)) {
            // (no colour may be stronger than what covers: that is what the painter relies on)
            to.copy_from_slice(&[c[2].min(c[3]), c[1].min(c[3]), c[0].min(c[3]), c[3]]);
        }
        Ok(pm)
    }
}

/// Where in the larger picture each pixel of the smaller one comes from.
fn larger(from: (i32, i32), to: (i32, i32), corner: (i32, i32)) -> Transform {
    let fixed = |v: f64| (v * 65536.0).round() as i32;
    let k = |a: i32, b: i32| fixed(a as f64 / b as f64);
    Transform {
        matrix11: k(from.0, to.0), matrix13: fixed(corner.0 as f64),
        matrix22: k(from.1, to.1), matrix23: fixed(corner.1 as f64),
        matrix33: fixed(1.0),
        ..Default::default()
    }
}

/// What the server keeps for us until we are done with one picture, also when that fails.
struct Rubbish<'a> {
    conn: &'a RustConnection,
    pixmaps: Vec<u32>,
    pictures: Vec<u32>,
}

impl Drop for Rubbish<'_> {
    fn drop(&mut self) {
        self.pictures.iter().for_each(|p| drop(self.conn.render_free_picture(*p)));
        self.pixmaps.iter().for_each(|p| drop(self.conn.free_pixmap(*p)));
        let _ = self.conn.flush();
    }
}
