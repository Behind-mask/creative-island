//! The Control Center's overview: flat tiles on a grid, which can be moved, resized, taken out and
//! put in.
//!
//! What there is to see is worked out from the state for each frame (`face`). Only how it gets
//! there is remembered: each tile has springs for its place, for being pressed and for being
//! switched on, so that whatever changes goes on from where it is.

use std::time::{Duration, Instant};

use super::signs::{self, Now};
use super::tiles::{self, Placed, Size, Tile, COLUMNS, ROWS};
use super::{levels, percent, side, Step};
use crate::control::quick::{Power, Switch};
use crate::control::radio::Kind;
use crate::control::sound as audio;
use crate::control::Do as Change;
use crate::draw::{Align, Icon, Rgb};
use crate::i18n::{t, tf};
use crate::model::MediaCmd;
use crate::pages::{Action, Cx, Outcome, PageId};
use crate::sys::Panel;
use crate::ui::access::Is;
use crate::ui::theme::{Style, Theme};
use crate::ui::{away, blend, spring, Axis, Rect, Ui};

pub const GAP: f32 = 8.0;
/// The height of a row.
pub const ROW: f32 = 62.0;
const ROUND: f32 = 20.0;
/// While it is changed, there is what can be added below the grid: a line of words, and the tiles.
const SHELF: f32 = 118.0;
const HEAD: f32 = 34.0;
/// Farther than this, something held is moved and not only pressed.
const MOVES: f32 = 5.0;
/// So long after the last change the page stays open without the pointer.
const WORKS: Duration = Duration::from_secs(120);
/// How stiff the springs are: places, a press, colours.
const GOES: f32 = 20.0;
const GIVES: f32 = 42.0;
const TURNS: f32 = 22.0;

pub fn height(rows: usize) -> f32 {
    rows as f32 * (ROW + GAP) - GAP
}

/// The height of the overview, without header and dots.
pub fn tall(cx: &Cx, edit: bool) -> f32 {
    if edit {
        return height(ROWS) + SHELF;
    }
    height(tiles::rows(&shown(cx)).max(2))
}

/// What is done with the tiles themselves.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Do {
    Edit(bool),
    /// The usual ones again.
    Usual,
    Remove(Tile),
    /// It is held, and the pointer is there.
    Hold(Tile, f32, f32),
    /// The same with its corner, which changes its size.
    Stretch(Tile, f32, f32),
    /// Others of those that can be added.
    Leaf(i32),
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Spring {
    at: f32,
    speed: f32,
}

impl Spring {
    fn on(at: f32) -> Spring {
        Spring { at, speed: 0.0 }
    }

    /// True: it is still on its way.
    fn go(&mut self, to: f32, stiff: f32, near: f32, dt: f32) -> bool {
        if (self.at, self.speed) == (to, 0.0) {
            return false;
        }
        (self.at, self.speed) = spring(self.at, self.speed, to, stiff, dt);
        if (self.at - to).abs() < near && self.speed.abs() < near * stiff {
            *self = Spring::on(to);
        }
        true
    }
}

/// How a tile looks at the moment.
struct Look {
    tile: Tile,
    /// Its place on the page: x, y, width, height; and where it goes, which is where it is
    /// pressed (nobody has to hit something that moves) and what its words are laid out for.
    at: [Spring; 4],
    goal: Rect,
    /// Its sign: how far from its corner, and how large.
    sign: [Spring; 3],
    size: Size,
    press: Spring,
    on: Spring,
    level: Spring,
    /// 0: not there, 1: there.
    seen: Spring,
    /// The words on it, which come after it has got its size.
    words: Spring,
    /// Its name above it, while the pointer is on it.
    name: Spring,
    /// What it stood at the last time, and when it began to play.
    was: Option<(bool, String)>,
    played: Option<Instant>,
}

impl Look {
    fn new(tile: Tile, size: Size, r: Rect, f: &Face) -> Look {
        let mut l = Look {
            tile, size, goal: r, at: [r.x, r.y, r.w, r.h].map(Spring::on), sign: Default::default(), press: Spring::default(), on: Spring::on(f.on as u8 as f32), level: Spring::on(f.value),
            seen: Spring::on(1.0), words: Spring::on(1.0), name: Spring::default(), was: None, played: None,
        };
        l.sign = sign_place(tile, size, r.w, r.h).map(Spring::on);
        l
    }

    fn rect(&self) -> Rect {
        Rect::new(self.at[0].at, self.at[1].at, self.at[2].at, self.at[3].at)
    }

    /// How far its play has come.
    fn t(&self, now: Instant) -> f32 {
        self.played.map_or(1.0, |p| (now.saturating_duration_since(p).as_secs_f32() / signs::PLAYS).min(1.0))
    }
}

/// Where the sign is on a tile of this size (from its corner), and how large.
fn sign_place(tile: Tile, size: Size, w: f32, h: f32) -> [f32; 3] {
    let level = matches!(tile, Tile::Screen(_) | Tile::Volume);
    match size {
        (1, 1) => [(w - 25.0) / 2.0, (h - 25.0) / 2.0, 25.0],
        (1, _) => [(w - 24.0) / 2.0, h - 42.0, 24.0],
        (_, 1) if level => [18.0, (h - 23.0) / 2.0, 23.0],
        (_, 1) => [16.0, (h - 24.0) / 2.0, 24.0],
        _ => [16.0, 16.0, 30.0],
    }
}

/// What a tile shows and does.
pub struct Face {
    pub name: String,
    pub sub: String,
    /// It is switched on: the whole tile lights up.
    pub on: bool,
    /// 0 to 1: a slider's place, or where a needle points.
    pub value: f32,
    pub tap: Option<Action>,
    /// What the rest of a wide tile opens.
    pub list: Option<(String, Action)>,
}

impl Face {
    /// For those who can't see it lit up. ("Microphone muted" and "Notifications" say it themselves.)
    fn is(&self) -> Is {
        match &self.tap {
            Some(Action::Control(Change::Switch(..) | Change::Wifi(_) | Change::Bluetooth(_) | Change::Airplane(_))) => Is::Switch(self.on),
            _ => Is::Button,
        }
    }
}

/// None: this computer has no such thing, or nobody knows yet.
pub fn face(cx: &Cx, tile: Tile) -> Option<Face> {
    let c = &cx.control.state;
    let plain = |name: &str, tap: Action| Some(Face { name: t(name).into(), sub: String::new(), on: false, value: 0.0, tap: Some(tap), list: None });
    let state = |on: bool| t(if on { "control.on" } else { "control.off" }).to_string();
    let switch = |name: &str, s: Switch| {
        let on = c.quick.get(s)?;
        Some(Face { on, sub: state(on), ..plain(name, Action::Control(Change::Switch(s, !on)))? })
    };
    let panel = |name: &str, p: Panel| plain(name, Action::Near(Step::Panel(p))).filter(|_| cfg!(windows));
    match tile {
        Tile::Wifi | Tile::Bluetooth => {
            let s = side(cx, if tile == Tile::Wifi { Kind::Wifi } else { Kind::Bluetooth })?;
            let list = s.list.then(|| (tf("control.list", &[("name", s.name)]), Action::Near(Step::Open(s.kind))));
            Some(Face { name: s.name.into(), sub: s.sub, on: s.on, value: 0.0, tap: Some(Action::Control(s.switch)), list })
        }
        Tile::Airplane => {
            let on = c.radios.airplane()?;
            Some(Face { on, sub: state(on), ..plain("control.airplane", Action::Control(Change::Airplane(!on)))? })
        }
        Tile::Cellular => switch("control.cellular", Switch::Cellular),
        // (until it is known, it has its place and does nothing)
        Tile::Hotspot if c.quick.waits => Some(Face { tap: None, ..plain("control.hotspot", Action::Capture)? }),
        Tile::Hotspot => switch("control.hotspot", Switch::Hotspot),
        Tile::Night => switch("control.night", Switch::Night),
        Tile::Dark => switch("control.dark", Switch::Dark),
        Tile::Saver => switch("control.saver", Switch::Saver).map(|f| match c.quick.plugged {
            true => Face { tap: Some(Action::Near(Step::Panel(Panel::Energy))), ..f },
            false => f,
        }),
        Tile::Captions => switch("control.captions", Switch::Captions),
        Tile::Rotation => switch("control.rotation", Switch::Rotation),
        Tile::Power => {
            let p = c.quick.power?;
            let (sub, value) = match p {
                Power::Saving => ("control.power.saving", 0.0),
                Power::Balanced => ("control.power.balanced", 0.5),
                Power::Fast => ("control.power.fast", 1.0),
            };
            Some(Face { sub: t(sub).into(), value, ..plain("control.power", Action::Control(Change::Power(p.next())))? })
        }
        Tile::Cast => plain("control.cast", Action::Control(Change::Cast)).filter(|_| cfg!(windows)),
        Tile::Project => plain("control.project", Action::Control(Change::Project)).filter(|_| cfg!(windows)),
        Tile::NearShare => panel("control.near_share", Panel::NearShare),
        Tile::Vpn => panel("control.vpn", Panel::Vpn),
        Tile::Access => panel("control.access", Panel::Accessibility),
        Tile::Colour => panel("control.colour", Panel::Colour),
        Tile::CameraFx => panel("control.camera_fx", Panel::CameraEffects),
        Tile::Phone => panel("control.phone", Panel::Phone),
        Tile::Speed => plain("control.speed", Action::Near(Step::SpeedTest)),
        Tile::Mic => {
            // (until the sound is known it only has its place)
            if !cx.control.sound.known {
                return Some(Face { name: t("control.mic").into(), sub: String::new(), on: false, value: 0.0, tap: None, list: None });
            }
            let muted = cx.control.sound.state.mic?;
            Some(Face { on: muted, ..plain(if muted { "control.mic_muted" } else { "control.mic" }, Action::Near(Step::Sound(audio::Do::MuteMic(!muted))))? })
        }
        Tile::Quiet => {
            let quiet = !cx.notifications;
            Some(Face { on: quiet, ..plain(if quiet { "control.quiet" } else { "control.notifications" }, Action::Notifications(quiet))? })
        }
        Tile::Capture => plain("capture", Action::Capture),
        Tile::Mirror => plain("mirror", Action::GoTo(PageId::Mirror)),
        Tile::Lock => plain("control.lock", Action::Control(Change::Lock)),
        Tile::Sleep => plain("control.sleep", Action::Control(Change::Sleep)).filter(|_| c.can_sleep),
        Tile::Media => {
            let m = cx.media.as_ref();
            let (name, sub) = m.map_or((t("music.none"), ""), |m| (m.title.as_str(), if m.artist.is_empty() { &m.app } else { &m.artist }));
            Some(Face { name: name.into(), sub: sub.into(), on: false, value: 0.0, tap: None, list: None })
        }
        Tile::Screen(_) | Tile::Volume => {
            let l = level_of(cx, tile)?;
            Some(Face { name: l.name, sub: String::new(), on: false, value: l.value, tap: None, list: None })
        }
    }
}

fn level_of(cx: &Cx, tile: Tile) -> Option<super::Level> {
    let mut all = levels(cx);
    let i = match tile {
        Tile::Screen(n) => all.iter().enumerate().filter(|(_, l)| l.screen.is_some()).nth(n as usize)?.0,
        _ => all.iter().position(|l| l.screen.is_none())?,
    };
    Some(all.swap_remove(i))
}

/// Before anyone has looked what there is: what nearly every computer has takes its place already.
fn likely(cx: &Cx, tile: Tile) -> bool {
    match tile {
        Tile::Screen(n) => n == 0,
        Tile::Cellular | Tile::Rotation => false,
        Tile::Volume => cx.volume.is_some(),
        _ => cfg!(windows) || matches!(tile, Tile::Wifi | Tile::Bluetooth | Tile::Airplane | Tile::Mic | Tile::Sleep) || face(cx, tile).is_some(),
    }
}

fn is_here(cx: &Cx, tile: Tile) -> bool {
    if cx.control.known { face(cx, tile).is_some() } else { likely(cx, tile) }
}

/// The tiles that are on the grid: those of what there is.
fn shown(cx: &Cx) -> Vec<Placed> {
    let all: Vec<Placed> = cx.tiles.iter().copied().filter(|p| is_here(cx, p.tile)).collect();
    let at = tiles::pack(all.iter().map(|p| p.size));
    all.into_iter().zip(at).filter(|(_, c)| c.is_some()).map(|(p, _)| p).collect()
}

/// A colour of its own for each, once it is switched on.
fn accent(th: &Theme, tile: Tile) -> Rgb {
    let a = &th.accents;
    match tile {
        Tile::Screen(_) | Tile::Airplane | Tile::Night | Tile::Power => a.focus,
        Tile::Cellular | Tile::Saver | Tile::Hotspot => a.tasks,
        Tile::Mic | Tile::Quiet => a.calendar,
        Tile::Dark | Tile::Rotation => a.shelf,
        _ => a.control,
    }
}

const BRIGHT: Theme = Theme::light();

/// The colours of what is on: its plate, what is written on it, and its sign.
fn lit(ui: &Ui<Action>, tile: Tile, slider: bool) -> (Rgb, Rgb, Rgb) {
    let th = ui.theme;
    match ui.block(accent(th, tile)) {
        Some(b) if !slider => (b.fill, b.text, b.text),
        // on a bright one the sign has its colour, deep enough to be seen there
        _ if th.style != Style::Glass && th.level.1 > 0.6 => (th.level, th.on_level, accent(&BRIGHT, tile)),
        _ => (th.level, th.on_level, th.on_level),
    }
}

/// Something that is held.
struct Held {
    tile: Tile,
    size: Size,
    /// Where the pointer was at first, where the tile was then, and where the pointer is.
    from: (f32, f32),
    start: Rect,
    now: (f32, f32),
    moved: bool,
    /// Its corner is held.
    stretch: bool,
    /// It was not on the grid.
    new: bool,
    /// All tiles as they were, and without it.
    before: Vec<Placed>,
    others: Vec<Placed>,
}

#[derive(Default)]
pub struct Grid {
    looks: Vec<Look>,
    last: Option<Instant>,
    pub edit: bool,
    /// When something was done with the tiles the last time.
    touched: Option<Instant>,
    held: Option<Held>,
    leaf: usize,
    /// Where the page has drawn it.
    area: Option<Rect>,
    /// Something moves; and only these parts of the page.
    pub busy: bool,
    pub parts: Vec<Rect>,
}

fn unit(area: Rect) -> f32 {
    (area.w - GAP * (COLUMNS - 1) as f32) / COLUMNS as f32
}

fn rect_of(area: Rect, (x, y): (u8, u8), (w, h): Size) -> Rect {
    let u = unit(area);
    let long = |n: u8, one: f32| n as f32 * (one + GAP) - GAP;
    Rect::new(area.x + x as f32 * (u + GAP), area.y + y as f32 * (ROW + GAP), long(w, u), long(h, ROW))
}

fn grown(r: Rect, by: f32) -> Rect {
    Rect::new(r.x - by, r.y - by, r.w + 2.0 * by, r.h + 2.0 * by)
}

fn holds(r: Rect, at: Option<(f32, f32)>) -> bool {
    at.is_some_and(|(x, y)| r.contains(x, y))
}

impl Grid {
    /// The page has closed: the next time all are in their places at once.
    pub fn rest(&mut self, cx: &mut Cx) {
        self.drop_held(false, cx);
        *self = Grid::default();
    }

    /// Something was pressed that is not a switch: its sign plays, too.
    pub fn play(&mut self, now: Instant, a: &Action, cx: &Cx) {
        if let Some(l) = self.looks.iter_mut().find(|l| face(cx, l.tile).is_some_and(|f| f.tap.as_ref() == Some(a))) {
            l.played = Some(now);
        }
    }

    fn look(&mut self, tile: Tile) -> Option<&mut Look> {
        self.looks.iter_mut().find(|l| l.tile == tile)
    }

    /// Someone arranges the tiles: the page stays open, but not for ever.
    pub fn at_work(&self, cx: &Cx) -> bool {
        self.edit && !cx.full && self.touched.is_some_and(|t| cx.now < t + WORKS)
    }

    pub fn act(&mut self, d: Do, cx: &mut Cx) -> Option<Outcome> {
        self.touched = Some(cx.now);
        match d {
            Do::Edit(on) => {
                self.drop_held(true, cx);
                (self.edit, self.leaf) = (on, 0);
            }
            Do::Usual => {
                cx.tiles = tiles::usual();
                return Some(Outcome::Tiles(Vec::new()));
            }
            Do::Remove(tile) => {
                cx.tiles.retain(|p| p.tile != tile);
                return Some(self.saved(cx));
            }
            Do::Leaf(by) => self.leaf = self.leaf.saturating_add_signed(by as isize),
            Do::Hold(tile, x, y) => self.hold(tile, (x, y), false, cx),
            Do::Stretch(tile, x, y) => self.hold(tile, (x, y), true, cx),
        }
        None
    }

    fn saved(&self, cx: &Cx) -> Outcome {
        Outcome::Tiles(tiles::write(&cx.tiles))
    }

    fn hold(&mut self, tile: Tile, at: (f32, f32), stretch: bool, cx: &mut Cx) {
        if self.held.as_ref().is_none_or(|h| h.tile != tile) {
            let placed = cx.tiles.iter().find(|p| p.tile == tile).copied();
            let Some(start) = self.look(tile).map(|l| l.rect()) else { return };
            let others = cx.tiles.iter().copied().filter(|p| p.tile != tile).collect();
            // (one there was no room for is on the shelf, too)
            let placed = placed.filter(|p| shown(cx).contains(p));
            let size = placed.map_or(tile.sizes()[0], |p| p.size);
            self.held = Some(Held { tile, size, from: at, start, now: at, moved: false, stretch, new: placed.is_none(), before: cx.tiles.clone(), others });
            return;
        }
        let Some(h) = &mut self.held else { return };
        h.now = at;
        h.moved |= (at.0 - h.from.0).hypot(at.1 - h.from.1) > MOVES;
        if let Some(all) = self.area.and_then(|a| self.arrange(cx, a)) {
            cx.tiles = all;
        }
    }

    /// Let go; `done`: not called off.
    pub fn drop_held(&mut self, done: bool, cx: &mut Cx) -> Option<Outcome> {
        let h = self.held.take()?;
        if !done {
            cx.tiles = h.before;
            return None;
        }
        if h.new && !h.moved {
            // (only pressed: to the end)
            let here = |all: &[Placed]| tiles::left_over(&all.iter().copied().filter(|p| is_here(cx, p.tile)).collect::<Vec<_>>());
            let mut all = h.others.clone();
            let before = here(&all);
            all.push(Placed { tile: h.tile, size: h.size });
            if here(&all) > before {
                return Some(Outcome::Say(t("control.no_room").into()));
            }
            cx.tiles = all;
        }
        (cx.tiles != h.before).then(|| self.saved(cx))
    }

    /// While something is held: the tiles as they would be if it was let go now.
    fn arrange(&mut self, cx: &Cx, area: Rect) -> Option<Vec<Placed>> {
        let h = self.held.as_mut().filter(|h| h.moved)?;
        let u = unit(area);
        let by = (h.now.0 - h.from.0, h.now.1 - h.from.1);
        let here = |all: &[Placed]| -> Vec<Placed> { all.iter().copied().filter(|p| is_here(cx, p.tile)).collect() };
        if h.stretch {
            // the size that is nearest to where the corner is now, of those there is room for
            let (w, tall) = (h.start.w + by.0, h.start.h + by.1);
            let i = h.before.iter().position(|p| p.tile == h.tile)?;
            let with = |size: Size| {
                let mut all = h.before.clone();
                all[i].size = size;
                all
            };
            let full = tiles::left_over(&here(&h.before));
            let far = |s: &Size| {
                let r = rect_of(area, (0, 0), *s);
                (r.w - w).hypot(r.h - tall)
            };
            let best = h.tile.sizes().iter().filter(|s| tiles::left_over(&here(&with(**s))) <= full).min_by(|a, b| far(a).total_cmp(&far(b)))?;
            h.size = *best;
            return Some(with(*best));
        }
        // (held where it was taken, as far as its size allows)
        let mid = (h.start.x + by.0 + h.start.w / 2.0, h.start.y + by.1 + h.start.h / 2.0);
        let mid = if h.new { h.now } else { mid };
        if mid.1 > area.y + height(ROWS) + HEAD {
            return Some(h.others.clone()); // out of the grid: gone when it is let go
        }
        let cells = ((mid.0 - area.x) / (u + GAP), (mid.1 - area.y) / (ROW + GAP));
        let cells = (cells.0.clamp(0.0, COLUMNS as f32), cells.1.clamp(0.0, ROWS as f32));
        let one = Placed { tile: h.tile, size: h.size };
        let visible = here(&h.others);
        let now = here(&cx.tiles).iter().position(|p| p.tile == h.tile);
        let i = match tiles::nearest(&visible, one, cells, now) {
            Some(i) => i,
            None => return Some(h.before.clone()),
        };
        // (among all of them, also those this computer has not)
        let at = visible.get(i).and_then(|next| h.others.iter().position(|p| p.tile == next.tile)).unwrap_or(h.others.len());
        let mut all = h.others.clone();
        all.insert(at, one);
        Some(all)
    }

    pub fn draw(&mut self, ui: &mut Ui<Action>, cx: &Cx, area: Rect) {
        let fresh = self.looks.is_empty();
        let dt = self.last.map_or(0.016, |l| cx.now.saturating_duration_since(l).as_secs_f32()).min(0.05);
        self.last = Some(cx.now);
        (self.busy, self.parts) = (false, Vec::new());
        self.area = Some(area);
        let of = shown(cx);
        let cells = tiles::pack(of.iter().map(|p| p.size));
        let places: Vec<(Placed, Rect)> = of.iter().zip(cells).filter_map(|(p, c)| Some((*p, rect_of(area, c?, p.size)))).collect();
        if !cx.control.known {
            return self.draw_ghosts(ui, cx, &places);
        }
        let mut moves = false;
        if self.edit {
            self.draw_cells(ui, area, &places);
        }
        let (leaf, more) = self.leaf_of(cx, area);
        if self.edit {
            self.draw_shelf(ui, area, &leaf, more);
        }
        // those that are gone fade away where they are
        for l in &mut self.looks {
            let there = places.iter().any(|(p, _)| p.tile == l.tile) || self.edit && leaf.iter().any(|(t, _)| *t == l.tile);
            let there = there || self.held.as_ref().is_some_and(|h| h.tile == l.tile);
            moves |= l.seen.go(there as u8 as f32, TURNS, 0.01, dt);
        }
        self.looks.retain(|l| l.seen.at > 0.01);
        let all = places.iter().copied().chain(leaf.iter().map(|(t, r)| (Placed { tile: *t, size: (1, 1) }, *r)));
        let mut order: Vec<Tile> = Vec::new();
        for (p, r) in all {
            let Some(f) = face(cx, p.tile) else { continue };
            let held = self.held.as_ref().filter(|h| h.tile == p.tile && h.moved && !h.stretch).map(|h| (h.now, h.from, h.start, h.new));
            if self.look(p.tile).is_none() {
                let mut l = Look::new(p.tile, p.size, r, &f);
                if !fresh {
                    l.seen = Spring::default();
                }
                self.looks.push(l);
            }
            let Some(l) = self.look(p.tile) else { continue };
            // it follows the pointer at once, and all others make room
            let to = match held {
                Some((now, from, start, new)) => {
                    let (x, y) = if new { (now.0 - r.w / 2.0, now.1 - r.h / 2.0) } else { (start.x + now.0 - from.0, start.y + now.1 - from.1) };
                    Rect { x, y, ..r }
                }
                None => r,
            };
            l.goal = r;
            for (i, v) in [to.x, to.y, to.w, to.h].into_iter().enumerate() {
                if held.is_some() && i < 2 {
                    moves |= l.at[i].at != v;
                    l.at[i] = Spring::on(v);
                } else {
                    moves |= l.at[i].go(v, GOES, 0.1, dt);
                }
            }
            if l.size != p.size {
                (l.size, l.words) = (p.size, Spring::default());
            }
            for (s, v) in l.sign.iter_mut().zip(sign_place(p.tile, p.size, r.w, r.h)) {
                moves |= s.go(v, GOES, 0.1, dt);
            }
            moves |= l.words.go(1.0, 14.0, 0.01, dt);
            order.push(p.tile);
        }
        // a flown-out one is held, but has no place
        if let Some(h) = self.held.as_ref().filter(|h| h.moved && !order.contains(&h.tile)) {
            let (tile, by, start) = (h.tile, (h.now.0 - h.from.0, h.now.1 - h.from.1), h.start);
            if let Some(l) = self.look(tile) {
                (l.at[0], l.at[1]) = (Spring::on(start.x + by.0), Spring::on(start.y + by.1));
                order.push(tile);
                moves = true;
            }
        }
        // (those that fade are behind the others, and the held one before them)
        let held = self.held.as_ref().filter(|h| h.moved).map(|h| h.tile);
        let rank = |l: &Look| if held == Some(l.tile) { usize::MAX } else { order.iter().position(|t| *t == l.tile).map_or(0, |i| i + 1) };
        self.looks.sort_by_key(rank);
        let mut looks = std::mem::take(&mut self.looks);
        for l in &mut looks {
            let on_shelf = leaf.iter().any(|(t, _)| *t == l.tile);
            let gone = !order.contains(&l.tile);
            self.draw_tile(ui, cx, l, dt, gone, on_shelf);
        }
        for l in &mut looks {
            self.draw_name(ui, cx, l, area, dt);
        }
        self.looks = looks;
        self.busy |= moves;
        if moves {
            self.parts.clear(); // (all of it)
        }
    }

    /// Everything has its place already, so that nothing jumps when it is known.
    fn draw_ghosts(&self, ui: &mut Ui<Action>, cx: &Cx, places: &[(Placed, Rect)]) {
        for (p, r) in places {
            // (the volume is known from the start)
            if p.tile == Tile::Volume {
                if let (Some(l), Some(f)) = (level_of(cx, p.tile), face(cx, p.tile)) {
                    let look = Look::new(p.tile, p.size, *r, &f);
                    draw_level(ui, &look, *r, &l, true);
                    continue;
                }
            }
            ui.face(*r, ROUND, false, 0.45);
        }
    }

    /// Where tiles can go.
    fn draw_cells(&self, ui: &mut Ui<Action>, area: Rect, places: &[(Placed, Rect)]) {
        for y in 0..ROWS as u8 {
            for x in 0..COLUMNS as u8 {
                let r = rect_of(area, (x, y), (1, 1));
                // (through a tile of glass they would be seen)
                if ui.theme.style != Style::Glass || !places.iter().any(|(_, p)| p.contains(r.x + r.w / 2.0, r.y + r.h / 2.0)) {
                    ui.face(r, ROUND, false, 0.26);
                }
            }
        }
    }

    /// Those that can be added, as many as there is room for at once, and whether there are more.
    fn leaf_of(&mut self, cx: &Cx, area: Rect) -> (Vec<(Tile, Rect)>, bool) {
        if !self.edit {
            return (Vec::new(), false);
        }
        let held = self.held.as_ref().map(|h| h.tile);
        // (also those there was no room for)
        let used = shown(cx);
        let free: Vec<Tile> = Tile::ALL.into_iter().filter(|t| !used.iter().any(|p| p.tile == *t) && face(cx, *t).is_some()).collect();
        let last = free.len().saturating_sub(1) / COLUMNS;
        self.leaf = self.leaf.min(last);
        let y = area.y + height(ROWS) + HEAD;
        let one = |i: usize| Rect { y, h: ROW - 6.0, ..rect_of(area, (i as u8, 0), (1, 1)) };
        let some = free.into_iter().skip(self.leaf * COLUMNS).take(COLUMNS).enumerate().map(|(i, t)| (t, one(i)));
        let moved = self.held.as_ref().is_some_and(|h| h.moved);
        (some.filter(|(t, _)| !(moved && held == Some(*t))).collect(), last > 0)
    }

    fn draw_shelf(&self, ui: &mut Ui<Action>, area: Rect, leaf: &[(Tile, Rect)], more: bool) {
        let th = *ui.theme;
        let cy = area.y + height(ROWS) + HEAD / 2.0;
        let w = ui.label(t("control.add"), area.x + 2.0, cy, 10.0, true, th.text, None, Align::Left);
        let hint = t(if leaf.is_empty() { "control.all_used" } else { "control.edit_hint" });
        let room = area.w - w - if more { 80.0 } else { 20.0 };
        let size = ui.fitting(hint, 8.5, false, room);
        ui.label(hint, area.x + w + 14.0, cy, size, false, th.dim, Some(room), Align::Left);
        if more {
            let act = |by| Some(Action::Near(Step::Tiles(Do::Leaf(by))));
            ui.icon_button(Icon::ChevronLeft, area.x + area.w - 42.0, cy, 24.0, None, t("shell.previous_page"), act(-1).filter(|_| self.leaf > 0));
            ui.icon_button(Icon::ChevronRight, area.x + area.w - 12.0, cy, 24.0, None, t("shell.next_page"), act(1));
        }
    }

    fn draw_tile(&mut self, ui: &mut Ui<Action>, cx: &Cx, l: &mut Look, dt: f32, gone: bool, on_shelf: bool) {
        let Some(f) = face(cx, l.tile) else { return };
        let r = l.rect();
        let held = self.held.as_ref().is_some_and(|h| h.tile == l.tile && h.moved && !h.stretch);
        // what it stands at may have changed anywhere: a key, Windows' own settings
        let level = matches!(l.tile, Tile::Screen(_) | Tile::Volume | Tile::Media);
        let is = (f.on, if l.tile == Tile::Power { f.sub.clone() } else { String::new() });
        if l.was.as_ref().is_some_and(|w| *w != is) && !level {
            l.played = Some(cx.now);
        }
        l.was = Some(is);
        let down = !self.edit && !gone && holds(l.goal, cx.press);
        let mut works = l.press.go(down as u8 as f32, GIVES, 0.01, dt);
        works |= l.on.go(f.on as u8 as f32, TURNS, 0.01, dt);
        works |= l.level.go(f.value, GIVES, 0.002, dt);
        let t = l.t(cx.now);
        works |= t < 1.0;
        if works {
            self.busy = true;
            self.parts.push(grown(r, 2.0));
        }
        let was = ui.a;
        ui.a *= l.seen.at.clamp(0.0, 1.0);
        // (it comes and goes small, gives way under the finger, and is lifted when it is moved)
        let k = (0.7 + 0.3 * l.seen.at.min(1.0)) * (1.0 - 0.05 * l.press.at) * if held { 1.04 } else { 1.0 };
        let r = Rect::new(r.x + r.w * (1.0 - k) / 2.0, r.y + r.h * (1.0 - k) / 2.0, r.w * k, r.h * k);
        if held {
            for (by, a) in [(7.0, 0.07), (4.0, 0.1), (2.0, 0.12)] {
                ui.p.round_rect(r.x - by, r.y - by + 4.0, r.w + 2.0 * by, r.h + 2.0 * by, ROUND + by, (0.0, 0.0, 0.0), a * ui.a);
            }
        }
        if held && ui.theme.style == Style::Glass {
            // (nor what is under the one that is carried)
            ui.p.round_rect(r.x, r.y, r.w, r.h, ROUND, ui.theme.bg_bottom, ui.a);
        }
        let live = !self.edit && !gone;
        match l.tile {
            Tile::Screen(_) | Tile::Volume if l.size != (1, 1) => {
                if let Some(v) = level_of(cx, l.tile) {
                    draw_level(ui, l, r, &v, live);
                }
            }
            Tile::Media if l.size != (1, 1) => draw_media(ui, cx, l, r, t, live),
            _ => draw_plain(ui, l, r, k, &f, t, live, on_shelf),
        }
        if self.edit && !gone {
            self.draw_handles(ui, l, r, &f, on_shelf);
        }
        ui.a = was;
    }

    fn draw_handles(&self, ui: &mut Ui<Action>, l: &Look, r: Rect, f: &Face, on_shelf: bool) {
        let th = *ui.theme;
        let tile = l.tile;
        let act = move |d: Do| Action::Near(Step::Tiles(d));
        let name = if tile == Tile::Media { t("page.music").to_string() } else { f.name.clone() };
        ui.carry(r, &name, move |x, y| act(Do::Hold(tile, x, y)));
        if on_shelf {
            let lines = ui.p.wrapped(&name, r.w + 6.0, 2, 7.5);
            for (i, line) in lines.iter().enumerate() {
                let size = ui.fitting(line, 7.5, false, r.w + 6.0);
                ui.label(line, r.x + r.w / 2.0, r.y + r.h + 9.0 + 11.0 * i as f32, size, false, th.dim, Some(r.w + 7.0), Align::Center);
            }
            return;
        }
        // what takes it out
        let (cx, cy) = (r.x + 7.0, r.y + 7.0);
        ui.p.circle(cx, cy, 9.0, th.bg_bottom, ui.a);
        ui.p.circle(cx, cy, 7.5, th.text, ui.a);
        ui.p.round_rect(cx - 3.6, cy - 0.9, 7.2, 1.8, 0.9, th.bg_bottom, ui.a);
        ui.click(Rect::new(cx - 9.0, cy - 9.0, 18.0, 18.0), &tf("control.remove", &[("name", &name)]), act(Do::Remove(tile)));
        if tile.sizes().len() > 1 {
            // its corner
            let (x, y) = (r.x + r.w - ROUND + 3.0, r.y + r.h - ROUND + 3.0);
            ui.p.arc(x, y, ROUND - 6.0, 105.0, 60.0, 4.6, th.bg_bottom, ui.a);
            ui.p.arc(x, y, ROUND - 6.0, 105.0, 60.0, 2.6, th.text, ui.a);
            ui.carry(Rect::new(r.x + r.w - 20.0, r.y + r.h - 20.0, 22.0, 22.0), &tf("control.resize", &[("name", &name)]), move |x, y| act(Do::Stretch(tile, x, y)));
        }
    }

    /// The name of a tile that shows only its sign, while the pointer rests on it.
    fn draw_name(&mut self, ui: &mut Ui<Action>, cx: &Cx, l: &mut Look, area: Rect, dt: f32) {
        let r = l.rect();
        let on = !self.edit && l.size == (1, 1) && cx.press.is_none() && holds(r, ui.pointer);
        let moving = l.name.go(on as u8 as f32, TURNS, 0.01, dt);
        let a = l.name.at.clamp(0.0, 1.0);
        if !moving && a == 0.0 {
            return;
        }
        let Some(f) = face(cx, l.tile) else { return };
        let th = *ui.theme;
        let (w, h) = (ui.p.text_width(&f.name, 8.5, true) + 20.0, 22.0);
        let x = (r.x + (r.w - w) / 2.0).clamp(area.x - 6.0, (area.x + area.w + 6.0 - w).max(area.x - 6.0));
        let y = r.y - h - 3.0 + 4.0 * (1.0 - a);
        let was = ui.a;
        ui.a *= a;
        ui.p.round_rect(x, y, w, h, h / 2.0, th.edge, 0.25 * ui.a);
        ui.p.round_rect(x + 0.75, y + 0.75, w - 1.5, h - 1.5, h / 2.0 - 0.75, th.bg_bottom, ui.a);
        ui.label(&f.name, x + w / 2.0, y + h / 2.0, 8.5, true, th.text, Some(w - 8.0), Align::Center);
        ui.a = was;
        if moving {
            self.busy = true;
            self.parts.push(Rect::new(x - 2.0, r.y - h - 5.0, w + 4.0, h + 9.0));
        }
    }
}

/// A sign on a tile that lights up when it is on; wide ones also tell what it is.
#[allow(clippy::too_many_arguments)]
fn draw_plain(ui: &mut Ui<Action>, l: &Look, r: Rect, k: f32, f: &Face, t: f32, live: bool, on_shelf: bool) {
    let th = *ui.theme;
    let on = l.on.at.clamp(0.0, 1.0);
    let [sx, sy, s] = l.sign.map(|s| s.at * k);
    let sign = Rect::new(r.x + sx, r.y + sy, s, s);
    let switch = Rect::new(r.x, r.y, sx + s + 7.0 * k, if l.size.1 > 1 { sy + s + 8.0 * k } else { r.h });
    let split = f.list.is_some() && l.size.0 > 1;
    let g = l.goal;
    let over = live && ui.hovered(r);
    let (back, written, sign_on) = lit(ui, l.tile, false);
    if on < 1.0 {
        ui.face(r, ROUND, over, 1.0);
    }
    if on > 0.0 {
        let back = if over { away(back, written, 0.1) } else { back };
        ui.p.round_rect(r.x, r.y, r.w, r.h, ROUND, back, ui.a * on);
    }
    let quiet = ui.block(accent(&th, l.tile)).map_or(blend(written, back, 0.1), |b| b.dim);
    let (fg, dim) = (blend(th.text, written, on), blend(th.dim, quiet, on));
    let colour = blend(th.text, sign_on, on);
    let faint = if split && live && ui.hovered(switch) { 0.8 } else { 1.0 };
    signs::draw(ui.p, l.tile, sign.x, sign.y, s, colour, ui.a * faint, Now { on, t, v: l.level.at });
    let was = ui.a;
    ui.a *= l.words.at.clamp(0.0, 1.0);
    if l.size.0 > 1 && !on_shelf {
        let tall = l.size.1 > 1;
        let x = if tall { r.x + 16.0 } else { sign.x + s + 11.0 };
        let [gx, _, gs] = sign_place(l.tile, l.size, g.w, g.h);
        let w = g.w - if tall { 16.0 } else { gx + gs + 11.0 } - 12.0;
        // (the arrow is on the line of the name; what it is connected to has the other for itself)
        let first = if split && !tall { w - 20.0 } else { w };
        let (cy, size) = if tall { (r.y + r.h - 38.0, 11.5) } else { (r.y + r.h / 2.0 - if f.sub.is_empty() { 0.0 } else { 8.5 }, 9.5) };
        let one = ui.p.text_width(&f.name, 8.0, true) <= first - 1.0;
        if one || tall {
            ui.name(&f.name, x, cy, size, fg, first);
            if !f.sub.is_empty() {
                let small = ui.readable(&f.sub, 8.5, false, w);
                ui.label(&f.sub, x, cy + if tall { 20.0 } else { 17.0 }, small, false, dim, Some(w), Align::Left);
            }
        } else {
            // (a long name takes both lines: whether it is on is to be seen anyway)
            let lines = ui.p.wrapped(&f.name, first, 2, 8.5);
            let from = r.y + r.h / 2.0 - 7.0 * (lines.len() as f32 - 1.0);
            for (i, line) in lines.iter().enumerate() {
                ui.name(line, x, from + 14.0 * i as f32, 8.5, fg, first);
            }
        }
        if split {
            let y = if tall { r.y + 31.0 } else if one { cy } else { r.y + r.h / 2.0 };
            ui.p.icon(Icon::ChevronRight, r.x + r.w - 23.0, y - 5.5, 11.0, dim, ui.a);
        }
    }
    ui.a = was;
    if !live {
        return;
    }
    match (&f.list, &f.tap) {
        // the sign switches it, the rest opens its list
        (Some((name, list)), Some(tap)) if split => {
            ui.click(g, name, list.clone());
            ui.click_is(Rect { x: g.x, y: g.y, ..switch }, &f.name, f.is(), tap.clone());
        }
        (_, Some(tap)) => ui.click_is(g, &f.name, f.is(), tap.clone()),
        _ => {}
    }
}

/// A slider whose filling is the value: upright, or lying where it is wide. What is written on it
/// is dark on the filling and light on the rest, also where the edge runs through it.
fn draw_level(ui: &mut Ui<Action>, l: &Look, r: Rect, v: &super::Level, live: bool) {
    let (th, g) = (*ui.theme, l.goal);
    let upright = l.size.1 > 1;
    let at = l.level.at.clamp(0.0, 1.0);
    let [sx, sy, s] = l.sign.map(|s| s.at);
    // (a muted one has its cross; the sign knows no level then)
    let now = Now { on: (v.value > 0.0) as u8 as f32, t: 1.0, v: at };
    let words = l.words.at.clamp(0.0, 1.0);
    let paint = |ui: &mut Ui<Action>, fg: Rgb, colour: Rgb| {
        signs::draw(ui.p, l.tile, r.x + sx, r.y + sy, s, colour, ui.a, now);
        let was = ui.a;
        ui.a *= words;
        let (n, arrow) = (percent(v.value), if v.more { 11.0 } else { 0.0 });
        if upright {
            let cx = r.x + r.w / 2.0;
            let w = ui.p.text_width(&n, 10.5, false);
            let x = cx - (w + arrow) / 2.0;
            ui.label(&n, x, r.y + 20.0, 10.5, false, fg, None, Align::Left);
            if v.more {
                ui.p.icon(Icon::ChevronRight, x + w + 2.0, r.y + 20.0 - arrow / 2.0, arrow, fg, ui.a);
            }
            if v.named {
                let size = ui.readable(&v.name, 7.5, false, g.w - 10.0);
                // (a monitor's own name may be cut off: it is not ours to shorten)
                ui.label(&v.name, cx, r.y + 36.0, size, false, fg, Some(g.w - 10.0), Align::Center);
            }
        } else {
            let (right, cy) = (r.x + r.w - 14.0 - arrow, r.y + r.h / 2.0);
            let w = ui.label(&n, right, cy, 10.5, false, fg, None, Align::Right);
            if v.more {
                ui.p.icon(Icon::ChevronRight, right + 1.0, cy - arrow / 2.0, arrow, fg, ui.a);
            }
            let x = r.x + sx + s + 10.0;
            if v.named && l.size.0 > 2 {
                ui.label(&v.name, x, cy, 9.0, false, fg, Some((g.w - 14.0 - arrow - w - 26.0 - sx - s).max(10.0)), Align::Left);
            }
        }
        ui.a = was;
    };
    let over = live && ui.hovered(r);
    ui.face(r, ROUND, over, 1.0);
    paint(ui, th.text, th.text);
    if at > 0.0 {
        let (a, colour) = (ui.a, lit(ui, l.tile, true).2);
        let f = |p: &mut crate::draw::Painter| {
            p.round_rect(r.x, r.y, r.w, r.h, ROUND, th.level, a);
            paint(&mut Ui::new(p, &th, a, None), th.on_level, colour);
        };
        if upright { ui.p.below(r.x, r.y, r.w, r.h, r.y + r.h * (1.0 - at), f) } else { ui.p.before(r.x, r.y, r.w, r.h, r.x + r.w * at, f) }
    }
    if !live {
        return;
    }
    let screen = v.screen;
    ui.drag(g, if upright { Axis::Vertical } else { Axis::Horizontal }, &v.name, v.value, move |v| match screen {
        Some(id) => Action::Control(Change::Screen(id, v)),
        None => Action::Volume(v),
    });
    if let Some((label, act)) = &v.tap {
        ui.click(Rect::new(g.x + sx - 6.0, g.y + sy - 6.0, s + 12.0, s + 12.0), label, act.clone());
    }
    if v.more {
        let place = if upright { Rect::new(g.x + 6.0, g.y + 4.0, g.w - 12.0, 32.0) } else { Rect::new(g.x + g.w - 58.0, g.y + 6.0, 54.0, g.h - 12.0) };
        ui.click(place, &tf("control.list", &[("name", t("control.sound"))]), Action::Near(Step::OpenSound));
    }
}

/// What is playing, with its buttons.
fn draw_media(ui: &mut Ui<Action>, cx: &Cx, l: &Look, r: Rect, t: f32, live: bool) {
    let th = *ui.theme;
    let over = live && ui.hovered(r);
    ui.face(r, ROUND, over, 1.0);
    if live {
        ui.click(l.goal, crate::i18n::t("page.music"), Action::GoTo(PageId::Music));
    }
    let tall = l.size.1 > 1;
    let m = cx.media.as_ref();
    let d = if tall { 40.0 } else { r.h - 20.0 };
    let (ax, ay) = (r.x + if tall { 14.0 } else { 10.0 }, r.y + if tall { 13.0 } else { 10.0 });
    match m.and_then(|m| m.art.as_ref()) {
        Some(art) => ui.p.still(art, ax, ay, d, d, 11.0, ui.a),
        None => {
            // (nothing of its own to show: only the sign)
            signs::draw(ui.p, Tile::Media, ax + 4.0, ay + 4.0, d - 12.0, if m.is_some() { th.text } else { th.dim }, ui.a, Now { on: 1.0, t, v: 0.0 });
        }
    }
    let was = ui.a;
    ui.a *= l.words.at.clamp(0.0, 1.0);
    let (title, sub) = match m {
        Some(m) => (m.title.as_str(), if m.artist.is_empty() { m.app.as_str() } else { m.artist.as_str() }),
        None => (crate::i18n::t("music.none"), ""),
    };
    let (buttons, wide) = (104.0, l.goal.w);
    let (x, cy, w) = if tall { (r.x + 14.0, r.y + 66.0, wide - 28.0) } else { (ax + d + 11.0, r.y + r.h / 2.0 - if sub.is_empty() { 0.0 } else { 8.5 }, wide - d - 44.0 - buttons) };
    let size = ui.fitting(title, 9.5, true, w).max(8.0);
    let colour = if m.is_some() { th.text } else { th.dim };
    if m.is_none() && ui.p.text_width(title, size, true) > w {
        for (i, line) in ui.p.wrapped(title, w, 2, 8.0).iter().enumerate() {
            ui.name(line, x, cy - 6.0 + 13.0 * i as f32, 8.0, colour, w);
        }
    } else {
        ui.label(title, x, cy, size, true, colour, Some(w), Align::Left);
    }
    // (the artist stands beside the cover where there is room)
    if !sub.is_empty() {
        let (x, cy, w) = if tall { (ax + d + 9.0, ay + d / 2.0, wide - d - 37.0) } else { (x, cy + 17.0, w) };
        ui.label(sub, x, cy, 8.5, false, th.dim, Some(w), Align::Left);
    }
    let (mid, by) = if tall { (r.x + r.w / 2.0, r.y + r.h - 24.0) } else { (r.x + r.w - 10.0 - buttons / 2.0, r.y + r.h / 2.0) };
    let step = if tall { 42.0 } else { 34.0 };
    let (playing, prev, next) = m.map_or((false, false, false), |m| (m.playing, m.can_prev, m.can_next));
    let play = if playing { (Icon::Pause, crate::i18n::t("music.pause")) } else { (Icon::Play, crate::i18n::t("music.play")) };
    let act = |on: bool, c| (on && live).then_some(Action::Media(c));
    ui.icon_button(Icon::Previous, mid - step, by, 30.0, None, crate::i18n::t("music.previous"), act(prev, MediaCmd::Previous));
    ui.icon_button(play.0, mid, by, 34.0, None, play.1, act(m.is_some(), MediaCmd::PlayPause));
    ui.icon_button(Icon::Next, mid + step, by, 30.0, None, crate::i18n::t("music.next"), act(next, MediaCmd::Next));
    ui.a = was;
}
