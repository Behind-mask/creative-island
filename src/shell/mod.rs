//! The windows of other programs, and what to do with them: for the Dock.
//!   Windows: EnumWindows, told by window events
//!   Linux:   the window manager's lists (EWMH), on X11

#[cfg_attr(windows, path = "windows.rs")]
#[cfg_attr(unix, path = "linux.rs")]
pub(crate) mod imp;

use std::sync::Arc;

use tiny_skia::Pixmap;

use crate::model::{AppEvent, Tx};

/// The pixels of a program's icon, each way (or what comes closest).
const ICON: u32 = 128;

/// An icon in two sizes: made much smaller at once, a picture gets rough.
#[derive(Debug)]
pub struct Art {
    large: Pixmap,
    small: Pixmap,
}

impl Art {
    pub fn new(large: Pixmap) -> Option<Art> {
        let img = image::RgbaImage::from_raw(large.width(), large.height(), large.data().to_vec())?;
        // (the colours are multiplied already, so nothing see-through bleeds in)
        let half = |v: u32| (v / 2).max(1);
        let small = image::imageops::resize(&img, half(large.width()), half(large.height()), image::imageops::FilterType::Triangle);
        let size = tiny_skia::IntSize::from_wh(small.width(), small.height())?;
        Some(Art { small: Pixmap::from_vec(small.into_raw(), size)?, large })
    }

    /// As it was given.
    pub fn large(&self) -> &Pixmap {
        &self.large
    }

    /// The one to draw `pixels` wide.
    pub fn at(&self, pixels: f32) -> &Pixmap {
        if pixels <= self.small.width() as f32 * 1.1 { &self.small } else { &self.large }
    }
}

/// A program with a window.
#[derive(Clone, Debug)]
pub struct Program {
    /// The same for all its windows, and the next time it runs.
    pub key: String,
    pub name: String,
    pub icon: Option<Arc<Art>>,
}

impl PartialEq for Program {
    fn eq(&self, o: &Program) -> bool {
        self.key == o.key && self.name == o.name && self.icon.is_some() == o.icon.is_some()
    }
}

/// Of a window on the screen, in pixels of the whole desktop.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Area {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Area {
    pub fn meets(&self, o: &Area) -> bool {
        self.x < o.x + o.w && o.x < self.x + self.w && self.y < o.y + o.h && o.y < self.y + self.h
    }
}

/// A window someone would find in a task bar.
#[derive(Clone, Debug, PartialEq)]
pub struct Win {
    pub id: u64,
    /// Its program's key.
    pub program: String,
    pub minimised: bool,
    /// Maximised.
    pub full: bool,
    pub area: Area,
}

/// How things stand.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct State {
    pub programs: Vec<Program>,
    /// The topmost first.
    pub windows: Vec<Win>,
    /// The one in use.
    pub front: Option<u64>,
}

impl State {
    /// A program's windows, the topmost first.
    pub fn of<'a>(&'a self, key: &'a str) -> impl Iterator<Item = &'a Win> {
        self.windows.iter().filter(move |w| w.program == key)
    }

    /// What a click on a program does: bring it to the front; there already, go on to its next
    /// window, or put its only one away.
    pub fn click(&self, key: &str) -> Option<Do> {
        let mine: Vec<&Win> = self.of(key).collect();
        let first = mine.first()?;
        if !mine.iter().any(|w| Some(w.id) == self.front) {
            // (one that is still open goes before one that was put away)
            return Some(Do::Show(mine.iter().find(|w| !w.minimised).unwrap_or(first).id));
        }
        match mine.iter().rev().find(|w| Some(w.id) != self.front && !w.minimised) {
            Some(next) => Some(Do::Show(next.id)),
            None => self.front.map(Do::Minimise),
        }
    }
}

/// The programs of `windows`, each once: those of `before` keep their places, new ones follow.
fn in_order(before: &[String], windows: &[Win]) -> Vec<String> {
    let runs = |k: &String| windows.iter().any(|w| w.program == *k);
    let mut all: Vec<String> = before.iter().filter(|k| runs(k)).cloned().collect();
    // (from the bottom up: the oldest is most likely there)
    for w in windows.iter().rev() {
        if !all.contains(&w.program) {
            all.push(w.program.clone());
        }
    }
    all
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Do {
    /// To the front, also when it was put away.
    Show(u64),
    Minimise(u64),
    /// Ask it to close, as with its own button.
    Close(u64),
}

/// Ends when it is dropped.
pub struct Watch(imp::Stop);

impl Watch {
    /// Sends `AppEvent::Shell` with how things stand, now and after every change.
    pub fn start(tx: Tx) -> Watch {
        let stop = imp::Stop::default();
        let handle = stop.clone();
        let _ = std::thread::Builder::new().name("shell".into()).spawn(move || {
            crate::control::prepare_thread();
            let mut last: Option<State> = None;
            imp::watch(&handle, &mut |s: State| {
                last.as_ref() == Some(&s) || {
                    last = Some(s.clone());
                    tx.send_event(AppEvent::Shell(s)).is_ok()
                }
            });
        });
        Watch(stop)
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        self.0.now();
    }
}

/// Sends `AppEvent::Background` with the programs that run without a window; `open`: the keys of
/// those that have one.
pub fn ask_background(open: Vec<String>, tx: Tx) {
    let _ = std::thread::Builder::new().name("background".into()).spawn(move || {
        crate::control::prepare_thread();
        let _ = tx.send_event(AppEvent::Background(imp::background(&open)));
    });
}

/// Sends `AppEvent::Apps` with all programs on this computer: first their names, then their icons too.
pub fn ask_apps(tx: Tx) {
    const PAGE: usize = 18;
    let _ = std::thread::Builder::new().name("programs".into()).spawn(move || {
        crate::control::prepare_thread();
        let mut all = imp::installed();
        all.sort_by_cached_key(|p| (p.name.to_lowercase(), p.key.clone()));
        let mut seen = std::collections::HashSet::new();
        all.retain(|p| seen.insert(p.key.to_lowercase()));
        if tx.send_event(AppEvent::Apps(all.clone())).is_ok() {
            // (all of them take seconds: page by page, those that are seen first come first)
            for from in (0..all.len()).step_by(PAGE) {
                all.iter_mut().skip(from).take(PAGE).for_each(|p| p.icon = imp::icon(&p.key));
                if tx.send_event(AppEvent::Apps(all.clone())).is_err() {
                    return;
                }
            }
        }
    });
}

/// Only their names, for Search: `AppEvent::Names`. Icons are asked for one by one (`ask_icons`).
pub fn ask_names(tx: Tx) {
    let _ = std::thread::Builder::new().name("programs".into()).spawn(move || {
        crate::control::prepare_thread();
        let mut all = imp::installed();
        all.sort_by_cached_key(|p| (p.name.to_lowercase(), p.key.clone()));
        let mut seen = std::collections::HashSet::new();
        all.retain(|p| seen.insert(p.key.to_lowercase()));
        let _ = tx.send_event(AppEvent::Names(all));
    });
}

/// Sends `AppEvent::IconIs` for each of these programs or files ("file:" and where it is).
pub fn ask_icons(keys: Vec<String>, tx: Tx) {
    let _ = std::thread::Builder::new().name("icons".into()).spawn(move || {
        crate::control::prepare_thread();
        for k in keys {
            let icon = imp::icon(&k);
            if tx.send_event(AppEvent::IconIs(k, icon)).is_err() {
                return;
            }
        }
    });
}

/// Sends `AppEvent::OpenWindows` with what stands in the titles of all windows.
pub fn ask_windows(tx: Tx) {
    let _ = std::thread::Builder::new().name("windows".into()).spawn(move || {
        crate::control::prepare_thread();
        let s = imp::look_once();
        let name = |k: &str| s.programs.iter().find(|p| p.key == k).map(|p| p.name.clone()).unwrap_or_default();
        let all = s.windows.iter().map(|w| crate::search::Window { id: w.id, name: name(&w.program), title: imp::title(w.id), program: w.program.clone() });
        let _ = tx.send_event(AppEvent::OpenWindows(all.filter(|w| !w.title.trim().is_empty()).collect()));
    });
}

/// Sends `AppEvent::Pinned` with what there is to know about these programs.
pub fn ask_programs(keys: Vec<String>, tx: Tx) {
    let _ = std::thread::Builder::new().name("pins".into()).spawn(move || {
        crate::control::prepare_thread();
        let _ = tx.send_event(AppEvent::Pinned(keys.iter().map(|k| imp::describe(k)).collect()));
    });
}

/// Start a program, or bring back the window of one that runs without.
pub fn open(key: &str) {
    imp::open(key);
}

/// The same, without waiting until the system has done so.
pub fn open_aside(key: &str) {
    imp::open_aside(key);
}

/// What stands in a window's title.
pub fn title(id: u64) -> String {
    imp::title(id)
}

/// The program a window belongs to; None: there is no such window (any more).
pub fn whose(id: u64) -> Option<String> {
    imp::whose(id)
}

/// Put a window beside the screen, without bringing it to the front. One that is maximised is not
/// so any more; then this returns where it is otherwise, if that can be told.
pub fn put_out(id: u64, to: Area, full: bool) -> Option<Area> {
    imp::put_out(id, to, full)
}

/// Put a window here; or maximise it, and `small` is where it is otherwise.
pub fn put_in(id: u64, to: Area, full: bool, small: Option<Area>) {
    imp::put_in(id, to, full, small);
}

/// End the programs of these windows at once, whatever they are doing.
pub fn kill(ids: &[u64]) -> Result<(), String> {
    imp::kill(ids)
}

/// Does not wait for the other program.
pub fn act(d: Do) {
    imp::act(d);
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn win(id: u64, program: &str, minimised: bool) -> Win {
        Win { id, program: program.into(), minimised, full: false, area: Area { x: 0, y: 0, w: 100, h: 100 } }
    }

    pub fn state(windows: Vec<Win>, front: Option<u64>) -> State {
        let programs = in_order(&[], &windows).into_iter().map(|k| Program { name: k.to_uppercase(), key: k, icon: None }).collect();
        State { programs, windows, front }
    }

    /// How things stand on this computer.
    pub fn real() -> State {
        imp::look_once()
    }

    #[test]
    fn windows_are_grouped_and_places_stay() {
        let all = [win(1, "b", false), win(2, "a", false), win(3, "b", true)];
        assert_eq!(in_order(&[], &all), ["b", "a"]);
        assert_eq!(in_order(&["a".into(), "gone".into(), "b".into()], &all), ["a", "b"], "whatever is on top");
        let more = [win(4, "c", false), win(2, "a", false), win(1, "b", false)];
        assert_eq!(in_order(&["a".into(), "b".into()], &more), ["a", "b", "c"], "new ones at the end");
    }

    #[test]
    fn what_a_click_does() {
        let s = |front| state(vec![win(1, "a", false), win(2, "b", true), win(3, "b", false), win(4, "c", true)], front);
        assert_eq!(s(Some(1)).click("b"), Some(Do::Show(3)), "not the one put away");
        assert_eq!(s(Some(1)).click("c"), Some(Do::Show(4)), "it comes back");
        assert_eq!(s(Some(1)).click("a"), Some(Do::Minimise(1)));
        assert_eq!(s(None).click("a"), Some(Do::Show(1)));
        assert_eq!(s(None).click("d"), None);
        // from one window to the next, round and round
        let two = |a, b, front| state(vec![win(a, "a", false), win(b, "a", false)], Some(front));
        assert_eq!([two(1, 2, 1).click("a"), two(2, 1, 2).click("a")], [Some(Do::Show(2)), Some(Do::Show(1))]);
    }

    #[test]
    fn areas() {
        let a = Area { x: -10, y: 0, w: 20, h: 20 };
        assert!(a.meets(&Area { x: 5, y: 5, w: 1, h: 1 }));
        assert!(!a.meets(&Area { x: 10, y: 0, w: 5, h: 5 }), "side by side");
    }

    /// Prints how many windows and programs there are, and which programs have an icon; no titles.
    #[test]
    #[ignore]
    fn real_windows() {
        crate::control::prepare_thread();
        let t = std::time::Instant::now();
        let (first, took) = (real(), t.elapsed());
        for p in &first.programs {
            println!("{}: {} windows, icon {:?}", p.name, first.of(&p.key).count(), p.icon.as_ref().map(|a| (a.large.width(), a.large.height())));
        }
        let keys: Vec<String> = first.programs.iter().map(|p| p.key.clone()).collect();
        let t = std::time::Instant::now();
        let names: Vec<_> = imp::background(&keys).into_iter().map(|p| (p.name, p.icon.is_some())).collect();
        println!("without a window: {names:?}, {:?}", t.elapsed());
        println!("{} windows, in front: {}, {took:?}", first.windows.len(), first.front.is_some());
        assert!(first.windows.iter().all(|w| first.programs.iter().any(|p| p.key == w.program)));
    }
}
