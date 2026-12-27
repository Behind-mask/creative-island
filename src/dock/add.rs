//! The gallery: all widgets as they will look, and the programs on this computer. A click puts one
//! into the Dock or on the desktop; or one takes it with the pointer and lets it go where it is to be.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use tiny_skia::Pixmap;

use super::layout::under;
use super::{modules, same, Act, Dock, Entry, Glide, Panel, BELOW, DRAG, HEIGHT, UNDER};
use crate::draw::{Align, Icon, Painter};
use crate::i18n::t;
use crate::shell::Program;
use crate::ui::{theme::{self, Theme}, Is, Rect};
use crate::widgets::menu::mark;
use crate::widgets::{self, Kind};

/// A small widget's picture (points): a medium one is as wide as two of them with the gap.
const ONE: f32 = 96.0;
const GAP: f32 = 14.0;
const COLUMNS: usize = 5;
const PAD: f32 = 18.0;
/// From one row to the next: a picture and its name.
const ROW: f32 = ONE + 32.0;
/// Above the first row, for what reaches beyond a picture.
const TOP: f32 = 9.0;
/// The line with the tabs.
const HEAD: f32 = 48.0;
const WIDE: f32 = COLUMNS as f32 * ONE + (COLUMNS - 1) as f32 * GAP;
/// The programs: so many side by side, and how high one is.
const ACROSS: usize = 6;
const CELL: f32 = 78.0;
/// The buttons on a picture.
const KEYS: f32 = 28.0;
/// How fast it scrolls to its place, and how far a notch of the wheel goes.
const SCROLLS: f32 = 22.0;
const NOTCH: f32 = 72.0;
/// So far around the Dock counts as over it, for something that is carried.
const NEAR: f32 = 26.0;
/// It was opened from elsewhere: so long it waits for the pointer.
const WAITS: Duration = Duration::from_secs(6);

/// In this order. (A widget may be made for the Dock, for the desktop, or for both.)
const ALL: &[&str] = &[
    "clock", "music", "weather", "system", "battery", "date", "agenda", "month", "tasks", "water", "world", "prayer", "sun", "notes", "photos", "shortcuts", "currency", "picker", "memo", "repeat",
    "wallpaper", "pomodoro", "mic",
];

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Tab {
    #[default]
    Widgets,
    Apps,
}

const TABS: [(Tab, &str); 2] = [(Tab::Widgets, "widgets"), (Tab::Apps, "dock.apps")];

/// A widget there is: for the Dock, for the desktop, or both.
#[derive(Clone, Copy)]
pub struct Offer {
    pub key: &'static str,
    pub module: Option<&'static modules::Module>,
    pub kind: Option<&'static Kind>,
}

impl Offer {
    fn all() -> impl Iterator<Item = Offer> {
        ALL.iter().map(|key| Offer { key, module: modules::named(key), kind: widgets::kind(key) })
    }

    fn name(&self) -> &'static str {
        match (self.kind, self.module) {
            (Some(k), _) => t(k.title),
            (None, Some(m)) => m.name(),
            (None, None) => "",
        }
    }

    /// Its size in the Dock, or else on the desktop (points).
    fn size(&self, dock: bool) -> (f32, f32) {
        match (self.kind, self.module) {
            (_, Some(m)) if dock || self.kind.is_none() => (m.wide(true), modules::tile::HIGH),
            (Some(k), _) => (k.sizes[0].points().0 as f32, k.sizes[0].points().1 as f32),
            _ => (ONE, ONE),
        }
    }

    /// How many columns its picture has.
    fn columns(&self) -> usize {
        let (w, h) = self.size(false);
        if w > 1.3 * h { 2 } else { 1 }
    }

    /// How much smaller than it is it's shown.
    pub fn zoom(&self, dock: bool) -> f32 {
        let (w, h) = self.size(dock);
        let room = if self.columns() == 2 { 2.0 * ONE + GAP } else { ONE };
        // (what is for the desktop: all in the same scale, but those that would be too high)
        (room / w).min(ONE / h).min(if dock || self.kind.is_none() { 1.0 } else { 0.6 })
    }

    /// Where it goes with a click on its picture.
    fn first(&self) -> Way {
        if self.module.is_some() { Way::Dock } else { Way::Desktop }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Way {
    Dock,
    Desktop,
}

/// What can be clicked.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Part {
    Tab(usize),
    /// A widget or program by its place in the list, or one of a widget's buttons.
    One(usize),
    Button(usize, Way),
}

/// Where something is that is carried.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Over {
    /// Still on the gallery: letting go does nothing.
    Gallery,
    Dock,
    Elsewhere,
}

/// Taken from the gallery, and held.
#[derive(Clone)]
pub struct Carried {
    /// As an entry of the Dock.
    program: Option<Program>,
    /// As a widget on the desktop.
    pub kind: Option<&'static str>,
    pub over: Over,
    /// How it looks, `wide` points; and where the pointer holds that.
    pub picture: Option<Arc<Pixmap>>,
    pub size: (f32, f32),
    pub grip: (f32, f32),
    /// What was pinned before, and how all stood.
    before: Vec<String>,
    order: Vec<String>,
}

/// What the gallery shows.
#[derive(Default)]
pub struct Add {
    tab: Tab,
    /// How far it is scrolled, and where to.
    at: Glide,
    to: f32,
    /// The programs on this computer; None: not known yet.
    apps: Option<Vec<Program>>,
    /// The widgets' pictures by key, for the desktop and for the Dock.
    shots: HashMap<(&'static str, bool), Arc<Pixmap>>,
    /// Where the button went down.
    from: Option<(f32, f32)>,
    carried: Option<Carried>,
}

/// Row and first column of each, without gaps where another one fits.
fn places(columns: &[usize]) -> Vec<(usize, usize)> {
    let mut all = vec![None; columns.len()];
    let mut row = 0;
    while all.iter().any(Option::is_none) {
        let mut at = 0;
        for (i, n) in columns.iter().enumerate() {
            if all[i].is_none() && at + n <= COLUMNS {
                all[i] = Some((row, at));
                at += n;
            }
        }
        row += 1;
    }
    all.into_iter().flatten().collect()
}

impl Dock {
    /// The programs on this computer: their names first, and then with more and more icons.
    pub fn set_apps(&mut self, all: Vec<Program>) {
        if self.panel == Panel::Add {
            self.add.apps = Some(all);
            self.dirty = true;
        }
    }

    pub(super) fn close_add(&mut self) {
        // (all of that takes a few megabytes)
        self.add = Add { tab: self.add.tab, carried: self.add.carried.take(), ..Add::default() };
    }

    pub(super) fn open_add(&mut self) -> Option<Act> {
        self.set_panel(Panel::Add);
        (self.add.tab == Tab::Apps).then_some(Act::Apps)
    }

    /// Open the gallery, from somewhere else.
    pub fn show_gallery(&mut self, now: Instant) {
        self.add.tab = Tab::Widgets;
        self.open_add();
        self.left = Some(now + WAITS);
    }

    /// The pictures that are to be seen now: of what, and whether for the Dock.
    pub fn shots(&self) -> Vec<(Offer, bool)> {
        if self.panel != Panel::Add || self.add.tab != Tab::Widgets {
            return Vec::new();
        }
        let dock = |o: &Offer| o.kind.is_none();
        let mut all: Vec<_> = Offer::all().map(|o| (o, dock(&o))).collect();
        // (the other look of the one whose button the pointer is on: ready before that)
        if let Some(Part::One(i) | Part::Button(i, _)) = self.over() {
            all.extend(all.get(i).copied().filter(|(o, d)| !d && o.module.is_some()).map(|(o, _)| (o, true)));
        }
        all
    }

    pub fn set_shot(&mut self, key: &'static str, dock: bool, p: Pixmap) {
        self.add.shots.insert((key, dock), Arc::new(p));
        self.dirty = true;
    }

    pub fn carried(&self) -> Option<&Carried> {
        self.add.carried.as_ref()
    }

    fn view(&self) -> f32 {
        let room = self.room.1 - 60.0 - HEAD - if self.edge.stands() { 0.0 } else { UNDER * self.zoom };
        // (a little of the next row shows that there is more)
        [3.2f32, 2.2, 1.2].into_iter().map(|n| n * ROW).find(|h| *h <= room).unwrap_or(1.2 * ROW)
    }

    pub(super) fn add_size(&self) -> (f32, f32) {
        (WIDE + 2.0 * PAD, HEAD + self.view() + 8.0)
    }

    /// How high all of it is.
    fn long(&self) -> f32 {
        match self.add.tab {
            Tab::Widgets => {
                let all: Vec<usize> = Offer::all().map(|o| o.columns()).collect();
                (places(&all).iter().map(|p| p.0).max().unwrap_or(0) + 1) as f32 * ROW + TOP
            }
            Tab::Apps => self.add.apps.as_ref().map_or(0, Vec::len).div_ceil(ACROSS) as f32 * CELL + TOP,
        }
    }

    /// Where each is on the panel at `r`, as it is scrolled now.
    fn frames(&self, r: Rect) -> Vec<Rect> {
        let (x, y) = (r.x + PAD, r.y + HEAD + TOP - self.add.at.at);
        match self.add.tab {
            Tab::Widgets => {
                let all: Vec<usize> = Offer::all().map(|o| o.columns()).collect();
                places(&all).into_iter().zip(&all).map(|((row, at), n)| {
                    Rect::new(x + at as f32 * (ONE + GAP), y + row as f32 * ROW, *n as f32 * (ONE + GAP) - GAP, ROW - 6.0)
                }).collect()
            }
            Tab::Apps => {
                let w = WIDE / ACROSS as f32;
                (0..self.add.apps.as_ref().map_or(0, Vec::len)).map(|i| Rect::new(x + (i % ACROSS) as f32 * w, y + (i / ACROSS) as f32 * CELL, w, CELL)).collect()
            }
        }
    }

    fn tab_at(r: Rect, i: usize) -> Rect {
        Rect::new(r.x + PAD + 116.0 * i as f32, r.y + 12.0, 110.0, 28.0)
    }

    /// A widget's buttons, on the lower part of its picture.
    fn button_of(cell: Rect, o: &Offer, way: Way) -> Option<Rect> {
        let both = o.module.is_some() && o.kind.is_some();
        let there = match way {
            Way::Dock => o.module.is_some(),
            Way::Desktop => o.kind.is_some(),
        };
        let (w, y) = (cell.w - 12.0, cell.y + ONE - KEYS - 6.0);
        there.then(|| match (both, way) {
            (false, _) => Rect::new(cell.x + 6.0, y, w, KEYS),
            (true, Way::Dock) => Rect::new(cell.x + 6.0, y, w / 2.0 - 2.0, KEYS),
            (true, Way::Desktop) => Rect::new(cell.x + 8.0 + w / 2.0, y, w / 2.0 - 2.0, KEYS),
        })
    }

    fn part(&self, r: Rect, x: f32, y: f32) -> Option<Part> {
        if let Some(i) = (0..TABS.len()).find(|i| Dock::tab_at(r, *i).contains(x, y)) {
            return Some(Part::Tab(i));
        }
        if !Rect::new(r.x, r.y + HEAD, r.w, self.view()).contains(x, y) {
            return None;
        }
        let i = self.frames(r).iter().position(|c| c.contains(x, y))?;
        if self.add.tab == Tab::Widgets {
            let (c, o) = (self.frames(r)[i], Offer::all().nth(i)?);
            if let Some(w) = [Way::Dock, Way::Desktop].into_iter().find(|w| Dock::button_of(c, &o, *w).is_some_and(|b| b.contains(x, y))) {
                return Some(Part::Button(i, w));
            }
        }
        Some(Part::One(i))
    }

    pub(super) fn over(&self) -> Option<Part> {
        if self.panel != Panel::Add {
            return None;
        }
        if let Some(n) = self.part_in_use().filter(|_| self.add.carried.is_none()) {
            return Some(Dock::part_of(n));
        }
        let (x, y) = self.pointer.filter(|_| self.add.carried.is_none())?;
        let (x, y) = self.hand((x, y));
        self.part(self.panel()?, x, y)
    }

    /// As a number: what else can be open above the Dock counts its parts, too.
    pub(super) fn add_part_at(&self, r: Rect, x: f32, y: f32) -> Option<usize> {
        self.part(r, x, y).map(|p| match p {
            Part::Tab(i) => i,
            Part::One(i) => 10 + 3 * i,
            Part::Button(i, Way::Dock) => 11 + 3 * i,
            Part::Button(i, Way::Desktop) => 12 + 3 * i,
        })
    }

    /// What can be pressed, for the keyboard and screen readers: its number, place, what it belongs
    /// to, name and kind.
    pub(super) fn add_controls(&self, r: Rect) -> Vec<(usize, Rect, String, String, Is)> {
        let mut all: Vec<_> = TABS.iter().enumerate().map(|(i, (tab, name))| (i, Dock::tab_at(r, i), String::new(), t(name).to_string(), Is::Tab(*tab == self.add.tab))).collect();
        let pinned = |key: &str| self.entries.iter().any(|e| e.pinned && e.has(key));
        let cells = self.frames(r);
        match self.add.tab {
            Tab::Widgets => for (i, (o, c)) in Offer::all().zip(cells).enumerate() {
                for (n, way) in [(11, Way::Dock), (12, Way::Desktop)] {
                    let Some(b) = Dock::button_of(c, &o, way) else { continue };
                    let name = match way {
                        Way::Dock if o.module.is_some_and(|m| pinned(&m.pin())) => "dock.unpin",
                        Way::Dock => "add.to_dock",
                        Way::Desktop => "add.to_desktop",
                    };
                    all.push((n + 3 * i, b, o.name().into(), t(name).into(), Is::Button));
                }
            },
            // (one that is ticked is in the Dock)
            Tab::Apps => all.extend(self.add.apps.iter().flatten().zip(cells).enumerate().map(|(i, (p, c))| (10 + 3 * i, c, t("add.to_dock").to_string(), p.name.clone(), Is::Check(pinned(&p.key))))),
        }
        all
    }

    /// Why there is nothing in it.
    pub(super) fn nothing_to_add(&self) -> &'static str {
        if self.add.tab == Tab::Apps && self.add.apps.as_ref().is_some_and(Vec::is_empty) { t("dock.no_apps") } else { "" }
    }

    /// The part of the panel that scrolls.
    pub(super) fn gallery_view(&self) -> Option<Rect> {
        let r = self.panel().filter(|_| self.panel == Panel::Add)?;
        Some(Rect::new(r.x + 1.0, r.y + HEAD, r.w - 2.0, self.view()))
    }

    /// Scroll so that all of this part is to be seen.
    pub(super) fn scroll_to(&mut self, part: usize) {
        let (Part::One(i) | Part::Button(i, _)) = Dock::part_of(part) else { return };
        let Some(c) = self.panel().and_then(|r| Some(Rect { y: self.frames(r).get(i)?.y - r.y - HEAD + self.add.at.at, ..self.frames(r)[i] })) else { return };
        self.add.to = self.add.to.clamp((c.y + c.h - self.view()).max(0.0).min(c.y), (c.y - TOP).max(0.0));
        self.dirty = true;
    }

    pub(super) fn part_of(n: usize) -> Part {
        match n.checked_sub(10) {
            None => Part::Tab(n),
            Some(i) => match i % 3 {
                0 => Part::One(i / 3),
                1 => Part::Button(i / 3, Way::Dock),
                _ => Part::Button(i / 3, Way::Desktop),
            },
        }
    }

    fn key_of(&self, i: usize) -> Option<String> {
        match self.add.tab {
            Tab::Widgets => Some(Offer::all().nth(i)?.key.into()),
            Tab::Apps => Some(self.add.apps.as_ref()?.get(i)?.key.clone()),
        }
    }

    /// Something to tell a part from the others, also when the list changes.
    pub(super) fn add_key(&self, part: usize) -> Option<String> {
        Some(match Dock::part_of(part) {
            Part::Tab(i) => format!("add: tab {i}"),
            Part::One(i) => format!("add: {:?} {}", self.add.tab, self.key_of(i)?),
            Part::Button(i, w) => format!("add: {w:?} {}", self.key_of(i)?),
        })
    }

    /// One step towards where it is scrolled. True: it moves.
    pub(super) fn scroll(&mut self, dt: f32) -> bool {
        if self.panel != Panel::Add {
            return false;
        }
        self.add.to = self.add.to.clamp(0.0, (self.long() - self.view()).max(0.0));
        if self.still {
            let moves = self.add.at.at != self.add.to;
            self.add.at = Glide { at: self.add.to, speed: 0.0 };
            return moves;
        }
        self.add.at.step(self.add.to, SCROLLS, 0.3, dt)
    }

    /// The wheel turned by so many notches, down is positive. False: nothing here scrolls.
    pub fn wheel(&mut self, by: f32) -> bool {
        if self.panel != Panel::Add || self.pointer.is_none() {
            return false;
        }
        self.add.to = (self.add.to + by * NOTCH).clamp(0.0, (self.long() - self.view()).max(0.0));
        self.dirty = true;
        true
    }

    /// A part was clicked. The gallery stays open: one may want to add more.
    pub(super) fn add_click(&mut self, part: usize) -> Option<Act> {
        let (i, way) = match Dock::part_of(part) {
            Part::Tab(i) => {
                let tab = TABS.get(i)?.0;
                (self.add.tab, self.add.at, self.add.to, self.dirty) = (tab, Glide::default(), 0.0, true);
                return (tab == Tab::Apps && self.add.apps.is_none()).then_some(Act::Apps);
            }
            Part::One(i) => (i, None),
            Part::Button(i, w) => (i, Some(w)),
        };
        if self.add.tab == Tab::Apps {
            let p = self.add.apps.as_ref()?.get(i)?.clone();
            return self.add_or_remove(p);
        }
        let o = Offer::all().nth(i)?;
        match way.unwrap_or(o.first()) {
            Way::Dock => self.add_or_remove(modules::program(&o.module?.pin())?),
            Way::Desktop => Some(Act::Widget(o.kind?.key)),
        }
    }

    fn add_or_remove(&mut self, p: Program) -> Option<Act> {
        if let Some(group) = self.entries.iter().find(|e| e.is_group() && e.has(&p.key)).map(|e| e.program.key.clone()) {
            // (out of its group first, then away)
            let key = self.entry(&group)?.members.iter().find(|m| same(&m.key, &p.key))?.key.clone();
            self.take_out(&group, &key)?;
        }
        if let Some(e) = self.entries.iter_mut().find(|e| e.has(&p.key)) {
            e.pinned = !e.pinned;
            e.going = !e.pinned && e.windows == 0;
        } else {
            let mut new = Entry::new(p, 0, false);
            new.pinned = true;
            let at = self.entries.iter().rposition(|e| e.pinned).map_or(0, |i| i + 1);
            self.entries.insert(at, new);
        }
        self.dirty = true;
        Some(Act::Pins)
    }

    // -- carried from here --------------------------------------------------

    /// The button went down here.
    pub(super) fn take_hold(&mut self) {
        self.add.from = self.pointer;
    }

    /// What is held down in the gallery is taken along, once the pointer has moved a little.
    pub(super) fn begin_carry(&mut self, at: Option<(f32, f32)>) -> Option<()> {
        let ((x, y), (fx, fy)) = (at?, self.add.from.filter(|_| self.panel == Panel::Add && !self.finger)?);
        let held = self.pressed.as_ref()?.0.clone();
        if (x - fx).hypot(y - fy) * self.zoom < DRAG {
            return None;
        }
        let (r, from) = (self.panel()?, self.hand((fx, fy)));
        let Some(Part::One(i) | Part::Button(i, _)) = self.part(r, from.0, from.1) else { return None };
        // (still the one that was pressed)
        let same_one = |n: usize| self.add_key(10 + 3 * i + n).as_ref() == Some(&held);
        if !(0..3).any(same_one) {
            return None;
        }
        let c = self.frames(r)[i];
        let (program, kind, picture, size, corner) = match self.add.tab {
            Tab::Apps => {
                let p = self.add.apps.as_ref()?.get(i)?.clone();
                let art = self.icon_of(&p).map(|a| Arc::new(a.large().clone()));
                (Some(p), None, art, (44.0, 44.0), (c.x + (c.w - 44.0) / 2.0, c.y + 6.0))
            }
            Tab::Widgets => {
                let o = Offer::all().nth(i)?;
                let dock = o.kind.is_none();
                let ((w, h), k) = (o.size(dock), o.zoom(dock));
                let (w, h) = (w * k, h * k);
                let program = o.module.and_then(|m| modules::program(&m.pin()));
                (program, o.kind.map(|k| k.key), self.add.shots.get(&(o.key, dock)).cloned(), (w, h), (c.x + (c.w - w) / 2.0, c.y + (ONE - h) / 2.0))
            }
        };
        let grip = ((from.0 - corner.0).clamp(0.0, size.0), (from.1 - corner.1).clamp(0.0, size.1));
        self.add.carried = Some(Carried { program, kind, over: Over::Gallery, picture, size, grip, before: self.pins(), order: self.entries.iter().map(|e| e.program.key.clone()).collect() });
        (self.pressed, self.pointer, self.add.from, self.dirty) = (None, None, None, true);
        Some(())
    }

    /// It is there now (on the window, its own points).
    pub fn carry_to(&mut self, at: (f32, f32), now: Instant) {
        let Some(c) = self.add.carried.clone() else { return };
        let (x, y) = self.edge.back(at, self.high());
        if self.panel == Panel::Add {
            if self.panel_place().is_some_and(|p| p.contains(x, y)) {
                return;
            }
            // (it makes way for where one is going; the window changes with that)
            self.set_panel(Panel::None);
            self.set_over(Over::Elsewhere);
            return;
        }
        let end = self.shape().is_some_and(|s| Rect::new(s.x - NEAR, s.y - NEAR, s.w + 2.0 * NEAR, s.h + 2.0 * NEAR).contains(x, y));
        // (a member of a group stays there)
        let program = c.program.clone().filter(|p| end && !self.entries.iter().any(|e| e.is_group() && e.has(&p.key)));
        let Some(p) = program else {
            self.put_back(&c);
            return self.set_over(Over::Elsewhere);
        };
        self.along = x - self.size().0 / 2.0;
        (self.pointer, self.above) = (Some((x, y.max(self.high() - BELOW - HEIGHT))), false);
        if c.over != Over::Dock {
            let key = match self.entries.iter_mut().find(|e| e.has(&p.key)) {
                Some(e) => {
                    (e.pinned, e.going) = (true, false);
                    e.program.key.clone()
                }
                None => {
                    let last = self.entries.iter().position(Entry::is_fixed).unwrap_or(self.entries.len());
                    let (i, part) = under(&self.cells(), self.along);
                    let key = p.key.clone();
                    let mut new = Entry::new(p, 0, false);
                    new.pinned = true;
                    self.entries.insert((i + (part > 0.5) as usize).min(last), new);
                    key
                }
            };
            (self.pressed, self.dragged) = (Some((key, self.along)), Some(c.before));
            self.set_over(Over::Dock);
        }
        self.dirty = true;
        self.drag(now);
    }

    fn set_over(&mut self, over: Over) {
        if let Some(c) = &mut self.add.carried {
            self.dirty |= c.over != over;
            c.over = over;
        }
    }

    /// It is not over the Dock (any more).
    fn put_back(&mut self, c: &Carried) {
        if self.dragged.take().is_some() {
            for e in &mut self.entries {
                e.pinned = c.before.contains(&e.program.key);
                e.going = !e.pinned && !e.is_fixed() && e.windows == 0;
            }
            (self.pressed, self.onto, self.joins, self.dirty) = (None, None, false, true);
            // (what is new meanwhile comes after the others, but the bin stays at the end)
            let place = |e: &Entry| (e.is_fixed(), c.order.iter().position(|k| *k == e.program.key).unwrap_or(usize::MAX));
            self.rearrange(|all| all.sort_by_key(place));
        }
        self.pointer = None;
    }

    /// It was let go.
    pub(super) fn end_carry(&mut self) -> Option<Act> {
        let c = self.add.carried.take()?;
        self.dirty = true;
        match c.over {
            Over::Gallery => None,
            // (from here on it is an icon that was moved)
            Over::Dock => self.release(),
            Over::Elsewhere => Some(Act::Drop),
        }
    }

    /// Nobody holds it any more, and it goes nowhere.
    pub fn let_carried_go(&mut self) {
        if let Some(c) = self.add.carried.take() {
            self.put_back(&c);
            self.dirty = true;
        }
    }

    // -- how it looks -------------------------------------------------------

    pub(super) fn draw_add(&self, p: &mut Painter, th: &Theme, r: Rect) -> Rect {
        theme::plate(p, th, (r.x, r.y, r.w, r.h), 22.0, None);
        let over = self.over();
        for (i, (tab, name)) in TABS.into_iter().enumerate() {
            let (b, on) = (Dock::tab_at(r, i), tab == self.add.tab);
            let mut c = if on || over == Some(Part::Tab(i)) { th.text } else { th.dim };
            if on {
                c = mark(p, th, b, 14.0).0;
            }
            line(p, t(name), b.x + b.w / 2.0, b.y + 14.0, 10.0, true, c, b.w - 14.0, Align::Center);
        }
        let left = r.x + PAD + 116.0 * TABS.len() as f32 + 6.0;
        line(p, t("add.drag"), r.x + r.w - PAD - 2.0, r.y + 26.0, 8.5, false, th.dim, r.x + r.w - PAD - left, Align::Right);
        let (top, high) = (r.y + HEAD, self.view());
        p.push_clip(r.x + 1.0, top, r.w - 2.0, high, 0.0);
        let cells = self.frames(r);
        let seen = |c: &Rect| c.y < top + high && c.y + c.h > top;
        match self.add.tab {
            Tab::Widgets => {
                for (i, (o, c)) in Offer::all().zip(&cells).enumerate().filter(|(_, (_, c))| seen(c)) {
                    let on = o.module.is_some_and(|m| self.entries.iter().any(|e| e.pinned && e.has(&m.pin())));
                    self.draw_offer(p, th, &o, *c, i, over, on);
                }
            }
            Tab::Apps => {
                let all = self.add.apps.as_deref().unwrap_or_default();
                if all.is_empty() {
                    let text = if self.add.apps.is_some() { t("dock.no_apps") } else { "…" };
                    p.text(text, r.x + r.w / 2.0, top + high / 2.0, 10.0, false, th.dim, 1.0, Some(r.w - 40.0), Align::Center);
                }
                for (i, (one, c)) in all.iter().zip(&cells).enumerate().filter(|(_, (_, c))| seen(c)) {
                    let on = self.entries.iter().any(|e| e.pinned && e.has(&one.key));
                    self.draw_app(p, th, one, *c, over == Some(Part::One(i)), on);
                }
            }
        }
        p.pop_clip();
        let long = self.long();
        if long > high {
            let (h, y) = (high * high / long, self.add.at.at / long * high);
            p.round_rect(r.x + r.w - 8.0, top + y, 3.5, h, 1.75, th.text, 0.25);
        }
        Rect::new(r.x - 5.0, r.y - 5.0, r.w + 10.0, r.h + 10.0)
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_offer(&self, p: &mut Painter, th: &Theme, o: &Offer, c: Rect, i: usize, over: Option<Part>, on: bool) {
        let here = matches!(over, Some(Part::One(n) | Part::Button(n, _)) if n == i);
        let own = o.kind.is_none();
        // (on the button for the Dock it looks as it does there)
        let dock = own || over == Some(Part::Button(i, Way::Dock)) && self.add.shots.contains_key(&(o.key, true));
        let ((w, h), k) = (o.size(dock), o.zoom(dock));
        let (w, h) = (w * k, h * k);
        // (above the buttons)
        let y = if dock && here { c.y + (ONE - KEYS - 6.0 - h).max(0.0) / 2.0 } else { c.y + (ONE - h) / 2.0 };
        let x = c.x + (c.w - w) / 2.0;
        match self.add.shots.get(&(o.key, dock)) {
            Some(s) => {
                let whole = |v: f32| (v * p.scale).round() / p.scale;
                p.picture(s, whole(x), whole(y), s.width() as f32 / p.scale, s.height() as f32 / p.scale, 0.0, 1.0);
            }
            None => p.round_rect(x, y, w, h, 14.0, th.control, 0.35),
        }
        if here {
            p.frame(c.x - 3.0, c.y - 3.0, c.w + 6.0, ONE + 6.0, 17.0, 1.5, th.text, 0.35);
            for way in [Way::Dock, Way::Desktop] {
                let Some(b) = Dock::button_of(c, o, way) else { continue };
                let lit = over == Some(Part::Button(i, way));
                let (back, fg) = if lit { chosen(th) } else { (th.control, th.text) };
                p.round_rect(b.x, b.y, b.w, b.h, 9.0, back, 0.96);
                let (mx, my) = (b.x + b.w / 2.0, b.y + b.h / 2.0);
                match way {
                    Way::Dock if on => p.icon(Icon::Check, mx - 7.0, my - 7.0, 14.0, fg, 1.0),
                    Way::Dock => {
                        p.frame(mx - 11.0, my - 5.0, 22.0, 10.0, 3.5, 1.5, fg, 1.0);
                        (0..3).for_each(|n| p.circle(mx - 5.5 + 5.5 * n as f32, my, 1.6, fg, 1.0));
                    }
                    Way::Desktop => p.icon(Icon::Computer, mx - 8.0, my - 8.0, 16.0, fg, 1.0),
                }
            }
        }
        if on && !here {
            tick(p, th, x + w - 4.0, y + 4.0);
        }
        let name = match over {
            Some(Part::Button(n, Way::Dock)) if n == i => t(if on { "dock.unpin" } else { "add.to_dock" }),
            Some(Part::Button(n, Way::Desktop)) if n == i => t("add.to_desktop"),
            _ => o.name(),
        };
        line(p, name, c.x + c.w / 2.0, c.y + ONE + 13.0, 9.0, false, if here { th.text } else { th.dim }, c.w + GAP - 4.0, Align::Center);
    }

    fn draw_app(&self, p: &mut Painter, th: &Theme, one: &Program, c: Rect, here: bool, on: bool) {
        let text = if here { mark(p, th, Rect::new(c.x + 2.0, c.y, c.w - 4.0, c.h - 2.0), 12.0).0 } else { th.text };
        let (x, y) = (c.x + (c.w - 44.0) / 2.0, c.y + 6.0);
        match self.icon_of(one) {
            Some(art) => p.sticker(art.at(44.0 * p.scale), x, y, 44.0, 1.0),
            // (its icon is on its way)
            None => p.round_rect(x, y, 44.0, 44.0, 11.0, th.control, 0.5),
        }
        if on {
            tick(p, th, x + 42.0, y + 3.0);
        }
        let wide = c.w - 8.0;
        let size = (8.5 * (wide - 1.0) / p.text_width(&one.name, 8.5, false).max(1.0)).clamp(7.5, 8.5);
        p.text(&one.name, c.x + c.w / 2.0, c.y + 54.0, size, false, text, 1.0, Some(wide), Align::Center);
    }
}

/// A small sign of what is chosen, and what is on it.
fn chosen(th: &Theme) -> (crate::draw::Rgb, crate::draw::Rgb) {
    th.blocks.map_or((th.accents.control, th.on_accent), |b| (b.control.fill, b.control.text))
}

fn tick(p: &mut Painter, th: &Theme, x: f32, y: f32) {
    let (back, sign) = chosen(th);
    p.circle(x, y, 8.0, back, 1.0);
    p.icon(Icon::Check, x - 5.0, y - 5.0, 10.0, sign, 1.0);
}

/// One line of our own, around `cy`: smaller where it would not fit.
#[allow(clippy::too_many_arguments)]
fn line(p: &mut Painter, s: &str, x: f32, cy: f32, size: f32, bold: bool, c: crate::draw::Rgb, w: f32, align: Align) {
    let size = (size * (w - 1.0) / p.text_width(s, size, bold).max(1.0)).clamp(6.0, size);
    p.text(s, x, cy - crate::ui::widgets::line_height(size) / 2.0, size, bold, c, 1.0, Some(w), align);
}

#[cfg(test)]
pub mod tests {
    use super::*;

    #[test]
    fn everything_is_in_it_once() {
        let known = |k: &str| ALL.iter().filter(|a| **a == k).count() == 1;
        assert!(modules::ALL.iter().all(|m| known(m.key)) && widgets::KINDS.iter().all(|k| known(k.key)));
        for o in Offer::all() {
            assert!((o.module.is_some() || o.kind.is_some()) && !o.name().is_empty(), "{}", o.key);
            for dock in [false, true] {
                let ((w, h), k) = (o.size(dock), o.zoom(dock));
                assert!(h * k <= ONE + 0.1 && w * k <= o.columns() as f32 * (ONE + GAP) - GAP + 0.1 && k > 0.2, "{} {dock}", o.key);
            }
        }
    }

    #[test]
    fn nothing_overlaps_and_no_gap_stays() {
        let p = places(&[2, 2, 2, 1, 1, 2, 2]);
        assert_eq!(p, [(0, 0), (0, 2), (1, 0), (0, 4), (1, 2), (1, 3), (2, 0)].map(|(a, b)| (a, b)));
    }
}
