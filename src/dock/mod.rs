//! The Dock: the open programs and the pinned ones at the bottom of the screen. Like the notch it is only told what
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
/// The menu of an icon: its width, and the height of a line.
const MENU_W: f32 = 176.0;
const LINE: f32 = 30.0;
const MENU_PAD: f32 = 6.0;
/// The pointer moves this far before a held icon is dragged.
const DRAG: f32 = 8.0;
/// A program that starts hops: so high, one hop, and this long at most.
const HOP: (f32, f32, f32) = (12.0, 0.45, 5.4);
const FRAME: Duration = Duration::from_millis(16);
/// How long the pointer rests at the screen's edge until a hidden Dock comes.
const RESTS: Duration = Duration::from_millis(120);
/// How long it stays after the pointer has left.
const STAYS: Duration = Duration::from_millis(500);

/// What a click asks for.
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    Window(Do),
    /// Start the program with this key, or show it if it runs without a window.
    Open(String),
    /// `pins` are others now, or in another order.
    Pins,
    /// Open the Settings.
    Settings,
    /// Close all windows of the program with this key.
    Close(Vec<Do>),
    /// The folder was opened: `set_background` with what is in it now.
    Look,
}

/// What is open above the Dock.
#[derive(Clone, Debug, Default, PartialEq)]
enum Panel {
    #[default]
    None,
    Folder,
    /// Of the program with this key, or of the Dock itself.
    Menu(Option<String>),
}

/// A line of the menu.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Item {
    Open,
    /// It runs already.
    Again,
    Pin,
    Unpin,
    Close,
    Settings,
}

impl Item {
    fn label(self) -> &'static str {
        t(match self {
            Item::Open => "notify.open",
            Item::Again => "dock.again",
            Item::Pin => "dock.pin",
            Item::Unpin => "dock.unpin",
            Item::Close => "dock.close",
            Item::Settings => "tray.settings",
        })
    }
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
    /// It stays when the program ends.
    pinned: bool,
    /// It was clicked and has no window yet: since when it hops, and how high it is now.
    starts: bool,
    since: Option<Instant>,
    lift: f32,
}

impl Entry {
    fn new(program: Program, windows: usize, front: bool) -> Entry {
        Entry { program, windows, front, room: 0.0, going: false, pinned: false, starts: false, since: None, lift: 0.0 }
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
    /// The program that is held down, and where along the Dock that was.
    pressed: Option<(String, f32)>,
    /// It is being moved to another place; the pins as they were before.
    dragged: Option<Vec<String>>,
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
    panel: Panel,
    /// Where the Dock's own menu was called, from the middle.
    menu_at: f32,
    /// The pointer is in the panel.
    above: bool,
    /// What is in the folder, once that is known.
    background: Option<Vec<Program>>,
    /// Where something was drawn the last time.
    drawn: Option<Rect>,
}

impl Dock {
    pub fn new() -> Dock {
        Dock { away: 1.0, dirty: true, ..Dock::default() }
    }

    pub fn set(&mut self, s: State) {
        // (the open menu may have more lines, or fewer)
        self.resize(|d| d.take(s));
    }

    fn take(&mut self, s: State) {
        for e in self.entries.iter_mut().filter(|e| !e.is_folder()) {
            let runs = s.programs.iter().any(|p| p.key == e.program.key);
            e.going = !runs && !e.pinned;
            if !runs {
                (e.windows, e.front) = (0, false);
            }
        }
        for p in &s.programs {
            let front = s.front.is_some_and(|f| s.of(&p.key).any(|w| w.id == f));
            let windows = s.of(&p.key).count();
            match self.entries.iter_mut().find(|e| e.program.key == p.key) {
                Some(e) => (e.program, e.windows, e.front, e.starts) = (p.clone(), windows, front, false),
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

    /// The programs that are always there, in this order, before the others.
    pub fn set_pins(&mut self, pins: Vec<Program>) {
        for e in self.entries.iter_mut().filter(|e| !e.is_folder()) {
            e.pinned = false;
            e.going = e.windows == 0;
        }
        let mut old = std::mem::take(&mut self.entries);
        for p in pins {
            let mut e = match old.iter().position(|e| e.program.key == p.key) {
                Some(i) => old.remove(i),
                None => Entry::new(p, 0, false),
            };
            (e.pinned, e.going) = (true, false);
            self.entries.push(e);
        }
        self.entries.extend(old);
        self.dirty = true;
    }

    /// The keys of the pinned ones, as they stand.
    pub fn pins(&self) -> Vec<String> {
        self.entries.iter().filter(|e| e.pinned).map(|e| e.program.key.clone()).collect()
    }

    fn entry(&mut self, key: &str) -> Option<&mut Entry> {
        self.entries.iter_mut().find(|e| e.program.key == key)
    }

    /// Whether there is a folder for programs without a window.
    pub fn set_folder(&mut self, on: bool) {
        match self.entries.iter_mut().find(|e| e.is_folder()) {
            Some(e) => e.going = !on,
            None if on => self.entries.push(Entry::new(Program { key: FOLDER.into(), name: t("dock.background").into(), icon: None }, 0, false)),
            None => return,
        }
        if !on {
            self.set_panel(Panel::None);
        }
    }

    pub fn set_background(&mut self, all: Vec<Program>) {
        self.resize(|d| d.background = Some(all));
    }

    /// The keys of the programs with a window.
    pub fn keys(&self) -> Vec<String> {
        self.state.programs.iter().map(|p| p.key.clone()).collect()
    }

    fn set_panel(&mut self, p: Panel) {
        if self.panel != p {
            self.resize(|d| d.panel = p);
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

    /// The lines of the open menu.
    fn items(&self) -> Vec<Item> {
        let Panel::Menu(key) = &self.panel else { return Vec::new() };
        let mut all = Vec::new();
        if let Some(e) = self.entries.iter().find(|e| Some(&e.program.key) == key.as_ref() && !e.is_folder()) {
            all.push(if e.windows > 0 { Item::Again } else { Item::Open });
            all.push(if e.pinned { Item::Unpin } else { Item::Pin });
            if e.windows > 0 {
                all.push(Item::Close);
            }
        }
        all.push(Item::Settings);
        all
    }

    fn panel_size(&self) -> (f32, f32) {
        match (&self.panel, self.inside()) {
            (Panel::None, _) => (0.0, 0.0),
            (Panel::Menu(_), _) => (MENU_W, self.items().len() as f32 * LINE + 2.0 * MENU_PAD),
            (Panel::Folder, 0) => (NAME_W - 20.0, 44.0),
            (Panel::Folder, n) => (n.min(COLUMNS) as f32 * CELL.0 + 2.0 * PAD, n.div_ceil(COLUMNS) as f32 * CELL.1 + 2.0 * PAD),
        }
    }

    /// The window's height now.
    fn high(&self) -> f32 {
        if self.panel == Panel::None { WINDOW } else { WINDOW.max(self.panel_size().1 + UNDER + 6.0) }
    }

    /// What is open, above its icon.
    fn panel(&self) -> Option<Rect> {
        let key = match &self.panel {
            Panel::None => return None,
            Panel::Folder => Some(FOLDER),
            Panel::Menu(key) => key.as_deref(),
        };
        if self.away >= 0.5 {
            return None;
        }
        let ((w, h), all) = (self.panel_size(), self.window_size().0);
        // (where its icon is at rest: it stays there while the pointer moves)
        let rooms: Vec<f32> = self.entries.iter().map(|e| smooth(e.room)).collect();
        let from = match key {
            Some(k) => spots(&rooms, None).0[self.entries.iter().position(|e| e.program.key == k)?].x,
            None => self.menu_at,
        };
        let x = (all / 2.0 + from - w / 2.0).clamp(6.0, (all - w - 6.0).max(6.0));
        Some(Rect::new(x, self.high() - UNDER - h, w, h))
    }

    /// Where a program in the open folder is.
    fn cell(folder: Rect, i: usize) -> Rect {
        Rect::new(folder.x + PAD + (i % COLUMNS) as f32 * CELL.0, folder.y + PAD + (i / COLUMNS) as f32 * CELL.1, CELL.0, CELL.1)
    }

    /// Where a line of the open menu is.
    fn line(menu: Rect, i: usize) -> Rect {
        Rect::new(menu.x + MENU_PAD, menu.y + MENU_PAD + i as f32 * LINE, menu.w - 2.0 * MENU_PAD, LINE)
    }

    /// Which program of the open folder, or line of the menu, is at this place.
    fn part_at(&self, x: f32, y: f32) -> Option<usize> {
        let r = self.panel()?;
        match self.panel {
            Panel::Folder => (0..self.inside()).find(|i| Dock::cell(r, *i).contains(x, y)),
            _ => (0..self.items().len()).find(|i| Dock::line(r, *i).contains(x, y)),
        }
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
        let on = at.filter(|(x, y)| self.shape().is_some_and(|r| r.contains(*x, *y)) || self.icon_at(*x, *y).is_some() || self.at_panel(*x, *y) || self.dragged.is_some());
        if on.is_some() {
            self.left = None;
        } else if self.pointer.is_some() {
            self.left = Some(now);
        }
        self.dirty |= self.pointer != on;
        self.pointer = on;
        // (under the pointer in the panel the icons below rest)
        self.above = on.is_some_and(|(x, y)| y < self.high() - BELOW - HEIGHT && self.at_panel(x, y));
        if let Some((x, _)) = on.filter(|_| !self.above) {
            self.along = x - self.window_size().0 / 2.0;
            self.drag();
        }
    }

    /// Move the held icon to where the pointer is.
    fn drag(&mut self) {
        let Some((key, from)) = &self.pressed else { return };
        if self.dragged.is_none() {
            if (self.along - from).abs() < DRAG || self.panel != Panel::None || key == FOLDER {
                return;
            }
            self.dragged = Some(self.pins());
        }
        let Some(at) = self.entries.iter().position(|e| e.program.key == *key) else { return };
        // (what is under the pointer is what would be there at rest)
        let last = self.entries.iter().filter(|e| !e.is_folder()).count() - 1;
        let first = -(self.entries.len() as f32) * (ICON + GAP) / 2.0;
        let to = (((self.along - first) / (ICON + GAP)).max(0.0) as usize).min(last);
        if to != at {
            let e = self.entries.remove(at);
            self.entries.insert(to, e);
            self.dirty = true;
        }
    }

    /// On the open panel, or on the way there from its icon.
    fn at_panel(&self, x: f32, y: f32) -> bool {
        self.panel().is_some_and(|f| Rect { h: f.h + UNDER, ..f }.contains(x, y))
    }

    /// Something to tell from everything else that is at this place.
    fn key_at(&self, x: f32, y: f32) -> Option<String> {
        if let Some(i) = self.part_at(x, y) {
            // (by what it is: the list may change before the button is let go)
            return match self.panel {
                Panel::Folder => Some(format!("in the folder: {}", self.background.as_ref()?.get(i)?.key)),
                _ => Some(format!("menu: {:?}", self.items().get(i)?)),
            };
        }
        self.icon_at(x, y).map(|i| self.entries[i].program.key.clone())
    }

    pub fn press(&mut self) {
        self.dragged = None; // (a release may have been lost)
        self.pressed = self.pointer.and_then(|(x, y)| self.key_at(x, y)).map(|k| (k, self.along));
    }

    /// Let go: a click, when it is still the same thing, or the end of moving an icon.
    pub fn release(&mut self) -> Option<Act> {
        let (was, _) = self.pressed.take()?;
        if let Some(before) = self.dragged.take() {
            self.dirty = true;
            return (before != self.pins()).then_some(Act::Pins);
        }
        let (x, y) = self.pointer?;
        (self.key_at(x, y)? == was).then(|| self.click(x, y)).flatten()
    }

    /// The other button: the menu of what is there.
    pub fn menu(&mut self) {
        let Some((x, y)) = self.pointer.filter(|(x, y)| self.part_at(*x, *y).is_none()) else { return };
        let key = self.icon_at(x, y).map(|i| self.entries[i].program.key.clone()).filter(|k| k != FOLDER);
        self.menu_at = self.along;
        let new = Panel::Menu(key);
        self.set_panel(if self.panel == new { Panel::None } else { new });
    }

    fn start(&mut self, key: String) -> Option<Act> {
        if let Some(e) = self.entry(&key) {
            e.starts = e.windows == 0;
        }
        Some(Act::Open(key))
    }

    fn click(&mut self, x: f32, y: f32) -> Option<Act> {
        if let Some(i) = self.part_at(x, y) {
            return self.choose(i);
        }
        let key = self.icon_at(x, y).map(|i| self.entries[i].program.key.clone())?;
        if key == FOLDER {
            let open = self.panel != Panel::Folder;
            self.set_panel(if open { Panel::Folder } else { Panel::None });
            return open.then_some(Act::Look);
        }
        self.set_panel(Panel::None);
        match self.state.click(&key) {
            Some(d) => Some(Act::Window(d)),
            None => self.start(key),
        }
    }

    /// Something in the panel was clicked.
    fn choose(&mut self, i: usize) -> Option<Act> {
        let (items, panel) = (self.items(), self.panel.clone());
        self.set_panel(Panel::None);
        let Panel::Menu(key) = panel else {
            return Some(Act::Open(self.background.as_ref()?.get(i)?.key.clone()));
        };
        match (items.get(i)?, key) {
            (Item::Settings, _) => Some(Act::Settings),
            (Item::Open | Item::Again, Some(k)) => self.start(k),
            (Item::Close, Some(k)) => Some(Act::Close(self.state.of(&k).map(|w| Do::Close(w.id)).collect())),
            (pin, Some(k)) => {
                let e = self.entry(&k)?;
                e.pinned = *pin == Item::Pin;
                e.going = !e.pinned && e.windows == 0;
                Some(Act::Pins)
            }
            (_, None) => None,
        }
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
        std::iter::once(dock).chain(self.panel().map(|f| Rect { h: f.h + 8.0, ..f })).collect()
    }

    pub fn step(&mut self, now: Instant) -> Step {
        let dt = self.last.map_or(0.0, |l| now.saturating_duration_since(l).as_secs_f32()).min(0.05);
        if self.called && self.pointer.is_none() && self.left.is_none_or(|l| now >= l + STAYS) {
            self.called = false;
        }
        // (a little longer than the Dock itself: one looks for something in it)
        if self.panel != Panel::None && self.pointer.is_none() && self.left.is_none_or(|l| now >= l + 3 * STAYS) {
            self.set_panel(Panel::None);
        }
        let shown = !self.full && !self.entries.is_empty() && (!self.covered || self.called || self.panel != Panel::None || self.pointer.is_some());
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
        for e in &mut self.entries {
            if !e.starts && e.since.is_none() {
                continue;
            }
            let since = *e.since.get_or_insert(now);
            let t = now.saturating_duration_since(since).as_secs_f32();
            e.starts &= t < HOP.2;
            // (it ends on the ground)
            let hop = (t / HOP.1 * std::f32::consts::PI).sin().abs() * HOP.0;
            if !e.starts && (hop < 2.0 || t > HOP.2 + HOP.1) {
                (e.since, e.lift) = (None, 0.0);
            } else {
                e.lift = hop;
            }
            moving = true;
        }
        self.entries.retain(|e| !e.going || e.room > 0.0);
        // (narrower only when nothing moves: a window that changes its size with every icon would shake)
        // (a name may reach beyond the first or last icon)
        let need = (layout::widest(self.entries.len()) - ICON + if self.panel != Panel::None { self.panel_size().0.max(NAME_W) + 20.0 } else { NAME_W + 8.0 }).ceil();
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
        let stays = if self.panel != Panel::None { Some(3 * STAYS) } else { self.called.then_some(STAYS) };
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
            let held = self.dragged.is_some() && self.pressed.as_ref().is_some_and(|(k, _)| *k == e.program.key);
            let (x, y) = (s.x - s.size / 2.0, foot - s.size - if held { 5.0 } else { e.lift });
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
            also(Rect::new(s.x - s.size / 2.0 - 1.0, foot - s.size - HOP.0 - 1.0, s.size + 2.0, s.size + 2.0));
        }
        if let Some(r) = self.panel() {
            also(if self.panel == Panel::Folder { self.draw_folder(p, th, r) } else { self.draw_menu(p, th, r) });
        } else if let Some(i) = self.pointer.filter(|_| self.dragged.is_none()).and_then(|(x, y)| self.icon_at(x, y)) {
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
        let over = self.pointer.and_then(|(x, y)| self.part_at(x, y));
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

    fn draw_menu(&self, p: &mut Painter, th: &Theme, m: Rect) -> Rect {
        p.plate(m.x, m.y, m.w, m.h, 14.0, (th.bg_top, th.bg_bottom), 0.97, (th.edge, th.edge_alpha));
        let over = self.pointer.and_then(|(x, y)| self.part_at(x, y));
        for (i, item) in self.items().into_iter().enumerate() {
            let r = Dock::line(m, i);
            if over == Some(i) {
                p.round_rect(r.x, r.y, r.w, r.h, 9.0, th.control_hover, 0.8);
            }
            p.text(item.label(), r.x + 12.0, r.y + 7.0, 9.5, false, th.text, 1.0, Some(r.w - 24.0), crate::draw::Align::Left);
        }
        Rect::new(m.x - 5.0, m.y - 5.0, m.w + 10.0, m.h + 10.0)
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

    fn keys(r: &Run) -> Vec<&str> {
        r.d.entries.iter().map(|e| e.program.key.as_str()).collect()
    }

    fn program(key: &str) -> Program {
        Program { key: key.into(), name: key.to_uppercase(), icon: None }
    }

    /// Choose a line of the menu of the icon at `i`.
    fn choose(r: &mut Run, i: usize, what: Item) -> Option<Act> {
        r.point(i);
        r.d.menu();
        let n = r.d.items().iter().position(|x| *x == what).unwrap();
        let l = Dock::line(r.d.panel().unwrap(), n);
        r.d.set_pointer(Some((l.x + 5.0, l.y + 5.0)), r.t);
        r.ms(50);
        r.d.press();
        r.d.release()
    }

    #[test]
    fn pins_stay_and_start() {
        let mut r = Run::new(three());
        r.d.set_pins(vec![program("x"), program("a")]);
        r.ms(600);
        assert_eq!((keys(&r), r.d.pins()), (vec!["x", "a", "c", "b"], vec!["x".to_string(), "a".to_string()]));
        // one that doesn't run is started, and hops until it is there
        let (x, y) = r.point(0);
        assert_eq!(r.d.click(x, y), Some(Act::Open("x".into())));
        r.ms(200);
        assert!(r.d.entries[0].lift > 2.0);
        let mut more = three();
        more.windows.push(win(9, "x", false));
        more.programs.push(program("x"));
        r.d.set(more);
        r.ms(600);
        assert_eq!((r.d.entries[0].lift, r.d.entries[0].windows), (0.0, 1));
        // nothing comes of it: it gives up
        r.d.set(three());
        r.ms(300);
        assert_eq!(r.d.click(x, y), Some(Act::Open("x".into())));
        assert!(r.ms(7000).wake.is_none(), "it sleeps again");
        // its program ends, and it stays; the others go
        r.d.set(State::default());
        r.ms(600);
        assert_eq!(keys(&r), ["x", "a"]);
    }

    #[test]
    fn the_menu_of_an_icon() {
        let mut r = Run::new(three()); // c (two windows), b, a
        r.point(0);
        r.d.menu();
        assert_eq!(r.d.items(), [Item::Again, Item::Pin, Item::Close, Item::Settings]);
        r.d.menu();
        assert_eq!(r.d.panel, Panel::None, "once more puts it away");
        assert_eq!(choose(&mut r, 0, Item::Pin), Some(Act::Pins));
        assert_eq!(r.d.pins(), ["c"]);
        assert_eq!(choose(&mut r, 0, Item::Close), Some(Act::Close(vec![Do::Close(3), Do::Close(4)])));
        assert_eq!(choose(&mut r, 1, Item::Settings), Some(Act::Settings));
        // closed, but pinned; without the pin it goes
        r.d.set(state(vec![win(2, "b", false)], None));
        r.ms(600);
        assert_eq!(keys(&r), ["c", "b"]);
        r.point(0);
        r.d.menu();
        assert_eq!(r.d.items(), [Item::Open, Item::Unpin, Item::Settings]);
        r.d.menu();
        assert_eq!(choose(&mut r, 0, Item::Unpin), Some(Act::Pins));
        r.ms(600);
        assert_eq!((keys(&r), r.d.pins().len()), (vec!["b"], 0));
    }

    #[test]
    fn icons_can_be_moved() {
        let mut r = Run::new(three());
        r.d.set_folder(true);
        r.d.set_pins(vec![program("a"), program("b")]);
        r.ms(600);
        assert_eq!(keys(&r), ["a", "b", "c", FOLDER]);
        let step = |r: &mut Run, from: usize, to: usize| {
            let (x, y) = r.point(from);
            r.d.press();
            let far = (to as f32 - from as f32) * (ICON + GAP);
            for i in 1..=20 {
                r.d.set_pointer(Some((x + far * i as f32 / 20.0, y)), r.t);
                r.ms(20);
            }
            r.d.release()
        };
        assert_eq!(step(&mut r, 0, 1), Some(Act::Pins));
        assert_eq!((keys(&r), r.d.pins()), (vec!["b", "a", "c", FOLDER], vec!["b".to_string(), "a".to_string()]));
        // one that is not pinned: nothing to remember; and nothing goes behind the folder
        assert_eq!(step(&mut r, 2, 0), None);
        assert_eq!(keys(&r), ["c", "b", "a", FOLDER]);
        step(&mut r, 0, 3);
        assert_eq!(keys(&r), ["b", "a", "c", FOLDER]);
        // a little shaking is still a click
        let (x, y) = r.point(0);
        r.d.press();
        r.d.set_pointer(Some((x + 4.0, y)), r.t);
        assert_eq!(r.d.release(), window(Do::Show(2)));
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
        let c = Dock::cell(r.d.panel().unwrap(), 5);
        r.d.set_pointer(Some((c.x + 5.0, c.y + 5.0)), r.t);
        assert!(r.d.pointer.is_some());
        r.d.press();
        assert_eq!(r.d.release(), Some(Act::Open("k5".into())));
        assert!(r.d.panel == Panel::None && r.d.window_size().1 == low);
        // it closes when the pointer has been away, and by its icon
        r.point(3);
        let at = r.d.pointer.unwrap();
        r.d.click(at.0, at.1);
        r.d.set_pointer(None, r.t);
        assert!(r.ms(1000).wake.is_some() && r.d.panel == Panel::Folder);
        r.ms(1000);
        assert_eq!(r.d.panel, Panel::None);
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
            r.d.set_panel(Panel::Folder);
            r.point(2);
            let (f, (w, h)) = (r.d.panel().unwrap(), r.d.window_size());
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
            for (what, i) in [("rest", None), ("grown", Some(1)), ("folder", Some(last)), ("menu", Some(1))] {
                if let Some(i) = i {
                    r.point(i);
                }
                if what == "menu" {
                    r.d.set_panel(Panel::None);
                    r.point(1);
                    r.d.menu();
                    let l = Dock::line(r.d.panel().unwrap(), 1);
                    r.d.set_pointer(Some((l.x + 9.0, l.y + 9.0)), r.t);
                    r.ms(300);
                }
                if what == "folder" {
                    r.d.set_panel(Panel::Folder);
                    r.ms(100);
                    let c = Dock::cell(r.d.panel().unwrap(), 1);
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
