//! The first page: a row of widgets, the same as on the desktop. There are two such rows, Daily and Work, and
//! everyone chooses what is in them: the pen in the header lets one move, resize, add and take out.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use tiny_skia::Pixmap;

use super::{Action, Cx, Outcome, Page, PageId};
use crate::draw::{Align, Icon};
use crate::i18n::{t, tf};
use crate::ui::theme::Style;
use crate::ui::{spring, Rect, Ui};
use crate::widgets::{look, Kind, Size, Widget, KINDS};

/// There is room for so many small ones, a medium one is two.
const CELLS: usize = 5;
const ONE: f32 = 160.0;
const GAP: f32 = 16.0;
const ROUND: f32 = 22.0;
const TOP: f32 = 4.0;
/// Header and foot, and what is beside the page.
const HIGH: f32 = 245.0;
const SIDES: f32 = 88.0;
/// The notch is at least as wide as this many small ones: its header needs that.
const LEAST: usize = 4;
/// Below the row, while it is edited: a line of text, and small pictures of what can be added.
const HEAD: f32 = 36.0;
const LEAF: usize = 9;
const SHOT: f32 = 64.0;
const NAME: f32 = 25.0;
/// Something is moved, not only pressed.
const MOVES: f32 = 5.0;
/// The page stays open for so long after something was done with the tiles.
const WORKS: Duration = Duration::from_secs(120);
/// How stiff the springs are that tiles glide on.
const GOES: f32 = 20.0;
const FRAME: Duration = Duration::from_millis(16);

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Do {
    Edit(bool),
    /// As it was at first.
    Usual,
    Remove(&'static str),
    /// Others that can be added.
    Leaf(i32),
    /// This one is held, the pointer is here.
    Hold(&'static str, f32, f32),
    /// ... at its corner.
    Stretch(&'static str, f32, f32),
}

/// One in a row.
#[derive(Clone, Copy)]
pub struct Tile {
    kind: &'static Kind,
    size: Size,
}

impl PartialEq for Tile {
    fn eq(&self, o: &Tile) -> bool {
        (self.kind.key, self.size) == (o.kind.key, o.size)
    }
}

/// Only here: what was copied last is not for the desktop, where everyone sees it.
static CLIPS: Kind = Kind { key: "clips", title: "shelf.clipboard", sizes: &[Size::Medium, Size::Small], make: || Box::new(Clips) };

/// What can be on Home. (Notes and photos need a window of their own to write and to choose in, and the others
/// that are missing are too high.)
fn kinds() -> impl Iterator<Item = &'static Kind> {
    let fits = |k: &&Kind| !["notes", "photos", "shortcuts"].contains(&k.key) && k.sizes.iter().any(|s| cells(*s).is_some());
    KINDS.iter().filter(fits).chain([&CLIPS, &super::addon::RUNNING])
}

fn cells(s: Size) -> Option<usize> {
    match s {
        Size::Small => Some(1),
        Size::Medium => Some(2),
        _ => None,
    }
}

impl Tile {
    fn new(key: &str, size: Size) -> Option<Tile> {
        let kind = kinds().find(|k| k.key == key)?;
        let size = if kind.sizes.contains(&size) { size } else { Tile::first(kind) };
        Some(Tile { kind, size })
    }

    /// The smallest it can be.
    fn first(kind: &Kind) -> Size {
        if kind.sizes.contains(&Size::Small) { Size::Small } else { Size::Medium }
    }

    fn cells(&self) -> usize {
        cells(self.size).unwrap_or(1)
    }

    fn resizes(&self) -> bool {
        self.kind.sizes.contains(&Size::Small) && self.kind.sizes.contains(&Size::Medium)
    }
}

fn long(cells: usize) -> f32 {
    cells as f32 * (ONE + GAP) - GAP
}

fn taken(all: &[Tile]) -> usize {
    all.iter().map(Tile::cells).sum()
}

fn usual(work: bool) -> Vec<Tile> {
    use Size::{Medium, Small};
    let all: &[(&str, Size)] = if work {
        &[("music", Small), ("tasks", Medium), ("system", Medium)]
    } else {
        &[("music", Medium), ("month", Small), ("weather", Small), ("water", Small)]
    };
    all.iter().filter_map(|(k, s)| Tile::new(k, *s)).collect()
}

/// The two rows: daily, and work.
pub type Rows = [Vec<Tile>; 2];

/// From the settings; an empty list is the usual one. What it does not know belongs to a newer version.
pub fn read(daily: &[String], work: &[String]) -> Rows {
    let one = |saved: &[String], work: bool| {
        if saved.is_empty() {
            return usual(work);
        }
        let mut all: Vec<Tile> = Vec::new();
        for s in saved {
            let (key, size) = s.split_once(' ').unwrap_or((s, ""));
            let size = if size == "medium" { Size::Medium } else { Size::Small };
            if let Some(t) = Tile::new(key, size).filter(|t| all.iter().all(|o| o.kind.key != t.kind.key) && taken(&all) + t.cells() <= CELLS) {
                all.push(t);
            }
        }
        all
    };
    [one(daily, false), one(work, true)]
}

fn write(all: &[Tile]) -> Vec<String> {
    if all.is_empty() {
        return vec!["none".into()]; // (an empty list means the usual ones)
    }
    all.iter().map(|t| format!("{} {}", t.kind.key, if t.size == Size::Medium { "medium" } else { "small" })).collect()
}

/// What was copied last; a click copies it again.
struct Clips;

impl Widget for Clips {
    fn draw(&mut self, ui: &mut Ui<Action>, cx: &Cx, r: Rect, _: Size) {
        link(ui, cx, r, PageId::Shelf);
        if !cx.clips.on || cx.clips.items.is_empty() {
            return crate::widgets::nothing(ui, r, Icon::Clipboard, t(if cx.clips.on { "clip.none" } else { "clip.off" }));
        }
        let on = look::Part::plain(ui, r, ui.theme.accents.shelf);
        on.label(ui, t("shelf.clipboard"), 0.0);
        for (i, item) in cx.clips.items.iter().take(3).enumerate() {
            super::shelf::clip(ui, item, Rect::new(r.x + 9.0, r.y + 37.0 + 38.5 * i as f32, r.w - 18.0, 35.0), 1);
        }
    }

    fn looks(&self, cx: &Cx, _: Size) -> String {
        format!("{} {:?}", cx.clips.on, cx.clips.items.iter().take(3).map(|c| c.id).collect::<Vec<_>>())
    }
}

/// Clicking on the tile (but not on its buttons) opens its page.
fn link(ui: &mut Ui<Action>, cx: &Cx, r: Rect, to: PageId) {
    if cx.pages.contains(&to) {
        ui.click(r, to.title(), Action::GoTo(to));
    }
}

/// A tile as it is on the page.
struct Shown {
    tile: Tile,
    widget: Box<dyn Widget>,
    /// Its left end from the page's middle, and how fast that changes; and where it goes.
    x: (f32, f32),
    to: f32,
    /// What it looked like when it was drawn.
    looks: String,
}

struct Held {
    tile: Tile,
    from: (f32, f32),
    now: (f32, f32),
    /// Its left end from the page's middle.
    start: f32,
    moved: bool,
    /// Its corner is held.
    stretch: bool,
    /// It was not in the row.
    new: bool,
    before: Vec<Tile>,
}

#[derive(Default)]
pub struct Home {
    shown: Vec<Shown>,
    /// Which of the two rows that is.
    work: bool,
    pub edit: bool,
    held: Option<Held>,
    leaf: usize,
    touched: Option<Instant>,
    last: Option<Instant>,
    busy: bool,
    area: Option<Rect>,
    /// Small pictures of what can be added, for this theme and scale.
    shots: HashMap<&'static str, Pixmap>,
    made: Option<((Style, bool), u32)>,
}

impl Home {
    /// Those in the row now; one that stays keeps what it has.
    fn follow(&mut self, cx: &Cx) {
        let row = &cx.home[cx.work as usize];
        let other = std::mem::replace(&mut self.work, cx.work) != cx.work;
        if other {
            self.shown.clear();
        }
        let fresh = self.shown.is_empty();
        let mut old = std::mem::take(&mut self.shown);
        let mut x = -long(taken(row).max(1)) / 2.0;
        for tile in row {
            let kept = old.iter().position(|s| s.tile.kind.key == tile.kind.key).map(|i| old.swap_remove(i));
            let mut s = kept.unwrap_or_else(|| Shown { tile: *tile, widget: (tile.kind.make)(), x: (x, 0.0), to: x, looks: String::new() });
            (s.tile, s.to) = (*tile, x);
            if fresh || cx.calm {
                s.x = (x, 0.0);
            }
            self.shown.push(s);
            x += long(tile.cells()) + GAP;
        }
    }

    fn row<'a>(&self, cx: &'a mut Cx) -> &'a mut Vec<Tile> {
        &mut cx.home[cx.work as usize]
    }

    fn saved(&self, cx: &Cx) -> Outcome {
        Outcome::Home(cx.work, write(&cx.home[cx.work as usize]))
    }

    /// Someone arranges them: the page stays open, but not for ever.
    fn at_work(&self, cx: &Cx) -> bool {
        self.edit && !cx.full && self.touched.is_some_and(|t| cx.now < t + WORKS)
    }

    fn hold(&mut self, key: &'static str, at: (f32, f32), stretch: bool, cx: &mut Cx) {
        if self.held.as_ref().is_none_or(|h| h.tile.kind.key != key) {
            let row = self.row(cx);
            let there = row.iter().find(|t| t.kind.key == key).copied();
            let Some(tile) = there.or_else(|| Tile::new(key, Size::Small)) else { return };
            let start = self.shown.iter().find(|s| s.tile.kind.key == key).map_or(0.0, |s| s.to);
            self.held = Some(Held { tile, from: at, now: at, start, moved: false, stretch, new: there.is_none(), before: row.clone() });
            return;
        }
        let Some(h) = &mut self.held else { return };
        h.now = at;
        h.moved |= (at.0 - h.from.0).hypot(at.1 - h.from.1) > MOVES;
        if let Some(area) = self.area.filter(|_| h.moved) {
            *self.row(cx) = self.arrange(area);
        }
    }

    /// While something is held: the row as it would be if it was let go now.
    fn arrange(&self, area: Rect) -> Vec<Tile> {
        let Some(h) = &self.held else { return Vec::new() };
        let others: Vec<Tile> = h.before.iter().filter(|t| t.kind.key != h.tile.kind.key).copied().collect();
        if h.stretch {
            let wide = long(h.tile.cells()) + h.now.0 - h.from.0 > long(1) + (ONE + GAP) / 2.0;
            let size = if wide { Size::Medium } else { Size::Small };
            return resized(&h.before, h.tile.kind.key, size).unwrap_or_else(|| h.before.clone());
        }
        // (below the row it is taken out)
        if h.now.1 > area.y + TOP + ONE + HEAD {
            return others;
        }
        if taken(&others) + h.tile.cells() > CELLS {
            return h.before.clone();
        }
        let middle = area.x + area.w / 2.0;
        let at = if h.new { h.now.0 - middle } else { h.start + h.now.0 - h.from.0 + long(h.tile.cells()) / 2.0 };
        let all = -long(taken(&others) + h.tile.cells()) / 2.0;
        let far = |i: usize| {
            let before = taken(&others[..i]) as f32 * (ONE + GAP);
            (all + before + long(h.tile.cells()) / 2.0 - at).abs()
        };
        let i = (0..=others.len()).min_by(|a, b| far(*a).total_cmp(&far(*b))).unwrap_or(0);
        let mut row = others;
        row.insert(i, h.tile);
        row
    }

    /// Let go; `done`: not called off.
    fn drop_held(&mut self, done: bool, cx: &mut Cx) -> Option<Outcome> {
        let h = self.held.take()?;
        if !done {
            *self.row(cx) = h.before;
            return None;
        }
        if !h.moved {
            let key = h.tile.kind.key;
            // only pressed: a new one goes to the end, a corner is the other size
            let row = match () {
                _ if h.stretch => resized(&h.before, key, if h.tile.size == Size::Small { Size::Medium } else { Size::Small }),
                _ if h.new => (taken(&h.before) + h.tile.cells() <= CELLS).then(|| [&h.before[..], &[h.tile]].concat()),
                _ => return None,
            };
            match row {
                Some(row) => *self.row(cx) = row,
                None => return Some(Outcome::Say(t("control.no_room").into())),
            }
        }
        if h.moved && h.new && *self.row(cx) == h.before && taken(&h.before) + h.tile.cells() > CELLS && self.area.is_some_and(|a| h.now.1 <= a.y + TOP + ONE + HEAD) {
            return Some(Outcome::Say(t("control.no_room").into()));
        }
        (*self.row(cx) != h.before).then(|| self.saved(cx))
    }

    fn act_on(&mut self, d: Do, cx: &mut Cx) -> Option<Outcome> {
        self.touched = Some(cx.now);
        match d {
            Do::Edit(on) => {
                let out = self.drop_held(true, cx);
                (self.edit, self.leaf) = (on, 0);
                return out;
            }
            Do::Usual => {
                self.held = None;
                *self.row(cx) = usual(cx.work);
                return Some(Outcome::Home(cx.work, Vec::new()));
            }
            Do::Remove(key) => {
                self.row(cx).retain(|t| t.kind.key != key);
                return Some(self.saved(cx));
            }
            Do::Leaf(by) => self.leaf = self.leaf.saturating_add_signed(by as isize),
            Do::Hold(key, x, y) => self.hold(key, (x, y), false, cx),
            Do::Stretch(key, x, y) => self.hold(key, (x, y), true, cx),
        }
        None
    }

    /// What takes it out, and its corner.
    fn draw_handles(&self, ui: &mut Ui<Action>, tile: Tile, r: Rect) {
        let (th, key, name) = (*ui.theme, tile.kind.key, t(tile.kind.title));
        ui.carry(r, name, move |x, y| Action::Home(Do::Hold(key, x, y)));
        let (cx, cy) = (r.x + 8.0, r.y + 8.0);
        ui.p.circle(cx, cy, 11.0, th.bg_bottom, ui.a);
        ui.p.circle(cx, cy, 9.5, th.text, ui.a);
        ui.p.round_rect(cx - 4.5, cy - 1.0, 9.0, 2.0, 1.0, th.bg_bottom, ui.a);
        ui.click(Rect::new(cx - 11.0, cy - 11.0, 22.0, 22.0), &tf("control.remove", &[("name", name)]), Action::Home(Do::Remove(key)));
        if tile.resizes() {
            let (x, y) = (r.x + r.w - ROUND + 4.0, r.y + r.h - ROUND + 4.0);
            ui.p.arc(x, y, ROUND - 5.0, 102.0, 66.0, 5.4, th.bg_bottom, ui.a);
            ui.p.arc(x, y, ROUND - 5.0, 102.0, 66.0, 3.2, th.text, ui.a);
            ui.carry(Rect::new(r.x + r.w - 26.0, r.y + r.h - 26.0, 28.0, 28.0), &tf("control.resize", &[("name", name)]), move |x, y| Action::Home(Do::Stretch(key, x, y)));
        }
    }

    /// What can be added, below the row.
    fn draw_shelf(&mut self, ui: &mut Ui<Action>, cx: &Cx, area: Rect) {
        let th = *ui.theme;
        let row = &cx.home[cx.work as usize];
        let carried = self.held.as_ref().filter(|h| h.moved).map(|h| h.tile.kind.key);
        let free: Vec<&'static Kind> = kinds().filter(|k| row.iter().all(|t| t.kind.key != k.key) && carried != Some(k.key) && (cx.addon.on() || k.key != super::addon::RUNNING.key)).collect();
        self.leaf = self.leaf.min(free.len().saturating_sub(1) / LEAF);
        let cy = area.y + TOP + ONE + HEAD / 2.0 + 2.0;
        let more = free.len() > LEAF;
        let w = ui.label(t("control.add"), area.x + 2.0, cy, 10.0, true, th.text, None, Align::Left);
        let hint = t(if taken(row) >= CELLS { "home.full" } else { "control.edit_hint" });
        let room = area.w - w - if more { 80.0 } else { 20.0 };
        let size = ui.fitting(hint, 8.5, false, room);
        ui.label(hint, area.x + w + 14.0, cy, size, false, th.dim, Some(room), Align::Left);
        if more {
            let act = |by| Some(Action::Home(Do::Leaf(by)));
            ui.icon_button(Icon::ChevronLeft, area.x + area.w - 42.0, cy, 24.0, None, t("shell.previous_page"), act(-1).filter(|_| self.leaf > 0));
            ui.icon_button(Icon::ChevronRight, area.x + area.w - 12.0, cy, 24.0, None, t("shell.next_page"), act(1).filter(|_| (self.leaf + 1) * LEAF < free.len()));
        }
        // (they are made anew for another theme, a few in each frame)
        let made = (th.key(), ui.p.scale.to_bits());
        if self.made != Some(made) {
            (self.made, self.shots) = (Some(made), HashMap::new());
        }
        let step = area.w / LEAF as f32;
        let mut new = 0;
        for (i, k) in free.iter().skip(self.leaf * LEAF).take(LEAF).enumerate() {
            let cell = Rect::new(area.x + step * i as f32 + 4.0, area.y + TOP + ONE + HEAD, step - 8.0, SHOT);
            let size = Tile::first(k);
            let w = (SHOT * size.points().0 as f32 / ONE).min(cell.w);
            let r = Rect::new(cell.x + (cell.w - w) / 2.0, cell.y + (SHOT - w * ONE / size.points().0 as f32) / 2.0, w, w * ONE / size.points().0 as f32);
            if !self.shots.contains_key(k.key) && new < 3 {
                new += 1;
                // (nobody is to be told what is written in a picture)
                let said = ui.p.text.said.take();
                let scale = ui.p.scale * w / size.points().0 as f32;
                if let Some(pic) = crate::widgets::shot(ui.p.text, &th, cx, (k.make)().as_mut(), size, scale) {
                    self.shots.insert(k.key, pic);
                }
                ui.p.text.said = said;
            }
            match self.shots.get(k.key) {
                Some(pic) => {
                    ui.p.picture(pic, r.x, r.y, r.w, r.h, ROUND * r.h / ONE, ui.a * if ui.hovered(cell) { 1.0 } else { 0.86 });
                    if !th.style.is_clear() {
                        // (it has the page's own colour)
                        ui.p.frame(r.x + 0.4, r.y + 0.4, r.w - 0.8, r.h - 0.8, ROUND * r.h / ONE, 0.8, th.text, 0.18 * ui.a);
                    }
                }
                None => {
                    ui.face(r, ROUND * r.h / ONE, false, 0.55);
                    self.busy = true;
                }
            }
            let (name, key) = (t(k.title), k.key);
            let size = ui.fitting(name, 8.0, false, step - 6.0);
            ui.label(name, cell.x + cell.w / 2.0, cell.y + SHOT + 13.0, size, false, th.dim, Some(step - 4.0), Align::Center);
            ui.carry(Rect { h: SHOT + NAME, ..cell }, name, move |x, y| Action::Home(Do::Hold(key, x, y)));
        }
    }
}

/// None: there is no room for that.
fn resized(row: &[Tile], key: &str, size: Size) -> Option<Vec<Tile>> {
    let row: Vec<Tile> = row.iter().map(|t| if t.kind.key == key { Tile::new(key, size).unwrap_or(*t) } else { *t }).collect();
    (taken(&row) <= CELLS).then_some(row)
}

impl Page for Home {
    fn id(&self) -> PageId {
        PageId::Home
    }

    fn size(&self, cx: &Cx) -> (f32, f32) {
        if self.edit {
            return self.largest(cx);
        }
        (long(taken(&cx.home[cx.work as usize]).clamp(LEAST, CELLS)) + SIDES, HIGH)
    }

    fn largest(&self, _cx: &Cx) -> (f32, f32) {
        (long(CELLS) + SIDES, HIGH + HEAD + SHOT + NAME - 8.0)
    }

    fn header_buttons(&self, _cx: &Cx) -> Vec<(Icon, &'static str, bool, Action)> {
        if self.edit {
            return vec![(Icon::Check, t("control.done"), true, Action::Home(Do::Edit(false))), (Icon::Again, t("control.usual"), false, Action::Home(Do::Usual))];
        }
        vec![(Icon::Pen, t("control.edit"), false, Action::Home(Do::Edit(true)))]
    }

    /// Daily or Work.
    fn header_left(&self, ui: &mut Ui<Action>, cx: &Cx, x: f32, cy: f32) -> f32 {
        let names = [t("home.daily"), t("home.work")];
        let w = 2.0 * (names.iter().map(|n| ui.p.text_width(n, 9.0, true)).fold(34.0, f32::max) + 22.0);
        ui.segmented(Rect::new(x, cy - 13.0, w, 26.0), &names, cx.work as usize, |i| Action::Work(i == 1));
        w
    }

    fn refresh(&mut self, cx: &mut Cx) {
        self.follow(cx);
        self.shown.iter_mut().for_each(|s| s.widget.refresh(cx));
    }

    fn draw(&mut self, ui: &mut Ui<Action>, cx: &Cx, area: Rect) {
        let dt = self.last.map_or(0.016, |l| cx.now.saturating_duration_since(l).as_secs_f32()).min(0.05);
        (self.last, self.busy, self.area) = (Some(cx.now), false, Some(area));
        self.follow(cx);
        if self.edit {
            self.draw_shelf(ui, cx, area);
        } else if self.shown.is_empty() {
            let w = ui.p.text_width(t("control.edit"), 10.0, true) + 48.0;
            ui.tint_icon_button(area.x + (area.w - w) / 2.0, area.y + TOP + ONE / 2.0, 34.0, Icon::Pen, t("control.edit"), ui.theme.text, Action::Home(Do::Edit(true)));
        }
        let (middle, y) = (area.x + area.w / 2.0, area.y + TOP);
        let held = self.held.as_ref().filter(|h| h.moved && !h.stretch).map(|h| (h.tile, h.now, h.from, h.start, h.new));
        let mut shown = std::mem::take(&mut self.shown);
        let mut above = None;
        for (i, s) in shown.iter_mut().enumerate() {
            if held.is_some_and(|h| h.0.kind.key == s.tile.kind.key) {
                above = Some(i);
                continue;
            }
            if s.x != (s.to, 0.0) {
                s.x = spring(s.x.0, s.x.1, s.to, GOES, dt);
                if (s.x.0 - s.to).abs() < 0.2 && s.x.1.abs() < 4.0 {
                    s.x = (s.to, 0.0);
                }
                self.busy = true;
            }
            self.draw_tile(ui, cx, s, Rect::new(middle + s.x.0, y, long(s.tile.cells()), ONE), false);
        }
        // the one that is carried is above the others, also where it has no place
        if let Some((tile, now, from, start, new)) = held {
            let w = long(tile.cells());
            let at = if new { (now.0 - w / 2.0, now.1 - ONE / 2.0) } else { (middle + start + now.0 - from.0, y + now.1 - from.1) };
            let r = Rect::new(at.0, at.1, w, ONE);
            let mut out = Shown { tile, widget: (tile.kind.make)(), x: (0.0, 0.0), to: 0.0, looks: String::new() };
            let s = above.map_or(&mut out, |i| &mut shown[i]);
            s.x = (r.x - middle, 0.0);
            self.draw_tile(ui, cx, s, r, true);
        }
        self.shown = shown;
    }

    fn act(&mut self, a: Action, cx: &mut Cx) -> Option<Outcome> {
        match a {
            Action::Home(d) => self.act_on(d, cx),
            Action::Media(c) => Some(Outcome::Media(c)),
            Action::TaskManager => Some(Outcome::TaskManager),
            Action::AddOn(d) => super::addon::from_afar(d, cx).then_some(Outcome::GoTo(PageId::AddOn)),
            Action::Shelf(super::shelf::Do::Copy(id)) => super::shelf::again(cx, id),
            Action::Work(on) => {
                self.drop_held(false, cx);
                self.touched = Some(cx.now);
                cx.work = on;
                Some(Outcome::Work(on))
            }
            _ => None,
        }
    }

    fn let_go(&mut self, done: bool, cx: &mut Cx) -> Option<Outcome> {
        self.drop_held(done, cx)
    }

    fn left(&mut self, cx: &mut Cx) {
        self.drop_held(false, cx);
        (self.edit, self.leaf, self.shots, self.made) = (false, 0, HashMap::new(), None);
    }

    fn holds(&self, cx: &Cx) -> bool {
        self.at_work(cx)
    }

    /// Those that look different by now.
    fn moving_parts(&self, cx: &Cx, area: Rect) -> Vec<Rect> {
        if self.busy || self.edit {
            return Vec::new();
        }
        let place = |s: &Shown| Rect::new(area.x + area.w / 2.0 + s.to, area.y + TOP, long(s.tile.cells()), ONE);
        let parts: Vec<Rect> = self.shown.iter().filter(|s| s.widget.looks(cx, s.tile.size) != s.looks).map(place).collect();
        // (none would mean all of it)
        if parts.is_empty() { vec![Rect::new(area.x, area.y, 1.0, 1.0)] } else { parts }
    }

    fn frame_every(&self, _cx: &Cx) -> Option<Duration> {
        if self.busy { Some(FRAME) } else { (!self.shown.is_empty()).then_some(Duration::from_secs(1)) }
    }
}

impl Home {
    fn draw_tile(&self, ui: &mut Ui<Action>, cx: &Cx, s: &mut Shown, r: Rect, lifted: bool) {
        if lifted {
            for (by, a) in [(7.0, 0.07), (4.0, 0.1), (2.0, 0.12)] {
                ui.p.round_rect(r.x - by, r.y - by + 4.0, r.w + 2.0 * by, r.h + 2.0 * by, ROUND + by, (0.0, 0.0, 0.0), a * ui.a);
            }
            // (nor is what is below it to be seen through it)
            ui.p.round_rect(r.x, r.y, r.w, r.h, ROUND, ui.theme.bg_bottom, ui.a);
        }
        ui.card(r, ROUND);
        s.looks = s.widget.looks(cx, s.tile.size);
        if !self.edit {
            return s.widget.draw(ui, cx, r, s.tile.size);
        }
        // (while they are moved nothing on them can be pressed)
        let (hits, pointer) = (ui.hits.len(), ui.pointer.take());
        s.widget.draw(ui, cx, r, s.tile.size);
        ui.hits.truncate(hits);
        ui.pointer = pointer;
        self.draw_handles(ui, s.tile, r);
    }
}

/// How large the page is as it is at first.
#[cfg(test)]
pub const SIZE: (f32, f32) = (CELLS as f32 * (ONE + GAP) - GAP + SIDES, HIGH);

#[cfg(test)]
pub fn written(all: &[Tile]) -> Vec<String> {
    write(all)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(all: &[Tile]) -> Vec<String> {
        write(all)
    }

    #[test]
    fn saved_and_read_again() {
        let [daily, work] = read(&[], &[]);
        assert!(taken(&daily) == CELLS && taken(&work) == CELLS, "nothing is left empty at first");
        assert_eq!(keys(&read(&write(&daily), &write(&work))[1]), keys(&work));
        assert!(read(&write(&[]), &[])[0].is_empty(), "someone wants none");
        let some = ["weather medium", "jetpack small", "weather small", "notes small", "clock", "tasks huge", "music medium"].map(String::from);
        assert_eq!(keys(&read(&some, &[])[0]), ["weather medium", "clock small", "tasks small"], "no more than there is room for, and each once");
        for k in kinds() {
            assert!(cells(Tile::first(k)).is_some() && k.sizes.contains(&Tile::first(k)), "{}", k.key);
        }
    }
}
