//! Where the sound comes out, how loud each program is, and the microphone.
//!   Windows: Core Audio; choosing the output takes an interface that Microsoft does not
//!            document, but that every tool of this kind uses
//!   Linux:   `pactl` (PulseAudio, or PipeWire's pulse server), version 16 or later
//! A thread of its own does it, and only looks while the page is open.

#[cfg_attr(windows, path = "windows.rs")]
#[cfg_attr(unix, path = "linux.rs")]
mod imp;
#[cfg(any(unix, test))]
mod pactl;

use std::sync::mpsc::{channel, Sender};
use std::time::{Duration, Instant};

use crate::model::{AppEvent, Tx};

const LOOK_EVERY: Duration = Duration::from_millis(1000);
/// While only the microphone's switch is in view.
const LOOK_SELDOM: Duration = Duration::from_secs(4);
/// After a change of our own what was read a moment before does not count.
const SETTLES: Duration = Duration::from_millis(1200);

/// How a program calls itself, by its file.
#[cfg(windows)]
pub fn called(path: &str) -> String {
    imp::name(path)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Speaker,
    Headphones,
    Screen,
}

/// Something the sound can come out of.
#[derive(Clone, Debug, PartialEq)]
pub struct Output {
    /// The system's own name for it.
    pub id: String,
    pub name: String,
    /// What it belongs to; may be empty.
    pub of: String,
    pub kind: Kind,
    pub used: bool,
}

/// A program that plays, or has played, something.
#[derive(Clone, Debug, PartialEq)]
pub struct App {
    pub id: String,
    /// Empty: the system's own sounds.
    pub name: String,
    /// From 0 to 1.
    pub level: f32,
    pub muted: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct State {
    pub outputs: Vec<Output>,
    pub apps: Vec<App>,
    /// Whether the microphone is muted; None without one.
    pub mic: Option<bool>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Do {
    Output(String),
    App(String, f32),
    MuteApp(String, bool),
    MuteMic(bool),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Ask {
    Look,
    Do(Do),
}

/// The state, and what went wrong with the last change.
#[derive(Clone, Debug, PartialEq)]
pub struct News(pub State, pub Option<String>);

/// What the page knows of it.
#[derive(Default)]
pub struct Sound {
    pub state: State,
    /// Its list is open.
    pub open: bool,
    /// There was an answer.
    pub known: bool,
    looked: Option<Instant>,
    changed: Option<Instant>,
}

impl Sound {
    /// Time for the first look, so that the page has all of it when it is opened?
    pub fn first(&mut self, now: Instant) -> Option<Ask> {
        if self.looked.is_some() { None } else { self.due(now) }
    }

    /// Time to look again? While the page is on screen.
    pub fn due(&mut self, now: Instant) -> Option<Ask> {
        let every = if self.open { LOOK_EVERY } else { LOOK_SELDOM };
        if self.looked.is_some_and(|t| now < t + every) {
            return None;
        }
        self.looked = Some(now);
        Some(Ask::Look)
    }

    /// Returns whether there is something new to show.
    pub fn answer(&mut self, now: Instant, mut new: State) -> bool {
        if self.changed.is_some_and(|t| now < t + SETTLES) {
            // a slider that is being moved is ahead of its program
            for a in &mut new.apps {
                if let Some(o) = self.state.apps.iter().find(|o| o.id == a.id) {
                    (a.level, a.muted) = (o.level, o.muted);
                }
            }
        }
        // the programs stay where they are, new ones follow: no slider moves away under the hand
        let place = |a: &App| self.state.apps.iter().position(|o| o.id == a.id).unwrap_or(usize::MAX);
        new.apps.sort_by_key(place);
        let news = !self.known || self.state != new;
        (self.state, self.known) = (new, true);
        news
    }

    /// Show a change at once; the thread tells later how it really went.
    pub fn expect(&mut self, now: Instant, d: &Do) {
        self.changed = Some(now);
        let s = &mut self.state;
        match d {
            Do::Output(id) => s.outputs.iter_mut().for_each(|o| o.used = o.id == *id),
            Do::App(id, level) => {
                if let Some(a) = s.apps.iter_mut().find(|a| a.id == *id) {
                    (a.level, a.muted) = (*level, false);
                }
            }
            Do::MuteApp(id, on) => {
                if let Some(a) = s.apps.iter_mut().find(|a| a.id == *id) {
                    a.muted = *on;
                }
            }
            Do::MuteMic(on) => s.mic = s.mic.map(|_| *on),
        }
    }
}

/// Only the last place of a slider counts, and one look is enough.
fn thin_out(asks: Vec<Ask>) -> Vec<Do> {
    let mut out: Vec<Do> = Vec::new();
    for a in asks {
        let Ask::Do(d) = a else { continue };
        if let Do::App(id, _) = &d {
            out.retain(|o| !matches!(o, Do::App(i, _) if i == id));
        }
        out.push(d);
    }
    out
}

/// One row for each program, however many streams it plays: as loud as the loudest, and muted
/// only when all of them are. In the order of their names; the system's sounds last.
#[derive(Default)]
struct Mix(Vec<App>);

impl Mix {
    fn add(&mut self, id: &str, name: impl FnOnce() -> String, level: f32, muted: bool) {
        match self.0.iter_mut().find(|a| a.id == id) {
            Some(a) => (a.level, a.muted) = (a.level.max(level), a.muted && muted),
            None => self.0.push(App { id: id.into(), name: name(), level: level.clamp(0.0, 1.0), muted }),
        }
    }

    fn done(mut self) -> Vec<App> {
        self.0.sort_by_key(|a| (a.name.is_empty(), a.name.to_lowercase()));
        self.0
    }
}

/// Answers with `AppEvent::Sound`.
pub fn start(tx: Tx) -> Sender<Ask> {
    let (send, recv) = channel::<Ask>();
    let _ = std::thread::Builder::new().name("sound".into()).spawn(move || {
        super::prepare_thread();
        while let Ok(first) = recv.recv() {
            let mut error = None;
            for d in thin_out(std::iter::once(first).chain(recv.try_iter()).collect()) {
                error = imp::change(&d).err().or(error);
            }
            if tx.send_event(AppEvent::Sound(News(imp::look(), error))).is_err() {
                return;
            }
        }
    });
    send
}

#[cfg(test)]
pub fn real() -> State {
    imp::look()
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn state() -> State {
        let out = |id: &str, name: &str, of: &str, kind, used| Output { id: id.into(), name: name.into(), of: of.into(), kind, used };
        let app = |id: &str, name: &str, level, muted| App { id: id.into(), name: name.into(), level, muted };
        State {
            outputs: vec![
                out("1", "Speakers", "Realtek(R) Audio", Kind::Speaker, true),
                out("2", "Headphones", "Studio Buds", Kind::Headphones, false),
                out("3", "DELL U2723QE", "Intel(R) Display Audio", Kind::Screen, false),
            ],
            apps: vec![app("a", "Google Chrome", 0.8, false), app("b", "Spotify", 0.45, false), app("c", "Microsoft Teams", 1.0, true), app("system", "", 0.3, false)],
            mic: Some(false),
        }
    }

    #[test]
    fn one_row_for_each_program() {
        let mut m = Mix::default();
        m.add("system", String::new, 0.2, false);
        m.add("b", || "beta".into(), 0.4, true);
        m.add("a", || "Alpha".into(), 1.7, false);
        m.add("b", || unreachable!(), 0.9, false);
        let all = m.done();
        assert_eq!(all.iter().map(|a| (a.name.as_str(), a.level, a.muted)).collect::<Vec<_>>(), [("Alpha", 1.0, false), ("beta", 0.9, false), ("", 0.2, false)]);
    }

    #[test]
    fn rows_stay_where_they_are() {
        let t = Instant::now();
        let mut s = Sound::default();
        assert!(s.answer(t, state()) && !s.answer(t, state()));
        let mut new = state();
        new.apps.reverse();
        new.apps.insert(0, App { id: "n".into(), name: "New".into(), level: 1.0, muted: false });
        assert!(s.answer(t, new));
        assert_eq!(s.state.apps.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(), ["a", "b", "c", "system", "n"]);
    }

    #[test]
    fn a_moved_slider_does_not_jump_back() {
        let t = Instant::now();
        let mut s = Sound::default();
        s.answer(t, state());
        s.expect(t, &Do::App("c".into(), 0.5));
        s.expect(t, &Do::Output("2".into()));
        assert_eq!(s.state.outputs.iter().map(|o| o.used).collect::<Vec<_>>(), [false, true, false]);
        s.answer(t, state()); // read before the change
        assert_eq!((s.state.apps[2].level, s.state.apps[2].muted), (0.5, false));
        s.answer(t + SETTLES, state());
        assert_eq!((s.state.apps[2].level, s.state.apps[2].muted), (1.0, true));
        s.expect(t, &Do::MuteMic(true));
        assert_eq!(s.state.mic, Some(true));
    }

    #[test]
    fn looks_only_as_often_as_needed() {
        let t = Instant::now();
        let mut s = Sound::default();
        assert!(s.due(t).is_some() && s.due(t + LOOK_EVERY).is_none() && s.due(t + LOOK_SELDOM).is_some());
        s.open = true;
        assert!(s.due(t + LOOK_SELDOM + LOOK_EVERY).is_some());
    }

    #[test]
    fn only_the_last_place_counts() {
        let a = |id: &str, v| Ask::Do(Do::App(id.into(), v));
        let m = Ask::Do(Do::MuteMic(true));
        assert_eq!(thin_out(vec![a("a", 0.1), Ask::Look, a("b", 0.2), m, a("a", 0.3)]), [Do::App("b".into(), 0.2), Do::MuteMic(true), Do::App("a".into(), 0.3)]);
    }

    /// Only looks. Numbers and kinds, no names.
    #[test]
    #[ignore]
    fn real_sound_look() {
        crate::control::prepare_thread();
        let t = Instant::now();
        let s = imp::look();
        println!("in {:?}, microphone muted {:?}", t.elapsed(), s.mic);
        for o in &s.outputs {
            println!("  {:?} used {} name of {} letters, of {}", o.kind, o.used, o.name.len(), o.of.len());
        }
        for a in &s.apps {
            println!("  program: named {} level {:.2} muted {}", !a.name.is_empty(), a.level, a.muted);
        }
        assert_eq!(s.outputs.iter().filter(|o| o.used).count(), 1);
    }

    /// Moves one program's volume a little and back, and sets the output to what it is.
    #[test]
    #[ignore]
    fn real_sound_change() {
        crate::control::prepare_thread();
        let s = imp::look();
        let used = s.outputs.iter().find(|o| o.used).expect("no output");
        imp::change(&Do::Output(used.id.clone())).unwrap();
        assert_eq!(imp::look().outputs.iter().find(|o| o.used).map(|o| &o.id), Some(&used.id));
        let Some(a) = s.apps.first() else { return println!("no program plays") };
        let level = |id: &str| imp::look().apps.into_iter().find(|n| n.id == id).map(|n| n.level).unwrap();
        let other = if a.level > 0.5 { a.level - 0.1 } else { a.level + 0.1 };
        imp::change(&Do::App(a.id.clone(), other)).unwrap();
        let now = level(&a.id);
        imp::change(&Do::App(a.id.clone(), a.level)).unwrap();
        imp::change(&Do::MuteApp(a.id.clone(), a.muted)).unwrap();
        assert!((now - other).abs() < 0.02 && (level(&a.id) - a.level).abs() < 0.02);
    }
}
