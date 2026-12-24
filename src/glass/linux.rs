//! Linux and BSD: the wallpaper, from the picture most programs that paint one leave behind (X11).

use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::Duration;

use tiny_skia::Pixmap;
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{AtomEnum, ChangeWindowAttributesAux, ConnectionExt, EventMask, ImageFormat, ImageOrder, Window};
use x11rb::rust_connection::RustConnection;

use super::{is_empty, shrink, See, Told};
use crate::shell::Area;

/// How often it looks whether there is news of the wallpaper.
const EVERY: Duration = Duration::from_secs(1);

#[derive(Default)]
struct Asked {
    part: Area,
    new: bool,
    over: bool,
}

#[derive(Clone, Default)]
pub struct Stop(Arc<(Mutex<Asked>, Condvar)>);

impl Stop {
    fn change(&self, f: impl FnOnce(&mut Asked)) {
        f(&mut self.0.0.lock().unwrap_or_else(PoisonError::into_inner));
        self.0.1.notify_all();
    }

    pub fn now(&self) {
        self.change(|a| a.over = true);
    }

    pub fn ask(&self, part: Area) {
        self.change(|a| {
            a.new |= a.part != part;
            a.part = part;
        });
    }

    /// Waits until something is asked for, or it is time to look again. None: it is over.
    fn wait(&self) -> Option<(Area, bool)> {
        let mut a = self.0.0.lock().unwrap_or_else(PoisonError::into_inner);
        loop {
            if a.over {
                return None;
            }
            if std::mem::take(&mut a.new) && !is_empty(&a.part) {
                return Some((a.part, true));
            }
            if is_empty(&a.part) {
                a = self.0.1.wait(a).unwrap_or_else(PoisonError::into_inner);
                continue;
            }
            let (b, timeout) = self.0.1.wait_timeout(a, EVERY).unwrap_or_else(PoisonError::into_inner);
            a = b;
            if timeout.timed_out() && !a.over && !a.new {
                return Some((a.part, false));
            }
        }
    }
}

struct X {
    conn: RustConnection,
    root: Window,
    /// `_XROOTPMAP_ID`
    name: u32,
}

impl X {
    fn new() -> Option<X> {
        std::env::var_os("DISPLAY")?;
        let (conn, screen) = x11rb::connect(None).ok()?;
        let root = conn.setup().roots.get(screen)?.root;
        let name = conn.intern_atom(false, b"_XROOTPMAP_ID").ok()?.reply().ok()?.atom;
        let on = ChangeWindowAttributesAux::new().event_mask(EventMask::PROPERTY_CHANGE);
        conn.change_window_attributes(root, &on).ok()?.check().ok()?;
        Some(X { conn, root, name })
    }

    /// Whether the wallpaper is another one. None: there is no screen any more.
    fn news(&self) -> Option<bool> {
        let mut any = false;
        while let Some(e) = self.conn.poll_for_event().ok()? {
            any |= matches!(e, x11rb::protocol::Event::PropertyNotify(p) if p.atom == self.name);
        }
        Some(any)
    }

    fn picture(&self, part: Area) -> Option<Pixmap> {
        let id = self.conn.get_property(false, self.root, self.name, AtomEnum::PIXMAP, 0, 1).ok()?.reply().ok()?.value32()?.next()?;
        let g = self.conn.get_geometry(id).ok()?.reply().ok()?;
        let setup = self.conn.setup();
        let bits = setup.pixmap_formats.iter().find(|f| f.depth == g.depth)?.bits_per_pixel;
        if g.depth < 24 || bits != 32 || setup.image_byte_order != ImageOrder::LSB_FIRST {
            return None;
        }
        let c = inside(part, (g.width as i32, g.height as i32))?;
        let ask = self.conn.get_image(ImageFormat::Z_PIXMAP, id, c.x as i16, c.y as i16, c.w as u16, c.h as u16, !0);
        let data = ask.ok()?.reply().ok()?.data;
        shrink(&spread(&data, c, part)?, (part.w as u32, part.h as u32), part.w as usize * 4, true)
    }
}

/// What there is of `part` in a picture of this size, or the nearest line or corner of it.
fn inside(part: Area, (w, h): (i32, i32)) -> Option<Area> {
    if is_empty(&part) || w <= 0 || h <= 0 || part.w > 16_384 || part.h > 16_384 {
        return None;
    }
    let cut = |from: i32, len: i32, all: i32| {
        let a = from.clamp(0, all - 1);
        (a, from.saturating_add(len).clamp(a + 1, all) - a)
    };
    let ((x, w), (y, h)) = (cut(part.x, part.w, w), cut(part.y, part.h, h));
    Some(Area { x, y, w, h })
}

/// All of `part`, of which `data` has only `c`: its edges go on.
fn spread(data: &[u8], c: Area, part: Area) -> Option<Vec<u8>> {
    let line = c.w as usize * 4;
    if data.len() < line * c.h as usize {
        return None;
    }
    if (c.w, c.h) == (part.w, part.h) {
        return Some(data.to_vec());
    }
    let mut all = Vec::with_capacity(part.w as usize * part.h as usize * 4);
    for y in part.y..part.y + part.h {
        let row = &data[(y - c.y).clamp(0, c.h - 1) as usize * line..][..line];
        for x in part.x..part.x + part.w {
            all.extend_from_slice(&row[(x - c.x).clamp(0, c.w - 1) as usize * 4..][..4]);
        }
    }
    Some(all)
}

/// (other windows can't be seen without a compositor's help)
pub fn watch(stop: &Stop, _see: See, tell: &mut dyn FnMut(Area, Option<Pixmap>) -> Told) {
    let mut x: Option<X> = None;
    while let Some((part, new)) = stop.wait() {
        if x.is_none() && new {
            x = X::new();
        }
        let news = x.as_ref().map(X::news);
        if news == Some(None) {
            x = None;
        }
        if (new || news.flatten() == Some(true)) && tell(part, x.as_ref().and_then(|x| x.picture(part))) == Told::Over {
            return;
        }
    }
}

/// No common way to know.
pub fn saving_power() -> bool {
    false
}

#[cfg(test)]
#[test]
fn a_part_beside_the_picture() {
    let part = Area { x: -1, y: 1, w: 4, h: 2 };
    let c = inside(part, (2, 2)).unwrap();
    assert_eq!(c, Area { x: 0, y: 1, w: 2, h: 1 });
    assert_eq!(spread(&[1, 1, 1, 1, 2, 2, 2, 2], c, part).unwrap(), [[1; 4], [1; 4], [2; 4], [2; 4]].concat().repeat(2));
    assert_eq!(inside(Area { x: 50, y: 0, w: 5, h: 5 }, (1, 1)), Some(Area { x: 0, y: 0, w: 1, h: 1 }), "one colour");
    assert!(spread(&[0; 4], c, part).is_none() && inside(Area::default(), (2, 2)).is_none());
}
