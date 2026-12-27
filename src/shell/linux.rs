//! Linux and BSD: what the window manager tells about windows (EWMH), on X11.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use tiny_skia::{ColorU8, Pixmap};
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{
    AtomEnum, ChangeWindowAttributesAux, ClientMessageEvent, ConnectionExt, EventMask, PropMode, Window,
};
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

use super::{in_order, Area, Art, Do, Program, State, Win, ICON};

/// Many events come at once: look this often, and only when there were any.
const EVERY: Duration = Duration::from_millis(80);

#[derive(Clone, Default)]
pub struct Stop(Arc<AtomicBool>);

impl Stop {
    pub fn now(&self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

/// Where a window's best picture begins among its pictures, and how large it is: the smallest that is
/// large enough, or else the largest. They stand one after the other, each after its width and height;
/// `part` reads so many numbers from there. (Only the sizes are read here: all of them together may be
/// many megabytes.)
fn best_picture(part: &dyn Fn(u32, u32) -> Option<Vec<u32>>) -> Option<(u32, u32, u32)> {
    let (mut at, mut found) = (0u32, Vec::new());
    while let Some([w, h]) = part(at, 2).as_deref().filter(|_| found.len() < 32) {
        let (w, h) = (*w, *h);
        if w == 0 || h == 0 || w > 1024 || h > 1024 {
            break;
        }
        found.push((at + 2, w, h));
        at += 2 + w * h;
    }
    // (the last one may be cut off)
    found.retain(|(from, w, h)| part(from + w * h - 1, 1).is_some());
    found.iter().filter(|(_, w, _)| *w >= ICON).min_by_key(|(_, w, _)| *w).or_else(|| found.iter().max_by_key(|(_, w, _)| *w)).copied()
}

struct X {
    conn: RustConnection,
    root: Window,
    names: HashMap<&'static str, u32>,
}

const NAMES: [&str; 21] = [
    "_NET_CLIENT_LIST_STACKING", "_NET_ACTIVE_WINDOW", "_NET_WM_STATE", "_NET_WM_STATE_HIDDEN", "_NET_WM_STATE_SKIP_TASKBAR", "_NET_WM_WINDOW_TYPE",
    "_NET_WM_WINDOW_TYPE_NORMAL", "_NET_WM_WINDOW_TYPE_DIALOG", "_NET_WM_ICON", "WM_CHANGE_STATE", "_NET_WM_DESKTOP", "_NET_CURRENT_DESKTOP",
    "_NET_FRAME_EXTENTS", "_NET_CLOSE_WINDOW", "_NET_WM_NAME", "_NET_MOVERESIZE_WINDOW",
    "_NET_WM_STATE_MAXIMIZED_VERT", "_NET_WM_STATE_MAXIMIZED_HORZ", "_NET_WM_STATE_FULLSCREEN", "_NET_WM_WINDOW_OPACITY",
    "_NET_WM_PID",
];

impl X {
    fn new() -> Option<X> {
        std::env::var_os("DISPLAY")?;
        let (conn, screen) = x11rb::connect(None).ok()?;
        let root = conn.setup().roots.get(screen)?.root;
        let mut names = HashMap::new();
        for n in NAMES {
            names.insert(n, conn.intern_atom(false, n.as_bytes()).ok()?.reply().ok()?.atom);
        }
        Some(X { conn, root, names })
    }

    /// The numbers in a property, at most `most` of them.
    fn numbers(&self, w: Window, name: &str, most: u32) -> Vec<u32> {
        let ask = self.conn.get_property(false, w, self.names[name], AtomEnum::ANY, 0, most);
        let Some(r) = ask.ok().and_then(|c| c.reply().ok()) else { return Vec::new() };
        r.value32().map(|v| v.collect()).unwrap_or_default()
    }

    /// "Class", the second of the two names a window has.
    fn class(&self, w: Window) -> Option<String> {
        let r = self.conn.get_property(false, w, AtomEnum::WM_CLASS, AtomEnum::ANY, 0, 256).ok()?.reply().ok()?;
        let all: Vec<String> = r.value.split(|b| *b == 0).filter(|s| !s.is_empty()).map(|s| String::from_utf8_lossy(s).into_owned()).collect();
        all.last().cloned()
    }

    fn area(&self, w: Window) -> Option<Area> {
        let g = self.conn.get_geometry(w).ok()?.reply().ok()?;
        let at = self.conn.translate_coordinates(w, self.root, 0, 0).ok()?.reply().ok()?;
        let f = self.numbers(w, "_NET_FRAME_EXTENTS", 4);
        let edge = |i: usize| f.get(i).map_or(0, |v| *v as i32);
        Some(Area {
            x: at.dst_x as i32 - edge(0), y: at.dst_y as i32 - edge(2),
            w: g.width as i32 + edge(0) + edge(1), h: g.height as i32 + edge(2) + edge(3),
        })
    }

    /// The best of a window's pictures.
    fn icon(&self, w: Window) -> Option<Pixmap> {
        let part = |from: u32, many: u32| -> Option<Vec<u32>> {
            let r = self.conn.get_property(false, w, self.names["_NET_WM_ICON"], AtomEnum::ANY, from, many).ok()?.reply().ok()?;
            Some(r.value32()?.collect()).filter(|v: &Vec<u32>| v.len() == many as usize)
        };
        let (from, w, h) = best_picture(&part)?;
        let mut pm = Pixmap::new(w, h)?;
        for (to, c) in pm.pixels_mut().iter_mut().zip(part(from, w * h)?) {
            let [a, r, g, b] = c.to_be_bytes();
            *to = ColorU8::from_rgba(r, g, b, a).premultiply();
        }
        Some(pm)
    }

    /// Whether a task bar would show it.
    fn in_task_bar(&self, w: Window, state: &[u32]) -> bool {
        let kinds = self.numbers(w, "_NET_WM_WINDOW_TYPE", 8);
        let normal = kinds.is_empty() || kinds.iter().any(|k| [self.names["_NET_WM_WINDOW_TYPE_NORMAL"], self.names["_NET_WM_WINDOW_TYPE_DIALOG"]].contains(k));
        let here = self.numbers(self.root, "_NET_CURRENT_DESKTOP", 1);
        let its = self.numbers(w, "_NET_WM_DESKTOP", 1);
        // (all ones: on every desktop)
        let near = its.is_empty() || here.is_empty() || its[0] == u32::MAX || its == here;
        normal && near && !state.contains(&self.names["_NET_WM_STATE_SKIP_TASKBAR"])
    }

    fn look(&self, known: &mut Known) -> State {
        let mut windows = Vec::new();
        let all = self.numbers(self.root, "_NET_CLIENT_LIST_STACKING", 4096);
        for w in all.into_iter().rev() {
            let state = self.numbers(w, "_NET_WM_STATE", 32);
            if !self.in_task_bar(w, &state) {
                continue;
            }
            // (ours is on the screen anyway)
            let Some(class) = self.class(w).filter(|c| !c.eq_ignore_ascii_case("creative-island")) else { continue };
            if !known.programs.contains_key(&class) {
                known.programs.insert(class.clone(), Program { key: class.clone(), name: name(&class), icon: self.icon(w).and_then(Art::new).map(Arc::new).or_else(|| icon(&class)) });
            }
            // (to hear when it is moved or put away)
            if !known.heard.contains(&w) {
                let on = EventMask::PROPERTY_CHANGE | EventMask::STRUCTURE_NOTIFY;
                let _ = self.conn.change_window_attributes(w, &ChangeWindowAttributesAux::new().event_mask(on));
                known.heard.push(w);
            }
            windows.push(Win { id: w as u64, program: class, minimised: state.contains(&self.names["_NET_WM_STATE_HIDDEN"]), full: self.is_full(&state), area: self.area(w).unwrap_or_default() });
        }
        known.heard.retain(|h| windows.iter().any(|w| w.id == *h as u64));
        known.order = in_order(&known.order, &windows);
        let front = self.numbers(self.root, "_NET_ACTIVE_WINDOW", 1).first().map(|w| *w as u64);
        State {
            programs: known.order.iter().filter_map(|k| known.programs.get(k)).cloned().collect(),
            front: front.filter(|f| windows.iter().any(|w| w.id == *f)),
            windows,
        }
    }

    /// Maximised, and not hidden behind its own full screen.
    fn is_full(&self, state: &[u32]) -> bool {
        !state.contains(&self.names["_NET_WM_STATE_FULLSCREEN"]) && ["_NET_WM_STATE_MAXIMIZED_VERT", "_NET_WM_STATE_MAXIMIZED_HORZ"].iter().all(|n| state.contains(&self.names[n]))
    }

    fn set_full(&self, w: Window, on: bool) {
        self.ask(w, "_NET_WM_STATE", [on as u32, self.names["_NET_WM_STATE_MAXIMIZED_VERT"], self.names["_NET_WM_STATE_MAXIMIZED_HORZ"], 2, 0]);
        // (it takes the window manager a moment, and what follows must not overtake it)
        for _ in 0..30 {
            if self.is_full(&self.numbers(w, "_NET_WM_STATE", 32)) == on {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Not to be seen, or as ever.
    fn hide(&self, w: Window, on: bool) {
        let name = self.names["_NET_WM_WINDOW_OPACITY"];
        let _ = if on { self.conn.change_property32(PropMode::REPLACE, w, name, AtomEnum::CARDINAL, &[0]).map(|_| ()) } else { self.conn.delete_property(w, name).map(|_| ()) };
        let _ = self.conn.sync(); // (as below: else it may be lost)
    }

    /// With its frame; `size`: that, too.
    fn put(&self, w: Window, to: Area, size: bool) {
        const NORTH_WEST: u32 = 1;
        let f = self.numbers(w, "_NET_FRAME_EXTENTS", 4);
        let edge = |i: usize| f.get(i).map_or(0, |v| *v as i32);
        // (which of the numbers count, and that a task bar or pager asks)
        let flags = NORTH_WEST | 0x300 | if size { 0xc00 } else { 0 } | 2 << 12;
        let (wide, high) = ((to.w - edge(0) - edge(1)).max(1), (to.h - edge(2) - edge(3)).max(1));
        self.ask(w, "_NET_MOVERESIZE_WINDOW", [flags, to.x as u32, to.y as u32, wide as u32, high as u32]);
    }

    /// Ask the window manager for something.
    fn ask(&self, w: Window, what: &str, data: [u32; 5]) {
        let m = ClientMessageEvent::new(32, w, self.names[what], data);
        let _ = self.conn.send_event(false, self.root, EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY, m);
        // (wait until it has arrived: the connection closes next, and what is still under way is lost)
        let _ = self.conn.sync();
    }
}

/// Its .desktop file: named like the class, but often without its capitals. Else one that says that
/// its windows have this class.
pub(crate) fn entry(class: &str) -> Option<crate::apps::App> {
    named(class).or_else(|| crate::apps::listed().into_iter().find(|l| l.class.eq_ignore_ascii_case(class)).map(|l| l.app))
}

fn named(class: &str) -> Option<crate::apps::App> {
    [class.to_string(), class.to_lowercase()].iter().find_map(|id| crate::apps::by_id(id))
}

/// All programs, by the class their windows will have, if that leads back to them.
pub fn installed() -> Vec<Program> {
    let all = crate::apps::listed();
    let leads_to = |class: &str| named(class).or_else(|| all.iter().find(|l| l.class.eq_ignore_ascii_case(class)).map(|l| l.app.clone()));
    all.iter().map(|l| {
        let its = !l.class.is_empty() && leads_to(&l.class).is_some_and(|a| a.start == l.app.start);
        Program { key: if its { l.class.clone() } else { l.id.clone() }, name: l.app.name.clone(), icon: None }
    }).collect()
}

/// The picture its .desktop file names.
pub fn icon(key: &str) -> Option<Arc<Art>> {
    let file = crate::apps::icon(&entry(key)?)?;
    Art::new(crate::icons::open(&file)?).map(Arc::new)
}

/// What its .desktop file calls it, or its class with a capital.
fn name(class: &str) -> String {
    entry(class).map(|a| a.name).unwrap_or_else(|| {
        let mut c = class.chars();
        c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
    })
}

#[derive(Default)]
struct Known {
    programs: HashMap<String, Program>,
    order: Vec<String>,
    /// The windows that tell what happens to them.
    heard: Vec<Window>,
}

pub fn watch(stop: &Stop, tell: &mut dyn FnMut(State) -> bool) {
    let Some(x) = X::new() else { return };
    let on = ChangeWindowAttributesAux::new().event_mask(EventMask::PROPERTY_CHANGE);
    let _ = x.conn.change_window_attributes(x.root, &on);
    let (mut known, mut news) = (Known::default(), true);
    while !stop.0.load(Ordering::Relaxed) {
        loop {
            match x.conn.poll_for_event() {
                Ok(Some(_)) => news = true,
                Ok(None) => break,
                Err(_) => return,
            }
        }
        if std::mem::take(&mut news) && !tell(x.look(&mut known)) {
            return;
        }
        std::thread::sleep(EVERY);
    }
}

pub fn look_once() -> State {
    X::new().map(|x| x.look(&mut Known::default())).unwrap_or_default()
}

/// (its window may have another picture, once it runs)
pub fn describe(key: &str) -> Program {
    Program { key: key.into(), name: name(key), icon: icon(key) }
}

/// There is no list of these here.
pub fn background(_open: &[String]) -> Vec<Program> {
    Vec::new()
}

pub fn open(key: &str) {
    if let Some(Err(e)) = entry(key).map(|a| crate::apps::open(&a)) {
        eprintln!("creative-island: could not open {key}: {e}");
    }
}

/// (it does not wait anyway)
pub fn open_aside(key: &str) {
    open(key);
}

pub fn title(id: u64) -> String {
    let text = || {
        let x = X::new()?;
        let of = |name: u32| Some(x.conn.get_property(false, id as Window, name, AtomEnum::ANY, 0, 256).ok()?.reply().ok()?.value);
        let new = of(x.names["_NET_WM_NAME"]).filter(|v| !v.is_empty());
        Some(String::from_utf8_lossy(&new.or_else(|| of(AtomEnum::WM_NAME.into()))?).into_owned())
    };
    text().unwrap_or_default()
}

pub fn whose(id: u64) -> Option<String> {
    X::new()?.class(id as Window)
}

pub fn put_out(id: u64, to: Area, full: bool) -> Option<Area> {
    let (x, w) = (X::new()?, id as Window);
    let mut small = None;
    if full {
        x.set_full(w, false);
        small = x.area(w);
    }
    x.put(w, to, false);
    x.hide(w, true);
    small
}

pub fn put_in(id: u64, to: Area, full: bool, small: Option<Area>) {
    let (Some(x), w) = (X::new(), id as Window) else { return };
    x.hide(w, false);
    x.put(w, small.filter(|_| full).unwrap_or(to), true);
    if full {
        x.set_full(w, true);
    }
}

/// The process, when it runs on this computer.
fn process(x: &X, w: Window) -> Option<i32> {
    let machine = x.conn.get_property(false, w, AtomEnum::WM_CLIENT_MACHINE, AtomEnum::ANY, 0, 64).ok()?.reply().ok()?.value;
    let here = std::fs::read_to_string("/proc/sys/kernel/hostname").ok()?;
    let pid = *x.numbers(w, "_NET_WM_PID", 1).first()? as i32;
    let same = String::from_utf8_lossy(&machine).trim_end_matches('\0') == here.trim();
    (same && pid > 1 && pid as u32 != std::process::id()).then_some(pid)
}

pub fn kill(ids: &[u64]) -> Result<(), String> {
    let x = X::new().ok_or("X11")?;
    let mut wrong = None;
    // (all are looked up first: with the first one the others may go)
    let all: Vec<(Window, Option<i32>)> = ids.iter().map(|id| (*id as Window, process(&x, *id as Window))).collect();
    for (w, pid) in all {
        match pid {
            // SAFETY: only a number goes in.
            Some(pid) => if unsafe { libc::kill(pid, libc::SIGKILL) } != 0 {
                let e = std::io::Error::last_os_error();
                if e.raw_os_error() != Some(libc::ESRCH) {
                    wrong = Some(e.to_string());
                }
            },
            // (it loses its connection, which ends nearly every program)
            None => _ = x.conn.kill_client(w),
        }
    }
    let _ = x.conn.sync();
    wrong.map_or(Ok(()), Err)
}

pub fn act(d: Do) {
    let Some(x) = X::new() else { return };
    match d {
        // (2: from a pager or task bar, so the window manager does it)
        Do::Show(id) => x.ask(id as Window, "_NET_ACTIVE_WINDOW", [2, 0, 0, 0, 0]),
        Do::Minimise(id) => x.ask(id as Window, "WM_CHANGE_STATE", [3, 0, 0, 0, 0]),
        Do::Close(id) => x.ask(id as Window, "_NET_CLOSE_WINDOW", [0, 2, 0, 0, 0]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A window's pictures: only what is asked for is read, and the end may be missing.
    #[test]
    fn a_windows_best_picture() {
        let best = |sizes: &[u32], cut: usize| {
            let mut all: Vec<u32> = sizes.iter().flat_map(|s| [vec![*s, *s], vec![7; (s * s) as usize]].concat()).collect();
            all.truncate(all.len() - cut);
            let read = std::cell::Cell::new(0);
            let found = best_picture(&|from, many| {
                read.set(read.get() + many);
                all.get(from as usize..(from + many) as usize).map(<[u32]>::to_vec)
            });
            assert!(read.get() < 100, "only the sizes: {}", read.get());
            found
        };
        let after = |n: u32| 2 + n * n + 2;
        // (as VS Code has them: the first is as large as all that was read before)
        assert_eq!(best(&[1024, ICON, 16], 0), Some((after(1024), ICON, ICON)));
        assert_eq!(best(&[1024], 0), Some((2, 1024, 1024)));
        assert_eq!(best(&[16, 32], 0), Some((after(16), 32, 32)), "none is large enough");
        assert_eq!(best(&[32, 1024], 5), Some((2, 32, 32)), "the last one is cut off");
        assert_eq!((best(&[], 0), best(&[0], 0), best(&[48], 1)), (None, None, None));
    }
}
