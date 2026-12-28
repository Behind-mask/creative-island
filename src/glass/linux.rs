//! Linux and BSD: the windows that are behind, where a compositor runs, on the wallpaper; and that from the picture most programs that paint one leave behind (X11).
//! Some leave none (Xfce's, for one): then the desktop's own window has it, where a compositor runs.

use std::collections::HashMap;
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::{Duration, Instant};

use tiny_skia::Pixmap;
use x11rb::connection::{Connection, RequestConnection};
use x11rb::protocol::composite::{self, ConnectionExt as _};
use x11rb::protocol::damage::{self, ConnectionExt as _, ReportLevel};
use x11rb::protocol::xproto::{AtomEnum, ChangeWindowAttributesAux, ConnectionExt, Drawable, EventMask, ImageFormat, ImageOrder, MapState, Window};
use x11rb::rust_connection::RustConnection;

use super::{is_empty, shrink, Told};
use crate::shell::Area;

/// How often it looks whether there is news of the wallpaper.
const EVERY: Duration = Duration::from_secs(1);
/// So many of those pass before it looks again where nothing was found: at login the desktop may come after us.
const RETRY: u32 = 5;

#[derive(Default)]
struct Asked {
    part: Area,
    new: bool,
    /// With the windows on the wallpaper, this often at most.
    live: Option<Duration>,
    /// To be looked at now.
    soon: bool,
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
        // (only for another part: whoever is woken for nothing would never come to look for news)
        if self.0.0.lock().unwrap_or_else(PoisonError::into_inner).part != part {
            self.change(|a| (a.part, a.new) = (part, true));
        }
    }

    pub fn live(&self, every: Option<Duration>) {
        let old = self.0.0.lock().unwrap_or_else(PoisonError::into_inner).live;
        if old != every {
            self.change(|a| {
                a.new |= a.live.is_some() != every.is_some();
                (a.live, a.soon) = (every, true);
            });
        }
    }

    /// Waits until something is asked for, or it is time to look again. None: it is over.
    fn wait(&self) -> Option<(Area, bool, bool)> {
        let mut a = self.0.0.lock().unwrap_or_else(PoisonError::into_inner);
        let began = Instant::now();
        loop {
            if a.over {
                return None;
            }
            if std::mem::take(&mut a.new) && !is_empty(&a.part) {
                a.soon = false;
                return Some((a.part, true, a.live.is_some()));
            }
            if is_empty(&a.part) {
                a = self.0.1.wait(a).unwrap_or_else(PoisonError::into_inner);
                continue;
            }
            if std::mem::take(&mut a.soon) {
                return Some((a.part, false, a.live.is_some()));
            }
            // (counted from the beginning, however often it is woken)
            let left = a.live.unwrap_or(EVERY).saturating_sub(began.elapsed());
            if left.is_zero() {
                return Some((a.part, false, a.live.is_some()));
            }
            a = self.0.1.wait_timeout(a, left).unwrap_or_else(PoisonError::into_inner).0;
        }
    }
}

struct X {
    conn: RustConnection,
    root: Window,
    /// `_XROOTPMAP_ID`
    name: u32,
    /// The desktop's window, if that is where the wallpaper was found, and what tells when it changes.
    desktop: Option<(Window, damage::Damage)>,
    /// `_NET_CLIENT_LIST_STACKING`
    order: u32,
    /// The windows on it that are seen, and what tells when they change.
    seen: HashMap<Window, damage::Damage>,
    /// Windows that come, go or move are news, too.
    live: bool,
    /// What was looked at last: what changes elsewhere is no news.
    part: Area,
}

/// A window that is behind: what the compositor keeps, where that is, and whether all of it is solid.
struct Shown {
    frame: Window,
    at: Area,
    solid: bool,
}

/// What a window shows of the part: where on the screen, four bytes for each pixel, and whether nothing is seen through it.
struct Layer {
    at: Area,
    data: Vec<u8>,
    solid: bool,
}

impl X {
    fn new() -> Option<X> {
        std::env::var_os("DISPLAY")?;
        let (conn, screen) = x11rb::connect(None).ok()?;
        let root = conn.setup().roots.get(screen)?.root;
        let name = conn.intern_atom(false, b"_XROOTPMAP_ID").ok()?.reply().ok()?.atom;
        let order = conn.intern_atom(false, b"_NET_CLIENT_LIST_STACKING").ok()?.reply().ok()?.atom;
        let on = ChangeWindowAttributesAux::new().event_mask(EventMask::PROPERTY_CHANGE | EventMask::SUBSTRUCTURE_NOTIFY);
        conn.change_window_attributes(root, &on).ok()?.check().ok()?;
        Some(X { conn, root, name, desktop: None, order, seen: HashMap::new(), live: false, part: Area::default() })
    }

    /// Whether the wallpaper is another one. None: there is no screen any more.
    fn news(&self) -> Option<bool> {
        let mut any = false;
        while let Some(e) = self.conn.poll_for_event().ok()? {
            any |= match e {
                x11rb::protocol::Event::PropertyNotify(p) => p.atom == self.name || self.live && p.atom == self.order,
                x11rb::protocol::Event::ConfigureNotify(_) | x11rb::protocol::Event::MapNotify(_) | x11rb::protocol::Event::UnmapNotify(_) => self.live,
                x11rb::protocol::Event::DamageNotify(d) => {
                    // (only then it tells of the next change)
                    let _ = self.conn.damage_subtract(d.damage, x11rb::NONE, x11rb::NONE);
                    let _ = self.conn.flush();
                    // (all that changed lies in there; a pixel more, for a window with a line around it)
                    let (g, c) = (d.geometry, d.area);
                    meet(Area { x: g.x as i32 + c.x as i32 - 1, y: g.y as i32 + c.y as i32 - 1, w: c.width as i32 + 2, h: c.height as i32 + 2 }, self.part)
                }
                _ => false,
            };
        }
        Some(any)
    }

    fn picture(&mut self, part: Area, live: bool) -> Option<Pixmap> {
        (self.live, self.part) = (live, part);
        if let Some(p) = live.then(|| self.with_windows(part)).flatten() {
            return Some(p);
        }
        self.wallpaper(part).and_then(|all| small(&all, part))
    }

    /// Four bytes for each pixel of `part`.
    fn wallpaper(&mut self, part: Area) -> Option<Vec<u8>> {
        self.left_behind(part).or_else(|| self.on_desktop(part))
    }

    /// What other programs show there. None: only the wallpaper is there, or nobody can tell.
    fn with_windows(&mut self, part: Area) -> Option<Pixmap> {
        if is_empty(&part) || part.w > 16_384 || part.h > 16_384 {
            return None;
        }
        let all = self.windows(part)?;
        // From the top down to one that covers everything: nothing below that is to be seen. (Many programs could
        // be seen through, but are not: only their picture tells.)
        let (mut layers, mut frames, mut covered) = (Vec::new(), Vec::new(), false);
        for w in all.iter().rev() {
            // (first, so that no change is missed)
            self.listen_to(w.frame);
            frames.push(w.frame);
            // (one may close while it is looked at)
            let Some(l) = self.layer(w, part) else { continue };
            covered = l.solid && l.at == part;
            layers.push(l);
            if covered {
                break;
            }
        }
        self.listen_only_to(&frames);
        if all.is_empty() {
            return None;
        }
        if covered && layers.len() == 1 {
            return small(&layers[0].data, part);
        }
        let mut to = match covered {
            true => layers.pop()?.data,
            false => self.wallpaper(part).unwrap_or_else(|| vec![0; part.w as usize * part.h as usize * 4]),
        };
        layers.iter().rev().for_each(|l| lay(l, part, &mut to));
        small(&to, part)
    }

    /// The windows over a part of the screen, the lowest first; not our own, and not the desktop.
    fn windows(&self, part: Area) -> Option<Vec<Shown>> {
        self.conn.extension_information(composite::X11_EXTENSION_NAME).ok()??;
        self.conn.composite_query_version(0, 4).ok()?.reply().ok()?;
        let atom = |name: &[u8]| Some(self.conn.intern_atom(false, name).ok()?.reply().ok()?.atom);
        let (pid, kind, desktop) = (atom(b"_NET_WM_PID")?, atom(b"_NET_WM_WINDOW_TYPE")?, atom(b"_NET_WM_WINDOW_TYPE_DESKTOP")?);
        let numbers = |w: Window, name: u32, of: AtomEnum| -> Option<Vec<u32>> {
            Some(self.conn.get_property(false, w, name, of, 0, 1024).ok()?.reply().ok()?.value32()?.collect())
        };
        let one = |w: Window| -> Option<Shown> {
            if self.conn.get_window_attributes(w).ok()?.reply().ok()?.map_state != MapState::VIEWABLE {
                return None;
            }
            if numbers(w, pid, AtomEnum::CARDINAL).is_some_and(|p| p.first() == Some(&std::process::id())) || numbers(w, kind, AtomEnum::ATOM).is_some_and(|k| k.contains(&desktop)) {
                return None;
            }
            let frame = self.frame_of(w)?;
            let g = self.conn.get_geometry(frame).ok()?.reply().ok()?;
            let line = 2 * g.border_width as i32;
            let at = Area { x: g.x as i32, y: g.y as i32, w: g.width as i32 + line, h: g.height as i32 + line };
            meet(at, part).then_some(Shown { frame, at, solid: g.depth == 24 })
        };
        Some(numbers(self.root, self.order, AtomEnum::WINDOW)?.into_iter().filter_map(one).collect())
    }

    /// What the window manager put around it: that is what a compositor keeps.
    fn frame_of(&self, mut w: Window) -> Option<Window> {
        loop {
            let up = self.conn.query_tree(w).ok()?.reply().ok()?.parent;
            if up == self.root || up == x11rb::NONE {
                return Some(w);
            }
            w = up;
        }
    }

    /// Be told when this one changes, and where.
    fn listen_to(&mut self, w: Window) {
        let conn = &self.conn;
        if self.seen.contains_key(&w) || !matches!(conn.extension_information(damage::X11_EXTENSION_NAME), Ok(Some(_))) {
            return;
        }
        let made = || {
            conn.damage_query_version(1, 1).ok()?.reply().ok()?;
            let d = conn.generate_id().ok()?;
            conn.damage_create(d, w, ReportLevel::BOUNDING_BOX).ok()?.check().ok()?;
            Some(d)
        };
        if let Some(d) = made() {
            self.seen.insert(w, d);
        }
    }

    /// The others are not behind any more.
    fn listen_only_to(&mut self, frames: &[Window]) {
        let conn = &self.conn;
        self.seen.retain(|w, d| {
            let stays = frames.contains(w);
            if !stays {
                let _ = conn.damage_destroy(*d);
            }
            stays
        });
        let _ = conn.flush();
    }

    /// What a window shows there now.
    fn layer(&self, w: &Shown, part: Area) -> Option<Layer> {
        let (x, y) = (w.at.x.max(part.x), w.at.y.max(part.y));
        let at = Area { x, y, w: (w.at.x + w.at.w).min(part.x + part.w) - x, h: (w.at.y + w.at.h).min(part.y + part.h) - y };
        let picture = self.conn.generate_id().ok()?;
        self.conn.composite_name_window_pixmap(w.frame, picture).ok()?.check().ok()?;
        let data = self.raw(picture, Area { x: x - w.at.x, y: y - w.at.y, ..at });
        let _ = self.conn.free_pixmap(picture);
        let data = data?;
        let solid = w.solid || data.chunks_exact(4).all(|c| c[3] == 255);
        Some(Layer { at, data, solid })
    }

    fn left_behind(&self, part: Area) -> Option<Vec<u8>> {
        let id = self.conn.get_property(false, self.root, self.name, AtomEnum::PIXMAP, 0, 1).ok()?.reply().ok()?.value32()?.next()?;
        if id == x11rb::NONE { None } else { self.take(id, part) }
    }

    /// From the window that is the desktop. A compositor keeps all of it, whatever lies above.
    fn on_desktop(&mut self, part: Area) -> Option<Vec<u8>> {
        let w = self.find_desktop()?;
        if self.desktop.is_none_or(|d| d.0 != w) {
            if let Some((_, old)) = self.desktop.take() {
                let _ = self.conn.damage_destroy(old);
            }
            self.conn.extension_information(damage::X11_EXTENSION_NAME).ok()??;
            self.conn.damage_query_version(1, 1).ok()?.reply().ok()?;
            let d = self.conn.generate_id().ok()?;
            self.conn.damage_create(d, w, ReportLevel::BOUNDING_BOX).ok()?.check().ok()?;
            self.desktop = Some((w, d));
        }
        let at = self.conn.translate_coordinates(w, self.root, 0, 0).ok()?.reply().ok()?;
        let picture = self.conn.generate_id().ok()?;
        self.conn.composite_name_window_pixmap(w, picture).ok()?.check().ok()?;
        let taken = self.take(picture, Area { x: part.x - at.dst_x as i32, y: part.y - at.dst_y as i32, ..part });
        let _ = self.conn.free_pixmap(picture);
        taken
    }

    /// The window that says it is the desktop, with what the window manager put around it: that is
    /// what a compositor keeps.
    fn find_desktop(&self) -> Option<Window> {
        self.conn.extension_information(composite::X11_EXTENSION_NAME).ok()??;
        self.conn.composite_query_version(0, 4).ok()?.reply().ok()?;
        let atom = |name: &[u8]| Some(self.conn.intern_atom(false, name).ok()?.reply().ok()?.atom);
        let (all, kind, desktop) = (atom(b"_NET_CLIENT_LIST")?, atom(b"_NET_WM_WINDOW_TYPE")?, atom(b"_NET_WM_WINDOW_TYPE_DESKTOP")?);
        let numbers = |w: Window, name: u32, of: AtomEnum| -> Option<Vec<u32>> {
            Some(self.conn.get_property(false, w, name, of, 0, 1024).ok()?.reply().ok()?.value32()?.collect())
        };
        let seen = |w: Window| self.conn.get_window_attributes(w).ok().and_then(|a| a.reply().ok()).is_some_and(|a| a.map_state == MapState::VIEWABLE);
        let w = numbers(self.root, all, AtomEnum::WINDOW)?.into_iter()
            .find(|w| numbers(*w, kind, AtomEnum::ATOM).is_some_and(|k| k.contains(&desktop)) && seen(*w))?;
        self.frame_of(w)
    }

    fn take(&self, id: Drawable, part: Area) -> Option<Vec<u8>> {
        let g = self.conn.get_geometry(id).ok()?.reply().ok()?;
        let c = inside(part, (g.width as i32, g.height as i32))?;
        spread(&self.raw(id, c)?, c, part)
    }

    /// `c` lies inside the picture. Four bytes a pixel, blue first.
    fn raw(&self, id: Drawable, c: Area) -> Option<Vec<u8>> {
        let g = self.conn.get_geometry(id).ok()?.reply().ok()?;
        let setup = self.conn.setup();
        let bits = setup.pixmap_formats.iter().find(|f| f.depth == g.depth)?.bits_per_pixel;
        if g.depth < 24 || bits != 32 || setup.image_byte_order != ImageOrder::LSB_FIRST {
            return None;
        }
        let ask = self.conn.get_image(ImageFormat::Z_PIXMAP, id, c.x as i16, c.y as i16, c.w as u16, c.h as u16, !0);
        let data = ask.ok()?.reply().ok()?.data;
        (data.len() == c.w as usize * c.h as usize * 4).then_some(data)
    }
}

/// Lay a window over what is there already.
fn lay(l: &Layer, part: Area, to: &mut [u8]) {
    let wide = l.at.w as usize * 4;
    for (i, from) in l.data.chunks_exact(wide).enumerate() {
        let at = ((l.at.y - part.y) as usize + i) * part.w as usize * 4 + (l.at.x - part.x) as usize * 4;
        let Some(line) = to.get_mut(at..at + wide) else { return };
        if l.solid {
            line.copy_from_slice(from);
            continue;
        }
        for (d, s) in line.chunks_exact_mut(4).zip(from.chunks_exact(4)) {
            let rest = 255 - s[3] as u32;
            (0..3).for_each(|i| d[i] = (s[i] as u32 + (d[i] as u32 * rest + 127) / 255).min(255) as u8);
        }
    }
}

/// They have a pixel in common.
fn meet(a: Area, b: Area) -> bool {
    a.x < b.x + b.w && a.y < b.y + b.h && a.x + a.w > b.x && a.y + a.h > b.y
}

fn small(all: &[u8], part: Area) -> Option<Pixmap> {
    shrink(all, (part.w as u32, part.h as u32), part.w as usize * 4, true)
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

pub fn watch(stop: &Stop, tell: &mut dyn FnMut(Area, Option<Pixmap>, bool, bool) -> Told) {
    let mut x: Option<X> = None;
    let mut without = 0; // so many looks ago there was nothing
    while let Some((part, new, live)) = stop.wait() {
        if x.is_none() && new {
            x = X::new();
        }
        let news = x.as_ref().map(X::news);
        if news == Some(None) {
            x = None;
        }
        without += (without > 0) as u32;
        let again = without > RETRY;
        if new || again || news.flatten() == Some(true) {
            let p = x.as_mut().and_then(|x| x.picture(part, live));
            without = p.is_none() as u32;
            if tell(part, p, new, live) == Told::Over {
                return;
            }
        }
    }
}

/// No common way to know.
pub fn saving_power() -> bool {
    false
}

/// Whether this screen's wallpaper is found: cargo test wallpaper_here -- --ignored --nocapture
#[cfg(test)]
#[test]
#[ignore]
fn wallpaper_here() {
    let mut x = X::new().expect("a screen");
    let part = Area { x: 0, y: 0, w: 1920, h: 1080 };
    println!("left behind: {}, on the desktop: {}", x.left_behind(part).is_some(), x.on_desktop(part).is_some());
    let t = std::time::Instant::now();
    let live = std::env::var_os("LIVE").is_some();
    let p = x.picture(part, live).expect("a wallpaper");
    println!("{:?}, {} x {}", t.elapsed(), p.width(), p.height());
    if let Some(to) = std::env::var_os("UI_GALLERY") {
        image::save_buffer(std::path::Path::new(&to).join("wallpaper.png"), p.data(), p.width(), p.height(), image::ColorType::Rgba8).unwrap();
    }
}

/// Those who ask do so once a second and more, mostly for the same: it still looks for news in between.
#[cfg(test)]
#[test]
fn asking_for_the_same_does_not_keep_it_from_looking() {
    let (stop, part) = (Stop::default(), Area { x: 0, y: 0, w: 9, h: 9 });
    stop.ask(part);
    stop.live(Some(Duration::from_millis(100)));
    assert_eq!(stop.wait(), Some((part, true, true)));
    let (other, over) = (stop.clone(), Arc::new(std::sync::atomic::AtomicBool::new(false)));
    let ends = over.clone();
    let asks = std::thread::spawn(move || {
        while !ends.load(std::sync::atomic::Ordering::Relaxed) {
            other.ask(part);
            other.change(|_| ()); // (woken, too)
            std::thread::sleep(Duration::from_millis(10));
        }
    });
    let began = Instant::now();
    let looked = stop.wait();
    let took = began.elapsed();
    over.store(true, std::sync::atomic::Ordering::Relaxed);
    asks.join().unwrap();
    assert_eq!(looked, Some((part, false, true)));
    assert!(took >= Duration::from_millis(100) && took < Duration::from_secs(5), "{took:?}");
}

#[cfg(test)]
#[test]
fn windows_lie_on_each_other() {
    let part = Area { x: 10, y: 10, w: 3, h: 1 };
    let mut to = [100u8; 12];
    lay(&Layer { at: Area { x: 11, w: 2, ..part }, data: [[50, 0, 0, 128], [7, 8, 9, 255]].concat(), solid: false }, part, &mut to);
    assert_eq!(to[..3], [100; 3]);
    assert_eq!(to[4..7], [100, 50, 50], "half of what is below is seen");
    assert_eq!(to[8..11], [7, 8, 9]);
    lay(&Layer { at: Area { w: 1, ..part }, data: vec![1, 2, 3, 0], solid: true }, part, &mut to);
    assert_eq!(to[..3], [1, 2, 3]);
    assert!(meet(part, Area { x: 12, y: 10, w: 9, h: 9 }) && !meet(part, Area { x: 13, y: 10, w: 9, h: 9 }) && !meet(part, Area { x: 0, y: 0, w: 90, h: 10 }));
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
