//! Stage Manager: the windows of one program have the screen, those of the others wait in stacks at
//! its side, with live pictures. `app/stage.rs` has the window with the stacks.
//!
//! A window that is minimised has no picture any more, so the ones that wait are put beside the
//! screen, where nobody sees them. Where each of them belongs is written down first (`stage.json`),
//! and they go back when this is turned off and when the app ends. Should it crash or be killed,
//! a second, sleeping copy brings them back (`Guard`), or else the next start.

use std::io::Read;
use std::process::{Child, Stdio};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::draw::{Align, Icon, Painter};
use crate::shell::{self, Area, Program, State, Win};
use crate::store::Store;
use crate::ui::theme::{self, Theme};
use crate::ui::{Hit, Rect, Ui};

/// How wide the side with the stacks is (points).
pub const WIDE: f32 = 184.0;
const CARD: (f32, f32) = (150.0, 122.0);
const GAP: f32 = 18.0;
/// The live picture on a card: from its corner, and how large.
const PICTURE: (f32, f32, f32, f32) = (7.0, 7.0, 136.0, 82.0);
/// At most so many stacks.
const MOST: usize = 6;
/// Between a window and the side, where one had to make way.
const APART: i32 = 8;
/// ... and between one that waits and the screen.
const FAR: i32 = 60;
/// So much (pixels) of a window stays on the screen with some window managers.
const KEPT: i32 = 48;
/// What was asked of the window manager takes a moment.
const SETTLES: Duration = Duration::from_millis(900);
/// Some windows do not let themselves be moved.
const TRIES: u8 = 3;

/// A window that this has to do with.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Saved {
    pub id: u64,
    /// Its program: the system gives a number again some day.
    pub program: String,
    /// Where it belongs, and where it was put on the stage: `[x, y, w, h]`.
    pub home: [i32; 4],
    pub here: [i32; 4],
    /// It waits, but was maximised; and where it is otherwise.
    pub full: bool,
    pub small: Option<[i32; 4]>,
    /// It waits beside the screen.
    pub out: bool,
    #[serde(skip)]
    asked: Option<Instant>,
    #[serde(skip)]
    tries: u8,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct List {
    pub all: Vec<Saved>,
}

fn numbers(a: Area) -> [i32; 4] {
    [a.x, a.y, a.w, a.h]
}

fn area([x, y, w, h]: [i32; 4]) -> Area {
    Area { x, y, w, h }
}

/// (a frame may be counted a little differently)
fn near(a: Area, b: Area) -> bool {
    let close = |a: i32, b: i32| (a - b).abs() <= 3;
    close(a.x, b.x) && close(a.y, b.y) && close(a.w, b.w) && close(a.h, b.h)
}

/// Its middle is in there.
fn on(a: Area, screen: Area) -> bool {
    screen.meets(&Area { x: a.x + a.w / 2, y: a.y + a.h / 2, w: 1, h: 1 })
}

/// A window that is to move.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Move {
    pub id: u64,
    pub to: Area,
    /// Beside the screen; else back on it.
    pub out: bool,
    /// It is maximised, or is to be so again: then that is where it is otherwise.
    pub full: bool,
    pub small: Option<Area>,
}

/// The screen it is on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Room {
    pub screen: Area,
    /// What the stacks leave free.
    pub free: Area,
}

/// Where a window waits: beside the screen, on no other one, and nearest to its own, so that Windows
/// does not give it another scale.
///
/// Window managers on Linux keep a small part of each window in sight: there they wait at the side of
/// the stacks, which lie over that part, and cannot be seen (`shell::put_out`).
pub fn outside(a: Area, room: &Room, others: &[Area]) -> Area {
    let screen = room.screen;
    let below = Area { y: screen.y + screen.h + FAR, ..a };
    let above = Area { y: screen.y - a.h - FAR, ..a };
    let right = Area { x: screen.x + screen.w + FAR, ..a };
    let left = Area { x: screen.x - a.w - FAR, ..a };
    let at_left = room.free.x - screen.x >= screen.x + screen.w - room.free.x - room.free.w;
    let all = match (cfg!(unix), at_left) {
        (false, _) => [below, right, left, above],
        (true, true) => [left, below, right, above],
        (true, false) => [right, below, left, above],
    };
    all.into_iter().find(|p| !others.iter().any(|o| o.meets(p))).unwrap_or(all[0])
}

/// In the middle of what is free.
fn middle(a: Area, room: &Room) -> Area {
    let f = room.free;
    let (w, h) = (a.w.min(f.w), a.h.min(f.h));
    Area { x: f.x + (f.w - w) / 2, y: f.y + (f.h - h) / 2, w, h }
}

/// More of it than a window manager insists on.
fn in_sight(a: Area, screen: Area) -> bool {
    let both = |a: i32, long: i32, b: i32, wide: i32| (a + long).min(b + wide) - a.max(b);
    both(a.x, a.w, screen.x, screen.w) > KEPT && both(a.y, a.h, screen.y, screen.h) > KEPT
}

/// It is just where windows wait (`outside`).
fn waits_beside(a: Area, s: Area) -> bool {
    let at = |v: i32| (v - FAR).abs() <= 3;
    at(a.y - s.y - s.h) || at(a.x - s.x - s.w) || at(s.x - a.x - a.w) || at(s.y - a.y - a.h)
}

/// The place in `free` for a window that belongs at `home`: there, if it is clear of the stacks.
/// One that is too wide for that becomes narrower.
fn fit(home: Area, room: &Room) -> Area {
    let (f, s, mut a) = (room.free, room.screen, home);
    if !on(home, s) {
        return middle(home, room); // (the screen is another one now)
    }
    let (left, right) = (f.x + APART, f.x + f.w - APART);
    if f.x > s.x && a.x < left {
        let end = (s.x + s.w).max(home.x + home.w); // (one may hang over the edge)
        (a.x, a.w) = (left, a.w.min(end - left).max(1));
    }
    if f.x + f.w < s.x + s.w && a.x + a.w > right {
        a.x = (right - a.w).max(s.x.min(home.x));
        a.w = (right - a.x).max(1);
    }
    a
}

/// A stack: a program whose windows wait.
#[derive(Clone, Debug, PartialEq)]
pub struct Stack {
    pub program: Program,
    /// The topmost first.
    pub windows: Vec<u64>,
}

pub struct Stage {
    pub list: Store<List>,
    /// The program that has the screen.
    now: Option<String>,
    /// The others, from the top of the side.
    order: Vec<String>,
    /// Someone chose this one: what the system says meanwhile is older.
    wanted: Option<(String, Instant)>,
    state: State,
    /// All that are there.
    screens: Vec<Area>,
    pub pointer: Option<(f32, f32)>,
    pub hits: Vec<Hit<String>>,
}

impl Stage {
    pub fn new(list: Store<List>) -> Stage {
        Stage { list, now: None, order: Vec::new(), wanted: None, state: State::default(), screens: Vec::new(), pointer: None, hits: Vec::new() }
    }

    fn saved(&self, id: u64) -> Option<&Saved> {
        self.list.get().all.iter().find(|s| s.id == id)
    }

    /// The windows this has to do with: on this screen, or waiting beside it.
    fn mine<'a>(&'a self, room: &'a Room) -> impl Iterator<Item = &'a Win> {
        self.state.windows.iter().filter(|w| !w.minimised && (on(w.area, room.screen) || self.saved(w.id).is_some_and(|s| s.out)))
    }

    pub fn set(&mut self, s: State) {
        self.state = s;
    }

    /// Someone clicked on a stack. Returns the window that is to come to the front.
    pub fn choose(&mut self, program: &str, now: Instant) -> Option<u64> {
        self.wanted = Some((program.into(), now));
        self.state.of(program).find(|w| !w.minimised).map(|w| w.id)
    }

    /// A window in front covers all of the screen: a film, a game.
    pub fn covered(&self, room: &Room) -> bool {
        let front = self.state.windows.iter().find(|w| Some(w.id) == self.state.front);
        // (on Linux a maximised one may be as large, until it knows of the stacks; on Windows a film
        // may be maximised, too)
        front.is_some_and(|w| near(w.area, room.screen) && !(cfg!(unix) && w.full))
    }

    /// Who has the screen now?
    fn turn(&mut self, room: &Room, now: Instant) {
        let front = self.state.windows.iter().find(|w| Some(w.id) == self.state.front && !w.minimised);
        let front = front.filter(|w| on(w.area, room.screen) || self.saved(w.id).is_some_and(|s| s.out)).map(|w| w.program.clone());
        let here: Vec<String> = self.mine(room).map(|w| w.program.clone()).collect();
        self.wanted.take_if(|w| now >= w.1 + SETTLES || front.as_ref() == Some(&w.0));
        let next = self.wanted.as_ref().map(|w| w.0.clone()).or(front).or_else(|| self.now.is_none().then(|| here.first().cloned())?);
        if let Some(next) = next.filter(|n| self.now.as_ref() != Some(n)) {
            // (they change places)
            let old = self.now.replace(next.clone()).filter(|o| here.contains(o));
            match (self.order.iter().position(|k| *k == next), old) {
                (Some(i), Some(old)) => self.order[i] = old,
                (Some(i), None) => _ = self.order.remove(i),
                (None, Some(old)) => self.order.insert(0, old),
                (None, None) => {}
            }
        }
        for k in here {
            if self.now.as_ref() != Some(&k) && !self.order.contains(&k) {
                self.order.push(k);
            }
        }
    }

    /// Bring the windows where they belong. The moves are written down already.
    pub fn follow(&mut self, room: &Room, others: &[Area], now: Instant) -> Vec<Move> {
        self.turn(room, now);
        let mut all = self.list.get().all.clone();
        let mut moves: Vec<Move> = Vec::new();
        if self.screens != others {
            // (what is beside one screen may be on another now)
            self.screens = others.to_vec();
            all.iter_mut().for_each(|s| s.tries = 0);
        }
        // a program that was closed while it waited may open its window there again
        for w in self.state.windows.iter().filter(|w| !w.minimised && !w.full && waits_beside(w.area, room.screen)) {
            if !others.iter().any(|o| o.meets(&w.area)) && !all.iter().any(|s| s.id == w.id) {
                let to = middle(w.area, room);
                moves.push(Move { id: w.id, to, out: false, full: false, small: None });
                all.push(Saved { id: w.id, program: w.program.clone(), home: numbers(to), here: numbers(to), asked: Some(now), tries: 1, ..Saved::default() });
            }
        }
        for w in self.mine(room) {
            let i = all.iter().position(|s| s.id == w.id && s.program == w.program).unwrap_or_else(|| {
                all.retain(|s| s.id != w.id);
                let at = numbers(w.area);
                all.push(Saved { id: w.id, program: w.program.clone(), home: at, here: at, ..Saved::default() });
                all.len() - 1
            });
            let s = &mut all[i];
            let waits = self.now.as_ref() != Some(&w.program);
            let settled = s.asked.is_none_or(|t| now >= t + SETTLES);
            // (someone has moved it since)
            let moved = settled && !s.out && !w.full && on(w.area, room.screen) && !near(w.area, area(s.here));
            if moved {
                (s.home, s.here, s.tries) = (numbers(w.area), numbers(w.area), 1);
            }
            let away = |s: &Saved, full: bool| Move { id: w.id, to: outside(area(s.home), room, others), out: true, full, small: None };
            if waits != s.out {
                (s.out, s.asked, s.tries) = (waits, Some(now), 1);
                if waits {
                    (s.full, s.small) = (w.full, None);
                    moves.push(away(s, w.full));
                } else {
                    s.here = numbers(fit(area(s.home), room));
                    moves.push(Move { id: w.id, to: area(s.here), out: false, full: s.full, small: s.small.take().map(area) });
                    s.full = false;
                }
            } else if s.out && settled && others.iter().any(|o| in_sight(w.area, if *o == room.screen { room.free } else { *o })) && s.tries < TRIES {
                // (it did not go, or came back by itself)
                (s.asked, s.tries) = (Some(now), s.tries + 1);
                moves.push(away(s, w.full));
            } else if !s.out && s.tries == 0 {
                // (on the stage from the beginning: is it clear of the stacks?)
                let here = fit(area(s.home), room);
                (s.tries, s.asked) = (1, Some(now));
                if here != area(s.home) && !w.full {
                    s.here = numbers(here);
                    moves.push(Move { id: w.id, to: here, out: false, full: false, small: None });
                }
            }
        }
        // those that are gone; one that waits may only be on another desktop now
        all.retain(|s| self.state.windows.iter().any(|w| w.id == s.id) || (s.out && shell::whose(s.id).as_ref() == Some(&s.program)));
        let same = |a: &[Saved], b: &[Saved]| a.len() == b.len() && a.iter().zip(b).all(|(a, b)| (a.id, a.home, a.here, a.out, a.full, a.small) == (b.id, b.home, b.here, b.out, b.full, b.small));
        if same(&all, &self.list.get().all) {
            // (only for this run)
            self.list.note(|l| l.all = all);
        } else {
            self.list.change(now, |l| l.all = all);
        }
        // (the system may say so only when something else happens, too)
        for m in &moves {
            self.state.windows.iter_mut().filter(|w| w.id == m.id).for_each(|w| (w.area, w.full) = (m.to, m.full && !m.out));
        }
        moves
    }

    /// Where one that was maximised is otherwise.
    pub fn small(&mut self, id: u64, a: Area, now: Instant) {
        self.list.change(now, |l| l.all.iter_mut().filter(|s| s.id == id && s.full).for_each(|s| s.small = Some(numbers(a))));
    }

    /// The stacks, from the top, as many as have room in `high` points.
    pub fn stacks(&self, room: &Room, high: f32) -> Vec<Stack> {
        let n = (((high - GAP) / (CARD.1 + GAP)) as usize).min(MOST);
        let of = |k: &String| {
            let windows: Vec<u64> = self.mine(room).filter(|w| w.program == *k).map(|w| w.id).collect();
            let program = self.state.programs.iter().find(|p| p.key == *k)?.clone();
            (!windows.is_empty() && self.now.as_ref() != Some(k)).then_some(Stack { program, windows })
        };
        self.order.iter().filter_map(of).take(n).collect()
    }

    /// Where the pictures of the topmost windows go (points).
    pub fn pictures(stacks: &[Stack], high: f32) -> Vec<(u64, Rect)> {
        let r = |i| card(i, stacks.len(), high);
        stacks.iter().enumerate().map(|(i, s)| (s.windows[0], Rect::new(r(i).x + PICTURE.0, r(i).y + PICTURE.1, PICTURE.2, PICTURE.3))).collect()
    }

    /// Paint the side. `picture`: what a window looks like, where that is painted by us.
    pub fn draw(&mut self, p: &mut Painter, th: &Theme, stacks: &[Stack], (w, h): (f32, f32), picture: &dyn Fn(u64) -> Option<std::sync::Arc<tiny_skia::Pixmap>>) {
        p.clear((0.0, 0.0, w, h));
        let places = Self::pictures(stacks, h);
        let mut ui = Ui::new(p, th, 1.0, self.pointer);
        for (i, s) in stacks.iter().enumerate() {
            let r = card(i, stacks.len(), h);
            let on = |c| Theme { bg_top: c, bg_bottom: c, ..*th };
            // (those below look out at the right and the top)
            for d in (1..s.windows.len().min(3)).rev() {
                // (what is nearest to the one above it goes in that one's shadow)
                let (d, less) = (d as f32 * 6.0 + 1.5, d as f32 * 5.0);
                theme::plate(ui.p, &on(th.control_hover), (r.x + d + less, r.y - d, r.w - less, r.h - less), 14.0, None);
            }
            // (the one the pointer is on: a block in the colour theme)
            let (back, text) = match th.blocks {
                _ if !ui.hovered(r) => (*th, th.text),
                Some(b) => (on(b.control.fill), b.control.text),
                None => (on(th.control_hover), th.text),
            };
            theme::plate(ui.p, &back, (r.x, r.y, r.w, r.h), 14.0, None);
            let at = places[i].1;
            ui.p.round_rect(at.x, at.y, at.w, at.h, 8.0, th.control, 1.0);
            match (picture(s.windows[0]), &s.program.icon) {
                (Some(pic), _) => {
                    // (as large as fits, in the middle)
                    let k = (at.w / pic.width() as f32).min(at.h / pic.height() as f32);
                    let (pw, ph) = (pic.width() as f32 * k, pic.height() as f32 * k);
                    ui.p.picture(&pic, at.x + (at.w - pw) / 2.0, at.y + (at.h - ph) / 2.0, pw, ph, 5.0, 1.0);
                }
                (None, Some(icon)) => ui.p.sticker(icon.at(44.0 * ui.p.scale), at.x + at.w / 2.0 - 22.0, at.y + at.h / 2.0 - 22.0, 44.0, 1.0),
                (None, None) => ui.p.icon(Icon::Computer, at.x + at.w / 2.0 - 16.0, at.y + at.h / 2.0 - 16.0, 32.0, th.dim, 1.0),
            }
            let cy = r.y + r.h - 16.0;
            let mut x = r.x + 10.0;
            if let Some(icon) = &s.program.icon {
                ui.p.sticker(icon.at(20.0 * ui.p.scale), x, cy - 10.0, 20.0, 1.0);
                x += 26.0;
            }
            ui.label(&s.program.name, x, cy, 9.0, true, text, Some(r.x + r.w - 10.0 - x), Align::Left);
            ui.click(r, &s.program.name, s.program.key.clone());
        }
        self.hits = ui.hits;
    }

    /// It is over. Returns the windows that are to go back; the file is to be saved after that.
    pub fn end(&mut self) -> Vec<Saved> {
        let state = std::mem::take(&mut self.state);
        self.list.change(Instant::now(), |l| {
            for s in &mut l.all {
                // (someone put it elsewhere on the stage: there it stays)
                if let Some(w) = state.windows.iter().find(|w| w.id == s.id).filter(|w| !s.out && (w.full || !near(w.area, area(s.here)))) {
                    (s.home, s.here) = (numbers(w.area), numbers(w.area));
                }
            }
            std::mem::take(&mut l.all)
        })
    }
}

/// The card of a stack: they stand in the middle of the side.
fn card(i: usize, n: usize, high: f32) -> Rect {
    let all = n as f32 * (CARD.1 + GAP) - GAP;
    Rect::new((WIDE - CARD.0) / 2.0 - 4.0, (high - all) / 2.0 + i as f32 * (CARD.1 + GAP), CARD.0, CARD.1)
}

/// Put them back, those that are still there. `room`: when it is known.
pub fn give_back(all: &[Saved], room: Option<&Room>) {
    for s in all.iter().filter(|s| s.out || s.home != s.here) {
        if shell::whose(s.id).as_ref() == Some(&s.program) {
            let home = match room {
                Some(r) if !on(area(s.home), r.screen) => middle(area(s.home), r),
                _ => area(s.home),
            };
            shell::put_in(s.id, home, s.full, s.small.map(area));
        }
    }
}

/// After a crash: what is written down goes back.
pub fn restore() {
    let (mut list, _) = Store::<List>::load("stage", 1);
    if list.get().all.is_empty() {
        return;
    }
    give_back(&list.get().all, None);
    list.change(Instant::now(), |l| l.all.clear());
    if let Err(e) = list.save() {
        eprintln!("creative-island: {e}");
    }
}

/// A second copy of the app that sleeps until this one ends, however that is: then nobody holds the
/// other end of its input any more.
pub struct Guard(Child);

impl Guard {
    pub const ARGUMENT: &'static str = "--stage-guard";

    pub fn start() -> Result<Guard, String> {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let mut c = crate::sys::quiet(&exe.to_string_lossy());
        c.arg(Self::ARGUMENT).stdin(Stdio::piped()).spawn().map(Guard).map_err(|e| e.to_string())
    }

    /// It is still there.
    pub fn awake(&mut self) -> bool {
        matches!(self.0.try_wait(), Ok(None))
    }

    /// In the second copy.
    pub fn run() {
        // (what ends the app from a terminal, Ctrl+C, is not meant for this one)
        #[cfg(unix)]
        unsafe {
            libc::setsid();
        }
        let _ = std::io::stdin().read_to_end(&mut Vec::new());
        restore();
    }
}

/// It wakes then, and finds nothing left to do, or else does it.
impl Drop for Guard {
    fn drop(&mut self) {
        drop(self.0.stdin.take());
        let _ = self.0.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Area = Area { x: 0, y: 0, w: 1920, h: 1080 };
    const ROOM: Room = Room { screen: SCREEN, free: Area { x: 184, y: 0, w: 1736, h: 1040 } };

    fn win(id: u64, program: &str, a: [i32; 4]) -> Win {
        Win { id, program: program.into(), minimised: false, full: false, area: area(a) }
    }

    /// A desktop that does what it is told.
    struct Desk {
        s: Stage,
        windows: Vec<Win>,
        front: Option<u64>,
        now: Instant,
    }

    impl Desk {
        fn new(windows: Vec<Win>) -> Desk {
            let front = windows.first().map(|w| w.id);
            Desk { s: Stage::new(Store::default()), windows, front, now: Instant::now() }
        }

        fn go(&mut self) -> Vec<Move> {
            self.now += Duration::from_secs(1);
            self.s.set(crate::shell::tests::state(self.windows.clone(), self.front));
            let moves = self.s.follow(&ROOM, &[SCREEN], self.now);
            for m in &moves {
                self.windows.iter_mut().filter(|w| w.id == m.id).for_each(|w| {
                    (w.area, w.full) = (m.to, m.full && !m.out);
                    if w.full {
                        w.area = ROOM.free;
                    }
                });
                if m.out && m.full {
                    self.s.small(m.id, Area { x: 300, y: 200, w: 900, h: 600 }, self.now);
                }
            }
            moves
        }

        fn seen(&self) -> Vec<u64> {
            self.windows.iter().filter(|w| w.area.meets(&SCREEN)).map(|w| w.id).collect()
        }

        fn stacks(&self) -> Vec<String> {
            self.s.stacks(&ROOM, 1040.0).into_iter().map(|s| format!("{}{}", s.program.key, s.windows.len())).collect()
        }
    }

    fn three() -> Desk {
        Desk::new(vec![win(1, "a", [400, 100, 800, 600]), win(2, "b", [20, 50, 700, 500]), win(3, "b", [500, 300, 700, 500]), win(4, "c", [0, 0, 1920, 1040])])
    }

    #[test]
    fn they_change_places_and_go_back() {
        let mut d = three();
        let before = d.windows.clone();
        d.go();
        assert_eq!((d.seen(), d.stacks()), (vec![1], vec!["b2".to_string(), "c1".into()]));
        assert!(d.go().is_empty(), "then nothing moves");
        assert_eq!(d.s.choose("b", d.now), Some(2));
        d.front = Some(2);
        d.go();
        assert_eq!((d.seen(), d.stacks()), (vec![2, 3], vec!["a1".to_string(), "c1".into()]), "they changed places");
        assert!(d.windows[1].area.x >= ROOM.free.x, "clear of the stacks");
        assert!(d.go().is_empty());
        // someone moves one of them on the stage, and brings another program to the front by the Dock
        d.windows[2].area.y = 420;
        d.go();
        d.front = Some(4);
        d.go();
        assert_eq!(d.seen(), [4]);
        assert_eq!((d.windows[3].area.x, d.windows[3].area.x + d.windows[3].area.w), (192, 1920), "a wide one becomes narrower");
        let saved = d.s.end();
        let home = |id: u64| area(saved.iter().find(|s| s.id == id).unwrap().home);
        assert_eq!((home(1), home(2), home(4)), (before[0].area, before[1].area, before[3].area));
        assert_eq!(home(3), Area { y: 420, ..before[2].area }, "where it was put last");
        assert!(d.s.list.get().all.is_empty());
    }

    #[test]
    fn maximised_ones_stay_so() {
        let mut d = three();
        (d.windows[3].full, d.windows[3].area) = (true, ROOM.free);
        d.go();
        assert_eq!(d.seen(), [1]);
        assert!(!d.windows[3].full);
        d.front = Some(4);
        let back = d.go().into_iter().find(|m| m.id == 4).unwrap();
        assert_eq!((back.full, back.small), (true, Some(Area { x: 300, y: 200, w: 900, h: 600 })));
        assert!(d.windows[3].full && d.go().is_empty());
        assert!(d.s.end().iter().find(|s| s.id == 4).is_some_and(|s| s.home == s.here && !s.out), "the system does the rest");
    }

    #[test]
    fn what_the_system_says_late_changes_nothing() {
        let mut d = three();
        d.go();
        d.s.choose("c", d.now);
        // (the front is still the old one)
        d.s.set(crate::shell::tests::state(d.windows.clone(), Some(1)));
        d.s.follow(&ROOM, &[SCREEN], d.now + Duration::from_millis(50));
        assert_eq!(d.s.now.as_deref(), Some("c"));
        d.s.follow(&ROOM, &[SCREEN], d.now + Duration::from_millis(100));
        assert_eq!(d.s.now.as_deref(), Some("c"));
    }

    #[test]
    fn new_ones_closed_ones_and_stubborn_ones() {
        let mut d = three();
        d.go();
        d.windows.push(win(5, "d", [600, 200, 500, 400]));
        d.front = Some(5);
        d.go();
        assert_eq!((d.seen(), d.stacks()), (vec![5], vec!["a1".to_string(), "b2".into(), "c1".into()]));
        d.windows.retain(|w| w.program != "d");
        d.front = Some(1);
        d.go();
        assert_eq!((d.seen(), d.stacks()), (vec![1], vec!["b2".to_string(), "c1".into()]));
        // one that comes back by itself is asked a few times, and then left alone
        let mut n = 0;
        for _ in 0..10 {
            d.windows[3].area = area([0, 0, 1920, 1040]);
            n += d.go().len();
        }
        assert_eq!(n, TRIES as usize - 1);
        // one that opens where it waited before comes on the screen
        d.windows.push(win(9, "a", [300, 1140, 500, 400]));
        d.go();
        assert!(ROOM.free.meets(&d.windows.pop().unwrap().area));
        // minimised ones have no stack
        d.windows[1].minimised = true;
        d.go();
        assert_eq!(d.stacks(), ["b1", "c1"]);
        assert!(!d.s.covered(&ROOM));
        d.windows[0].area = SCREEN;
        d.go();
        assert!(d.s.covered(&ROOM));
    }

    #[test]
    fn beside_the_screen_and_on_no_other() {
        let a = Area { x: 300, y: 100, w: 800, h: 600 };
        let below = Area { x: 0, y: 1080, w: 1920, h: 1080 };
        let right = Area { x: 1920, y: 0, w: 2560, h: 1440 };
        for others in [vec![SCREEN], vec![SCREEN, below], vec![SCREEN, right], vec![SCREEN, below, right]] {
            let to = outside(a, &ROOM, &others);
            assert!(!others.iter().any(|o| o.meets(&to)), "{others:?}: {to:?}");
            assert_eq!((to.w, to.h), (a.w, a.h));
            assert!(in_sight(a, SCREEN) && !in_sight(Area { x: 20 - a.w, ..a }, SCREEN));
        }
    }

    /// UI_GALLERY=/some/folder cargo test stage_gallery -- --ignored
    #[test]
    #[ignore]
    fn stage_gallery() {
        let Some(dir) = std::env::var_os("UI_GALLERY").map(std::path::PathBuf::from) else { return };
        let mut d = three();
        d.go();
        let (mut text, mut pic) = (crate::draw::TextEngine::new(), tiny_skia::Pixmap::new(140, 100).unwrap());
        pic.fill(tiny_skia::Color::from_rgba8(230, 235, 240, 255));
        let pic = std::sync::Arc::new(pic);
        for (name, th) in theme::all() {
            let mut pm = tiny_skia::Pixmap::new(WIDE as u32 * 2, 1400).unwrap();
            let stacks = d.s.stacks(&ROOM, 700.0);
            d.s.pointer = Some((60.0, 300.0));
            d.s.draw(&mut Painter::new(pm.as_mut(), 2.0, &mut text), &th, &stacks, (WIDE, 700.0), &|id| (id == 2).then(|| pic.clone()));
            pm.save_png(dir.join(format!("stage-{name}.png"))).unwrap();
        }
    }
}
