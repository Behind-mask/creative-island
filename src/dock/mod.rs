//! The Dock: the open programs at the bottom of the screen. Like the notch it is only told what
//! happens, and has no clock or window of its own.

pub mod layout;

use std::time::{Duration, Instant};

use crate::draw::{Painter, TextEngine};
use crate::i18n::t;
use crate::shell::{Area, Do, Program, State};
use crate::ui::{theme::Theme, Rect};
use layout::{spots, Spot, EDGE, GAP, GROWS, ICON};

/// Below the Dock, and above it, where a name stands over the largest icon.
const BELOW: f32 = 6.0;
const NAME: f32 = 26.0;
const NAME_W: f32 = 260.0;
/// The room for the dots under the icons.
const DOTS: f32 = 7.0;
/// The Dock at rest.
const HEIGHT: f32 = EDGE + ICON + DOTS + 5.0;
const ROUND: f32 = 20.0;
/// The window: anything the Dock ever draws is on it.
const WINDOW: f32 = NAME + 10.0 + ICON * GROWS + HEIGHT + BELOW;
/// The key of the folder with programs that run without a window; no program has it.
const FOLDER: &str = "folder:";
/// One of them in the open folder, and how many are side by side, and below each other.
const CELL: (f32, f32) = (86.0, 74.0);
const COLUMNS: usize = 4;
const ROWS: usize = 3;
const PAD: f32 = 10.0;
/// From the open folder's lower edge to that of the window: an icon grows below it.
const UNDER: f32 = 8.0 + ICON * GROWS + HEIGHT + BELOW;
const FRAME: Duration = Duration::from_millis(16);
/// How long the pointer rests at the screen's edge until a hidden Dock comes.
const RESTS: Duration = Duration::from_millis(120);
/// How long it stays after the pointer has left.
const STAYS: Duration = Duration::from_millis(500);

/// What a click asks for.
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    Window(Do),
    /// The program with this key: it runs without a window.
    Open(String),
    /// The folder was opened: `set_background` with what is in it now.
    Look,
}

/// One icon.
struct Entry {
    program: Program,
    windows: usize,
    /// In use now.
    front: bool,
    /// Its room, from 0 to 1.
    room: f32,
    going: bool,
}

impl Entry {
    fn new(program: Program, windows: usize, front: bool) -> Entry {
        Entry { program, windows, front, room: 0.0, going: false }
    }

    fn is_folder(&self) -> bool {
        self.program.key == FOLDER
    }
}

/// What to do after a step.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Step {
    pub redraw: bool,
    /// The window is to be on the screen.
    pub visible: bool,
    /// Look again then; None: only when something happens.
    pub wake: Option<Instant>,
}

#[derive(Default)]
pub struct Dock {
    state: State,
    entries: Vec<Entry>,
    /// Where the pointer is on the window (points).
    pointer: Option<(f32, f32)>,
    /// The program that is held down.
    pressed: Option<String>,
    /// The last place along the Dock, for the way back to rest.
    along: f32,
    grown: f32,
    /// 0: it is there, 1: gone.
    away: f32,
    /// Something covers its place, or a program fills the screen.
    covered: bool,
    full: bool,
    /// Since when the pointer is at the screen's edge, and until when the Dock stays after that.
    edge: Option<Instant>,
    called: bool,
    left: Option<Instant>,
    last: Option<Instant>,
    /// The width of its window (points).
    width: f32,
    dirty: bool,
    /// The folder is open; what is in it, once that is known.
    open: bool,
    /// The pointer is in it.
    above: bool,
    background: Option<Vec<Program>>,
    /// Where something was drawn the last time.
    drawn: Option<Rect>,
}

impl Dock {
    pub fn new() -> Dock {
        Dock { away: 1.0, dirty: true, ..Dock::default() }
    }

    pub fn set(&mut self, s: State) {
        for e in self.entries.iter_mut().filter(|e| !e.is_folder()) {
            e.going = !s.programs.iter().any(|p| p.key == e.program.key);
        }
        for p in &s.programs {
            let front = s.front.is_some_and(|f| s.of(&p.key).any(|w| w.id == f));
            let windows = s.of(&p.key).count();
            match self.entries.iter_mut().find(|e| e.program.key == p.key) {
                Some(e) => (e.program, e.windows, e.front) = (p.clone(), windows, front),
                None => {
                    // (the folder stays the last one)
                    let at = self.entries.iter().position(Entry::is_folder).unwrap_or(self.entries.len());
                    self.entries.insert(at, Entry::new(p.clone(), windows, front));
                }
            }
        }
        self.state = s;
        self.dirty = true;
    }

    /// Whether there is a folder for programs without a window.
    pub fn set_folder(&mut self, on: bool) {
        match self.entries.iter_mut().find(|e| e.is_folder()) {
            Some(e) => e.going = !on,
            None if on => self.entries.push(Entry::new(Program { key: FOLDER.into(), name: t("dock.background").into(), icon: None }, 0, false)),
            None => return,
        }
        if !on {
            self.open_folder(false);
        }
    }

    pub fn set_background(&mut self, all: Vec<Program>) {
        self.resize(|d| d.background = Some(all));
    }

    /// The keys of the programs with a window.
    pub fn keys(&self) -> Vec<String> {
        self.state.programs.iter().map(|p| p.key.clone()).collect()
    }

    fn open_folder(&mut self, open: bool) {
        if self.open != open {
            self.resize(|d| d.open = open);
        }
    }

    /// Change what makes the window higher or lower: its lower edge stays, so the pointer is at
    /// another height on it.
    fn resize(&mut self, change: impl FnOnce(&mut Dock)) {
        let before = self.high();
        change(self);
        let more = self.high() - before;
        if let Some((_, y)) = &mut self.pointer {
            *y += more;
        }
        self.dirty = true;
    }

    /// How many are in the folder, as far as they are shown.
    fn inside(&self) -> usize {
        self.background.as_ref().map_or(0, |b| b.len().min(COLUMNS * ROWS))
    }

    fn folder_size(&self) -> (f32, f32) {
        match self.inside() {
            0 => (NAME_W - 20.0, 44.0),
            n => (n.min(COLUMNS) as f32 * CELL.0 + 2.0 * PAD, n.div_ceil(COLUMNS) as f32 * CELL.1 + 2.0 * PAD),
        }
    }

    /// The window's height now.
    fn high(&self) -> f32 {
        if self.open { WINDOW.max(self.folder_size().1 + UNDER + 6.0) } else { WINDOW }
    }

    /// The open folder, above its icon.
    fn folder(&self) -> Option<Rect> {
        let i = self.entries.iter().position(Entry::is_folder).filter(|_| self.open && self.away < 0.5)?;
        let ((w, h), all) = (self.folder_size(), self.window_size().0);
        // (where its icon is at rest: the folder stays where it is while the pointer moves)
        let rooms: Vec<f32> = self.entries.iter().map(|e| smooth(e.room)).collect();
        let x = (all / 2.0 + spots(&rooms, None).0[i].x - w / 2.0).clamp(6.0, (all - w - 6.0).max(6.0));
        Some(Rect::new(x, self.high() - UNDER - h, w, h))
    }

    /// Where a program in it is.
    fn cell(folder: Rect, i: usize) -> Rect {
        Rect::new(folder.x + PAD + (i % COLUMNS) as f32 * CELL.0, folder.y + PAD + (i / COLUMNS) as f32 * CELL.1, CELL.0, CELL.1)
    }

    fn cell_at(&self, x: f32, y: f32) -> Option<usize> {
        let f = self.folder()?;
        (0..self.inside()).find(|i| Dock::cell(f, *i).contains(x, y))
    }

    /// Whether the window in use lies over the Dock's place (pixels of the whole desktop).
    pub fn covered_at(&mut self, place: Area) {
        let front = self.state.windows.iter().find(|w| Some(w.id) == self.state.front);
        self.covered = front.is_some_and(|w| !w.minimised && w.area.meets(&place));
    }

    /// A program fills the whole screen: not even the edge calls the Dock.
    pub fn set_full(&mut self, full: bool) {
        self.full = full;
    }

    /// The window's size (points).
    pub fn window_size(&self) -> (f32, f32) {
        (self.width.max(200.0), self.high())
    }

    /// The Dock at rest on its window.
    pub fn resting(&self) -> Rect {
        let n = self.entries.iter().filter(|e| !e.going).count() as f32;
        let w = n * (ICON + GAP) - GAP + 2.0 * EDGE;
        Rect::new((self.window_size().0 - w) / 2.0, self.high() - BELOW - HEIGHT, w, HEIGHT)
    }

    /// Whether the pointer has to be looked for at the screen's edge.
    pub fn waits_at_edge(&self) -> bool {
        self.covered && !self.full && !self.called && !self.entries.is_empty()
    }

    pub fn at_edge(&mut self, there: bool, now: Instant) {
        match (there, self.edge) {
            (true, None) => self.edge = Some(now),
            (true, Some(since)) if now >= since + RESTS => (self.called, self.left, self.edge) = (true, Some(now), None),
            (true, _) => {}
            (false, _) => self.edge = None,
        }
    }

    pub fn set_pointer(&mut self, at: Option<(f32, f32)>, now: Instant) {
        // (the window reaches above the Dock: only what is on it counts)
        let on = at.filter(|(x, y)| self.shape().is_some_and(|r| r.contains(*x, *y)) || self.icon_at(*x, *y).is_some() || self.at_folder(*x, *y));
        if on.is_some() {
            self.left = None;
        } else if self.pointer.is_some() {
            self.left = Some(now);
        }
        self.dirty |= self.pointer != on;
        self.pointer = on;
        // (in the open folder the icons below rest)
        self.above = on.is_some_and(|(x, y)| y < self.high() - BELOW - HEIGHT && self.at_folder(x, y));
        if let Some((x, _)) = on.filter(|_| !self.above) {
            self.along = x - self.window_size().0 / 2.0;
        }
    }

    /// On the open folder, or on the way there from its icon.
    fn at_folder(&self, x: f32, y: f32) -> bool {
        self.folder().is_some_and(|f| Rect { h: f.h + UNDER, ..f }.contains(x, y))
    }

    /// The key of what is at this place.
    fn key_at(&self, x: f32, y: f32) -> Option<String> {
        if let Some(i) = self.cell_at(x, y) {
            return Some(self.background.as_ref()?.get(i)?.key.clone());
        }
        self.icon_at(x, y).map(|i| self.entries[i].program.key.clone())
    }

    pub fn press(&mut self) {
        self.pressed = self.pointer.and_then(|(x, y)| self.key_at(x, y));
    }

    /// Let go: a click, when it is still the same program.
    pub fn release(&mut self) -> Option<Act> {
        let (was, (x, y)) = (self.pressed.take()?, self.pointer?);
        (self.key_at(x, y)? == was).then(|| self.click(x, y)).flatten()
    }

    fn click(&mut self, x: f32, y: f32) -> Option<Act> {
        let key = self.key_at(x, y)?;
        if self.cell_at(x, y).is_some() {
            self.open_folder(false);
            return Some(Act::Open(key));
        }
        if key == FOLDER {
            self.open_folder(!self.open);
            return self.open.then_some(Act::Look);
        }
        self.open_folder(false);
        self.state.click(&key).map(Act::Window)
    }

    fn all(&self) -> (Vec<Spot>, (f32, f32)) {
        let rooms: Vec<f32> = self.entries.iter().map(|e| smooth(e.room)).collect();
        let mid = self.window_size().0 / 2.0;
        let (mut icons, (a, b)) = spots(&rooms, Some((self.along, smooth(self.grown))));
        icons.iter_mut().for_each(|s| s.x += mid);
        (icons, (a + mid, b + mid))
    }

    /// How far down it has gone.
    fn down(&self) -> f32 {
        smooth(self.away) * (HEIGHT + BELOW + 2.0)
    }

    /// The Dock as it is drawn now.
    fn shape(&self) -> Option<Rect> {
        let (icons, (a, b)) = self.all();
        (!icons.is_empty() && self.away < 1.0).then(|| Rect::new(a, self.high() - BELOW - HEIGHT + self.down(), b - a, HEIGHT + BELOW))
    }

    fn icon_at(&self, x: f32, y: f32) -> Option<usize> {
        let foot = self.high() - BELOW - DOTS - 5.0 + self.down();
        self.all().0.iter().position(|s| {
            (x - s.x).abs() <= s.size / 2.0 + GAP / 2.0 && y >= foot - s.size - 2.0 && y < self.high()
        }).filter(|i| self.away < 0.5 && !self.entries[*i].going)
    }

    /// Where it takes clicks.
    pub fn click_areas(&self) -> Vec<Rect> {
        let Some(r) = self.shape() else { return Vec::new() };
        let up = if self.grown > 0.0 { ICON * GROWS } else { 0.0 };
        let dock = Rect::new(r.x, r.y - up, r.w, r.h + up);
        std::iter::once(dock).chain(self.folder().map(|f| Rect { h: f.h + 8.0, ..f })).collect()
    }

    pub fn step(&mut self, now: Instant) -> Step {
        let dt = self.last.map_or(0.0, |l| now.saturating_duration_since(l).as_secs_f32()).min(0.05);
        if self.called && self.pointer.is_none() && self.left.is_none_or(|l| now >= l + STAYS) {
            self.called = false;
        }
        // (a little longer than the Dock itself: one looks for something in it)
        if self.open && self.pointer.is_none() && self.left.is_none_or(|l| now >= l + 3 * STAYS) {
            self.open_folder(false);
        }
        let shown = !self.full && !self.entries.is_empty() && (!self.covered || self.called || self.open || self.pointer.is_some());
        let mut moving = false;
        let mut go = |v: &mut f32, to: f32, seconds: f32| {
            if *v != to {
                let by = dt / seconds;
                *v = if *v < to { (*v + by).min(to) } else { (*v - by).max(to) };
                moving = true;
            }
        };
        go(&mut self.away, if shown { 0.0 } else { 1.0 }, 0.22);
        go(&mut self.grown, if self.pointer.is_some() && !self.above && shown { 1.0 } else { 0.0 }, 0.14);
        for e in &mut self.entries {
            go(&mut e.room, if e.going { 0.0 } else { 1.0 }, 0.2);
        }
        self.entries.retain(|e| !e.going || e.room > 0.0);
        // (narrower only when nothing moves: a window that changes its size with every icon would shake)
        // (a name may reach beyond the first or last icon)
        let need = (layout::widest(self.entries.len()) - ICON + if self.open { self.folder_size().0.max(NAME_W) + 20.0 } else { NAME_W + 8.0 }).ceil();
        if need > self.width || (!moving && self.pointer.is_none() && need < self.width) {
            // (the window grows to both sides)
            if let Some((x, _)) = &mut self.pointer {
                *x += (need.max(200.0) - self.width.max(200.0)) / 2.0;
            }
            self.width = need;
            self.dirty = true;
        }
        self.last = moving.then_some(now);
        let visible = self.away < 1.0;
        let redraw = (moving || std::mem::take(&mut self.dirty)) && visible;
        let stays = if self.open { Some(3 * STAYS) } else { self.called.then_some(STAYS) };
        let ends = stays.filter(|_| self.pointer.is_none()).and_then(|s| Some(self.left? + s));
        Step { redraw, visible, wake: if moving { Some(now + FRAME) } else { ends } }
    }

    /// Returns the part that is different now. `full`: all of the window is to be drawn.
    pub fn draw(&mut self, p: &mut Painter, th: &Theme, full: bool) -> (f32, f32, f32, f32) {
        let (w, h) = self.window_size();
        let before = if full { Some(Rect::new(0.0, 0.0, w + 1.0, h + 1.0)) } else { self.drawn };
        if let Some(r) = before {
            p.clear((r.x, r.y, r.w, r.h));
        }
        self.drawn = self.draw_all(p, th);
        // (a little around both, for the soft edges)
        let all = [before, self.drawn].into_iter().flatten().reduce(|a, b| {
            let (x, y) = (a.x.min(b.x), a.y.min(b.y));
            Rect::new(x, y, (a.x + a.w).max(b.x + b.w) - x, (a.y + a.h).max(b.y + b.h) - y)
        });
        all.map_or((0.0, 0.0, 0.0, 0.0), |r| (r.x, r.y, r.w, r.h))
    }

    /// Returns where something is now.
    fn draw_all(&self, p: &mut Painter, th: &Theme) -> Option<Rect> {
        let h = self.window_size().1;
        let (icons, (a, b)) = self.all();
        if icons.is_empty() {
            return None;
        }
        let (down, w) = (self.down(), b - a);
        let top = h - BELOW - HEIGHT + down;
        p.plate(a, top, w, HEIGHT, ROUND, (th.bg_top, th.bg_bottom), 0.92, (th.edge, th.edge_alpha));
        let foot = h - BELOW - DOTS - 5.0 + down;
        for (e, s) in self.entries.iter().zip(&icons).filter(|(_, s)| s.size > 1.0) {
            let (x, y) = (s.x - s.size / 2.0, foot - s.size);
            let seen = smooth(e.room);
            match &e.program.icon {
                _ if e.is_folder() => self.draw_small(p, th, Rect::new(x, y, s.size, s.size), seen),
                Some(art) => {
                    let img = art.at(s.size * p.scale);
                    p.sticker(img, x, y, s.size, seen);
                }
                None => {
                    p.round_rect(x, y, s.size, s.size, s.size * 0.24, th.control, seen);
                    let first: String = e.program.name.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_default();
                    let size = s.size * 0.36;
                    p.text(&first, s.x, y + s.size / 2.0 - size * 0.8, size, true, th.text, seen, None, crate::draw::Align::Center);
                }
            }
            // a dot for each window, up to three; bright for the program in use
            let n = e.windows.min(3);
            let (colour, r) = if e.front { (th.accents.control, 2.2) } else { (th.dim, 1.8) };
            for i in 0..n {
                p.circle(s.x + (i as f32 - (n as f32 - 1.0) / 2.0) * 6.0, foot + DOTS - 1.0, r, colour, seen);
            }
        }
        let mut at = Rect::new(a - 5.0, top - 4.0, w + 10.0, h - top + 5.0);
        let mut also = |r: Rect| {
            let (x, y) = (at.x.min(r.x), at.y.min(r.y));
            at = Rect::new(x, y, (at.x + at.w).max(r.x + r.w) - x, (at.y + at.h).max(r.y + r.h) - y);
        };
        for s in &icons {
            also(Rect::new(s.x - s.size / 2.0 - 1.0, foot - s.size - 1.0, s.size + 2.0, s.size + 2.0));
        }
        if let Some(f) = self.folder() {
            also(self.draw_folder(p, th, f));
        } else if let Some(i) = self.pointer.and_then(|(x, y)| self.icon_at(x, y)) {
            also(self.draw_name(p, th, i, &icons[i], foot));
        }
        Some(at)
    }

    /// The folder's own icon: what is in it, small.
    fn draw_small(&self, p: &mut Painter, th: &Theme, r: Rect, a: f32) {
        p.round_rect(r.x, r.y, r.w, r.h, r.w * 0.24, th.control, a);
        let (one, gap) = (r.w * 0.32, r.w * 0.12);
        for i in 0..4 {
            let (x, y) = (r.x + gap + (i % 2) as f32 * (one + gap), r.y + gap + (i / 2) as f32 * (one + gap));
            match self.background.as_ref().and_then(|b| b.get(i)?.icon.as_ref()) {
                Some(art) => p.sticker(art.at(one * p.scale), x, y, one, a),
                None => p.round_rect(x, y, one, one, one * 0.3, th.faint, 0.6 * a),
            }
        }
    }

    fn draw_folder(&self, p: &mut Painter, th: &Theme, f: Rect) -> Rect {
        p.plate(f.x, f.y, f.w, f.h, 18.0, (th.bg_top, th.bg_bottom), 0.96, (th.edge, th.edge_alpha));
        let mid = crate::draw::Align::Center;
        if self.inside() == 0 {
            let text = if self.background.is_some() { t("dock.no_background") } else { "…" };
            p.text(text, f.x + f.w / 2.0, f.y + f.h / 2.0 - 8.0, 9.5, false, th.dim, 1.0, Some(f.w - 20.0), mid);
        }
        let over = self.pointer.and_then(|(x, y)| self.cell_at(x, y));
        for (i, one) in self.background.iter().flatten().take(self.inside()).enumerate() {
            let c = Dock::cell(f, i);
            if over == Some(i) {
                p.round_rect(c.x + 2.0, c.y + 1.0, c.w - 4.0, c.h - 2.0, 12.0, th.control_hover, 0.7);
            }
            let (x, y) = (c.x + (c.w - 38.0) / 2.0, c.y + 8.0);
            match &one.icon {
                Some(art) => p.sticker(art.at(38.0 * p.scale), x, y, 38.0, 1.0),
                None => p.round_rect(x, y, 38.0, 38.0, 9.0, th.control, 1.0),
            }
            p.text(&one.name, c.x + c.w / 2.0, c.y + 51.0, 8.0, false, th.text, 1.0, Some(c.w - 10.0), mid);
        }
        Rect::new(f.x - 5.0, f.y - 5.0, f.w + 10.0, f.h + 10.0)
    }

    fn draw_name(&self, p: &mut Painter, th: &Theme, i: usize, s: &Spot, foot: f32) -> Rect {
        let (name, all) = (&self.entries[i].program.name, self.window_size().0);
        let seen = smooth(self.grown);
        let w = (p.text_width(name, 9.5, true) + 22.0).min(NAME_W);
        let x = (s.x - w / 2.0).clamp(0.0, (all - w).max(0.0));
        let y = foot - s.size - 6.0 - NAME;
        p.round_rect(x, y, w, NAME - 2.0, 12.0, th.edge, th.edge_alpha * seen);
        p.round_rect(x + 0.75, y + 0.75, w - 1.5, NAME - 3.5, 11.25, th.bg_bottom, 0.95 * seen);
        p.text(name, x + w / 2.0, y + 4.0, 9.5, true, th.text, seen, Some(w - 16.0), crate::draw::Align::Center);
        Rect::new(x - 1.0, y - 1.0, w + 2.0, NAME + 2.0)
    }

    /// Get the letters of its names ready: the first time takes longer.
    pub fn warm_up(&self, text: &mut TextEngine) {
        for e in &self.entries {
            text.width(&e.program.name, 9.5, true);
        }
    }
}

/// From 0 to 1, slowly at both ends.
fn smooth(v: f32) -> f32 {
    v * v * (3.0 - 2.0 * v)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell::tests::{state, win};
    use tiny_skia::Pixmap;

    struct Run {
        d: Dock,
        t: Instant,
    }

    impl Run {
        fn new(s: State) -> Run {
            let mut d = Dock::new();
            d.set(s);
            let mut r = Run { d, t: Instant::now() };
            r.ms(600);
            r
        }

        /// Returns the last step.
        fn ms(&mut self, ms: u64) -> Step {
            let mut last = self.d.step(self.t);
            for _ in 0..ms / 10 {
                self.t += Duration::from_millis(10);
                last = self.d.step(self.t);
            }
            last
        }

        fn point(&mut self, i: usize) -> (f32, f32) {
            let at = (self.d.resting().x + EDGE + ICON / 2.0 + i as f32 * (ICON + GAP), self.d.high() - BELOW - HEIGHT / 2.0);
            self.d.set_pointer(Some(at), self.t);
            self.ms(300);
            at
        }
    }

    fn window(d: Do) -> Option<Act> {
        Some(Act::Window(d))
    }

    fn three() -> State {
        state(vec![win(1, "a", false), win(2, "b", false), win(3, "c", true), win(4, "c", false)], Some(1))
    }

    const SCREEN: Area = Area { x: 0, y: 0, w: 1000, h: 800 };

    #[test]
    fn shows_programs_and_rests() {
        let mut r = Run::new(three());
        assert_eq!(r.d.entries.len(), 3);
        let s = r.ms(100);
        assert_eq!(s, Step { redraw: false, visible: true, wake: None }, "it sleeps when nothing happens");
        // nothing open: no Dock
        r.d.set(State::default());
        assert!(!r.ms(900).visible && r.d.entries.is_empty() && r.d.click_areas().is_empty());
    }

    #[test]
    fn icons_grow_and_can_be_clicked() {
        let mut r = Run::new(three());
        // (from the bottom window up: c, b, a)
        let (x, y) = r.point(1);
        let (all, _) = r.d.all();
        assert!(all[1].size > ICON * 1.5 && all[0].size < all[1].size);
        assert_eq!(r.d.click(x, y), window(Do::Show(2)));
        let (x, y) = r.point(2);
        assert_eq!(r.d.click(x, y), window(Do::Minimise(1)));
        // the enlarged part above the Dock belongs to it, what is beside that doesn't
        assert_eq!(r.d.click(x, WINDOW - BELOW - HEIGHT - 10.0), window(Do::Minimise(1)));
        assert_eq!(r.d.click(2.0, 2.0), None);
        // pressed and let go on the same one
        r.d.press();
        assert_eq!(r.d.release(), window(Do::Minimise(1)));
        r.d.press();
        r.point(0);
        assert_eq!([r.d.release(), r.d.release()], [None::<Act>, None]);
        r.d.set_pointer(Some((2.0, 2.0)), r.t);
        assert!(r.ms(400).wake.is_none() && r.d.all().0.iter().all(|s| s.size == ICON));
    }

    #[test]
    fn steps_aside_and_comes_when_called() {
        let mut r = Run::new(three());
        r.d.covered_at(SCREEN);
        assert!(!r.ms(400).visible && r.d.waits_at_edge());
        // only passing by
        r.d.at_edge(true, r.t);
        r.ms(50);
        r.d.at_edge(false, r.t);
        r.ms(200);
        r.d.at_edge(true, r.t);
        assert!(!r.ms(50).visible);
        r.ms(100);
        r.d.at_edge(true, r.t);
        assert!(r.ms(300).visible && !r.d.waits_at_edge());
        // it stays under the pointer, and for a moment after that
        r.point(0);
        assert!(r.ms(3000).visible);
        r.d.set_pointer(None, r.t);
        let s = r.ms(300);
        assert!(s.visible && s.wake.is_some());
        assert!(!r.ms(700).visible);
        // the window moves away, or another one is in front
        r.d.covered_at(Area { x: 0, y: 700, ..SCREEN });
        assert!(r.ms(400).visible);
        r.d.set_full(true);
        r.d.covered_at(SCREEN);
        assert!(!r.ms(400).visible && !r.d.waits_at_edge());
    }

    #[test]
    fn programs_come_and_go_in_their_places() {
        let mut r = Run::new(three());
        let before = r.d.window_size();
        r.d.set(state(vec![win(5, "d", false), win(1, "a", false), win(4, "c", false)], Some(5)));
        r.ms(60);
        assert_eq!(r.d.entries.len(), 4, "b is still going");
        assert!(r.d.window_size().0 > before.0);
        r.ms(600);
        let keys: Vec<&str> = r.d.entries.iter().map(|e| e.program.key.as_str()).collect();
        assert_eq!(keys, ["c", "a", "d"]);
        assert_eq!(r.d.window_size(), before);
        assert!(r.d.entries[2].front && !r.d.entries[1].front);
    }

    #[test]
    fn a_folder_for_programs_without_a_window() {
        let mut r = Run::new(three());
        r.d.set_folder(true);
        r.ms(600);
        let some = |n: usize| (0..n).map(|i| Program { key: format!("k{i}"), name: format!("Program {i}"), icon: None }).collect::<Vec<_>>();
        let (x, y) = r.point(3);
        let low = r.d.window_size().1;
        assert_eq!(r.d.click(x, y), Some(Act::Look));
        r.d.set_background(some(6));
        assert!(r.d.window_size().1 > low, "it needs room above");
        // the pointer has not moved on the screen
        assert_eq!(r.d.pointer.map(|p| r.d.window_size().1 - p.1), Some(low - y));
        r.ms(300);
        let c = Dock::cell(r.d.folder().unwrap(), 5);
        r.d.set_pointer(Some((c.x + 5.0, c.y + 5.0)), r.t);
        assert!(r.d.pointer.is_some());
        r.d.press();
        assert_eq!(r.d.release(), Some(Act::Open("k5".into())));
        assert!(!r.d.open && r.d.window_size().1 == low);
        // it closes when the pointer has been away, and by its icon
        r.point(3);
        let at = r.d.pointer.unwrap();
        r.d.click(at.0, at.1);
        r.d.set_pointer(None, r.t);
        assert!(r.ms(1000).wake.is_some() && r.d.open);
        r.ms(1000);
        assert!(!r.d.open);
        // new programs come before it, and without it nothing is left
        r.d.set(state(vec![win(9, "z", false), win(1, "a", false)], None));
        r.ms(600);
        assert_eq!(r.d.entries.iter().map(|e| e.program.key.as_str()).collect::<Vec<_>>(), ["a", "z", FOLDER]);
        r.d.set_folder(false);
        r.ms(600);
        assert_eq!(r.d.entries.len(), 2);
        // empty, and more than there is room for
        for n in [0, 30] {
            r.d.set_folder(true);
            r.d.set_background(some(n));
            r.d.open_folder(true);
            r.point(2);
            let (f, (w, h)) = (r.d.folder().unwrap(), r.d.window_size());
            assert!(f.x >= 0.0 && f.y >= 0.0 && f.x + f.w <= w && f.y + f.h < h, "{n}: {f:?} on {w} x {h}");
        }
    }

    /// Everything it draws is on its window, also with long names at the ends.
    #[test]
    fn stays_on_its_window() {
        let mut s = three();
        s.programs[0].name = "A program with quite a long name, longer than all".into();
        let mut r = Run::new(s);
        let mut text = TextEngine::new();
        for i in 0..3 {
            r.point(i);
            let (w, h) = r.d.window_size();
            let mut pm = Pixmap::new(w as u32, h as u32).unwrap();
            r.d.draw(&mut Painter::new(pm.as_mut(), 1.0, &mut text), &Theme::dark(), true);
            let edge = |x: u32, y: u32| pm.pixel(x, y).unwrap().alpha();
            assert!((0..h as u32).all(|y| edge(0, y) < 40 && edge(w as u32 - 1, y) < 40), "icon {i}");
            assert!((0..w as u32).all(|x| edge(x, 0) == 0), "icon {i}");
            assert!((0..w as u32).any(|x| edge(x, h as u32 / 2) > 100));
        }
    }

    /// Only what changed is painted, and nothing is left behind.
    #[test]
    fn painting_a_part_is_enough() {
        let mut r = Run::new(three());
        let mut text = TextEngine::new();
        let (w, h) = r.d.window_size();
        let new = || Pixmap::new((w * 1.5) as u32, (h * 1.5) as u32).unwrap();
        let mut pm = new();
        r.d.draw(&mut Painter::new(pm.as_mut(), 1.5, &mut text), &Theme::light(), true);
        for x in [60.0, 0.0, -50.0, 400.0, 20.0] {
            r.d.set_pointer(Some((w / 2.0 + x, WINDOW - 30.0)), r.t);
            for _ in 0..4 {
                r.ms(40);
                r.d.draw(&mut Painter::new(pm.as_mut(), 1.5, &mut text), &Theme::light(), false);
                let mut all = new();
                r.d.draw(&mut Painter::new(all.as_mut(), 1.5, &mut text), &Theme::light(), true);
                assert!(all.data() == pm.data(), "{x}");
                // (as if only this one had been drawn)
                r.d.drawn = r.d.draw_all(&mut Painter::new(new().as_mut(), 1.5, &mut text), &Theme::light());
            }
        }
    }

    /// The Dock with the programs that are open now: UI_GALLERY=/some/folder cargo test dock_gallery -- --ignored
    #[test]
    #[ignore]
    fn dock_gallery() {
        let Some(dir) = std::env::var_os("UI_GALLERY").map(std::path::PathBuf::from) else { return };
        crate::control::prepare_thread();
        let mut s = crate::shell::tests::real();
        s.programs.push(Program { key: "x".into(), name: "Without icon".into(), icon: None });
        s.windows.extend([win(1, "x", false), win(2, "x", true)]);
        let mut text = TextEngine::new();
        for (name, th) in [("dark", Theme::dark()), ("light", Theme::light())] {
            let mut r = Run::new(s.clone());
            r.d.set_folder(true);
            r.d.set_background(s.programs.iter().cycle().take(6).cloned().collect());
            r.ms(500);
            let last = r.d.entries.len() - 1;
            for (what, i) in [("rest", None), ("grown", Some(1)), ("folder", Some(last))] {
                if let Some(i) = i {
                    r.point(i);
                }
                if what == "folder" {
                    r.d.open_folder(true);
                    r.ms(100);
                    let c = Dock::cell(r.d.folder().unwrap(), 1);
                    r.d.set_pointer(Some((c.x + 9.0, c.y + 9.0)), r.t);
                    r.ms(100);
                }
                let (w, h) = r.d.window_size();
                let mut pm = Pixmap::new(w as u32 * 2, h as u32 * 2).unwrap();
                let t = Instant::now();
                r.d.draw(&mut Painter::new(pm.as_mut(), 2.0, &mut text), &th, true);
                println!("{name} {what}: {:?}", t.elapsed());
                let mut back = Pixmap::new(pm.width(), pm.height()).unwrap();
                back.fill(tiny_skia::Color::from_rgba8(90, 130, 170, 255));
                back.draw_pixmap(0, 0, pm.as_ref(), &Default::default(), Default::default(), None);
                image::save_buffer(dir.join(format!("dock-{name}-{what}.png")), back.data(), back.width(), back.height(), image::ColorType::Rgba8).unwrap();
            }
        }
    }
}
