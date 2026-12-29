//! The Dock: the open programs and the pinned ones at the bottom of the screen. Like the notch it is only told what
//! happens, and has no clock or window of its own.

pub mod add;
mod by_keyboard;
pub mod layout;
pub mod places;
pub mod modules;

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use tiny_skia::Pixmap;

use crate::draw::{Painter, TextEngine};
use crate::genie::Way;
use crate::launch::is_launch;
use crate::i18n::t;
use crate::jumps::{Jump, Kind};
use crate::pages::Action;
use crate::shell::{Area, Art, Do, Program, State};
use crate::ui::access::{Keys, Said};
use crate::ui::{hit_at, spring, theme::{self, Theme}, Hit, Rect};
use crate::widgets::menu::{apart, mark};
use layout::{spots, Cell, Edge, Spot, EDGE, GAP, GROWS, ICON};
use modules::tile::HIGH;

/// Below the Dock, and above it, where a name stands over the largest icon.
const BELOW: f32 = 6.0;
const NAME: f32 = 26.0;
const NAME_W: f32 = 260.0;
/// The room for the dots under the icons.
const DOTS: f32 = 7.0;
/// The Dock at rest.
const HEIGHT: f32 = EDGE + ICON + DOTS + 5.0;
const ROUND: f32 = 20.0;
/// The window without the room for a name: anything the Dock ever draws is on it.
const WINDOW: f32 = 10.0 + ICON * GROWS + HEIGHT + BELOW;
/// The key of the folder with programs that run without a window; no program has it.
const FOLDER: &str = "folder:";
/// ... and of the Recycle Bin.
const BIN: &str = "bin:";
/// The key of a group: this, and the keys of its programs with a line between them.
const GROUP: &str = "group:";
const BETWEEN: char = '|';
/// What tells a program in the open folder or group from its icon.
const INSIDE: &str = "in the folder: ";
/// So long an icon is held over another one until letting go puts them together, and how much of
/// the way over it counts as beside it.
const JOINS: Duration = Duration::from_millis(300);
const BESIDE: f32 = 0.25;
/// Whether these are the keys of the same program. (It may be known by its file, and call itself
/// the same with other capitals.)
fn same(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b)
}

/// The programs a pin stands for: one, or those of a group.
pub fn members(pin: &str) -> Vec<&str> {
    match pin.strip_prefix(GROUP) {
        Some(all) => all.split(BETWEEN).filter(|k| !k.is_empty()).collect(),
        None => vec![pin],
    }
}

/// One of them in the open folder, and how many are side by side, and below each other.
const CELL: (f32, f32) = (86.0, 74.0);
const COLUMNS: usize = 4;
const ROWS: usize = 3;
const PAD: f32 = 10.0;
/// From the open folder's lower edge to that of the window: an icon grows below it.
const UNDER: f32 = 8.0 + ICON * GROWS + HEIGHT + BELOW;
/// The menu of an icon: its width, and the height of a line.
const MENU_W: f32 = 216.0;
const LINE: f32 = 30.0;
/// ... when it has names of documents: as wide as the longest of them, between these; and so many
/// of them at most, of each kind and in all.
const MENU_WIDE: (f32, f32) = (236.0, 400.0);
const JUMPS: (usize, usize) = (6, 12);
const MENU_PAD: f32 = 6.0;
/// The pointer moves this far before a held icon is dragged.
const DRAG: f32 = 8.0;
/// A window's card: its width, how much of that its picture is high, the line with its title, and
/// the room around it.
const CARD: (f32, f32) = (110.0, 204.0);
const SHAPE: f32 = 0.6;
const TITLE: f32 = 26.0;
const AROUND: f32 = 8.0;
/// So long the pointer rests on an icon until its windows show, and they stay when it has left.
const LOOKS: Duration = Duration::from_millis(350);
const LINGERS: Duration = Duration::from_millis(300);
/// A program that starts hops: so high, one hop, and this long at most.
const HOP: (f32, f32, f32) = (12.0, 0.45, 5.4);
const FRAME: Duration = Duration::from_millis(16);
/// How stiff its springs are: the way up and down, icons that grow, and those that come and go,
/// or make room for another one.
const SLIDES: f32 = 21.0;
const SWELLS: f32 = 30.0;
const ROOMS: f32 = 24.0;
/// How far an icon grows for a window that flies into it or out of it, and how long that takes at
/// most: the word that it is over may get lost.
const CATCHES: f32 = 0.7;
const FLIGHT: Duration = Duration::from_secs(3);
/// An icon that is held down: how stiff the way there is, how much smaller it gets, and how much
/// darker.
const HOLDS: f32 = 55.0;
const SHRINKS: f32 = 0.05;
const DARKENS: f32 = 0.18;
/// The push an icon gets when a window lands in it (it swells: as fast as this, in sizes of its
/// own per second), and when one sets out from it (it ducks). It swings back from both.
const TAKES: f32 = 5.0;
const SENDS: f32 = -4.0;
/// So much larger or smaller it is at most.
const SWINGS: f32 = 0.15;
/// An icon that a card has brought back is so much smaller at first, and swells this slowly; and one whose card
/// has left comes from that size.
const LANDED: f32 = 1.0 - crate::card::LANDS as f32;
const SETTLES: f32 = 8.0;
const GROWN: f32 = 0.35;
/// So long the pointer is on something until a click there is expected.
const AIMS: Duration = Duration::from_millis(70);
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
    /// The program with this launch was just started: its card is to go back.
    Recall(u64),
    /// `pins` are others now, or in another order.
    Pins,
    /// Open the Settings.
    Settings,
    /// Close all windows of the program with this key.
    Close(Vec<Do>),
    /// The windows of the program with this key don't fly from now on (true), or do again.
    Still(String, bool),
    /// The menu of this program was opened: `set_jumps` with what it offers.
    Jumps(String),
    Jump(Jump),
    /// Show what is in the Recycle Bin.
    Bin,
    /// The folder was opened: `set_background` with what is in it now.
    Look,
    /// Look up all programs on this computer: `set_apps`.
    Apps,
    /// Put a widget of this kind on the desktop.
    Widget(&'static str),
    /// Something from the gallery was let go beside the Dock.
    Drop,
    /// A module was clicked that does something at once.
    Tap(&'static modules::Module),
    /// Something on a module's card, or its page.
    Do(Action),
}

/// When the Dock is there.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Hide {
    /// It steps aside for the window in use.
    #[default]
    Smart,
    /// Only when the pointer is at the screen's edge.
    Auto,
    /// Always: windows end before it. Only what does not fit into the rest covers it.
    Never,
}

impl Hide {
    pub fn named(name: &str) -> Hide {
        match name {
            "auto" => Hide::Auto,
            "never" => Hide::Never,
            _ => Hide::Smart,
        }
    }
}

/// What is open above the Dock.
#[derive(Clone, Debug, Default, PartialEq)]
enum Panel {
    #[default]
    None,
    Folder,
    /// The programs of the group with this key.
    Group(String),
    /// Of the program with this key, or of the Dock itself.
    Menu(Option<String>),
    /// The windows of the program with this key.
    Preview(String),
    /// What can be added.
    Add,
    /// The card of the module with this key.
    Card(String),
}

/// A module's card, drawn by the app: with `ROUND_CARD` around it, in the screen's points.
pub struct Drawn {
    pub picture: Pixmap,
    pub hits: Vec<Hit<Action>>,
    /// What is written on it (pixels), for screen readers.
    pub said: Vec<Said>,
}

/// Room for the card's soft edges.
pub const ROUND_CARD: f32 = 5.0;

/// A window in the preview.
#[derive(Clone, Debug, PartialEq)]
struct Card {
    id: u64,
    title: String,
    minimised: bool,
    /// How it looks now, where the system does not draw that itself (Linux).
    picture: Option<Arc<Pixmap>>,
}

/// A line of the menu.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Item {
    /// What the program offers itself, by its place; and what the ones from there on are.
    Jump(usize),
    Head(usize),
    Open,
    /// It runs already.
    Again,
    Pin,
    Unpin,
    Close,
    /// Its windows don't fly from now on; or do so again.
    Still,
    Flies,
    /// Take a group apart.
    Apart,
    /// The page of a module.
    Page,
    /// Open the panel to add something.
    Add,
    /// The system's list of what runs.
    Tasks,
    Settings,
}

impl Item {
    fn label(self, jumps: &[Jump]) -> &str {
        t(match self {
            Item::Jump(i) => return jumps.get(i).map_or("", |j| &j.title),
            Item::Head(i) => match jumps.get(i).map(|j| &j.kind) {
                Some(Kind::Own(name)) => return name,
                Some(Kind::Pinned) => "dock.jumps.pinned",
                Some(Kind::Frequent) => "dock.jumps.often",
                Some(Kind::Task) => "dock.jumps.tasks",
                _ => "dock.jumps.recent",
            },
            Item::Open => "notify.open",
            Item::Again => "dock.again",
            Item::Pin => "dock.pin",
            Item::Unpin => "dock.unpin",
            Item::Close => "dock.close",
            Item::Still => "dock.still",
            Item::Flies => "dock.flies",
            Item::Apart => "dock.apart",
            Item::Page => "dock.page",
            Item::Add => "widgets.gallery",
            Item::Tasks => "top.tasks",
            Item::Settings => "tray.settings",
        })
    }
}

/// What files can be dropped on.
#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    Program(String),
    Bin,
}

/// Something that moves to its place and comes to rest there. It can be sent elsewhere at any time,
/// and goes on from where it is, as fast as it is then.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Glide {
    at: f32,
    speed: f32,
}

impl Glide {
    /// `near`: so near it is there. True: it moves.
    fn step(&mut self, to: f32, stiff: f32, near: f32, dt: f32) -> bool {
        if (self.at, self.speed) == (to, 0.0) {
            return false;
        }
        (self.at, self.speed) = spring(self.at, self.speed, to, stiff, dt);
        if (self.at - to).abs() < near && self.speed.abs() < near * stiff {
            *self = Glide { at: to, speed: 0.0 };
        }
        true
    }

    /// The same, but it goes a little too far and swings back.
    fn swing(&mut self, to: f32, dt: f32) -> bool {
        if (self.at, self.speed) == (to, 0.0) {
            return false;
        }
        // (how fast it swings, and how soon that ends)
        const FAST: f32 = 21.0;
        const SOON: f32 = 11.0;
        let (d, e, (sin, cos)) = (self.at - to, (-SOON * dt).exp(), (FAST * dt).sin_cos());
        let b = (self.speed + SOON * d) / FAST;
        self.at = to + e * (d * cos + b * sin);
        self.speed = e * ((b * FAST - SOON * d) * cos - (d * FAST + SOON * b) * sin);
        if (self.at - to).abs() < 0.002 && self.speed.abs() < 0.05 {
            *self = Glide { at: to, speed: 0.0 };
        }
        true
    }
}

/// The pins, and all that stood here.
type Before = (Vec<String>, Vec<String>);

/// So many places are remembered, those of programs that don't run included.
const REMEMBERS: usize = 200;

/// How all stand now, and in between those of the old order that are not here: each after the one
/// it came after.
fn merged(now: Vec<String>, old: &[String]) -> Vec<String> {
    let mut all = now;
    for (i, k) in old.iter().enumerate() {
        if all.len() >= REMEMBERS {
            break;
        }
        // (a group that is not here has other programs now, or none)
        if !k.starts_with(GROUP) && !all.iter().any(|a| same(a, k)) {
            let at = old[..i].iter().rev().find_map(|b| all.iter().position(|a| same(a, b))).map_or(0, |b| b + 1);
            all.insert(at, k.clone());
        }
    }
    all
}

/// One icon.
struct Entry {
    program: Program,
    /// The programs of a group; empty for an ordinary one.
    members: Vec<Program>,
    windows: usize,
    /// In use now.
    front: bool,
    /// Its room, from 0 to 1; and how far it still is from its place when that has changed.
    room: Glide,
    shift: Glide,
    going: bool,
    /// It stays when the program ends.
    pinned: bool,
    /// How wide a widget is now, on its way from one form to the other; and whether the small one is
    /// wanted, because there are too many here.
    long: Glide,
    small: bool,
    /// It was clicked and has no window yet: since when it hops, and how high it is now.
    starts: bool,
    since: Option<Instant>,
    lift: f32,
    /// How far it is pressed down (1: all the way); and how much larger it is just now, after a
    /// window came or went.
    held: Glide,
    swell: Glide,
    /// How much smaller it still is since it has come back, and whether it was not to be seen before.
    back: Glide,
    fades: bool,
}

impl Entry {
    fn new(program: Program, windows: usize, front: bool) -> Entry {
        Entry { program, members: Vec::new(), windows, front, room: Glide::default(), shift: Glide::default(), going: false, pinned: false, long: Glide::default(), small: false, starts: false, since: None, lift: 0.0, held: Glide::default(), swell: Glide::default(), back: Glide::default(), fades: false }
    }

    fn is_folder(&self) -> bool {
        self.program.key == FOLDER
    }

    fn is_bin(&self) -> bool {
        self.program.key == BIN
    }

    /// It is no program and is never pinned; it is at the end until it is moved.
    fn is_fixed(&self) -> bool {
        self.is_folder() || self.is_bin()
    }

    fn is_module(&self) -> bool {
        modules::is_module(&self.program.key)
    }

    /// Something with windows of its own, or that could have some.
    fn is_program(&self) -> bool {
        !self.is_fixed() && !self.is_group() && !self.is_module()
    }

    /// Several programs behind one icon. It is always pinned.
    fn group(members: Vec<Program>) -> Entry {
        let mut e = Entry::new(Program { key: String::new(), name: String::new(), icon: None }, 0, false);
        (e.members, e.pinned) = (members, true);
        e.name_group();
        e
    }

    fn is_group(&self) -> bool {
        !self.members.is_empty()
    }

    /// Its key and name follow from what is in it.
    fn name_group(&mut self) {
        let all = |f: fn(&Program) -> &str, between: &str| self.members.iter().map(f).collect::<Vec<_>>().join(between);
        self.program.name = all(|p| &p.name, ", ");
        self.program.key = GROUP.to_string() + &all(|p| &p.key, &BETWEEN.to_string());
    }

    /// So much larger than its place it is drawn.
    fn swelled(&self) -> f32 {
        (1.0 + self.swell.at.clamp(-SWINGS, SWINGS)) * (1.0 - SHRINKS * self.held.at) * (1.0 - self.back.at)
    }

    /// How much of it is seen while it comes back.
    fn faded(&self) -> f32 {
        if self.fades { (1.0 - self.back.at / GROWN).clamp(0.0, 1.0) } else { 1.0 }
    }

    fn has(&self, key: &str) -> bool {
        same(&self.program.key, key) || self.members.iter().any(|m| same(&m.key, key))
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
    /// How all stood when one was last moved, also those that are not here now. Empty: none ever was.
    order: Vec<String>,
    /// Where the pointer is on the window (points).
    pointer: Option<(f32, f32)>,
    /// The program that is held down, and where along the Dock that was; and which button of a widget.
    pressed: Option<(String, f32)>,
    on_button: Option<usize>,
    /// The pointer is a finger.
    finger: bool,
    /// It is being moved to another place; the pins and all keys as they were before.
    dragged: Option<Before>,
    /// ... over this one, since when; and whether it was there long enough to join it.
    onto: Option<(String, Instant)>,
    joins: bool,
    /// The last place along the Dock, for the way back to rest.
    along: f32,
    /// Where icons are largest: there, but it stays while a window flies, and glides after it then.
    middle: f32,
    drifts: bool,
    grown: Glide,
    /// 0: it is there, 1: gone.
    away: Glide,
    /// The windows that fly now and which way, the last to set out at the end; when that was told;
    /// and those that fly into an icon here, or out of it, with the program it belongs to.
    flights: Vec<(u64, Way)>,
    told: Option<Instant>,
    here: Vec<(u64, Way, String)>,
    /// Launches (see `crate::launch`), and the programs that are started with them.
    launches: Vec<(u64, String)>,
    /// The program a click would start now, and since when.
    would: Option<(String, Instant)>,
    /// Programs whose icon is away with a window.
    lent: Vec<String>,
    /// See `set_one`.
    one: bool,
    /// The programs whose windows don't fly. None: no windows fly at all.
    alone: Option<Vec<String>>,
    /// Windows doesn't animate: nothing swings.
    still: bool,
    /// What a click would do with a window now, and since when.
    aims: Option<(Do, Instant)>,
    /// Something covers its place, or a program fills the screen.
    covered: bool,
    full: bool,
    /// Since when the pointer is at the screen's edge, and until when the Dock stays after that.
    waits: Option<Instant>,
    called: bool,
    left: Option<Instant>,
    last: Option<Instant>,
    /// The width of its window (points).
    width: f32,
    dirty: bool,
    panel: Panel,
    /// The windows that are shown there; some titles are not known yet.
    cards: Vec<Card>,
    untitled: bool,
    previews: bool,
    /// The free part of the screen (points), and in pixels of the whole desktop.
    room: (f32, f32),
    free: Area,
    edge: Edge,
    hide: Hide,
    /// How much larger than usual the Dock is. What opens above it and the names are not: so there
    /// are points of the Dock's own, and those of the screen (`zoom` of these are one of the Dock).
    zoom: f32,
    /// The icon the pointer rests on, and since when; and the one that was just clicked.
    rests: Option<(String, Instant)>,
    quiet: Option<String>,
    /// Where the Dock's own menu was called, from the middle.
    menu_at: f32,
    /// The pointer is in the panel.
    above: bool,
    /// What it lies on, and which pixel of the window its corner is at; None: a plain colour.
    glass: Option<Arc<crate::glass::Sheet>>,
    glass_at: (i32, i32),
    /// Icons for programs instead of their own.
    looks: HashMap<String, Arc<Art>>,
    /// How the modules look now, by their keys; and the open card.
    faces: HashMap<String, Arc<modules::Face>>,
    drawn_card: Option<Drawn>,
    add: add::Add,
    /// What the program whose menu is open offers.
    jumps: Vec<Jump>,
    /// ... and how wide its menu is with that.
    menu_wide: f32,
    /// Where the open menu ends, from the middle of the Dock, when it became longer: what one was
    /// about to choose stays under the pointer. Where that can't be, clicks wait until it moves.
    menu_end: Option<f32>,
    shifted: bool,
    /// Files are held over the Dock.
    files: bool,
    /// What is in the folder, once that is known.
    background: Option<Vec<Program>>,
    /// Where something was drawn the last time.
    drawn: Option<Rect>,
    /// The keyboard, and the icon from which was opened what it is in.
    keys: Keys,
    opened: Option<String>,
}

impl Dock {
    pub fn new() -> Dock {
        Dock { away: Glide { at: 1.0, speed: 0.0 }, dirty: true, room: (1280.0, 800.0), zoom: 1.0, ..Dock::default() }
    }

    pub fn set(&mut self, s: State) {
        // (the open menu may have more lines, or fewer; and the preview other windows)
        self.resize(|d| {
            d.take(s);
            if let Panel::Preview(k) = d.panel.clone() {
                d.fill(&k);
            }
        });
    }

    /// Where and how it is: at an edge, larger or smaller, there or not; and the free part of its
    /// screen in points, and in pixels of the whole desktop.
    pub fn set_place(&mut self, edge: Edge, zoom: f32, hide: Hide, room: (f32, f32), free: Area) {
        if (self.edge, self.zoom) != (edge, zoom) {
            (self.pointer, self.width, self.panel) = (None, 0.0, Panel::None);
            self.dirty = true;
        }
        (self.edge, self.zoom, self.hide, self.room, self.free) = (edge, zoom, hide, room, free);
    }

    /// Whether resting on an icon shows its windows, and how wide the screen is (points).
    pub fn set_previews(&mut self, on: bool, room: f32) {
        (self.previews, self.room.0) = (on, room);
        if !on && matches!(self.panel, Panel::Preview(_)) {
            self.set_panel(Panel::None);
        }
    }

    /// The windows of a program for the preview: the open ones first, as many as there is room for.
    fn fill(&mut self, key: &str) {
        let known = std::mem::take(&mut self.cards);
        let mut all: Vec<Card> = self.state.of(key).map(|w| {
            let old = known.iter().find(|c| c.id == w.id);
            let title = old.map(|c| c.title.clone()).unwrap_or_default();
            Card { id: w.id, title, minimised: w.minimised, picture: old.and_then(|c| c.picture.clone()) }
        }).collect();
        all.sort_by_key(|c| (c.minimised, c.id));
        all.truncate(((self.cards_room() / (CARD.0 + AROUND)) as usize).max(1));
        // (always in the same order: whichever is in front changes all the time)
        all.sort_by_key(|c| c.id);
        self.untitled = all.iter().any(|c| c.title.is_empty());
        self.cards = all;
        if self.cards.is_empty() {
            self.panel = Panel::None;
        }
    }

    /// The windows whose titles are asked for, once.
    pub fn untitled(&mut self) -> Vec<u64> {
        if !std::mem::take(&mut self.untitled) {
            return Vec::new();
        }
        self.cards.iter().map(|c| c.id).collect()
    }

    pub fn set_titles(&mut self, all: &[(u64, String)]) {
        for c in &mut self.cards {
            if let Some((_, t)) = all.iter().find(|(id, _)| *id == c.id) {
                c.title = t.clone();
            }
        }
        self.dirty = true;
    }

    pub fn set_picture(&mut self, id: u64, p: &Arc<Pixmap>) {
        if !matches!(self.panel, Panel::Preview(_)) {
            return; // (it was on its way when the preview closed)
        }
        if let Some(c) = self.cards.iter_mut().find(|c| c.id == id && c.picture.as_ref() != Some(p)) {
            c.picture = Some(p.clone());
            self.dirty = true;
        }
    }

    /// Where a live picture goes, and of which window.
    pub fn pictures(&self) -> Vec<(u64, Rect)> {
        let Some(p) = self.panel().filter(|_| matches!(self.panel, Panel::Preview(_)) && self.away.at == 0.0) else { return Vec::new() };
        self.cards.iter().enumerate().filter(|(_, c)| !c.minimised).map(|(i, c)| (c.id, scaled(self.picture(self.card(p, i)), 1.0 / self.zoom))).collect()
    }

    /// The room for all of them, side by side. (At the sides they begin beside the Dock.)
    fn cards_room(&self) -> f32 {
        self.room.0 - 60.0 - AROUND - if self.edge.stands() { UNDER * self.zoom } else { 0.0 }
    }

    fn card_width(&self) -> f32 {
        let n = self.cards.len().max(1) as f32;
        (self.cards_room() / n - AROUND).clamp(CARD.0, CARD.1)
    }

    fn card(&self, panel: Rect, i: usize) -> Rect {
        let w = self.card_width();
        Rect::new(panel.x + AROUND + i as f32 * (w + AROUND), panel.y + AROUND, w, panel.h - 2.0 * AROUND)
    }

    fn picture(&self, card: Rect) -> Rect {
        Rect::new(card.x + 4.0, card.y + TITLE, card.w - 8.0, card.h - TITLE - 4.0)
    }

    /// The button that closes a window.
    fn cross(card: Rect) -> Rect {
        Rect::new(card.x + card.w - 24.0, card.y + 3.0, 20.0, 20.0)
    }

    /// Show the windows of the icon the pointer rests on. Returns when to look again.
    fn look_after_previews(&mut self, now: Instant) -> Option<Instant> {
        // (someone who uses the keyboard opens and closes it that way)
        if self.files || self.keys.on {
            self.rests = None;
            return None;
        }
        let free = matches!(self.panel, Panel::None | Panel::Preview(_)) && self.pressed.is_none() && self.dragged.is_none();
        let on = self.pointer.filter(|_| free && self.previews && !self.above).and_then(|(x, y)| self.icon_at(x, y));
        let Some(e) = on.map(|i| &self.entries[i]) else {
            self.rests = None;
            return None;
        };
        let key = e.program.key.clone();
        let has = e.windows > 0 && !e.is_group();
        if self.quiet.as_ref() != Some(&key) {
            self.quiet = None;
        }
        if !has || self.quiet.is_some() {
            self.rests = None;
            if self.panel != Panel::None {
                self.set_panel(Panel::None);
            }
            return None;
        }
        let since = match &self.rests {
            Some((k, t)) if *k == key => *t,
            _ => now,
        };
        self.rests = Some((key.clone(), since));
        // (from one to the next at once)
        let open = matches!(self.panel, Panel::Preview(_));
        if !open && now < since + LOOKS {
            return Some(since + LOOKS);
        }
        let new = Panel::Preview(key.clone());
        if self.panel != new {
            self.resize(|d| {
                d.cards.clear();
                d.panel = new;
                d.fill(&key);
            });
        }
        None
    }

    fn take(&mut self, s: State) {
        for p in &s.programs {
            match self.entries.iter_mut().find(|e| e.has(&p.key)) {
                Some(e) => match e.members.iter_mut().find(|m| same(&m.key, &p.key)) {
                    Some(m) => (*m, e.starts) = (p.clone(), false),
                    None => (e.program, e.starts) = (p.clone(), false),
                },
                None => self.put(Entry::new(p.clone(), 0, false)),
            }
        }
        self.state = s;
        self.count();
        self.dirty = true;
    }

    /// One that is new goes where it stood before; otherwise to the end, but the folder and the bin
    /// stay the last ones there.
    fn put(&mut self, e: Entry) {
        let at = |k: &str| self.entries.iter().position(|e| same(&e.program.key, k));
        let was = self.order.iter().position(|k| same(k, &e.program.key));
        let place = was.and_then(|i| {
            let before = self.order[..i].iter().rev().find_map(|k| at(k)).map(|i| i + 1);
            before.or_else(|| self.order[i + 1..].iter().find_map(|k| at(k)))
        });
        let place = place.unwrap_or_else(|| {
            let last = |o: &Entry| if e.is_folder() { o.is_bin() } else { !e.is_bin() && o.is_fixed() };
            self.entries.iter().rposition(|o| !last(o)).map_or(0, |i| i + 1)
        });
        self.entries.insert(place, e);
    }

    /// Those that are not pinned go to their places between the pinned ones.
    fn put_all(&mut self, mut all: Vec<Entry>) {
        all.sort_by_key(|e| self.order.iter().position(|k| same(k, &e.program.key)).unwrap_or(usize::MAX));
        all.into_iter().for_each(|e| self.put(e));
    }

    /// How all stood when something was moved, here or on another screen.
    pub fn set_order(&mut self, order: &[String]) {
        // (not under someone's hand: it is asked again)
        if self.order == order || self.dragged.is_some() {
            return;
        }
        self.order = order.to_vec();
        self.rearrange(|d| {
            let (pinned, others) = std::mem::take(&mut d.entries).into_iter().partition(|e| e.pinned);
            d.entries = pinned;
            d.put_all(others);
        });
    }

    /// See `Settings::dock_order`.
    pub fn order(&self) -> &[String] {
        &self.order
    }

    fn keys_now(&self) -> Vec<String> {
        self.entries.iter().map(|e| e.program.key.clone()).collect()
    }

    /// Something was moved: remember how all stand now, if that is new.
    fn moved(&mut self, before: Before) -> Option<Act> {
        let now = self.keys_now();
        if before == (self.pins(), now.clone()) {
            return None;
        }
        self.order = merged(now, &self.order);
        Some(Act::Pins)
    }

    /// Which entries have windows, and which of them is in use.
    fn count(&mut self) {
        for e in self.entries.iter_mut().filter(|e| !e.is_fixed()) {
            let mine: Vec<&crate::shell::Win> = self.state.windows.iter().filter(|w| e.has(&w.program)).collect();
            e.windows = mine.len();
            e.front = mine.iter().any(|w| Some(w.id) == self.state.front);
            e.going = e.windows == 0 && !e.pinned;
        }
    }

    /// The programs that are always there, in this order, before the others; `known`: what there is
    /// to know about them and those in groups.
    pub fn set_pins(&mut self, pins: &[String], known: &[Program]) {
        let about = |k: &str| modules::program(k).or_else(|| known.iter().find(|p| p.key == k).cloned());
        let mut old = std::mem::take(&mut self.entries);
        old.iter_mut().for_each(|e| e.pinned = false);
        let mut used: Vec<String> = Vec::new();
        for pin in pins {
            let mut all: Vec<Program> = Vec::new();
            for p in members(pin).into_iter().filter_map(about) {
                if !used.iter().any(|u| same(u, &p.key)) {
                    used.push(p.key.clone());
                    all.push(p);
                }
            }
            let mut e = match all.len() {
                0 => continue,
                1 => {
                    let p = all.remove(0);
                    match old.iter().position(|e| same(&e.program.key, &p.key)) {
                        Some(i) => old.remove(i),
                        None => Entry::new(p, 0, false),
                    }
                }
                _ => {
                    let new = Entry::group(all);
                    match old.iter().position(|e| e.program.key == new.program.key) {
                        Some(i) => old.remove(i),
                        None => new,
                    }
                }
            };
            e.pinned = true;
            self.entries.push(e);
        }
        // (groups that are no more, and programs that are in one now)
        old.retain(|e| !e.is_group() && !used.iter().any(|u| same(u, &e.program.key)));
        self.put_all(old);
        // (a program that was in a group comes back when it runs)
        self.resize(|d| d.take(d.state.clone()));
    }

    /// The keys of the pinned ones, as they stand.
    pub fn pins(&self) -> Vec<String> {
        self.entries.iter().filter(|e| e.pinned).map(|e| e.program.key.clone()).collect()
    }

    /// The keys of all programs here but this one.
    pub fn others(&self, key: &str) -> Vec<String> {
        let all = self.entries.iter().flat_map(|e| std::iter::once(&e.program).chain(&e.members));
        all.filter(|p| !same(&p.key, key)).map(|p| p.key.clone()).collect()
    }

    fn entry(&mut self, key: &str) -> Option<&mut Entry> {
        self.entries.iter_mut().find(|e| e.program.key == key)
    }

    /// Move an icon to where another one is.
    fn take_place(&mut self, key: &str, of: &str) -> Option<()> {
        let place = |k: &str| self.entries.iter().position(|e| e.program.key == k);
        let (from, to) = (place(key)?, place(of)?);
        self.rearrange(|d| {
            let e = d.entries.remove(from);
            d.entries.insert(to, e);
        });
        Some(())
    }

    /// Change the icons' places: they glide there from where they are.
    fn rearrange(&mut self, change: impl FnOnce(&mut Dock)) {
        let before: Vec<(String, f32)> = self.entries.iter().zip(self.all().0).map(|(e, s)| (e.program.key.clone(), s.x)).collect();
        change(self);
        let after = self.all().0;
        for (e, s) in self.entries.iter_mut().zip(after) {
            if let Some((_, was)) = before.iter().find(|(k, _)| *k == e.program.key) {
                e.shift.at += was - s.x;
            }
        }
        self.dirty = true;
    }

    /// Put the dragged one and the one it is held over into one group.
    fn join(&mut self, key: &str, onto: &str) -> Option<()> {
        let from = self.entries.iter().position(|e| e.program.key == key)?;
        self.entries.iter().position(|e| e.program.key == onto).filter(|to| *to != from)?;
        let one = self.entries[from].program.clone();
        self.rearrange(|d| _ = d.entries.remove(from));
        let to = self.entries.iter_mut().find(|e| e.program.key == onto)?;
        if to.is_group() {
            to.members.push(one);
            to.name_group();
        } else {
            let (room, shift) = (to.room, to.shift);
            *to = Entry::group(vec![to.program.clone(), one]);
            (to.room, to.shift) = (room, shift);
        }
        self.count();
        self.dirty = true;
        Some(())
    }

    /// Take a program out of its group: it stands beside it, pinned as well.
    fn take_out(&mut self, group: &str, key: &str) -> Option<()> {
        let at = self.entries.iter().position(|e| e.program.key == group)?;
        let e = &mut self.entries[at];
        let one = e.members.iter().position(|m| m.key == key)?;
        let out = e.members.remove(one);
        if e.members.len() == 1 {
            let last = e.members.remove(0);
            e.program = last;
        } else {
            e.name_group();
        }
        let mut new = Entry::new(out, 0, false);
        new.pinned = true;
        self.entries.insert(at + 1, new);
        self.count();
        self.dirty = true;
        Some(())
    }

    /// All programs of a group stand for themselves again.
    fn take_apart(&mut self, group: &str) -> Option<()> {
        let at = self.entries.iter().position(|e| e.program.key == group)?;
        let e = self.entries.remove(at);
        for p in e.members.into_iter().rev() {
            let mut new = Entry::new(p, 0, false);
            (new.pinned, new.room) = (true, e.room);
            self.entries.insert(at, new);
        }
        self.count();
        self.dirty = true;
        Some(())
    }

    /// Whether there is a folder for programs without a window.
    pub fn set_folder(&mut self, on: bool) {
        match self.entries.iter_mut().find(|e| e.is_folder()) {
            Some(e) => e.going = !on,
            None if on => self.put(Entry::new(Program { key: FOLDER.into(), name: t("dock.background").into(), icon: None }, 0, false)),
            None => return,
        }
        if !on {
            self.set_panel(Panel::None);
        }
    }

    pub fn set_glass(&mut self, picture: Option<Arc<crate::glass::Sheet>>) {
        self.glass = picture;
        self.dirty = true;
    }

    /// The theme is another: all of it is to be drawn again.
    pub fn repaint(&mut self) {
        self.dirty = true;
    }

    /// The pixel of the window at which the glass begins.
    pub fn set_glass_at(&mut self, at: (i32, i32)) {
        self.dirty |= self.glass_at != at && self.glass.is_some();
        self.glass_at = at;
    }

    /// Icons for these programs instead of their own; `anew`: only these.
    pub fn set_looks(&mut self, all: &[(String, Arc<Art>)], anew: bool) {
        if anew {
            self.looks.clear();
        }
        self.looks.extend(all.iter().cloned());
        self.dirty = true;
    }

    fn icon_of<'a>(&'a self, p: &'a Program) -> Option<&'a Arc<Art>> {
        self.looks.get(&p.key).or(p.icon.as_ref())
    }

    /// Whether the Recycle Bin is there.
    pub fn set_bin(&mut self, on: bool) {
        match self.entries.iter_mut().find(|e| e.is_bin()) {
            Some(e) => e.going = !on,
            None if on => self.put(Entry::new(Program { key: BIN.into(), name: t("dock.bin").into(), icon: None }, 0, false)),
            None => return,
        }
        self.dirty = true;
    }

    /// The modules that are here.
    pub fn modules(&self) -> impl Iterator<Item = &'static modules::Module> {
        self.entries.iter().filter_map(|e| modules::of(&e.program.key))
    }

    /// How a module looks now.
    pub fn set_face(&mut self, m: &modules::Module, face: modules::Face) {
        self.faces.insert(m.pin(), Arc::new(face));
        self.dirty = true;
    }

    /// Whether this widget has its wide form here: not in a Dock that stands at a side, and not when
    /// there are too many.
    pub fn is_long(&self, m: &modules::Module) -> bool {
        !self.edge.stands() && self.entries.iter().any(|e| !e.small && modules::of(&e.program.key) == Some(m))
    }

    /// Give as many of them the small form as it takes until all fit at this size: the last ones first.
    fn make_room(&mut self, zoom: f32, along: f32) {
        let mut small = Vec::new();
        let wide: Vec<usize> = (0..self.entries.len()).filter(|i| self.entries[*i].is_module()).filter(|i| modules::of(&self.entries[*i].program.key).is_some_and(|m| m.wide(true) > HIGH)).collect();
        for n in 0..=wide.len() {
            small = wide[wide.len() - n..].to_vec();
            let cells: Vec<Cell> = self.entries.iter().enumerate().filter(|(_, e)| !e.going).map(|(i, e)| Cell { room: 1.0, wide: if small.contains(&i) { Some(HIGH) } else { self.full(e, false) } }).collect();
            if (layout::widest(&cells) + 24.0) * zoom <= along {
                break;
            }
        }
        for (i, e) in self.entries.iter_mut().enumerate() {
            let on = small.contains(&i);
            self.dirty |= e.small != on;
            e.small = on;
        }
    }

    /// The widget under the pointer, and where that is on it (the Dock's points).
    pub fn on_tile(&self) -> Option<(&'static modules::Module, (f32, f32))> {
        let (x, y) = self.pointer.filter(|_| !self.above && self.dragged.is_none())?;
        let i = self.icon_at(x, y)?;
        let m = modules::of(&self.entries[i].program.key)?;
        let s = self.all().0[i];
        Some((m, (x - s.x + s.size / 2.0, y - self.tile_top())))
    }

    /// Which button of a widget is there.
    fn button_at(&self) -> Option<usize> {
        let (m, (x, y)) = self.on_tile()?;
        let hits = &self.faces.get(&m.pin())?.hits;
        let one = hit_at(hits, x, y)?;
        hits.iter().position(|h| std::ptr::eq(h, one))
    }

    fn tile_top(&self) -> f32 {
        self.high() - BELOW - HEIGHT + self.down() + (HEIGHT - HIGH) / 2.0
    }

    /// Whatever is open above it goes.
    pub fn close_panel(&mut self) {
        self.set_panel(Panel::None);
    }

    /// The module whose card is open; and where the pointer is on that (points, in `Drawn`).
    pub fn open_card(&self) -> Option<(&'static modules::Module, Option<(f32, f32)>)> {
        let Panel::Card(k) = &self.panel else { return None };
        let at = self.pointer.and_then(|(x, y)| Some((self.panel()?, self.hand((x, y)))));
        let at = at.filter(|(r, (x, y))| r.contains(*x, *y)).map(|(r, (x, y))| (x - r.x + ROUND_CARD, y - r.y + ROUND_CARD));
        Some((modules::of(k)?, at))
    }

    pub fn set_card(&mut self, c: Drawn) {
        self.drawn_card = Some(c);
        self.dirty = true;
    }

    /// What this program offers in its menu: as much as fits.
    pub fn set_jumps(&mut self, key: &str, all: Vec<Jump>, text: &mut TextEngine) {
        if self.panel != Panel::Menu(Some(key.into())) {
            return; // (another one was opened meanwhile)
        }
        let room = ((self.room.1 - 60.0 - if self.edge.stands() { 0.0 } else { UNDER * self.zoom }) / LINE).max(0.0) as usize;
        let mut lines = 5; // (its own, below)
        let mut some: Vec<Jump> = Vec::new();
        for j in all {
            let new = some.last().is_none_or(|l| l.kind != j.kind);
            let more = if new { 2 } else { 1 };
            if some.len() < JUMPS.1 && some.iter().filter(|o| o.kind == j.kind).count() < JUMPS.0 && lines + more <= room {
                lines += more;
                some.push(j);
            }
        }
        let half = self.size().0 / 2.0;
        let end = self.panel_place().map(|r| r.x + r.w - half);
        let under = |d: &Dock| d.pointer.and_then(|(x, y)| d.key_at(x, y));
        let before = under(self);
        let longest = some.iter().map(|j| text.width(&j.title, 9.5, false)).fold(0.0, f32::max);
        let most = MENU_WIDE.1.min(self.room.0 - 40.0).max(MENU_WIDE.0);
        let wide = (longest + 1.0 + 24.0 + 2.0 * MENU_PAD).ceil().clamp(MENU_WIDE.0, most);
        self.resize(|d| (d.jumps, d.menu_end, d.menu_wide) = (some, end, wide));
        self.shifted = under(self) != before;
    }

    /// Files are held over the Dock at this place, or no longer.
    pub fn files_at(&mut self, at: Option<(f32, f32)>, now: Instant) {
        if at.is_some() {
            self.set_panel(Panel::None);
        }
        self.dirty |= self.files != at.is_some();
        self.files = at.is_some();
        self.set_pointer(at, now);
    }

    /// Where files would go when they are let go now.
    pub fn target(&self) -> Option<Target> {
        let (x, y) = self.pointer.filter(|_| self.files)?;
        let e = &self.entries[self.icon_at(x, y)?];
        match () {
            _ if e.is_bin() => Some(Target::Bin),
            _ if !e.is_program() => None,
            _ => Some(Target::Program(e.program.key.clone())),
        }
    }

    pub fn set_background(&mut self, all: Vec<Program>) {
        self.resize(|d| d.background = Some(all));
    }

    fn set_panel(&mut self, p: Panel) {
        if self.panel != p {
            if self.panel == Panel::Add {
                self.close_add();
            }
            self.drawn_card = None;
            self.resize(|d| (d.panel, d.jumps, d.menu_end, d.shifted) = (p, Vec::new(), None, false));
            // (they would be old the next time)
            self.cards.iter_mut().for_each(|c| c.picture = None);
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

    /// What is in the open folder or group.
    fn contents(&self) -> &[Program] {
        match &self.panel {
            Panel::Group(k) => self.entries.iter().find(|e| e.program.key == *k).map_or(&[], |e| &e.members),
            _ => self.background.as_deref().unwrap_or_default(),
        }
    }

    /// How many of these are shown.
    fn inside(&self) -> usize {
        self.contents().len().min(COLUMNS * ROWS)
    }

    /// The lines of the open menu.
    fn items(&self) -> Vec<Item> {
        let Panel::Menu(key) = &self.panel else { return Vec::new() };
        let mut all = Vec::new();
        for (i, j) in self.jumps.iter().enumerate() {
            if i == 0 || self.jumps[i - 1].kind != j.kind {
                all.push(Item::Head(i));
            }
            all.push(Item::Jump(i));
        }
        if let Some(e) = self.entries.iter().find(|e| Some(&e.program.key) == key.as_ref() && !e.is_fixed()) {
            if e.is_group() {
                return vec![Item::Apart, Item::Add, Item::Settings];
            }
            if e.is_module() {
                let page = modules::of(&e.program.key).and_then(|m| m.page).map(|_| Item::Page);
                return page.into_iter().chain([Item::Unpin, Item::Add, Item::Tasks, Item::Settings]).collect();
            }
            all.push(if e.windows > 0 { Item::Again } else { Item::Open });
            all.push(if e.pinned { Item::Unpin } else { Item::Pin });
            if let Some(s) = &self.alone {
                all.push(if s.contains(&e.program.key) { Item::Flies } else { Item::Still });
            }
            if e.windows > 0 {
                all.push(Item::Close);
            }
        }
        all.extend([Item::Add, Item::Tasks, Item::Settings]);
        all
    }

    fn panel_size(&self) -> (f32, f32) {
        match (&self.panel, self.inside()) {
            (Panel::None, _) => (0.0, 0.0),
            (Panel::Menu(_), _) => (if self.jumps.is_empty() { MENU_W } else { self.menu_wide }, self.items().len() as f32 * LINE + 2.0 * MENU_PAD),
            (Panel::Preview(_), _) => {
                let (n, w) = (self.cards.len() as f32, self.card_width());
                (n * (w + AROUND) + AROUND, TITLE + 4.0 + (w - 8.0) * SHAPE + 2.0 * AROUND)
            }
            (Panel::Add, _) => self.add_size(),
            (Panel::Card(k), _) => modules::of(k).and_then(|m| m.card_size()).unwrap_or_default(),
            (Panel::Folder | Panel::Group(_), 0) => (NAME_W - 20.0, 44.0),
            (Panel::Folder | Panel::Group(_), n) => (n.min(COLUMNS) as f32 * CELL.0 + 2.0 * PAD, n.div_ceil(COLUMNS) as f32 * CELL.1 + 2.0 * PAD),
        }
    }

    /// The window's height now.
    fn high(&self) -> f32 {
        let name = if self.edge.stands() { NAME_W } else { NAME };
        let least = WINDOW + name / self.zoom;
        if self.panel == Panel::None { least } else { least.max(self.panel_room().1 + UNDER + 6.0) }
    }

    /// The panel's size along the Dock and away from it, in the Dock's own points.
    fn panel_room(&self) -> (f32, f32) {
        let (w, h) = self.panel_size();
        let (w, h) = (w / self.zoom, h / self.zoom);
        if self.edge.stands() { (h, w) } else { (w, h) }
    }

    /// What is open, on the window in the screen's points.
    fn panel(&self) -> Option<Rect> {
        Some(scaled(self.edge.out(self.panel_place()?, self.high()), self.zoom))
    }

    /// Where a place on the Dock is in a panel.
    fn hand(&self, (x, y): (f32, f32)) -> (f32, f32) {
        let p = self.edge.out(Rect::new(x, y, 0.0, 0.0), self.high());
        (p.x * self.zoom, p.y * self.zoom)
    }

    /// What is open, above its icon.
    fn panel_place(&self) -> Option<Rect> {
        let key = match &self.panel {
            Panel::None => return None,
            Panel::Folder => Some(FOLDER),
            Panel::Add => None,
            Panel::Card(key) => Some(key.as_str()),
            Panel::Group(key) => Some(key.as_str()),
            Panel::Menu(key) => key.as_deref(),
            Panel::Preview(key) => Some(key.as_str()),
        };
        if self.away.at >= 0.5 {
            return None;
        }
        let ((w, h), all) = (self.panel_room(), self.size().0);
        // (where its icon is at rest: it stays there while the pointer moves)
        let rooms = self.cells();
        let from = match key {
            Some(k) => spots(&rooms, None).0[self.entries.iter().position(|e| e.program.key == k)?].x,
            // (it is almost as wide as the Dock: in the middle)
            None if self.panel == Panel::Add => 0.0,
            None => self.menu_at,
        };
        let from = self.menu_end.filter(|_| self.edge.stands()).map_or(from - w / 2.0, |end| end - w);
        let x = (all / 2.0 + from).clamp(6.0, (all - w - 6.0).max(6.0));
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

    /// Which program of the open folder, line of the menu, or window is at this place.
    fn part_at(&self, x: f32, y: f32) -> Option<usize> {
        let (r, (x, y)) = (self.panel()?, self.hand((x, y)));
        match self.panel {
            Panel::Folder | Panel::Group(_) => (0..self.inside()).find(|i| Dock::cell(r, *i).contains(x, y)),
            Panel::Preview(_) => (0..self.cards.len()).find(|i| self.card(r, *i).contains(x, y)),
            Panel::Add => self.add_part_at(r, x, y),
            Panel::Card(_) => {
                let hits = &self.drawn_card.as_ref().filter(|_| r.contains(x, y))?.hits;
                let one = hit_at(hits, x - r.x + ROUND_CARD, y - r.y + ROUND_CARD)?;
                hits.iter().position(|h| std::ptr::eq(h, one))
            }
            _ => self.items().iter().enumerate().position(|(i, l)| Dock::line(r, i).contains(x, y) && !matches!(l, Item::Head(_))),
        }
    }

    /// Whether the window in use lies over the Dock's place (pixels of the whole desktop).
    pub fn covered_at(&mut self, place: Area, screen: Area) {
        let here = |w: &&crate::shell::Win| !w.minimised && w.area.meets(&screen);
        let used = self.state.windows.iter().find(|w| Some(w.id) == self.state.front);
        // (while another screen is used: what was used last on this one)
        let front = match used {
            Some(w) if !w.minimised && !here(&w) => self.state.windows.iter().find(here),
            w => w,
        };
        let over = front.is_some_and(|w| !w.minimised && w.area.meets(&place));
        let too_large = front.is_some_and(|w| if self.edge.stands() { w.area.w > self.free.w } else { w.area.h > self.free.h });
        self.covered = match self.hide {
            Hide::Smart => over,
            Hide::Auto => true,
            Hide::Never => over && too_large,
        };
    }

    /// The window in use is on this screen, or nobody knows where it is.
    pub fn in_use_on(&self, screen: Area) -> bool {
        let used = self.state.windows.iter().find(|w| Some(w.id) == self.state.front);
        used.is_none_or(|w| w.area.meets(&screen))
    }

    /// It comes to another screen, where the pointer called it: up from the edge, and it stays as after a call.
    pub fn arrive(&mut self, now: Instant) {
        self.set_panel(Panel::None);
        (self.pointer, self.waits) = (None, None);
        (self.called, self.left) = (true, Some(now));
        self.away = Glide { at: 1.0, speed: 0.0 };
        self.dirty = true;
    }

    /// Someone uses it: it is not to go anywhere.
    pub fn is_held(&self) -> bool {
        self.keys.on || self.carried().is_some() || self.dragged.is_some()
    }

    /// A program fills the whole screen: not even the edge calls the Dock.
    pub fn set_full(&mut self, full: bool) {
        self.full = full;
    }

    /// The window's size (the Dock's own points).
    pub fn window_size(&self) -> (f32, f32) {
        let (w, h) = self.size();
        if self.edge.stands() { (h, w) } else { (w, h) }
    }

    /// ... along the Dock and away from it.
    fn size(&self) -> (f32, f32) {
        (self.width.max(200.0), self.high())
    }

    /// The Dock at rest on its window.
    pub fn resting(&self) -> Rect {
        let w = self.entries.iter().filter(|e| !e.going).map(|e| self.wide(e).unwrap_or(ICON) + GAP).sum::<f32>() - GAP + 2.0 * EDGE;
        self.edge.out(Rect::new((self.size().0 - w) / 2.0, self.high() - BELOW - HEIGHT, w, HEIGHT), self.high())
    }

    /// Where the icon of a program is at rest, or that of its group (on the window, its own points).
    pub fn icon_at_rest(&self, key: &str) -> Option<Rect> {
        let i = self.entries.iter().position(|e| e.has(key))?;
        let cells: Vec<Cell> = self.entries.iter().map(|e| Cell { room: if e.going { 0.0 } else { 1.0 }, wide: self.wide(e) }).collect();
        let x = self.size().0 / 2.0 + spots(&cells, None).0[i].x;
        let foot = self.high() - BELOW - DOTS - 5.0;
        Some(self.edge.out(Rect::new(x - ICON / 2.0, foot - ICON, ICON, ICON), self.high()))
    }

    /// How far it reaches from the screen's edge at rest (its own points).
    pub fn thickness() -> f32 {
        HEIGHT + 2.0 * BELOW
    }

    /// The size at which all icons fit: `zoom`, or less when there are too many for this length
    /// of the screen's edge (points).
    pub fn fits(&mut self, zoom: f32, along: f32) -> f32 {
        if !self.edge.stands() {
            self.make_room(zoom, along);
        }
        let cells: Vec<Cell> = self.entries.iter().map(|e| Cell { room: 1.0, wide: self.wide(e) }).collect();
        zoom.min(along / (layout::widest(&cells) + 24.0))
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Whether the pointer has to be looked for at the screen's edge.
    pub fn waits_at_edge(&self) -> bool {
        self.covered && !self.full && !self.called && !self.entries.is_empty()
    }

    pub fn at_edge(&mut self, there: bool, now: Instant) {
        match (there, self.waits) {
            (true, None) => self.waits = Some(now),
            (true, Some(since)) if now >= since + RESTS => (self.called, self.left, self.waits) = (true, Some(now), None),
            (true, _) => {}
            (false, _) => self.waits = None,
        }
    }

    pub fn set_pointer(&mut self, at: Option<(f32, f32)>, now: Instant) {
        let at = at.map(|p| self.edge.back(p, self.high()));
        // (what is carried follows the pointer all over the screen: `carry_to`)
        if self.carried().is_some() || self.begin_carry(at).is_some() {
            return;
        }
        // (the window reaches above the Dock: only what is on it counts)
        self.drag_out(at);
        let on = at.filter(|(x, y)| self.shape().is_some_and(|r| r.contains(*x, *y)) || self.icon_at(*x, *y).is_some() || self.at_panel(*x, *y) || self.dragged.is_some());
        if on.is_some() {
            self.left = None;
        } else if self.pointer.is_some() {
            self.left = Some(now);
        }
        self.dirty |= self.pointer != on;
        self.shifted &= self.pointer == on;
        self.pointer = on;
        // (under the pointer in the panel the icons below rest; one that reaches up there is still an icon)
        self.above = on.is_some_and(|(x, y)| y < self.high() - BELOW - HEIGHT && self.at_panel(x, y) && self.icon_at(x, y).is_none());
        if let Some((x, _)) = on.filter(|_| !self.above) {
            self.along = x - self.size().0 / 2.0;
            if !self.is_fixed_now() && !self.drifts {
                self.middle = self.along;
            }
            self.drag(now);
        }
    }

    /// A program that is held in an open group and pulled off it is an icon of its own again.
    fn drag_out(&mut self, at: Option<(f32, f32)>) -> Option<()> {
        let ((x, y), Panel::Group(group)) = (at?, self.panel.clone()) else { return None };
        let key = self.pressed.as_ref()?.0.strip_prefix(INSIDE)?.to_string();
        // (also towards the Dock: there is some room between them)
        if self.panel_place()?.contains(x, y) {
            return None;
        }
        let before = (self.pins(), self.keys_now());
        self.take_out(&group, &key)?;
        self.set_panel(Panel::None);
        (self.pressed, self.dragged) = (Some((key, self.along)), Some(before));
        Some(())
    }

    /// Move the held icon to where the pointer is.
    fn drag(&mut self, now: Instant) {
        let Some((key, from)) = self.pressed.clone() else { return };
        let Some(at) = self.entries.iter().position(|e| e.program.key == key) else { return };
        if self.dragged.is_none() {
            // (a preview opens by itself: it makes way; what was opened with a click stays)
            if (self.along - from).abs() < DRAG || !matches!(self.panel, Panel::None | Panel::Preview(_)) {
                return;
            }
            self.set_panel(Panel::None);
            self.dragged = Some((self.pins(), self.keys_now()));
        }
        // (what is under the pointer is what would be there at rest)
        let (over, part) = layout::under(&self.cells(), self.along);
        // past the middle of another one it takes its place; over the middle it may join it
        let fits = |e: &Entry| (e.is_program() || e.is_group()) && e.members.len() < COLUMNS * ROWS;
        let can = over != at && self.entries[at].is_program() && fits(&self.entries[over]);
        // (where it can't, half the way is enough, and a little less)
        let beside = if can { BESIDE } else { 0.51 };
        let to = match over.cmp(&at) {
            std::cmp::Ordering::Greater if part < 1.0 - beside => over - 1,
            std::cmp::Ordering::Less if part > beside => over + 1,
            _ => over,
        };
        let middle = over != to && (BESIDE..=1.0 - BESIDE).contains(&part);
        let onto = (middle && can).then(|| self.entries[over].program.key.clone());
        if self.onto.as_ref().map(|(k, _)| k) != onto.as_ref() {
            (self.onto, self.joins) = (onto.map(|k| (k, now)), false);
            self.dirty = true;
        }
        if to != at {
            self.rearrange(|d| {
                let e = d.entries.remove(at);
                d.entries.insert(to, e);
            });
        }
    }

    /// On the open panel, or on the way there from its icon.
    fn at_panel(&self, x: f32, y: f32) -> bool {
        self.panel_place().is_some_and(|f| Rect { h: f.h + UNDER, ..f }.contains(x, y))
    }

    /// Something to tell from everything else that is at this place.
    fn key_at(&self, x: f32, y: f32) -> Option<String> {
        if let Some(i) = self.part_at(x, y) {
            // (by what it is: the list may change before the button is let go)
            return match self.panel {
                Panel::Folder | Panel::Group(_) => Some(INSIDE.to_string() + &self.contents().get(i)?.key),
                Panel::Preview(_) => Some(format!("window {} {}", self.cards.get(i)?.id, self.on_cross(i, x, y))),
                Panel::Add => self.add_key(i),
                Panel::Card(_) => Some(format!("card: {}", self.drawn_card.as_ref()?.hits.get(i)?.label)),
                _ => Some(format!("menu: {:?}", self.items().get(i)?)),
            };
        }
        self.icon_at(x, y).map(|i| self.entries[i].program.key.clone())
    }

    fn on_cross(&self, i: usize, x: f32, y: f32) -> bool {
        let (x, y) = self.hand((x, y));
        self.panel().is_some_and(|p| Dock::cross(self.card(p, i)).contains(x, y))
    }

    pub fn set_finger(&mut self, on: bool) {
        self.finger = on;
    }

    /// Whether someone wants as little movement as possible.
    pub fn set_still(&mut self, on: bool) {
        self.still = on;
    }

    pub fn press(&mut self) {
        self.rests = None;
        self.let_carried_go(); // (a release may have been lost)
        (self.dragged, self.onto, self.joins) = (None, None, false);
        self.on_button = self.button_at();
        self.take_hold();
        self.pressed = self.pointer.filter(|_| !self.shifted).and_then(|(x, y)| self.key_at(x, y)).map(|k| (k, self.along));
    }

    /// Let go: a click, when it is still the same thing, or the end of moving an icon.
    pub fn release(&mut self) -> Option<Act> {
        if self.carried().is_some() {
            return self.end_carry();
        }
        let (was, _) = self.pressed.take()?;
        if let Some(before) = self.dragged.take() {
            self.dirty = true;
            let joins = std::mem::take(&mut self.joins);
            match self.onto.take() {
                Some((onto, _)) if joins => self.join(&was, &onto),
                Some((onto, _)) => self.take_place(&was, &onto), // (only a moment over it)
                None => None,
            };
            return self.moved(before);
        }
        let (x, y) = self.pointer?;
        let same = self.key_at(x, y)? == was && self.button_at() == self.on_button;
        same.then(|| self.click(x, y)).flatten()
    }

    /// The other button: the menu of what is there.
    pub fn menu(&mut self) -> Option<Act> {
        let (x, y) = self.pointer.filter(|(x, y)| self.part_at(*x, *y).is_none())?;
        self.menu_at = self.along;
        self.menu_of(self.icon_at(x, y).filter(|i| !self.entries[*i].is_fixed()))
    }

    /// Open or close the menu of this icon, or of the Dock itself.
    fn menu_of(&mut self, i: Option<usize>) -> Option<Act> {
        let e = i.map(|i| &self.entries[i]);
        let (key, asks) = (e.map(|e| e.program.key.clone()), e.is_some_and(Entry::is_program));
        let new = Panel::Menu(key);
        self.set_panel(if self.panel == new { Panel::None } else { new });
        match &self.panel {
            Panel::Menu(Some(k)) if asks => Some(Act::Jumps(k.clone())),
            _ => None,
        }
    }

    fn start(&mut self, key: String) -> Option<Act> {
        if let Some(e) = self.entry(&key) {
            e.starts = e.windows == 0;
        }
        Some(Act::Open(key))
    }

    fn click(&mut self, x: f32, y: f32) -> Option<Act> {
        if let Some(i) = self.part_at(x, y) {
            let r = self.panel()?;
            let on_card = self.hand((x, y));
            return self.use_part(i, self.on_cross(i, x, y), Some((on_card.0 - r.x + ROUND_CARD, on_card.1 - r.y + ROUND_CARD)));
        }
        let key = self.icon_at(x, y).map(|i| self.entries[i].program.key.clone())?;
        if let Some(i) = self.button_at() {
            let (_, (x, y)) = self.on_tile()?;
            return Some(Act::Do(self.faces.get(&key)?.hits.get(i)?.action(x, y)));
        }
        self.use_icon(key)
    }

    /// A part of what is open above the Dock is pressed: `cross`: the one that closes a window;
    /// `at`: where on a card, or None: in the middle.
    fn use_part(&mut self, i: usize, cross: bool, at: Option<(f32, f32)>) -> Option<Act> {
        if matches!(self.panel, Panel::Preview(_)) {
            let id = self.cards.get(i)?.id;
            if cross {
                return Some(Act::Close(vec![Do::Close(id)])); // (the others stay in sight)
            }
            self.set_panel(Panel::None);
            return Some(Act::Window(self.turned(id).unwrap_or(Do::Show(id))));
        }
        if self.panel == Panel::Add {
            return self.add_click(i);
        }
        if let Panel::Card(_) = self.panel {
            let h = self.drawn_card.as_ref()?.hits.get(i)?;
            let (x, y) = at.unwrap_or((h.rect.x + h.rect.w / 2.0, h.rect.y + h.rect.h / 2.0));
            let a = h.action(x, y);
            if matches!(a, Action::GoTo(_)) {
                self.set_panel(Panel::None); // (the notch opens)
            }
            return Some(Act::Do(a));
        }
        self.choose(i)
    }

    /// An icon is pressed, or a widget beside its own buttons.
    fn use_icon(&mut self, key: String) -> Option<Act> {
        if key == BIN {
            self.set_panel(Panel::None);
            return Some(Act::Bin);
        }
        if modules::is_module(&key) {
            let m = modules::of(&key)?;
            let new = Panel::Card(key);
            let opens = m.card_size().is_some() && self.panel != new;
            self.set_panel(if opens { new } else { Panel::None });
            return m.card_size().is_none().then_some(Act::Tap(m));
        }
        if key == FOLDER {
            let open = self.panel != Panel::Folder;
            self.set_panel(if open { Panel::Folder } else { Panel::None });
            return open.then_some(Act::Look);
        }
        if self.entries.iter().any(|e| e.program.key == key && e.is_group()) {
            let new = Panel::Group(key);
            self.set_panel(if self.panel == new { Panel::None } else { new });
            return None;
        }
        self.set_panel(Panel::None);
        self.quiet = Some(key.clone());
        self.show_or_start(key)
    }

    fn show_or_start(&mut self, key: String) -> Option<Act> {
        match self.click_on(&key) {
            Some(d) => Some(Act::Window(d)),
            // (its card is out: that goes back, and the program is not started twice)
            None => match self.here.iter().find(|h| is_launch(h.0) && same(&h.2, &key)) {
                Some(h) => Some(Act::Recall(h.0)),
                None => self.start(key),
            },
        }
    }

    /// Something in the panel was clicked.
    fn choose(&mut self, i: usize) -> Option<Act> {
        let (items, panel) = (self.items(), self.panel.clone());
        let jumps = self.jumps.clone();
        let inside = self.contents().get(i).map(|p| p.key.clone());
        self.set_panel(Panel::None);
        let key = match panel {
            Panel::Menu(key) => key,
            Panel::Group(_) => return self.show_or_start(inside?),
            _ => return Some(Act::Open(inside?)),
        };
        match (items.get(i)?, key) {
            (Item::Jump(i), _) => jumps.get(*i).cloned().map(Act::Jump),
            (Item::Head(_), _) => None,
            (Item::Settings, _) => Some(Act::Settings),
            (Item::Tasks, _) => Some(Act::Do(Action::TaskManager)),
            (Item::Add, _) => self.open_add(),
            (Item::Page, Some(k)) => modules::of(&k)?.page.map(|p| Act::Do(Action::GoTo(p))),
            (Item::Open | Item::Again, Some(k)) => self.start(k),
            (Item::Close, Some(k)) => Some(Act::Close(self.state.of(&k).map(|w| Do::Close(w.id)).collect())),
            (Item::Apart, Some(k)) => self.take_apart(&k).map(|_| Act::Pins),
            (how @ (Item::Still | Item::Flies), Some(k)) => Some(Act::Still(k, *how == Item::Still)),
            (pin, Some(k)) => {
                let e = self.entry(&k)?;
                e.pinned = *pin == Item::Pin;
                e.going = !e.pinned && e.windows == 0;
                Some(Act::Pins)
            }
            (_, None) => None,
        }
    }

    /// How wide a widget is along the Dock; None: an icon.
    fn wide(&self, e: &Entry) -> Option<f32> {
        self.full(e, e.small)
    }

    fn full(&self, e: &Entry, small: bool) -> Option<f32> {
        e.is_module().then(|| modules::of(&e.program.key).map_or(HIGH, |m| m.wide(!small && !self.edge.stands())))
    }

    fn cells(&self) -> Vec<Cell> {
        // (one that is new has its size at once)
        let now = |e: &Entry, w: f32| if e.long.at > 0.0 { e.long.at } else { w };
        self.entries.iter().map(|e| Cell { room: e.room.at.clamp(0.0, 1.0), wide: self.wide(e).map(|w| now(e, w)) }).collect()
    }

    fn all(&self) -> (Vec<Spot>, (f32, f32)) {
        let mid = self.size().0 / 2.0;
        let (mut icons, (a, b)) = spots(&self.cells(), Some((self.middle, self.grown.at)));
        icons.iter_mut().zip(&self.entries).for_each(|(s, e)| s.x += mid + e.shift.at);
        (icons, (a + mid, b + mid))
    }

    /// How far down it has gone.
    fn down(&self) -> f32 {
        self.away.at.clamp(0.0, 1.0) * (HEIGHT + BELOW + 2.0)
    }

    /// The Dock as it is drawn now.
    fn shape(&self) -> Option<Rect> {
        let (icons, (a, b)) = self.all();
        (!icons.is_empty() && self.away.at < 1.0).then(|| Rect::new(a, self.high() - BELOW - HEIGHT + self.down(), b - a, HEIGHT + BELOW))
    }

    fn icon_at(&self, x: f32, y: f32) -> Option<usize> {
        let foot = self.high() - BELOW - DOTS - 5.0 + self.down();
        self.all().0.iter().zip(&self.entries).position(|(s, e)| {
            let top = if e.is_module() { self.tile_top() } else { foot - s.size };
            (x - s.x).abs() <= s.size / 2.0 + GAP / 2.0 && y >= top - 2.0 && y < self.high()
        }).filter(|i| self.away.at < 0.5 && !self.entries[*i].going)
    }

    /// Where it takes clicks.
    pub fn click_areas(&self) -> Vec<Rect> {
        let Some(r) = self.shape() else { return Vec::new() };
        let up = if self.grown.at > 0.0 { ICON * GROWS } else { 0.0 };
        let dock = Rect::new(r.x, r.y - up, r.w, r.h + up);
        let all = std::iter::once(dock).chain(self.panel_place().map(|f| Rect { h: f.h + 8.0, ..f }));
        all.map(|r| self.edge.out(r, self.high())).collect()
    }

    pub fn step(&mut self, now: Instant) -> Step {
        // (what begins to move now does so with this very picture)
        let dt = self.last.map_or(FRAME, |l| now.saturating_duration_since(l)).as_secs_f32().min(0.05);
        if self.called && self.pointer.is_none() && self.left.is_none_or(|l| now >= l + STAYS) {
            self.called = false;
        }
        // (a little longer than the Dock itself: one looks for something in it)
        let lingers = if matches!(self.panel, Panel::Preview(_)) { LINGERS } else { 3 * STAYS };
        if self.panel != Panel::None && !self.keys.on && self.carried().is_none() && self.pointer.is_none() && self.left.is_none_or(|l| now >= l + lingers) {
            self.set_panel(Panel::None);
        }
        let look = self.look_after_previews(now);
        if self.pointer.is_none() {
            self.quiet = None;
        }
        if matches!(&self.panel, Panel::Group(k) if !self.entries.iter().any(|e| e.program.key == *k)) {
            self.set_panel(Panel::None);
        }
        let joins = self.onto.as_ref().filter(|_| !self.joins && self.dragged.is_some()).map(|(_, since)| *since + JOINS);
        if joins.is_some_and(|t| now >= t) {
            (self.joins, self.dirty) = (true, true);
        }
        let joins = joins.filter(|t| now < *t);
        let flies = self.catch(now);
        let shown = !self.full && !self.entries.is_empty() && (self.keys.on || self.carried().is_some() || !self.covered || self.called || self.panel != Panel::None || self.pointer.is_some() || flies.is_some());
        let grown = match () {
            _ if !shown || self.above => 0.0,
            // (a card flies to where an icon is now)
            _ if self.is_fixed_now() => self.grown.at,
            _ if self.pointer.is_some() => 1.0,
            _ if flies.is_some() => CATCHES,
            _ => 0.0,
        };
        let mut moving = self.scroll(dt);
        moving |= self.away.step(if shown { 0.0 } else { 1.0 }, SLIDES, 0.01, dt);
        moving |= self.grown.step(grown, SWELLS, 0.004, dt);
        if self.is_fixed_now() {
            self.drifts = true;
        } else if self.drifts {
            self.middle += (self.along - self.middle) * (1.0 - (-SWELLS * dt).exp());
            if (self.along - self.middle).abs() < 0.5 || self.grown.at < 0.01 {
                (self.middle, self.drifts) = (self.along, false);
            }
            moving = true;
        }
        let long: Vec<Option<f32>> = self.entries.iter().map(|e| self.wide(e)).collect();
        for (e, to) in self.entries.iter_mut().zip(long) {
            if let Some(w) = to {
                if e.long.at == 0.0 || self.still {
                    e.long = Glide { at: w, speed: 0.0 };
                }
                moving |= e.long.step(w, ROOMS, 0.2, dt);
            }
            moving |= e.room.step(if e.going { 0.0 } else { 1.0 }, ROOMS, 0.004, dt);
            moving |= e.shift.step(0.0, ROOMS, 0.2, dt);
        }
        // (only as long as the pointer is still on it: else letting go does nothing)
        let down = self.pressed.as_ref().filter(|_| self.dragged.is_none()).map(|(k, _)| k.clone());
        let down = down.filter(|k| self.pointer.is_some_and(|(x, y)| self.key_at(x, y).as_ref() == Some(k)));
        for e in &mut self.entries {
            let on = down.as_ref() == Some(&e.program.key);
            moving |= if on || self.still { e.held.step(on as u8 as f32, HOLDS, 0.01, dt) } else { e.held.swing(0.0, dt) };
            moving |= e.swell.swing(0.0, dt);
            moving |= e.back.step(0.0, if e.fades { SWELLS / 2.0 } else { SETTLES }, 0.002, dt);
        }
        for e in &mut self.entries {
            if !e.starts && e.since.is_none() {
                continue;
            }
            // (a card has grown out of it: it need not hop as well)
            if self.here.iter().any(|h| is_launch(h.0) && e.has(&h.2)) {
                (e.since, e.lift) = (None, 0.0);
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
        self.entries.retain(|e| !e.going || e.room.at > 0.0);
        // (narrower only when nothing moves: a window that changes its size with every icon would shake)
        // (a name may reach beyond the first or last icon)
        let name = if self.edge.stands() { 60.0 } else { NAME_W / self.zoom };
        let widest = layout::widest(&self.cells());
        let need = (widest - ICON + if self.panel != Panel::None { self.panel_room().0.max(name) + 20.0 } else { name + 8.0 }).ceil();
        // (a menu that became longer reaches further on one side)
        let longer = self.menu_end.filter(|_| self.edge.stands()).map_or(0.0, |end| 2.0 * (self.panel_room().0 - end).max(end) + 14.0);
        let need = need.max(longer.ceil());
        // (never wider than the screen; the panel then moves a little to the side)
        let room = if self.edge.stands() { self.room.1 } else { self.room.0 } / self.zoom;
        let need = need.min(room.max(widest + 24.0));
        if need > self.width || (!moving && self.pointer.is_none() && need < self.width) {
            // (the window grows to both sides)
            if let Some((x, _)) = &mut self.pointer {
                *x += (need.max(200.0) - self.width.max(200.0)) / 2.0;
            }
            self.width = need;
            self.dirty = true;
        }
        self.settle_keys();
        let next = self.next();
        if self.aims.map(|(d, _)| d) != next {
            self.aims = next.map(|d| (d, now));
        }
        let would = self.sleeps_there();
        if self.would.as_ref().map(|w| &w.0) != would.as_ref() {
            self.would = would.map(|k| (k, now));
        }
        let since = [self.aims.map(|a| a.1), self.would.as_ref().map(|w| w.1)].into_iter().flatten();
        let aims = since.map(|t| t + AIMS).filter(|t| now < *t).min();
        self.last = moving.then_some(now);
        let visible = self.away.at < 1.0;
        let redraw = (moving || std::mem::take(&mut self.dirty)) && visible;
        let stays = if self.panel != Panel::None { Some(lingers) } else { self.called.then_some(STAYS) };
        let ends = stays.filter(|_| self.pointer.is_none() && !self.keys.on).and_then(|s| Some(self.left? + s));
        Step { redraw, visible, wake: if moving { Some(now + FRAME) } else { [ends, look, joins, aims, flies].into_iter().flatten().min() } }
    }

    /// All windows that fly now, the last to set out at the end. `here`: these of them fly into
    /// their icons on this Dock, or out of them: the Dock is there for that, and a moment longer.
    pub fn flies(&mut self, all: &[(u64, Way)], here: &[u64], now: Instant) {
        (self.flights, self.told) = (all.to_vec(), (!all.is_empty()).then_some(now));
        let was = std::mem::take(&mut self.here);
        let before = |id: u64| was.iter().find(|(i, ..)| *i == id);
        for id in here {
            let Some((_, way)) = all.iter().find(|(i, _)| i == id) else { continue };
            // (one whose window or icon has gone meanwhile still flies there)
            let key = before(*id).map(|(.., k)| k.clone()).or_else(|| {
                let k = self.launches.iter().find(|l| l.0 == *id).map(|l| &l.1);
                let k = k.or_else(|| Some(&self.state.windows.iter().find(|w| w.id == *id)?.program))?;
                self.entries.iter().any(|e| e.has(k)).then(|| k.clone())
            });
            if let Some(k) = key {
                if before(*id).is_none() && *way == Way::Out && !self.one {
                    self.nudge(&k, SENDS);
                }
                self.here.push((*id, *way, k));
            }
        }
        for (id, way, k) in &was {
            if *way == Way::In && !self.one && !self.here.iter().any(|(i, ..)| i == id) {
                self.nudge(k, TAKES);
            }
        }
        if self.here.is_empty() && !was.is_empty() && self.pointer.is_none() {
            (self.called, self.left) = (true, Some(now));
        }
    }

    /// The icons of these windows are on their way with them: they are not here meanwhile, there is only one of
    /// each. One that comes back is as large as it was brought.
    pub fn lend(&mut self, all: &[u64]) {
        let lent: Vec<String> = self.here.iter().filter(|(id, ..)| all.contains(id)).map(|(.., k)| k.clone()).collect();
        if lent == self.lent {
            return;
        }
        for k in std::mem::replace(&mut self.lent, lent) {
            if self.lent.contains(&k) {
                continue;
            }
            let brought = self.here.iter().any(|(_, way, key)| *key == k && *way == Way::In);
            if let Some(e) = self.entries.iter_mut().find(|e| same(&e.program.key, &k)).filter(|_| !self.still) {
                (e.back, e.fades) = (Glide { at: if brought { LANDED } else { GROWN }, speed: 0.0 }, !brought);
                (e.swell, e.held) = (Glide::default(), Glide::default());
            }
        }
        self.dirty = true;
    }

    /// Windows take their icons along and bring them back: icons don't swing for that, and stay as large as
    /// they are meanwhile.
    pub fn set_one(&mut self, on: bool) {
        self.one = on;
    }

    /// The programs whose windows don't fly. None: no windows fly at all.
    pub fn set_alone(&mut self, all: Option<&[String]>) {
        if self.alone.as_deref() != all {
            self.alone = all.map(<[String]>::to_vec);
        }
    }

    fn is_fixed_now(&self) -> bool {
        self.one && !self.here.is_empty()
    }

    /// Where the icons of windows are now, when the pointer has made them larger; at rest: none.
    pub fn places(&self) -> Vec<(u64, Rect)> {
        if self.grown.at <= 0.0 {
            return Vec::new();
        }
        let icons = self.all().0;
        let place = |key: &str| self.place_of(key, &icons);
        let launches = self.launches.iter().filter_map(|(id, k)| Some((*id, place(k)?)));
        self.state.windows.iter().filter_map(|w| Some((w.id, place(&w.program)?))).chain(launches).collect()
    }

    /// The same for one program, whether it has a window or not.
    pub fn icon_now(&self, key: &str) -> Option<Rect> {
        if self.grown.at <= 0.0 { None } else { self.place_of(key, &self.all().0) }
    }

    fn place_of(&self, key: &str, icons: &[Spot]) -> Option<Rect> {
        let s = icons[self.entries.iter().position(|e| e.has(key))?];
        let foot = self.high() - BELOW - DOTS - 5.0;
        Some(self.edge.out(Rect::new(s.x - s.size / 2.0, foot - s.size, s.size, s.size), self.high()))
    }

    /// This program is being started, and a card may grow out of its icon.
    pub fn launches(&mut self, id: u64, key: &str) {
        self.launches.retain(|l| !same(&l.1, key));
        self.launches.push((id, key.into()));
        // (more than a few at once nobody starts)
        let many = self.launches.len().saturating_sub(8);
        self.launches.drain(..many);
    }

    /// The program with this key that has an icon here and no window, and its own icon.
    pub fn sleeper(&self, key: &str) -> Option<&Program> {
        let e = self.entries.iter().find(|e| e.has(key))?;
        let p = e.members.iter().find(|m| same(&m.key, key)).or(Some(&e.program).filter(|_| e.is_program()))?;
        self.state.of(&p.key).next().is_none().then_some(p)
    }

    /// The program that is likely to be started next: the pointer has been on it for a moment, or presses it.
    pub fn would_start(&self, now: Instant) -> Option<&str> {
        let (key, since) = self.would.as_ref()?;
        let pressed = self.pressed.as_ref().is_some_and(|p| p.0 == *key);
        (pressed || now >= *since + AIMS).then_some(key)
    }

    /// The icon a program has here.
    pub fn face(&self, p: &Program) -> Option<Arc<Art>> {
        self.icon_of(p).cloned()
    }

    /// Something happens to the icon of this program: it swings.
    fn nudge(&mut self, key: &str, speed: f32) {
        if let Some(e) = self.entries.iter_mut().find(|e| e.has(key)).filter(|_| !self.still) {
            e.swell.speed = speed; // (several at once are not more than one)
        }
    }

    /// The icon that waits for a window grows a little. Returns until when at most.
    fn catch(&mut self, now: Instant) -> Option<Instant> {
        let until = self.told? + if self.here.iter().any(|h| is_launch(h.0)) { 2 * FLIGHT } else { FLIGHT };
        if now >= until {
            // (nobody knows what became of them: no icon swings for that)
            self.here.iter_mut().for_each(|(_, way, _)| *way = Way::Out);
            self.flies(&[], &[], now);
            self.lend(&[]);
            return None;
        }
        let (.., key) = self.here.last()?;
        // (not while icons are large somewhere else: they would jump)
        if let Some(i) = self.entries.iter().position(|e| e.has(key)).filter(|_| self.pointer.is_none() && !self.one && self.grown.at < 0.02) {
            self.along = spots(&self.cells(), None).0[i].x;
            self.middle = self.along;
        }
        Some(until)
    }

    /// A window that is on its way turns around when it is clicked.
    fn turned(&self, id: u64) -> Option<Do> {
        let (_, way) = self.flights.iter().find(|(i, _)| *i == id)?;
        Some(if *way == Way::Out { Do::Minimise(id) } else { Do::Show(id) })
    }

    /// What a click on a program does with its windows.
    fn click_on(&self, key: &str) -> Option<Do> {
        let flies = self.flights.iter().rev().find(|(id, _)| self.state.of(key).any(|w| w.id == *id));
        flies.and_then(|(id, _)| self.turned(*id)).or_else(|| self.state.click(key))
    }

    /// What a click would do with a window, where the pointer is now.
    fn next(&self) -> Option<Do> {
        let (x, y) = self.pointer.filter(|_| !self.files && !self.shifted && self.dragged.is_none())?;
        if let Some(i) = self.part_at(x, y) {
            let card = self.cards.get(i).filter(|_| matches!(self.panel, Panel::Preview(_)) && !self.on_cross(i, x, y))?;
            return self.turned(card.id).or(Some(Do::Show(card.id)));
        }
        let e = self.entries.get(self.icon_at(x, y)?).filter(|e| e.is_program())?;
        self.click_on(&e.program.key)
    }

    /// The program without a window whose icon the pointer is on.
    fn sleeps_there(&self) -> Option<String> {
        let (x, y) = self.pointer.filter(|(x, y)| !self.files && !self.shifted && self.dragged.is_none() && self.part_at(*x, *y).is_none())?;
        let e = self.entries.get(self.icon_at(x, y)?).filter(|e| e.is_program() && e.windows == 0 && !e.starts)?;
        Some(e.program.key.clone())
    }

    /// The same, once the pointer has been there for a moment: a click is likely.
    pub fn expects(&self, now: Instant) -> Option<Do> {
        self.aims.filter(|(_, since)| now >= *since + AIMS).map(|(d, _)| d)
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
        let h = self.high();
        let (icons, (a, b)) = self.all();
        if icons.is_empty() {
            return None;
        }
        let on = |x: f32, y: f32, w: f32, h: f32| self.edge.out(Rect::new(x, y, w, h), self.high());
        let (down, w) = (self.down(), b - a);
        let top = h - BELOW - HEIGHT + down;
        let r = on(a, top, w, HEIGHT);
        theme::liquid(p, th, (r.x, r.y, r.w, r.h), ROUND, self.glass.as_deref().map(|g| (g, self.glass_at)));
        let foot = h - BELOW - DOTS - 5.0 + down;
        let into = self.target();
        for (e, s) in self.entries.iter().zip(&icons).filter(|(_, s)| s.size > 1.0) {
            let held = self.dragged.is_some() && self.pressed.as_ref().is_some_and(|(k, _)| *k == e.program.key);
            // (it stands on its foot, but is pressed down around its middle)
            if e.is_module() {
                self.draw_tile(p, th, e, s, if held { 5.0 } else { 0.0 });
                continue;
            }
            let (size, up) = (s.size * e.swelled(), s.size * (SHRINKS * e.held.at + e.back.at) / 2.0 + if held { 5.0 } else { e.lift });
            let r = on(s.x - size / 2.0, foot - size - up, size, size);
            let dark = DARKENS * e.held.at.clamp(0.0, 1.0);
            let seen = if self.lent.iter().any(|k| same(k, &e.program.key)) { 0.0 } else { e.room.at.clamp(0.0, 1.0) * e.faded() };
            let takes = match &into {
                Some(Target::Program(k)) => *k == e.program.key,
                Some(Target::Bin) => e.is_bin(),
                None => false,
            };
            if takes || self.joins && self.onto.as_ref().is_some_and(|(k, _)| *k == e.program.key) {
                // (what is held goes into this one when it is let go)
                p.round_rect(r.x - 4.0, r.y - 4.0, r.w + 8.0, r.h + 8.0, r.w * 0.28, th.accents.control, if th.style.is_clear() { 0.30 } else { 0.55 });
            }
            match self.icon_of(&e.program) {
                _ if e.is_folder() => self.draw_small(p, th, r, seen, self.background.as_deref().unwrap_or_default(), 4),
                _ if e.is_bin() => draw_bin(p, th, r, seen),
                _ if e.is_group() => self.draw_small(p, th, r, seen, &e.members, e.members.len()),
                Some(art) if dark > 0.0 => p.sticker(&darker(art.at(size * p.scale), dark), r.x, r.y, size, seen),
                Some(art) => p.sticker(art.at(size * p.scale), r.x, r.y, size, seen),
                None => {
                    ground(p, th, r, size * 0.24, seen);
                    let first: String = e.program.name.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_default();
                    let high = size * 0.36;
                    p.text(&first, r.x + size / 2.0, r.y + size / 2.0 - high * 0.8, high, true, th.text, seen, None, crate::draw::Align::Center);
                }
            }
            // (the others have a plate)
            if dark > 0.0 && (e.is_fixed() || e.is_group() || self.icon_of(&e.program).is_none()) {
                p.round_rect(r.x, r.y, r.w, r.h, r.w * 0.24, (0.0, 0.0, 0.0), dark * seen);
            }
            // a dot for each window, up to three; bright for the program in use
            let n = e.windows.min(3);
            let (colour, size) = if e.front { (th.accents.control, 2.2) } else { (th.dim, 1.8) };
            for i in 0..n {
                let d = on(s.x + (i as f32 - (n as f32 - 1.0) / 2.0) * 6.0, foot + DOTS - 1.0, 0.0, 0.0);
                p.circle(d.x, d.y, size, colour, seen);
            }
        }
        let mut at = on(a - 5.0, top - 4.0, w + 10.0, h - top + 5.0);
        let mut also = |r: Rect| {
            let (x, y) = (at.x.min(r.x), at.y.min(r.y));
            at = Rect::new(x, y, (at.x + at.w).max(r.x + r.w) - x, (at.y + at.h).max(r.y + r.h) - y);
        };
        for (s, _) in icons.iter().zip(&self.entries).filter(|(_, e)| !e.is_module()) {
            let (side, up) = (s.size * SWINGS / 2.0 + 1.0, s.size * SWINGS + HOP.0 + 1.0);
            also(on(s.x - s.size / 2.0 - side, foot - s.size - up, s.size + 2.0 * side, s.size + up + 1.0));
        }
        // (what is written is as large as elsewhere on the screen, whatever the Dock's size)
        let z = self.zoom;
        p.scale /= z;
        if let Some(r) = self.panel() {
            also(scaled(match self.panel {
                Panel::Folder | Panel::Group(_) => self.draw_folder(p, th, r),
                Panel::Preview(_) => self.draw_preview(p, th, r),
                Panel::Add => self.draw_add(p, th, r),
                Panel::Card(_) => self.draw_card(p, th, r),
                _ => self.draw_menu(p, th, r),
            }, 1.0 / z));
        } else if let Some(i) = self.pointer.filter(|_| self.dragged.is_none()).and_then(|(x, y)| self.icon_at(x, y)) {
            also(scaled(self.draw_name(p, th, i, &icons[i], foot, self.grown.at.clamp(0.0, 1.0)), 1.0 / z));
        } else if let Some(i) = self.icon_in_use() {
            also(scaled(self.draw_name(p, th, i, &icons[i], foot, 1.0), 1.0 / z));
        }
        if let Some(r) = self.draw_keys(p, th) {
            also(scaled(r, 1.0 / z));
        }
        p.scale *= z;
        Some(at)
    }

    /// A widget: its picture, as the app has drawn it.
    fn draw_tile(&self, p: &mut Painter, th: &Theme, e: &Entry, s: &Spot, up: f32) {
        let seen = e.room.at.clamp(0.0, 1.0);
        let k = seen * (1.0 - 0.4 * SHRINKS * e.held.at);
        let (w, h) = (s.size * (1.0 - 0.4 * SHRINKS * e.held.at), HIGH * k);
        let r = self.edge.out(Rect::new(s.x - w / 2.0, self.tile_top() - up + (HIGH - h) / 2.0, w, h), self.high());
        match self.faces.get(&e.program.key) {
            Some(f) => {
                let (pw, ph) = (f.picture.width() as f32 / p.scale, f.picture.height() as f32 / p.scale);
                if (pw - r.w).abs() * p.scale < 1.5 && (ph - r.h).abs() * p.scale < 1.5 {
                    // (on whole pixels: it has the right size already)
                    let whole = |v: f32| (v * p.scale).round() / p.scale;
                    p.picture(&f.picture, whole(r.x), whole(r.y), pw, ph, 0.0, seen);
                } else {
                    p.picture(&f.picture, r.x, r.y, r.w, r.h, 0.0, seen);
                }
            }
            None => ground(p, th, r, modules::tile::ROUND, seen),
        }
        if e.held.at > 0.0 {
            p.round_rect(r.x, r.y, r.w, r.h, modules::tile::ROUND * k, (0.0, 0.0, 0.0), 0.5 * DARKENS * e.held.at.clamp(0.0, 1.0));
        }
    }

    /// The icon of a folder or group: what is in it, small. `n`: how many there are at least.
    fn draw_small(&self, p: &mut Painter, th: &Theme, r: Rect, a: f32, all: &[Program], n: usize) {
        ground(p, th, r, r.w * 0.24, a);
        let (one, gap) = (r.w * 0.32, r.w * 0.12);
        // (two stand in the middle)
        let down = if n <= 2 { (one + gap) / 2.0 } else { 0.0 };
        for i in 0..n.min(4) {
            let (x, y) = (r.x + gap + (i % 2) as f32 * (one + gap), r.y + gap + down + (i / 2) as f32 * (one + gap));
            match all.get(i).and_then(|b| self.icon_of(b)) {
                Some(art) => p.sticker(art.at(one * p.scale), x, y, one, a),
                None => p.round_rect(x, y, one, one, one * 0.3, th.faint, 0.6 * a),
            }
        }
    }

    fn draw_folder(&self, p: &mut Painter, th: &Theme, f: Rect) -> Rect {
        theme::plate(p, th, (f.x, f.y, f.w, f.h), 18.0, None);
        let mid = crate::draw::Align::Center;
        if self.inside() == 0 {
            let text = if self.background.is_some() { t("dock.no_background") } else { "…" };
            p.text(text, f.x + f.w / 2.0, f.y + f.h / 2.0 - 8.0, 9.5, false, th.dim, 1.0, Some(f.w - 20.0), mid);
        }
        let over = self.pointer.and_then(|(x, y)| self.part_at(x, y));
        for (i, one) in self.contents().iter().take(self.inside()).enumerate() {
            let c = Dock::cell(f, i);
            let (text, dim) = if over == Some(i) { mark(p, th, Rect::new(c.x + 2.0, c.y + 1.0, c.w - 4.0, c.h - 2.0), 10.0) } else { (th.text, th.dim) };
            let (x, y) = (c.x + (c.w - 38.0) / 2.0, c.y + 8.0);
            match self.icon_of(one) {
                Some(art) => p.sticker(art.at(38.0 * p.scale), x, y, 38.0, 1.0),
                None => p.round_rect(x, y, 38.0, 38.0, 9.0, th.control, 1.0),
            }
            if self.panel != Panel::Folder && self.state.windows.iter().any(|w| same(&w.program, &one.key)) {
                p.circle(c.x + c.w / 2.0, c.y + 4.0, 1.8, dim, 1.0); // (it runs)
            }
            p.text(&one.name, c.x + c.w / 2.0, c.y + 51.0, 8.0, false, text, 1.0, Some(c.w - 10.0), mid);
        }
        Rect::new(f.x - 5.0, f.y - 5.0, f.w + 10.0, f.h + 10.0)
    }

    /// A module's card, as the app has drawn it.
    fn draw_card(&self, p: &mut Painter, th: &Theme, r: Rect) -> Rect {
        let out = Rect::new(r.x - ROUND_CARD, r.y - ROUND_CARD, r.w + 2.0 * ROUND_CARD, r.h + 2.0 * ROUND_CARD);
        match &self.drawn_card {
            Some(c) => {
                // (on whole pixels: it has the right size already)
                let whole = |v: f32| (v * p.scale).round() / p.scale;
                let (w, h) = (c.picture.width() as f32 / p.scale, c.picture.height() as f32 / p.scale);
                p.picture(&c.picture, whole(out.x), whole(out.y), w, h, 0.0, 1.0);
            }
            None => theme::plate(p, th, (r.x, r.y, r.w, r.h), 22.0, None),
        }
        Rect::new(out.x - 1.0, out.y - 1.0, out.w + 2.0, out.h + 2.0)
    }

    /// The windows of a program. The live pictures are laid over it by the system.
    fn draw_preview(&self, p: &mut Painter, th: &Theme, r: Rect) -> Rect {
        theme::plate(p, th, (r.x, r.y, r.w, r.h), 16.0, None);
        let icon = match &self.panel {
            Panel::Preview(k) => self.entries.iter().find(|e| e.program.key == *k).and_then(|e| e.program.icon.as_ref()),
            _ => None,
        };
        let at = self.pointer.and_then(|(x, y)| Some((self.part_at(x, y)?, self.hand((x, y)))));
        for (i, card) in self.cards.iter().enumerate() {
            let c = self.card(r, i);
            let over = at.is_some_and(|(o, _)| o == i);
            let (text, dim) = if over { mark(p, th, c, 10.0) } else { (th.text, th.dim) };
            let room = c.w - 14.0 - if over { 22.0 } else { 0.0 };
            p.text(&card.title, c.x + 7.0, c.y + 5.0, 8.5, false, text, 1.0, Some(room), crate::draw::Align::Left);
            if over {
                let x = Dock::cross(c);
                let on = at.is_some_and(|(_, (px, py))| x.contains(px, py));
                let (red, sign) = th.blocks.map_or((th.accents.calendar, th.on_accent), |b| (b.calendar.fill, b.calendar.text));
                if on {
                    p.circle(x.x + 10.0, x.y + 10.0, 9.0, red, 1.0);
                }
                p.icon(crate::draw::Icon::Close, x.x + 5.0, x.y + 5.0, 10.0, if on { sign } else { dim }, 1.0);
            }
            let b = self.picture(c);
            p.round_rect(b.x, b.y, b.w, b.h, 6.0, if over { th.bg_top } else { th.control }, if over { 0.45 } else { 0.7 });
            if let Some(pic) = card.picture.as_ref().filter(|_| !card.minimised) {
                // (on whole pixels: it has the right size already)
                let (w, h) = (pic.width() as f32 / p.scale, pic.height() as f32 / p.scale);
                let whole = |v: f32| (v * p.scale).round() / p.scale;
                p.picture(pic, whole(b.x + (b.w - w) / 2.0), whole(b.y + (b.h - h) / 2.0), w, h, 4.0, 1.0);
            } else if card.minimised || cfg!(unix) {
                // (no picture of one that was put away, or without a compositor)
                let size = (b.h * 0.55).min(48.0);
                if let Some(art) = icon {
                    p.sticker(art.at(size * p.scale), b.x + (b.w - size) / 2.0, b.y + (b.h - size) / 2.0, size, if card.minimised { 0.6 } else { 1.0 });
                }
            }
        }
        Rect::new(r.x - 5.0, r.y - 5.0, r.w + 10.0, r.h + 10.0)
    }

    fn draw_menu(&self, p: &mut Painter, th: &Theme, m: Rect) -> Rect {
        theme::plate(p, th, (m.x, m.y, m.w, m.h), 14.0, None);
        let over = self.pointer.and_then(|(x, y)| self.part_at(x, y));
        let items = self.items();
        for (i, item) in items.iter().enumerate() {
            let r = Dock::line(m, i);
            if matches!(item, Item::Head(_)) {
                p.text(item.label(&self.jumps), r.x + 12.0, r.y + 11.0, 8.0, true, th.dim, 1.0, Some(r.w - 24.0), crate::draw::Align::Left);
                continue;
            }
            // (a line between what the program offers and what the Dock does)
            if i > 0 && matches!(items[i - 1], Item::Jump(_)) && !matches!(item, Item::Jump(_)) {
                apart(p, th, r);
            }
            let text = if over == Some(i) { mark(p, th, r, 8.0).0 } else { th.text };
            p.text(item.label(&self.jumps), r.x + 12.0, r.y + 7.0, 9.5, false, text, 1.0, Some(r.w - 24.0), crate::draw::Align::Left);
        }
        Rect::new(m.x - 5.0, m.y - 5.0, m.w + 10.0, m.h + 10.0)
    }

    fn draw_name(&self, p: &mut Painter, th: &Theme, i: usize, s: &Spot, foot: f32, seen: f32) -> Rect {
        let (name, z) = (&self.entries[i].program.name, self.zoom);
        let (w, h) = ((p.text_width(name, 9.5, true) + 22.0).min(NAME_W - 10.0), NAME - 2.0);
        let (along, up) = if self.edge.stands() { (h / z, w / z) } else { (w / z, h / z) };
        let x = (s.x - along / 2.0).clamp(0.0, (self.size().0 - along).max(0.0));
        let top = if self.entries[i].is_module() { self.tile_top() } else { foot - s.size };
        let r = scaled(self.edge.out(Rect::new(x, top - 8.0 - up, along, up), self.high()), z);
        // (as `theme::plate`, but it comes softly, and an icon that hops may be below it)
        p.round_rect(r.x, r.y, r.w, r.h, 12.0, th.bg_top, seen * if th.style.is_clear() { 0.95 } else { 1.0 });
        p.frame(r.x + 0.4, r.y + 0.4, r.w - 0.8, r.h - 0.8, 11.6, 0.8, th.edge, th.edge_alpha * seen);
        p.text(name, r.x + r.w / 2.0, r.y + 4.0, 9.5, true, th.text, seen, Some(r.w - 16.0), crate::draw::Align::Center);
        Rect::new(r.x - 1.0, r.y - 1.0, r.w + 2.0, r.h + 2.0)
    }

    /// Get the letters of its names ready: the first time takes longer.
    pub fn warm_up(&self, text: &mut TextEngine) {
        for e in &self.entries {
            text.width(&e.program.name, 9.5, true);
        }
    }
}

fn scaled(r: Rect, k: f32) -> Rect {
    Rect::new(r.x * k, r.y * k, r.w * k, r.h * k)
}

/// The same picture, but so much darker.
fn darker(art: &Pixmap, by: f32) -> Pixmap {
    let (mut pm, k) = (art.clone(), ((1.0 - by) * 256.0) as u32);
    for p in pm.data_mut().as_chunks_mut::<4>().0 {
        *p = [(p[0] as u32 * k >> 8) as u8, (p[1] as u32 * k >> 8) as u8, (p[2] as u32 * k >> 8) as u8, p[3]];
    }
    pm
}

/// What a folder, the bin and a program without an icon stand on.
fn ground(p: &mut Painter, th: &Theme, r: Rect, round: f32, a: f32) {
    let (c, solid) = if th.style.is_clear() { (th.text, 0.12) } else { (th.control, 1.0) };
    p.round_rect(r.x, r.y, r.w, r.h, round, c, solid * a);
}

fn draw_bin(p: &mut Painter, th: &Theme, r: Rect, a: f32) {
    ground(p, th, r, r.w * 0.24, a);
    // on a square of 16
    let k = r.w / 16.0;
    let mut part = |x: f32, y: f32, w: f32, h: f32, round: f32, colour, a: f32| p.round_rect(r.x + x * k, r.y + y * k, w * k, h * k, round * k, colour, a);
    part(6.6, 3.0, 2.8, 1.6, 0.7, th.text, 0.85 * a);
    part(3.6, 4.0, 8.8, 1.3, 0.6, th.text, 0.85 * a);
    part(4.5, 5.9, 7.0, 7.2, 1.3, th.text, 0.85 * a);
    for x in [6.2, 7.7, 9.2] {
        part(x, 7.3, 0.6, 4.4, 0.3, th.control, a);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell::tests::{state, win};
    use tiny_skia::Pixmap;

    pub(super) struct Run {
        pub d: Dock,
        pub t: Instant,
    }

    impl Run {
        pub fn new(s: State) -> Run {
            let mut d = Dock::new();
            d.set(s);
            let mut r = Run { d, t: Instant::now() };
            r.ms(600);
            r
        }

        /// Returns the last step.
        pub fn ms(&mut self, ms: u64) -> Step {
            let mut last = self.d.step(self.t);
            for _ in 0..ms / 10 {
                self.t += Duration::from_millis(10);
                last = self.d.step(self.t);
            }
            last
        }

        pub fn point(&mut self, i: usize) -> (f32, f32) {
            let cells = self.d.cells();
            let before: f32 = cells[..i].iter().map(|c| c.full() + GAP).sum();
            let at = (self.d.resting().x + EDGE + cells[i].full() / 2.0 + before, self.d.high() - BELOW - HEIGHT / 2.0);
            self.d.set_pointer(Some(at), self.t);
            self.ms(300);
            at
        }
    }

    fn window(d: Do) -> Option<Act> {
        Some(Act::Window(d))
    }

    pub(super) fn three() -> State {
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
        assert_eq!(r.d.click(x, r.d.high() - BELOW - HEIGHT - 10.0), window(Do::Minimise(1)));
        assert_eq!(r.d.click(2.0, 2.0), None);
        // pressed and let go on the same one
        r.d.press();
        assert_eq!(r.d.release(), window(Do::Minimise(1)));
        // ... and on another one: it was moved there, not clicked
        r.d.press();
        let other = middle(&r, 0.0);
        r.d.set_pointer(Some(other), r.t);
        assert_eq!([r.d.release(), r.d.release()], [Some(Act::Pins), None]);
        r.d.set_pointer(Some((2.0, 2.0)), r.t);
        assert!(r.ms(400).wake.is_none() && r.d.all().0.iter().all(|s| s.size == ICON));
    }

    #[test]
    fn steps_aside_and_comes_when_called() {
        let mut r = Run::new(three());
        r.d.covered_at(SCREEN, SCREEN);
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
        r.d.covered_at(Area { x: 0, y: 700, ..SCREEN }, SCREEN);
        assert!(r.ms(400).visible);
        r.d.set_full(true);
        r.d.covered_at(SCREEN, SCREEN);
        assert!(!r.ms(400).visible && !r.d.waits_at_edge());
    }

    #[test]
    fn comes_up_on_another_screen() {
        let mut r = Run::new(three());
        r.d.set_place(Edge::Bottom, 1.0, Hide::Smart, (1280.0, 800.0), SCREEN);
        r.d.covered_at(SCREEN, SCREEN);
        assert!(!r.ms(600).visible);
        r.d.arrive(r.t);
        assert!(!r.d.waits_at_edge(), "it is called already");
        assert!(r.ms(300).visible && !r.d.is_held());
        // a window covers its place there, too: it goes when nobody wants it
        assert!(!r.ms(1500).visible);
        // where none does it stays
        r.d.covered_at(Area { x: 0, y: 700, ..SCREEN }, SCREEN);
        r.d.arrive(r.t);
        assert!(r.ms(3000).visible);
    }

    /// A window that is put away with its own button pours into its icon, not into nothing.
    #[test]
    fn is_there_for_a_window_that_flies() {
        for hide in [Hide::Smart, Hide::Auto] {
            let mut r = Run::new(three()); // c, b, a
            r.d.set_place(Edge::Bottom, 1.0, hide, (1280.0, 800.0), SCREEN);
            r.d.covered_at(SCREEN, SCREEN);
            assert!(!r.ms(600).visible);
            r.d.flies(&[(2, Way::In)], &[2], r.t);
            assert!(r.d.step(r.t).visible, "at once");
            r.ms(200);
            assert!(r.d.away.at < 0.1, "it is there before the window is");
            r.ms(200);
            let all = r.d.all().0;
            assert!(r.d.away.at == 0.0 && all[1].size > ICON * 1.35, "its icon is waiting: {:?}", all[1]);
            assert!((all[1].x - r.d.size().0 / 2.0).abs() < 0.5 && (all[0].size - all[2].size).abs() < 0.5, "and stays in its place");
            // (however long that takes)
            assert!(r.ms(1500).visible && !r.d.click_areas().is_empty());
            r.d.flies(&[], &[], r.t);
            let s = r.ms(300);
            assert!(s.visible && s.wake.is_some() && r.d.grown.at < 0.02, "a moment longer, and calm again");
            let s = r.ms(700);
            assert_eq!((s.visible, s.wake), (false, None));
        }
    }

    #[test]
    fn flights_that_are_none_of_its_business() {
        let mut r = Run::new(three());
        // over a full-screen program nothing comes
        r.d.covered_at(SCREEN, SCREEN);
        r.d.set_full(true);
        r.ms(600);
        r.d.flies(&[(2, Way::In)], &[2], r.t);
        assert!(!r.ms(300).visible);
        r.d.flies(&[], &[], r.t);
        assert!(!r.ms(300).visible);
        r.d.set_full(false);
        r.ms(1000);
        // a window without an icon here, and one that flies to another Dock
        for here in [&[77][..], &[]] {
            r.d.flies(&[(77, Way::In)], here, r.t);
            assert!(!r.ms(300).visible);
            r.d.flies(&[], &[], r.t);
            assert!(!r.ms(300).visible);
        }
        // nobody says that it is over
        r.d.flies(&[(1, Way::In)], &[1], r.t);
        assert!(r.ms(2000).visible && !r.ms(3000).visible && r.ms(100).wake.is_none());
        assert!(r.d.flights.is_empty(), "and a click is an ordinary one again");
        // told again, as when it turns around, it has as long as at first
        r.d.flies(&[(1, Way::In)], &[1], r.t);
        r.ms(2000);
        r.d.flies(&[(1, Way::Out)], &[1], r.t);
        assert!(r.ms(2000).visible && !r.ms(2000).visible);
        // it is there anyway: then it stays, and with the pointer on it nothing changes
        r.d.covered_at(Area { x: 0, y: 700, ..SCREEN }, SCREEN);
        r.ms(600);
        r.d.flies(&[(1, Way::In)], &[1], r.t);
        r.point(0);
        let with = r.d.all().0;
        r.d.flies(&[], &[], r.t);
        assert_eq!(r.d.all().0, with);
        r.d.set_pointer(None, r.t);
        assert!((0..100).all(|_| r.ms(20).visible));
    }

    /// A program that hides beside the clock when it is put away takes its icon along: the Dock
    /// stays all the same until the window is there. It went, and then came up once more.
    #[test]
    fn stays_when_the_icon_goes() {
        let mut r = Run::new(three());
        r.d.covered_at(SCREEN, SCREEN);
        r.ms(600);
        r.d.flies(&[(2, Way::In)], &[2], r.t);
        let mut seen = Vec::new();
        for i in 0..250 {
            match i {
                8 => r.d.set(state(vec![win(1, "a", false), win(3, "c", true), win(4, "c", false)], Some(1))),
                // (told again meanwhile)
                60 => r.d.flies(&[(2, Way::In), (9, Way::In)], &[2], r.t),
                120 => r.d.flies(&[], &[], r.t),
                _ => {}
            }
            r.ms(10);
            seen.push(r.d.away.at);
        }
        assert_eq!(keys(&r), ["c", "a"]);
        assert!(seen[40..165].iter().all(|a| *a == 0.0), "it is there all the time, and a moment longer: {seen:?}");
        assert!(seen[165..].windows(2).all(|p| p[1] >= p[0]) && seen[249] == 1.0, "then it goes, once");
    }

    /// An icon goes down when it is pressed, and springs back when it is let go, or left.
    #[test]
    fn an_icon_feels_a_press() {
        let mut r = Run::new(three());
        r.ms(300);
        let (b, a) = (middle(&r, 1.0), middle(&r, 2.0));
        r.d.set_pointer(Some(b), r.t);
        r.ms(400);
        let held = |r: &Run| r.d.entries.iter().map(|e| e.held.at).collect::<Vec<_>>();
        assert_eq!(held(&r), [0.0; 3]);
        r.d.press();
        r.ms(70);
        assert!(r.d.entries[1].held.at > 0.8, "a short click is seen, too");
        r.ms(300);
        assert_eq!(held(&r), [0.0, 1.0, 0.0]);
        assert!((r.d.entries[1].swelled() - (1.0 - SHRINKS)).abs() < 0.001);
        assert_eq!(r.ms(300).wake.filter(|w| *w <= r.t + FRAME), None, "nothing moves while it is held");
        // off it, letting go does nothing: it says so
        r.d.set_pointer(Some((b.0, b.1 - 300.0)), r.t);
        r.ms(600);
        assert_eq!(held(&r), [0.0; 3]);
        r.d.set_pointer(Some(b), r.t);
        r.ms(400);
        r.d.release();
        let seen: Vec<f32> = (0..60).map(|_| { r.ms(10); r.d.entries[1].swelled() }).collect();
        assert!(seen.iter().any(|s| *s > 1.002) && seen.iter().all(|s| *s < 1.05), "a little too far: {seen:?}");
        assert_eq!(seen[59], 1.0);
        // one that is dragged is lifted, not pressed
        r.d.set_pointer(Some(a), r.t);
        r.d.press();
        r.ms(200);
        r.d.set_pointer(Some((a.0 - 20.0, a.1)), r.t);
        r.ms(600);
        assert!(r.d.dragged.is_some() && held(&r) == [0.0; 3]);
    }

    /// A program that starts as a card: its icon is away with that and doesn't hop, a second click calls it back,
    /// and once the card has given up the icon hops.
    #[test]
    fn a_program_grows_out_of_its_icon() {
        let mut r = Run::new(three());
        r.d.set_one(true);
        r.d.set_pins(&["x", "a"].map(String::from), &[program("x"), program("a")]);
        r.ms(600);
        assert!(r.d.others("x").contains(&"a".to_string()) && !r.d.others("x").contains(&"x".to_string()));
        assert!(r.d.sleeper("x").is_some_and(|p| p.key == "x") && r.d.sleeper("a").is_none() && r.d.sleeper("y").is_none());
        // the pointer rests on it, or it is pressed at once
        let (x, y) = r.point(0);
        assert_eq!(r.d.would_start(r.t), Some("x"));
        r.d.set_pointer(None, r.t);
        r.ms(300);
        assert_eq!(r.d.would_start(r.t), None);
        r.d.set_pointer(Some((x, y)), r.t);
        r.d.step(r.t);
        assert_eq!(r.d.would_start(r.t), None);
        r.d.press();
        assert_eq!(r.d.would_start(r.t), Some("x"));
        assert_eq!(r.d.release(), Some(Act::Open("x".into())));
        let id = crate::launch::number();
        r.d.launches(id, "x");
        r.d.flies(&[(id, Way::Out)], &[id], r.t);
        r.d.lend(&[id]);
        r.ms(200);
        assert_eq!((r.d.lent.clone(), r.d.entries[0].lift), (vec!["x".to_string()], 0.0));
        assert!(r.d.places().iter().any(|p| p.0 == id) && r.d.icon_now("x") == r.d.places().iter().find(|p| p.0 == id).map(|p| p.1));
        assert_eq!(r.d.click(x, y), Some(Act::Recall(id)));
        // it goes back, and is there again
        r.d.flies(&[(id, Way::In)], &[id], r.t);
        r.ms(300);
        assert_eq!(r.d.entries[0].lift, 0.0);
        r.d.lend(&[]);
        r.d.flies(&[], &[], r.t);
        r.ms(200);
        assert!(r.d.entries[0].lift > 2.0 && r.d.lent.is_empty());
        assert_eq!(r.d.click(x, y), Some(Act::Open("x".into())), "as if it had never been");
        // its window is there while the card still flies: a click means that
        r.d.flies(&[(id, Way::Out)], &[id], r.t);
        let mut more = three();
        more.windows.push(win(9, "x", false));
        more.programs.push(program("x"));
        more.front = Some(9);
        r.d.set(more);
        r.ms(100);
        assert_eq!(r.d.click(x, y), window(Do::Minimise(9)));
        assert!(r.d.sleeper("x").is_none());
    }

    /// With cards there is only one icon: it is away with the window, comes back as large as it was brought, and
    /// swells from there. Meanwhile icons stay as large as they are.
    #[test]
    fn there_is_only_one_icon() {
        let mut r = Run::new(three());
        r.d.set_one(true);
        r.ms(300);
        let (rest, drawn) = (r.d.icon_at_rest(&r.d.entries[1].program.key.clone()).unwrap(), |r: &Run| r.d.places().into_iter().find(|p| p.0 == 2).map(|p| p.1));
        assert_eq!(drawn(&r), None, "at rest");
        // someone presses it: it is larger, and that is where the window flies to
        let b = middle(&r, 1.0);
        r.d.set_pointer(Some(b), r.t);
        r.ms(500);
        let large = drawn(&r).unwrap();
        assert!(large.w > rest.w * 1.1 && (large.y + large.h - rest.y - rest.h).abs() < 1.0, "{large:?} {rest:?}");
        r.d.flies(&[(2, Way::In)], &[2], r.t);
        r.d.lend(&[2]);
        assert_eq!(r.d.lent.len(), 1);
        // (the pointer goes away: the icon's place stays)
        r.d.set_pointer(None, r.t);
        r.ms(400);
        assert_eq!((drawn(&r), r.d.entries[1].swell), (Some(large), Glide::default()));
        r.d.lend(&[]);
        assert!((r.d.entries[1].swelled() - crate::card::LANDS as f32).abs() < 0.001 && r.d.entries[1].faded() == 1.0);
        r.d.flies(&[], &[], r.t);
        let mut last = 0.0;
        for _ in 0..150 {
            r.ms(10);
            let now = r.d.entries[1].swelled();
            assert!(now >= last && now <= 1.0, "{last} {now}");
            last = now;
        }
        assert_eq!(last, 1.0);
        // one that opens leaves its place empty, and then there is one again
        r.d.flies(&[(2, Way::Out)], &[2], r.t);
        r.d.lend(&[2]);
        r.ms(250);
        r.d.lend(&[]);
        assert_eq!(r.d.entries[1].faded(), 0.0);
        r.ms(900);
        assert_eq!((r.d.entries[1].faded(), r.d.entries[1].swelled()), (1.0, 1.0));
        // the pointer goes elsewhere on the Dock meanwhile: what is large glides after it, and what is done there counts
        let (x, y) = middle(&r, 1.0);
        r.d.set_pointer(Some((x, y)), r.t);
        r.ms(400);
        let was = r.d.middle;
        r.d.flies(&[(2, Way::In)], &[2], r.t);
        let far = middle(&r, 2.0);
        r.d.set_pointer(Some(far), r.t);
        r.ms(300);
        assert!(r.d.middle == was && r.d.along > was + 20.0);
        r.d.flies(&[], &[], r.t);
        r.ms(20);
        assert!(r.d.middle > was && r.d.middle < r.d.along);
        r.ms(600);
        assert_eq!((r.d.middle, r.d.drifts), (r.d.along, false));
    }

    /// Its icon ducks when a window sets out, and swells when one lands; then it is as before.
    #[test]
    fn an_icon_sends_and_takes() {
        let run = |r: &mut Run| (0..80).map(|_| { r.ms(10); r.d.entries[1].swell.at }).collect::<Vec<f32>>();
        let ends = |v: &[f32]| (v.iter().copied().fold(0.0, f32::min), v.iter().copied().fold(0.0, f32::max));
        let mut r = Run::new(three());
        r.ms(300);
        r.d.flies(&[(2, Way::Out)], &[2], r.t);
        let v = run(&mut r);
        let (low, high) = ends(&v);
        assert!((-SWINGS..-0.08).contains(&low) && (0.01..0.05).contains(&high), "{low} {high}");
        assert!(v.iter().position(|a| *a == low) < v.iter().position(|a| *a == high) && v[79] == 0.0);
        // there is nothing to take when it is out
        r.d.flies(&[], &[], r.t);
        assert_eq!(ends(&run(&mut r)), (0.0, 0.0));
        // on the way in nothing swings until it is there, also when another one still flies
        r.d.flies(&[(2, Way::In), (3, Way::In)], &[2, 3], r.t);
        assert_eq!(ends(&run(&mut r)), (0.0, 0.0));
        r.d.flies(&[(3, Way::In)], &[3], r.t);
        let (low, high) = ends(&run(&mut r));
        assert!((0.1..SWINGS).contains(&high) && (-0.06..-0.01).contains(&low), "{low} {high}");
        assert_eq!(r.d.entries[0].swell, Glide::default());
        // one that turned around is not taken
        r.d.flies(&[(2, Way::In)], &[2], r.t);
        r.d.flies(&[(2, Way::Out)], &[2], r.t);
        r.d.flies(&[], &[], r.t);
        assert_eq!(ends(&run(&mut r)), (0.0, 0.0));
        // when nobody tells what became of it, nothing swings
        r.d.flies(&[(2, Way::In)], &[2], r.t);
        r.ms(FLIGHT.as_millis() as u64);
        assert_eq!(ends(&run(&mut r)), (0.0, 0.0));
        assert!(r.d.here.is_empty() && r.ms(1000).wake.is_none());
    }

    /// Who wants no movement sees that an icon is held, and nothing swings.
    #[test]
    fn nothing_swings_when_it_is_to_be_still() {
        let mut r = Run::new(three());
        r.d.set_still(true);
        r.point(1);
        r.ms(400);
        r.d.press();
        r.ms(300);
        assert_eq!(r.d.entries[1].held.at, 1.0);
        r.d.release();
        for _ in 0..40 {
            r.ms(10);
            assert!(r.d.entries[1].held.at >= 0.0);
        }
        r.d.flies(&[(2, Way::In)], &[2], r.t);
        r.d.flies(&[], &[], r.t);
        assert_eq!(r.d.entries[1].swell, Glide::default());
    }

    /// It is the same however often one looks, and never flies off.
    #[test]
    fn swings_alike_at_every_rate() {
        let at = |n: u32| { let mut g = Glide { at: 0.0, speed: TAKES }; (0..n).for_each(|_| { g.swing(0.0, 0.1 / n as f32); }); g.at };
        assert!((at(2) - at(24)).abs() < 0.001, "{} {}", at(2), at(24));
        let mut g = Glide { at: 0.0, speed: TAKES };
        let n = (0..200).take_while(|_| g.swing(0.0, 0.05)).count();
        assert!(n < 20 && g == Glide::default());
    }

    #[test]
    fn darker_keeps_its_shape() {
        let mut pm = Pixmap::new(2, 1).unwrap();
        pm.data_mut().copy_from_slice(&[200, 100, 50, 255, 0, 0, 0, 0]);
        assert_eq!(darker(&pm, 0.5).data(), [100, 50, 25, 255, 0, 0, 0, 0]);
    }

    /// A click on a window that is on its way turns it around: the system still says what it was.
    #[test]
    fn a_click_turns_a_window_around() {
        let click = |r: &mut Run, at: (f32, f32)| {
            r.d.set_pointer(Some(at), r.t);
            r.ms(50);
            r.d.press();
            r.d.release()
        };
        // c has two windows, 3 is put away; b's only one is put away, too; a's is in front
        let s = || state(vec![win(1, "a", false), win(2, "b", true), win(3, "c", true), win(4, "c", false)], Some(1));
        let mut r = Run::new(s());
        r.ms(300);
        assert_eq!(keys(&r), ["c", "b", "a"]);
        let icon = |r: &Run, i: f32| middle(r, i);
        let (b, a) = (icon(&r, 1.0), icon(&r, 2.0));
        assert_eq!(click(&mut r, b), window(Do::Show(2)));
        r.d.flies(&[(2, Way::Out)], &[2], r.t);
        assert_eq!(click(&mut r, b), window(Do::Minimise(2)), "it counts as put away until it is there");
        assert_eq!(r.d.expects(r.t).or(r.d.next()), Some(Do::Minimise(2)));
        r.d.flies(&[(2, Way::In)], &[2], r.t);
        assert_eq!(click(&mut r, b), window(Do::Show(2)));
        // it has just set out, and still counts as the one in front; also on a Dock of another screen
        r.d.flies(&[(2, Way::In), (1, Way::In)], &[], r.t);
        assert_eq!(click(&mut r, a), window(Do::Show(1)));
        // over: an ordinary click again
        r.d.flies(&[], &[], r.t);
        assert_eq!([click(&mut r, b), click(&mut r, a)], [window(Do::Show(2)), window(Do::Minimise(1))]);
        // of several windows the one that flies is meant, on the icon and among the pictures above it
        r.d.flies(&[(3, Way::Out)], &[3], r.t);
        let c = icon(&r, 0.0);
        assert_eq!(click(&mut r, c), window(Do::Minimise(3)));
        let mut r = Run::new(s());
        r.d.set_previews(true, 1280.0);
        for (i, what) in [(0, Do::Minimise(3)), (1, Do::Show(4))] {
            r.d.flies(&[(3, Way::Out)], &[3], r.t);
            r.point(1);
            r.ms(500);
            r.point(0);
            r.ms(500);
            assert_eq!(r.d.panel, Panel::Preview("c".into()));
            let card = r.d.card(r.d.panel().unwrap(), i);
            assert_eq!(click(&mut r, (card.x + 20.0, card.y + 60.0)), window(what));
        }
        // one that is in a group
        let mut r = Run::new(s());
        r.d.set_pins(&["group:b|x".to_string()], &[program("b"), program("x")]);
        r.ms(600);
        r.d.flies(&[(2, Way::Out)], &[2], r.t);
        let g = icon(&r, 0.0);
        assert_eq!(click(&mut r, g), None);
        r.ms(200);
        let c = Dock::cell(r.d.panel().unwrap(), 0);
        assert_eq!(click(&mut r, (c.x + c.w / 2.0, c.y + c.h / 2.0)), window(Do::Minimise(2)));
    }

    /// Sent back on the way, nothing jumps, and nothing turns around at once.
    #[test]
    fn turns_around_softly() {
        let mut r = Run::new(three());
        let look = |r: &mut Run, n: usize| -> Vec<(f32, f32)> {
            (0..n).map(|_| {
                r.t += Duration::from_millis(10);
                r.d.step(r.t);
                (r.d.away.at, r.d.grown.at)
            }).collect()
        };
        let mut all = look(&mut r, 3);
        for (n, over) in [(8, true), (6, false), (12, true), (4, false), (3, true), (60, false)] {
            let place = if over { SCREEN } else { Area { x: 0, y: 700, ..SCREEN } };
            r.d.covered_at(place, SCREEN);
            r.d.pointer = (!over).then(|| (r.d.size().0 / 2.0, r.d.high() - 30.0));
            all.extend(look(&mut r, n));
        }
        let steps = |of: fn(&(f32, f32)) -> f32| -> Vec<f32> { all.windows(2).map(|p| of(&p[1]) - of(&p[0])).collect() };
        for (name, s) in [("away", steps(|p| p.0)), ("grown", steps(|p| p.1))] {
            assert!(s.iter().any(|d| *d > 0.03) && s.iter().any(|d| *d < -0.03), "{name} went both ways: {s:?}");
            assert!(s.iter().all(|d| d.abs() < 0.13) && s.windows(2).all(|p| (p[1] - p[0]).abs() < 0.1), "{name}: {s:?}");
        }
        assert_eq!((r.d.away.at, r.d.grown.at), (0.0, 1.0));
        // what is told to move does so with the next picture
        r.d.pointer = None;
        r.d.covered_at(SCREEN, SCREEN);
        r.d.step(r.t);
        assert!(r.d.away.at > 0.0 && r.d.grown.at < 1.0);
    }

    #[test]
    fn a_click_is_expected() {
        let mut r = Run::new(three());
        r.d.set_folder(true);
        r.d.set_previews(true, 1280.0);
        r.ms(600);
        for i in 0..3 {
            let (x, y) = middle(&r, i as f32);
            r.d.set_pointer(Some((x, y)), r.t);
            r.ms(30);
            assert_eq!(r.d.expects(r.t), None, "it may only be passing by");
            r.ms(60);
            let e = r.d.expects(r.t).unwrap();
            let mut same = Run::new(three());
            assert_eq!(same.d.show_or_start(r.d.entries[i].program.key.clone()), Some(Act::Window(e)), "{i}");
        }
        // it looks again for that by itself
        r.ms(1000);
        r.d.set_pointer(Some(middle(&r, 0.0)), r.t);
        let s = r.d.step(r.t);
        assert!(s.wake.is_some_and(|w| w <= r.t + AIMS));
        // a window's picture above its icon, but not the cross on it; and no folder
        r.ms(500);
        assert_eq!(r.d.panel, Panel::Preview("c".into()));
        let c = r.d.card(r.d.panel().unwrap(), 0);
        let mut at = |x: f32, y: f32| {
            r.d.set_pointer(Some((x, y)), r.t);
            r.ms(100);
            r.d.expects(r.t)
        };
        assert_eq!(at(c.x + 20.0, c.y + 60.0), Some(Do::Show(3)));
        let x = Dock::cross(c);
        assert_eq!(at(x.x + 5.0, x.y + 5.0), None);
        r.d.set_pointer(None, r.t);
        r.ms(1000);
        let p = middle(&r, 3.0);
        r.d.set_pointer(Some(p), r.t);
        r.ms(200);
        assert_eq!(r.d.expects(r.t), None);
    }

    /// One is dragged past the others: all of them go where they belong, and none jumps.
    #[test]
    fn icons_glide_to_their_places() {
        let mut r = Run::new(three());
        r.d.set_pins(&["a", "b"].map(String::from), &[program("a"), program("b")]);
        r.ms(600);
        let from = middle(&r, 0.0);
        r.d.set_pointer(Some(from), r.t);
        r.ms(400);
        r.d.press();
        let places = |r: &Run| -> HashMap<String, f32> { r.d.entries.iter().zip(r.d.all().0).map(|(e, s)| (e.program.key.clone(), s.x)).collect() };
        let mut was = places(&r);
        let mut order = Vec::new();
        for i in 1..=70 {
            r.d.set_pointer(Some((from.0 + 2.0 * i as f32, from.1)), r.t);
            r.ms(10);
            let now = places(&r);
            for (k, x) in &now {
                assert!((x - was[k]).abs() < 13.0, "{k} at {i}: {} {x}", was[k]);
            }
            was = now;
            order.push(keys(&r).join(" "));
        }
        order.dedup();
        assert_eq!(order, ["a b c", "b a c", "b c a"]);
        r.d.release();
        r.ms(600);
        assert!(r.d.entries.iter().all(|e| e.shift == Glide::default()));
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
        r.d.set_pins(&["x", "a"].map(String::from), &[program("x"), program("a")]);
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

    /// On Linux the letters may be wider: a tenth of the room stays free.
    #[test]
    fn a_menu_has_room_for_wider_letters() {
        let mut text = TextEngine::new();
        for l in crate::i18n::Lang::ALL {
            crate::i18n::choose(l.code());
            for i in [Item::Open, Item::Again, Item::Pin, Item::Unpin, Item::Close, Item::Still, Item::Flies, Item::Apart, Item::Page, Item::Add, Item::Tasks, Item::Settings] {
                let (w, room) = (text.width(i.label(&[]), 9.5, false), MENU_W - 2.0 * MENU_PAD - 24.0);
                assert!(1.1 * w <= room, "{} {}: {w} of {room}", l.code(), i.label(&[]));
            }
        }
        crate::i18n::choose("en");
    }

    #[test]
    fn the_menu_of_an_icon() {
        let mut r = Run::new(three()); // c (two windows), b, a
        r.point(0);
        r.d.menu();
        assert_eq!(r.d.items(), [Item::Again, Item::Pin, Item::Close, Item::Add, Item::Tasks, Item::Settings]);
        r.d.menu();
        assert_eq!(r.d.panel, Panel::None, "once more puts it away");
        assert_eq!(choose(&mut r, 0, Item::Pin), Some(Act::Pins));
        assert_eq!(r.d.pins(), ["c"]);
        assert_eq!(choose(&mut r, 0, Item::Close), Some(Act::Close(vec![Do::Close(3), Do::Close(4)])));
        assert_eq!(choose(&mut r, 1, Item::Settings), Some(Act::Settings));
        // (where windows fly: this program's don't, or do again)
        r.d.set_alone(Some(&["b".to_string()]));
        assert_eq!(choose(&mut r, 0, Item::Still), Some(Act::Still("c".into(), true)));
        assert_eq!(choose(&mut r, 1, Item::Flies), Some(Act::Still("b".into(), false)));
        r.d.set_alone(None);
        // closed, but pinned; without the pin it goes
        r.d.set(state(vec![win(2, "b", false)], None));
        r.ms(600);
        assert_eq!(keys(&r), ["c", "b"]);
        r.point(0);
        r.d.menu();
        assert_eq!(r.d.items(), [Item::Open, Item::Unpin, Item::Add, Item::Tasks, Item::Settings]);
        r.d.menu();
        assert_eq!(choose(&mut r, 0, Item::Unpin), Some(Act::Pins));
        r.ms(600);
        assert_eq!((keys(&r), r.d.pins().len()), (vec!["b"], 0));
    }

    /// At the sides and in other sizes everything is where it is drawn.
    #[test]
    fn at_every_edge_and_size() {
        let mut text = TextEngine::new();
        for edge in [Edge::Bottom, Edge::Left, Edge::Right] {
            for zoom in [0.7, 1.0, 1.7] {
                let mut r = Run::new(three());
                r.d.set_place(edge, zoom, Hide::Smart, (1280.0, 800.0), SCREEN);
                r.d.set_folder(true);
                r.d.set_background((0..5).map(|i| program(&format!("k{i}"))).collect());
                r.ms(600);
                let (w, h) = r.d.window_size();
                let rest = r.d.resting();
                // it is at its edge, with a little room behind it
                let gap = match edge {
                    Edge::Bottom => h - rest.y - rest.h,
                    Edge::Left => rest.x,
                    Edge::Right => w - rest.x - rest.w,
                };
                assert!((gap - BELOW).abs() < 0.01, "{edge:?} {zoom}: {gap}");
                // the middle of each icon at rest, on the window
                let icon = |r: &Run, i: usize| {
                    let (rest, d) = (r.d.resting(), EDGE + ICON / 2.0 + i as f32 * (ICON + GAP));
                    if edge.stands() { (rest.x + rest.w / 2.0, rest.y + d) } else { (rest.x + d, rest.y + rest.h / 2.0) }
                };
                let p = icon(&r, 1);
                r.d.set_pointer(Some(p), r.t);
                r.ms(300);
                r.d.press();
                assert_eq!(r.d.release(), window(Do::Show(2)), "{edge:?} {zoom}");
                for panel in [Panel::Menu(Some("b".into())), Panel::Folder, Panel::None] {
                    r.d.set_panel(panel.clone());
                    r.ms(500);
                    let (w, h) = r.d.window_size();
                    if let Some(m) = r.d.panel() {
                        // (in the screen's points, whatever the Dock's size)
                        assert!(m.x >= 0.0 && m.y >= 0.0 && m.x + m.w <= w * zoom + 0.1 && m.y + m.h <= h * zoom + 0.1, "{edge:?} {zoom} {panel:?}: {m:?} on {w} x {h}");
                        let size = r.d.panel_size();
                        assert!((m.w - size.0).abs() < 0.01 && (m.h - size.1).abs() < 0.01, "{m:?} {size:?}");
                    }
                    let mut pm = Pixmap::new((w * 1.5 * zoom) as u32 + 1, (h * 1.5 * zoom) as u32 + 1).unwrap();
                    let mut p = Painter::new(pm.as_mut(), 1.5 * zoom, &mut text);
                    let r = r.d.draw(&mut p, &Theme::dark(), true);
                    assert_eq!(p.scale, 1.5 * zoom);
                    assert!(r.2 >= w && r.3 >= h);
                    let (pw, ph) = (pm.width(), pm.height());
                    let ink = |x: u32, y: u32| pm.pixel(x, y).unwrap().alpha() > 60;
                    assert!((0..pw).any(|x| (0..ph).any(|y| ink(x, y))));
                    let clean = (0..pw).all(|x| !ink(x, 0) && !ink(x, ph - 1)) && (0..ph).all(|y| !ink(0, y) && !ink(pw - 1, y));
                    assert!(clean, "{edge:?} {zoom} {panel:?}: cut off");
                }
                // a line of the menu can be chosen
                r.d.set_pointer(Some(icon(&r, 1)), r.t);
                r.d.menu();
                let l = Dock::line(r.d.panel().unwrap(), 1);
                r.d.set_pointer(Some(((l.x + 6.0) / zoom, (l.y + 6.0) / zoom)), r.t);
                r.ms(50);
                r.d.press();
                assert_eq!(r.d.release(), Some(Act::Pins), "{edge:?} {zoom}");
            }
        }
    }

    /// The middle of an icon at rest.
    fn middle(r: &Run, i: f32) -> (f32, f32) {
        let rest = r.d.resting();
        (rest.x + EDGE + ICON / 2.0 + i * (ICON + GAP), rest.y + rest.h / 2.0)
    }

    /// Take the icon at `from` to `to` (icons from the first), hold it there, let go.
    fn carry(r: &mut Run, from: f32, to: f32, hold: u64) -> Option<Act> {
        let p = middle(r, from);
        r.d.set_pointer(Some(p), r.t);
        r.ms(300);
        r.d.press();
        for i in 1..=10 {
            let p = middle(r, from + (to - from) * i as f32 / 10.0);
            r.d.set_pointer(Some(p), r.t);
            r.ms(16);
        }
        r.ms(hold);
        let what = r.d.release();
        r.d.set_pointer(None, r.t);
        r.ms(2000);
        what
    }

    /// The icon with this key; it is there.
    fn at(r: &Run, key: &str) -> usize {
        r.d.entries.iter().position(|e| e.program.key == key).unwrap()
    }

    fn click(r: &mut Run, (x, y): (f32, f32)) -> Option<Act> {
        r.d.set_pointer(Some((x, y)), r.t);
        r.ms(50);
        r.d.press();
        r.d.release()
    }

    /// The part of the open panel with this in its key.
    fn part(r: &Run, what: &str) -> (f32, f32) {
        let p = r.d.panel().unwrap();
        for y in (0..p.h as i32).step_by(6) {
            for x in (0..p.w as i32).step_by(6) {
                let (x, y) = (p.x + x as f32 + 0.5, p.y + y as f32 + 0.5);
                let (a, b) = r.d.edge.back((x, y), r.d.high());
                if r.d.key_at(a, b).is_some_and(|k| k.ends_with(what)) {
                    return (x, y);
                }
            }
        }
        panic!("no {what}");
    }

    /// (the panel moves in its window while the icons below it grow or shrink)
    fn click_part(r: &mut Run, what: &str) -> Option<Act> {
        for _ in 0..3 {
            let to = part(r, what);
            r.d.set_pointer(Some(to), r.t);
            r.ms(400);
        }
        let to = part(r, what);
        click(r, to)
    }

    #[test]
    fn modules_are_pins() {
        let mut r = Run::new(three());
        r.d.set_pins(&["module:clock", "a", "module:mic", "module:of tomorrow"].map(String::from), &["a"].map(program));
        r.ms(600);
        assert_eq!((keys(&r), pins(&r)), (vec!["module:clock", "a", "module:mic", "c", "b"], "module:clock a module:mic".into()));
        assert_eq!(r.d.modules().map(|m| m.key).collect::<Vec<_>>(), ["clock", "mic"]);
        // moved like the others, but never in a group: neither of the two joins the other
        for (from, to) in [(0, 1), (1, 0), (0, 2)] {
            carry(&mut r, from as f32, to as f32, 700);
            assert!(r.d.entries.iter().all(|e| !e.is_group()));
            assert_eq!(r.d.pins().len(), 3);
        }
        // no windows to show, nothing to drop on it
        let i = at(&r, "module:clock");
        let p = r.point(i);
        assert_eq!((r.d.menu(), r.d.items()), (None, vec![Item::Unpin, Item::Add, Item::Tasks, Item::Settings]));
        r.d.set_panel(Panel::None);
        r.d.files_at(Some(p), r.t);
        r.ms(100);
        assert_eq!(r.d.target(), None);
        r.d.files_at(None, r.t);
        assert_eq!(choose(&mut r, i, Item::Unpin), Some(Act::Pins));
        r.ms(600);
        assert!(!pins(&r).contains("clock"));
    }

    #[test]
    fn a_module_opens_its_card_or_does_something() {
        let mut r = Run::new(three());
        r.d.set_pins(&["module:water", "module:mic"].map(String::from), &[]);
        r.ms(600);
        let p = r.point(0);
        assert_eq!(click(&mut r, p), None);
        assert_eq!(r.d.open_card().map(|(m, at)| (m.key, at)), Some(("water", None)));
        let size = r.d.panel().map(|p| (p.w, p.h));
        assert_eq!(size, modules::of("module:water").unwrap().card_size());
        // something on it
        let hit = |a| Hit::new(Rect::new(20.0, 20.0, 40.0, 40.0), crate::ui::HitKind::Click(a), "x");
        r.d.set_card(Drawn { picture: Pixmap::new(8, 8).unwrap(), hits: vec![hit(Action::Drink)], said: Vec::new() });
        let on = |r: &mut Run| {
            for _ in 0..3 {
                let c = r.d.panel().unwrap();
                r.d.set_pointer(Some((c.x + 30.0, c.y + 30.0)), r.t);
                r.ms(400);
            }
            r.d.pointer.unwrap()
        };
        let p = on(&mut r);
        assert_eq!(click(&mut r, p), Some(Act::Do(Action::Drink)));
        assert_eq!(r.d.open_card().and_then(|(_, at)| at), Some((35.0, 35.0)));
        let c = r.d.panel().unwrap();
        assert_eq!(click(&mut r, (c.x + c.w - 5.0, c.y + 5.0)), None);
        assert!(r.d.open_card().is_some(), "it stays");
        // its page: the notch opens, and this makes way
        r.d.set_card(Drawn { picture: Pixmap::new(8, 8).unwrap(), hits: vec![hit(Action::GoTo(crate::pages::PageId::Water))], said: Vec::new() });
        let p = on(&mut r);
        assert!(matches!(click(&mut r, p), Some(Act::Do(Action::GoTo(_)))));
        assert!(r.d.open_card().is_none());
        // once more closes it
        for open in [true, false] {
            let p = r.point(0);
            click(&mut r, p);
            assert_eq!(r.d.open_card().is_some(), open);
        }
        let p = r.point(1);
        assert!(matches!(click(&mut r, p), Some(Act::Tap(m)) if m.key == "mic"));
        assert!(r.d.panel().is_none());
    }

    /// The gallery of widgets and programs: clicked, scrolled, and carried away from it.
    #[test]
    fn things_are_added_and_taken_away() {
        for edge in [Edge::Bottom, Edge::Left, Edge::Right] {
            let mut r = Run::new(three());
            r.d.set_place(edge, 1.0, Hide::Never, (1000.0, 800.0), SCREEN);
            r.d.set_bin(true);
            r.ms(600);
            r.d.show_gallery(r.t);
            r.ms(1000);
            assert_eq!(r.d.panel, Panel::Add, "it waits for the pointer");
            let p = r.d.panel().unwrap();
            let (w, h) = r.d.window_size();
            assert!(p.x >= 0.0 && p.y >= 0.0 && p.x + p.w <= w && p.y + p.h <= h, "{edge:?}: {p:?} in {w} {h}");
            // into the Dock, and away again; the gallery stays
            for want in ["module:clock", ""] {
                assert_eq!(click_part(&mut r, "Dock clock"), Some(Act::Pins));
                r.ms(600);
                assert_eq!((pins(&r).as_str(), &r.d.panel), (want, &Panel::Add));
            }
            assert_eq!(click_part(&mut r, "Desktop clock"), Some(Act::Widget("clock")));
            // programs: they have to be looked up; one that runs is pinned where it is
            assert_eq!(click_part(&mut r, "tab 1"), Some(Act::Apps));
            r.d.set_apps((0..80).map(|i| program(&format!("p{i:02}"))).chain([program("B")]).collect());
            assert!(r.d.wheel(100.0));
            r.ms(1500);
            assert_eq!(click_part(&mut r, "Apps B"), Some(Act::Pins));
            assert_eq!(pins(&r), "b", "known by another spelling");
            r.d.wheel(-100.0);
            r.ms(1500);
            assert_eq!(click_part(&mut r, "p07"), Some(Act::Pins));
            r.ms(600);
            assert_eq!(pins(&r), "b p07");
            // the list is let go with the gallery
            r.d.set_panel(Panel::None);
            r.d.set_apps(vec![program("late")]);
            assert_eq!(r.d.open_add(), Some(Act::Apps));
        }
    }

    /// From the gallery to a place in the Dock, onto the desktop, or back.
    #[test]
    fn something_is_carried_from_the_gallery() {
        use add::Over;
        for edge in [Edge::Bottom, Edge::Left, Edge::Right] {
            let mut r = Run::new(three());
            r.d.set_place(edge, 1.0, Hide::Never, (1000.0, 800.0), SCREEN);
            r.d.set_pins(&["a".to_string()], &["a"].map(program));
            r.ms(600);
            let take = |r: &mut Run, what: &str| {
                r.d.show_gallery(r.t);
                r.ms(500);
                let p = part(r, what);
                r.d.set_pointer(Some(p), r.t);
                r.ms(100);
                r.d.press();
                r.d.set_pointer(Some((p.0 + 5.0, p.1 + 1.0)), r.t);
                assert!(r.d.carried().is_none(), "a click may shake a little");
                r.d.set_pointer(Some((p.0 + 20.0, p.1 + 4.0)), r.t);
                r.ms(200);
                assert_eq!((r.d.carried().map(|c| c.over), &r.d.panel), (Some(Over::Gallery), &Panel::Add), "it stays open meanwhile");
                p
            };
            // let go on the gallery: nothing
            let p = take(&mut r, "Widgets weather");
            r.d.carry_to(p, r.t);
            assert_eq!((r.d.release(), pins(&r).as_str()), (None, "a"));
            // beside everything: the desktop's
            take(&mut r, "Widgets weather");
            r.d.carry_to((-300.0, -300.0), r.t);
            r.ms(300);
            assert_eq!(r.d.panel, Panel::None, "the gallery makes way");
            r.d.carry_to((-300.0, -300.0), r.t);
            let c = r.d.carried().unwrap();
            assert_eq!((c.over, c.kind), (Over::Elsewhere, Some("weather")));
            // over the Dock it has a place there, and gives it up again
            for _ in 0..2 {
                let to = own_middle(&r, "a");
                r.d.carry_to(to, r.t);
                r.ms(300);
                assert!(pins(&r).contains("module:weather") && r.d.carried().is_some_and(|c| c.over == Over::Dock), "{edge:?}: {}", pins(&r));
                r.d.carry_to((-300.0, -300.0), r.t);
                r.ms(600);
                assert_eq!((pins(&r).as_str(), r.d.entries.len()), ("a", 3));
            }
            assert_eq!(r.d.release(), Some(Act::Drop));
            // (one that is there already keeps its place)
            r.d.set_pins(&["a", "module:weather", "module:clock"].map(String::from), &["a"].map(program));
            r.ms(600);
            take(&mut r, "Widgets weather");
            r.d.carry_to((-300.0, -300.0), r.t);
            r.ms(300);
            for to in ["module:clock", "a"] {
                let to = own_middle(&r, to);
                r.d.carry_to(to, r.t);
                r.ms(300);
            }
            r.d.carry_to((-300.0, -300.0), r.t);
            assert_eq!((pins(&r).as_str(), r.d.release()), ("a module:weather module:clock", Some(Act::Drop)));
            // a finger scrolls or taps, but takes nothing along
            r.d.show_gallery(r.t);
            r.ms(500);
            r.d.set_finger(true);
            let p = part(&r, "Widgets weather");
            r.d.set_pointer(Some(p), r.t);
            r.d.press();
            r.d.set_pointer(Some((p.0 + 30.0, p.1)), r.t);
            assert!(r.d.carried().is_none());
            r.d.release();
            r.d.set_finger(false);
            r.d.set_panel(Panel::None);
            r.d.set_pins(&["a".to_string()], &["a"].map(program));
            r.ms(900);
            // ... or stays there
            take(&mut r, "Widgets battery");
            r.d.carry_to((-300.0, -300.0), r.t);
            r.ms(300);
            let to = own_middle(&r, "a");
            r.d.carry_to(to, r.t);
            r.ms(200);
            assert_eq!(r.d.release(), Some(Act::Pins));
            r.ms(600);
            assert!(pins(&r).contains("module:battery") && pins(&r).contains('a') && r.d.carried().is_none() && r.d.dragged.is_none());
            // its release was lost
            take(&mut r, "Widgets tasks");
            r.d.carry_to((-300.0, -300.0), r.t);
            r.ms(300);
            let to = own_middle(&r, "a");
            r.d.carry_to(to, r.t);
            r.d.let_carried_go();
            r.ms(600);
            assert!(!pins(&r).contains("tasks") && r.d.pressed.is_none() && r.d.entries.len() == 4);
        }
    }

    /// The middle of an icon at rest, on the window.
    fn own_middle(r: &Run, key: &str) -> (f32, f32) {
        let q = r.d.icon_at_rest(key).unwrap();
        (q.x + q.w / 2.0, q.y + q.h / 2.0)
    }

    #[test]
    fn a_button_on_a_widget() {
        let mut r = Run::new(three());
        r.d.set_pins(&["module:music".to_string()], &[]);
        r.ms(600);
        let m = modules::of("module:music").unwrap();
        let hit = Hit::new(Rect::new(150.0, 14.0, 28.0, 28.0), crate::ui::HitKind::Click(Action::Drink), "x");
        r.d.set_face(m, modules::Face { picture: Pixmap::new(250, 56).unwrap(), hits: vec![hit], said: Vec::new(), about: String::new(), is: crate::ui::Is::Button });
        let left = r.d.icon_at_rest("module:music").unwrap().x + ICON / 2.0 - m.wide(true) / 2.0;
        let at = |x: f32| (left + x, r.d.high() - BELOW - HEIGHT / 2.0);
        let (on, beside) = (at(164.0), at(40.0));
        assert_eq!(click(&mut r, on), Some(Act::Do(Action::Drink)));
        assert_eq!(r.d.panel, Panel::None);
        // pressed on it and let go beside it: nothing
        r.d.set_pointer(Some(on), r.t);
        r.d.press();
        r.d.set_pointer(Some((on.0 - 40.0, on.1)), r.t);
        r.d.dragged = None;
        r.d.release();
        r.ms(300);
        assert_eq!(click(&mut r, beside), None);
        assert!(r.d.open_card().is_some(), "elsewhere on it its card opens");
    }

    /// Too many wide ones: the last of them get their small form, and the Dock keeps its size.
    #[test]
    fn widgets_make_themselves_small() {
        let mut r = Run::new(three());
        let all = ["clock", "music", "system", "weather", "tasks", "notes"];
        r.d.set_pins(&all.map(|k| format!("module:{k}")), &[]);
        let long = |r: &Run| all.iter().filter(|k| r.d.is_long(modules::named(k).unwrap())).copied().collect::<Vec<_>>();
        for (along, want) in [(1900.0, 6), (1000.0, 2), (600.0, 0), (1900.0, 6)] {
            for _ in 0..3 {
                let zoom = r.d.fits(1.0, along);
                r.ms(400);
                assert!(zoom == 1.0 || want == 0, "{along}: {zoom}");
                assert!((layout::widest(&r.d.cells()) + 24.0) * zoom <= along + 1.0);
            }
            assert_eq!(long(&r), all[..want], "{along}");
        }
        // at a side all of them are small
        r.d.set_place(Edge::Left, 1.0, Hide::Smart, (1000.0, 800.0), SCREEN);
        r.d.fits(1.0, 800.0);
        assert!(long(&r).is_empty() && r.d.entries.iter().filter(|e| e.is_module()).all(|e| r.d.wide(e) == Some(HIGH)));
    }

    #[test]
    fn a_member_of_a_group_is_taken_away_too() {
        let mut r = Run::new(three());
        r.d.set_pins(&["group:x|y".to_string()], &["x", "y"].map(program));
        r.ms(600);
        assert!(r.d.entries.iter().any(Entry::is_group));
        r.d.show_gallery(r.t);
        click_part(&mut r, "tab 1");
        r.d.set_apps(["x", "y"].map(program).to_vec());
        assert_eq!(click_part(&mut r, "Apps x"), Some(Act::Pins));
        r.ms(600);
        assert_eq!(pins(&r), "y");
    }

    /// Each module, each card and the gallery: UI_GALLERY=/some/folder cargo test module_gallery -- --ignored
    #[test]
    #[ignore = "needs a folder"]
    fn module_gallery() {
        let Some(dir) = std::env::var_os("UI_GALLERY").map(std::path::PathBuf::from) else { return };
        const TIME: f64 = 1_798_230_600.0;
        let mut text = TextEngine::new();
        for (name, th) in theme::all() {
            let mut busy = crate::widgets::tests::busy(Instant::now(), TIME);
            modules::tests::fill(&mut busy);
            for (full, cx) in [("busy", busy), ("empty", crate::pages::Cx::new(Instant::now(), TIME))] {
                let mut r = Run::new(state(Vec::new(), None));
                r.d.set_pins(&modules::ALL.iter().map(|m| m.pin()).collect::<Vec<_>>(), &[]);
                for m in modules::ALL {
                    r.d.set_face(m, modules::picture(m, &cx, &th, &mut text, 2.0, true, None).unwrap());
                }
                r.ms(600);
                let save = |r: &mut Run, text: &mut TextEngine, what: &str| {
                    r.ms(300);
                    let (w, h) = r.d.window_size();
                    let mut pm = Pixmap::new(w as u32 * 2, h as u32 * 2).unwrap();
                    r.d.draw(&mut Painter::new(pm.as_mut(), 2.0, text), &th, true);
                    pm.save_png(dir.join(format!("modules-{name}-{full}-{what}.png"))).unwrap();
                };
                save(&mut r, &mut text, "rest");
                r.point(3);
                save(&mut r, &mut text, "grown");
                if full == "busy" {
                    r.d.show_gallery(r.t);
                    r.ms(300);
                    let p = part(&r, "Dock clock");
                    r.d.set_pointer(Some(p), r.t);
                    for (o, dock) in r.d.shots() {
                        let shot = match (o.kind.filter(|_| !dock), o.module) {
                            (Some(k), _) => crate::widgets::shot(&mut text, &th, &cx, (k.make)().as_mut(), k.sizes[0], o.zoom(dock) * 2.0),
                            (_, m) => modules::picture(m.unwrap(), &cx, &th, &mut text, o.zoom(dock) * 2.0, true, None).map(|f| f.picture),
                        };
                        r.d.set_shot(o.key, dock, shot.unwrap());
                    }
                    for what in ["gallery", "gallery-end"] {
                        save(&mut r, &mut text, what);
                        r.d.wheel(99.0);
                        r.ms(1500);
                    }
                }
                for m in modules::ALL {
                    let (Some((w, h)), Some((mut c, size))) = (m.card_size(), m.card()) else { continue };
                    let mut pm = Pixmap::new(w as u32 * 2, h as u32 * 2).unwrap();
                    crate::widgets::draw(&mut Painter::new(pm.as_mut(), 2.0, &mut text), &th, &cx, c.as_mut(), Rect::new(0.0, 0.0, w, h), size, None, false, None);
                    pm.save_png(dir.join(format!("card-{name}-{full}-{}.png", m.key))).unwrap();
                }
            }
        }
    }

    /// Something like icons, all made up.
    fn icon(i: usize) -> Option<Arc<Art>> {
        let c = [0x3B82F6u32, 0xF59E0B, 0x10B981, 0xEF4444, 0x8B5CF6, 0xF4F4F5][i % 6];
        let (mut pm, mut text) = (Pixmap::new(96, 96)?, TextEngine::new());
        let mut p = Painter::new(pm.as_mut(), 1.0, &mut text);
        p.round_rect(4.0, 4.0, 88.0, 88.0, 22.0, theme::rgb(c), 1.0);
        let sign = [crate::draw::Icon::Folder, crate::draw::Icon::Bell, crate::draw::Icon::Phone, crate::draw::Icon::Heart, crate::draw::Icon::Camera, crate::draw::Icon::Search][i % 6];
        p.icon(sign, 24.0, 24.0, 48.0, if i % 6 == 5 { (0.2, 0.2, 0.2) } else { (1.0, 1.0, 1.0) }, 1.0);
        Art::new(pm).map(Arc::new)
    }

    /// The parts of one picture for each theme, on a wallpaper (`PAPER`, a picture):
    /// UI_GALLERY=/some/folder PAPER=/a/picture.png cargo test dock_overview -- --ignored
    #[test]
    #[ignore = "needs a folder"]
    fn dock_overview() {
        let (Some(dir), Some(paper)) = (std::env::var_os("UI_GALLERY").map(std::path::PathBuf::from), std::env::var_os("PAPER")) else { return };
        let paper = Pixmap::load_png(paper).unwrap();
        const TIME: f64 = 1_798_230_600.0;
        let mut text = TextEngine::new();
        let mut cx = crate::widgets::tests::busy(Instant::now(), TIME);
        modules::tests::fill(&mut cx);
        cx.battery = Some((0.84, false));
        let mut s = state(vec![win(1, "Mail", false), win(2, "Files", false), win(3, "Files", true), win(4, "Studio", false)], Some(2));
        s.programs.iter_mut().enumerate().for_each(|(i, p)| (p.name, p.icon) = (p.key.clone(), icon(i)));
        let apps: Vec<Program> = ["Camera", "Search", "Phone", "Notes"].iter().enumerate().map(|(i, k)| Program { key: k.to_string(), name: k.to_string(), icon: icon(i + 2) }).collect();
        for (name, th) in theme::all() {
            let new = |keys: &[&str]| {
                let mut r = Run::new(s.clone());
                r.d.set_place(Edge::Bottom, 1.0, Hide::Never, (1500.0, 900.0), SCREEN);
                r.d.set_pins(&["Mail", "Files", "Studio"].iter().map(|k| k.to_string()).chain(keys.iter().map(|k| format!("module:{k}"))).collect::<Vec<_>>(), &s.programs);
                r.d.set_folder(true);
                r.d.set_bin(true);
                r.d.set_background(apps.clone());
                r.ms(900);
                r
            };
            let mut save = |r: &mut Run, cx: &crate::pages::Cx, what: &str| {
                for m in modules::ALL {
                    let lies = r.d.is_long(m);
                    r.d.set_face(m, modules::picture(m, cx, &th, &mut text, 2.0, lies, None).unwrap());
                }
                r.ms(300);
                let (w, h) = r.d.window_size();
                let mut pm = Pixmap::new(w as u32 * 2, h as u32 * 2).unwrap();
                if th.style.is_clear() {
                    // (as it stands at the lower edge, in the middle)
                    let part = Area { x: 0, y: pm.height() as i32 - 180, w: pm.width() as i32, h: 180 };
                    let (sw, sh) = (part.w as u32 / 4, 45);
                    let mut small = Pixmap::new(sw, sh).unwrap();
                    let left = paper.width() as i32 / 2 - part.w / 2;
                    for y in 0..sh {
                        for x in 0..sw {
                            let from = ((left + x as i32 * 4).clamp(0, paper.width() as i32 - 1) as u32, paper.height() - 180 + y * 4);
                            let i = ((from.1 * paper.width() + from.0) * 4) as usize;
                            small.data_mut()[((y * sw + x) * 4) as usize..][..4].copy_from_slice(&paper.data()[i..i + 4]);
                        }
                    }
                    crate::glass::blur(&mut small, 5);
                    r.d.set_glass(crate::glass::clear(&crate::glass::Behind::new(part, Arc::new(small)), &th).map(Arc::new));
                    r.d.set_glass_at((part.x, part.y));
                }
                r.d.draw(&mut Painter::new(pm.as_mut(), 2.0, &mut text), &th, true);
                pm.save_png(dir.join(format!("{name}-{what}.png"))).unwrap();
            };
            let first = ["clock", "music", "battery", "weather", "water"];
            let mut r = new(&first);
            save(&mut r, &cx, "dock");
            r.point(1);
            save(&mut r, &cx, "name");
            r.d.menu();
            let l = Dock::line(r.d.panel().unwrap(), 1);
            r.d.set_pointer(Some((l.x + 9.0, l.y + 9.0)), r.t);
            save(&mut r, &cx, "menu");
            let mut r = new(&["agenda", "tasks", "prayer", "sun", "system", "currency", "notes"]);
            save(&mut r, &cx, "more");
            let mut r = new(&first);
            let last = r.d.entries.len() - 2;
            r.point(last);
            r.d.set_panel(Panel::Folder);
            r.ms(100);
            let c = Dock::cell(r.d.panel().unwrap(), 1);
            r.d.set_pointer(Some((c.x + 9.0, c.y + 9.0)), r.t);
            save(&mut r, &cx, "folder");
            let mut r = new(&["mic", "pomodoro", "picker", "memo", "repeat", "wallpaper"]);
            r.d.set_previews(true, 1500.0);
            r.point(1);
            r.ms(400);
            r.d.set_titles(&[(2, "Holiday pictures".into()), (3, "Report".into())]);
            let c = r.d.card(r.d.panel().unwrap(), 0);
            r.d.set_pointer(Some((c.x + 30.0, c.y + 40.0)), r.t);
            save(&mut r, &cx, "preview");
            let mut r = new(&first);
            r.d.set_place(Edge::Left, 1.0, Hide::Never, (1500.0, 900.0), SCREEN);
            save(&mut r, &cx, "left");
            r.d.set_pins(&["agenda", "tasks", "prayer", "sun", "system", "currency", "notes", "mic", "pomodoro", "repeat"].map(|k| format!("module:{k}")), &[]);
            save(&mut r, &cx, "left-more");
            save(&mut r, &crate::pages::Cx::new(Instant::now(), TIME), "left-empty");
        }
    }

    /// The four that others know, with what they show there: UI_GALLERY=/some/folder cargo test like_the_picture -- --ignored
    #[test]
    #[ignore = "needs a folder"]
    fn like_the_picture() {
        let Some(dir) = std::env::var_os("UI_GALLERY").map(std::path::PathBuf::from) else { return };
        let now = Instant::now();
        let time = crate::days::at(crate::days::date(1_798_230_600.0), 18 * 60 + 33);
        let mut cx = crate::widgets::tests::busy(now, time);
        let mut art = Pixmap::new(200, 200).unwrap();
        let mut p = art.as_mut();
        let paint = |c: u32| { let mut p = tiny_skia::Paint::default(); p.set_color_rgba8((c >> 16) as u8, (c >> 8) as u8, c as u8, 255); p };
        for (i, c) in [0x5B3A8C, 0x8A4A90, 0xC0607F, 0xE88468].into_iter().enumerate() {
            p.fill_rect(tiny_skia::Rect::from_xywh(0.0, 50.0 * i as f32, 200.0, 50.0).unwrap(), &paint(c), Default::default(), None);
        }
        for i in 0..8 {
            p.fill_rect(tiny_skia::Rect::from_xywh(25.0 * i as f32, 130.0 + 13.0 * (i % 3) as f32, 25.0, 80.0).unwrap(), &paint(0x4A2E60), Default::default(), None);
        }
        let m = cx.media.as_mut().unwrap();
        (m.title, m.artist, m.art, m.position, m.can_prev) = ("Sunset".into(), "Aya Band".into(), Some(Arc::new(art)), 80.0, true);
        (cx.battery, cx.load.processor, cx.load.memory) = (Some((0.84, false)), Some(0.28), Some(0.62));
        let mut text = TextEngine::new();
        let mut r = Run::new(state(Vec::new(), None));
        let all = ["clock", "music", "battery", "system"];
        r.d.set_pins(&all.map(|k| format!("module:{k}")), &[]);
        for k in all {
            r.d.set_face(modules::named(k).unwrap(), modules::picture(modules::named(k).unwrap(), &cx, &Theme::dark(), &mut text, 2.0, true, None).unwrap());
        }
        r.ms(600);
        let (w, h) = r.d.window_size();
        let mut pm = Pixmap::new(w as u32 * 2, h as u32 * 2).unwrap();
        r.d.draw(&mut Painter::new(pm.as_mut(), 2.0, &mut text), &Theme::dark(), true);
        pm.save_png(dir.join("like.png")).unwrap();
    }

    /// Everything in the gallery can be read, in each language.
    #[test]
    fn the_panel_is_not_cut_off() {
        let mut text = TextEngine::new();
        for l in crate::i18n::Lang::ALL {
            crate::i18n::choose(l.code());
            let mut r = Run::new(three());
            r.ms(600);
            r.d.open_add();
            for tab in ["0", "1"] {
                click_part(&mut r, &format!("tab {tab}"));
                r.d.set_apps(Vec::new());
                for _ in 0..2 {
                    let (w, h) = r.d.window_size();
                    for (name, th) in theme::all() {
                        let mut pm = Pixmap::new(w as u32, h as u32).unwrap();
                        r.d.draw(&mut Painter::new(pm.as_mut(), 1.0, &mut text), &th, true);
                        assert!(text.cut.is_empty(), "{} {tab} {name}: {:?}", l.code(), text.cut);
                    }
                    r.d.wheel(9.0);
                }
            }
        }
        crate::i18n::choose("en");
    }

    fn pins(r: &Run) -> String {
        r.d.pins().join(" ")
    }

    #[test]
    fn groups_are_made_and_taken_apart() {
        let mut r = Run::new(three());
        let known = ["x", "y", "a", "b", "c"].map(program);
        r.d.set_pins(&["y", "x", "a"].map(String::from), &known);
        r.ms(600);
        assert_eq!(keys(&r), ["y", "x", "a", "c", "b"]);
        // only a moment on another one, or past it, makes no group
        assert_eq!((carry(&mut r, 0.0, 1.0, 100), pins(&r)), (Some(Act::Pins), "x y a".into()));
        assert_eq!((carry(&mut r, 0.0, 1.45, 400), pins(&r)), (Some(Act::Pins), "y x a".into()));
        // held there it does, from both sides, and more can join
        assert_eq!((carry(&mut r, 1.0, 0.0, 400), pins(&r)), (Some(Act::Pins), "group:y|x a".into()));
        assert_eq!((carry(&mut r, 1.0, 0.0, 400), pins(&r)), (Some(Act::Pins), "group:y|x|a".into()));
        assert_eq!(keys(&r), ["group:y|x|a", "c", "b"]);
        assert_eq!(r.d.entries[0].windows, 1, "the window of one of them");
        // a group does not join another icon: it takes its place, and goes back
        assert_eq!((carry(&mut r, 0.0, 1.0, 400), keys(&r)), (Some(Act::Pins), vec!["c", "group:y|x|a", "b"]));
        assert_eq!((carry(&mut r, 1.0, 0.0, 400), keys(&r)), (Some(Act::Pins), vec!["group:y|x|a", "c", "b"]));
        // it opens and closes with a click; what is inside starts or comes to the front
        let p = middle(&r, 0.0);
        let inside = |r: &mut Run, i: usize| {
            r.d.set_pointer(Some(p), r.t);
            r.ms(300);
            r.d.press();
            assert_eq!(r.d.release(), None);
            assert!(matches!(r.d.panel, Panel::Group(_)));
            r.ms(200);
            let c = Dock::cell(r.d.panel().unwrap(), i);
            let at = (c.x + c.w / 2.0, c.y + c.h / 2.0);
            r.d.set_pointer(Some(at), r.t);
            r.ms(50);
            r.d.press();
            at
        };
        inside(&mut r, 2);
        assert!(matches!(r.d.release(), Some(Act::Window(_))));
        inside(&mut r, 1);
        assert_eq!(r.d.release(), Some(Act::Open("x".into())));
        // pulled off it, one stands for itself again
        let at = inside(&mut r, 1);
        r.d.set_pointer(Some((at.0, 2.0)), r.t);
        r.ms(50);
        r.d.set_pointer(Some(middle(&r, 1.0)), r.t);
        r.ms(50);
        assert_eq!((r.d.release(), pins(&r)), (Some(Act::Pins), "group:y|a x".into()));
        // ... also straight down
        let at = inside(&mut r, 1);
        r.d.set_pointer(Some((at.0, r.d.high() - UNDER + 4.0)), r.t);
        assert!(r.d.dragged.is_some());
        r.d.release();
        r.ms(300);
        r.d.set_pins(&["group:y|a", "x"].map(String::from), &known);
        r.ms(600);
        // the same after a restart
        let mut new = Run::new(three());
        new.d.set_pins(&r.d.pins(), &known);
        new.ms(600);
        assert_eq!((keys(&new), pins(&new)), (vec!["group:y|a", "x", "c", "b"], "group:y|a x".into()));
        // and all of it apart, with the menu
        assert_eq!(choose(&mut new, 0, Item::Apart), Some(Act::Pins));
        new.ms(600);
        assert_eq!((keys(&new), pins(&new)), (vec!["y", "a", "x", "c", "b"], "y a x".into()));
        // another screen's Dock hears of it: what ran in a group is still there, where it was before that
        r.d.set_pins(&["x".to_string()], &known);
        r.ms(1000);
        assert_eq!(keys(&r), ["a", "x", "c", "b"]);
    }

    #[test]
    fn what_a_pin_stands_for() {
        assert_eq!(members("file:a"), ["file:a"]);
        assert_eq!(members("group:id:a|file:b"), ["id:a", "file:b"]);
        // odd ones: the same twice, a group of one, an empty one
        let mut r = Run::new(three());
        r.d.set_pins(&["group:x|x", "group:", "group:x|a", "a"].map(String::from), &[program("x"), program("a")]);
        r.ms(600);
        assert_eq!(pins(&r), "x a");
    }

    /// While another screen is used, a Dock looks at what is on its own.
    #[test]
    fn each_screen_for_itself() {
        let other = Area { x: 1000, ..SCREEN };
        let place = Area { x: 300, y: 710, w: 400, h: 80 };
        let look = |all: Vec<(Area, bool)>, front: Option<u64>| {
            let mut s = state((1..).zip(&all).map(|(i, (_, min))| win(i, "a", *min)).collect(), front);
            s.windows.iter_mut().zip(&all).for_each(|(w, (a, _))| w.area = *a);
            let mut r = Run::new(s);
            r.d.covered_at(place, SCREEN);
            r.ms(500).visible
        };
        assert!(!look(vec![(other, false), (SCREEN, false)], Some(1)), "a large one stays covered");
        assert!(look(vec![(other, false), (SCREEN, true)], Some(1)), "it was put away");
        assert!(look(vec![(other, false)], Some(1)));
        assert!(look(vec![(SCREEN, false)], None), "the desktop is used");
    }

    #[test]
    fn always_fits_on_the_screen() {
        for (n, along) in [(12, 960.0), (18, 960.0), (17, 1536.0), (3, 960.0), (60, 700.0)] {
            for edge in [Edge::Left, Edge::Bottom] {
                let mut r = Run::new(state((0..n).map(|i| win(i, &format!("k{i}"), false)).collect(), None));
                let zoom = r.d.fits(80.0 / ICON, along);
                assert!(zoom > 0.1 && (n > 3 || zoom == 80.0 / ICON));
                r.d.set_place(edge, zoom, Hide::Smart, (along, along), SCREEN);
                r.ms(900);
                let rest = centre(&r, edge, 0);
                r.d.set_pointer(Some(rest), r.t);
                r.ms(400);
                assert!(r.d.size().0 * zoom <= along + 0.5, "{n} on {along}: {}", r.d.size().0 * zoom);
            }
        }
        // the windows of a program beside a Dock at the side
        for n in [3, 7, 12, 30] {
            let mut r = Run::new(state((1..=n).map(|i| win(i, "a", false)).collect(), None));
            r.d.set_place(Edge::Left, 80.0 / ICON, Hide::Smart, (1536.0, 960.0), SCREEN);
            r.d.set_previews(true, 1536.0);
            r.ms(600);
            let at = centre(&r, Edge::Left, 0);
            r.d.set_pointer(Some(at), r.t);
            r.ms(1500);
            let p = r.d.panel().unwrap();
            assert!(matches!(r.d.panel, Panel::Preview(_)) && p.x + p.w <= 1536.0, "{n}: {p:?}");
        }
    }

    fn centre(r: &Run, edge: Edge, i: usize) -> (f32, f32) {
        let (rest, d) = (r.d.resting(), EDGE + ICON / 2.0 + i as f32 * (ICON + GAP));
        if edge.stands() { (rest.x + rest.w / 2.0, rest.y + d) } else { (rest.x + d, rest.y + rest.h / 2.0) }
    }

    #[test]
    fn a_menu_with_what_the_program_offers() {
        let mut r = Run::new(three());
        r.ms(600);
        let open = |r: &mut Run, i: f32| {
            let p = middle(r, i);
            r.d.set_pointer(Some(p), r.t);
            r.ms(300);
            r.d.menu()
        };
        assert_eq!(open(&mut r, 1.0), Some(Act::Jumps("b".into())));
        let own = r.d.items();
        r.d.set_jumps("c", vec![Jump::test("Not this one", Kind::Task)], &mut TextEngine::new());
        assert_eq!(r.d.items(), own, "it came too late");
        let mut all: Vec<Jump> = (0..9).map(|i| Jump::test(&format!("{i}.txt"), Kind::Recent)).collect();
        all.push(Jump::test("New window", Kind::Task));
        let low = |r: &Run| r.d.panel().map(|p| r.d.window_size().1 - p.y - p.h).unwrap();
        let before = low(&r);
        r.d.set_jumps("b", all.clone(), &mut TextEngine::new());
        assert!((low(&r) - before).abs() < 0.01, "it grows upwards");
        let items = r.d.items();
        assert_eq!(items[..2], [Item::Head(0), Item::Jump(0)]);
        assert_eq!(items[7..10], [Item::Head(6), Item::Jump(6), own[0]], "not too many of one kind");
        // a heading does nothing, an entry does what it says
        let click = |r: &mut Run, i: usize| {
            let l = Dock::line(r.d.panel().unwrap(), i);
            r.d.set_pointer(Some((l.x + 9.0, l.y + 9.0)), r.t);
            r.ms(50);
            r.d.press();
            r.d.release()
        };
        assert_eq!(click(&mut r, 0), None);
        assert_eq!(click(&mut r, 8), Some(Act::Jump(all[9].clone())));
        assert_eq!((r.d.panel.clone(), r.d.jumps.len()), (Panel::None, 0));
        // at the sides, too, what was under the pointer stays there
        for edge in [Edge::Left, Edge::Right] {
            let mut r = Run::new(three());
            r.d.set_place(edge, 1.0, Hide::Smart, (1280.0, 800.0), SCREEN);
            r.ms(600);
            let p = centre(&r, edge, 1);
            r.d.set_pointer(Some(p), r.t);
            r.ms(300);
            r.d.menu();
            r.ms(200);
            let l = Dock::line(r.d.panel().unwrap(), 2);
            r.d.set_pointer(Some((l.x + 9.0, l.y + 9.0)), r.t);
            r.ms(50);
            let (what, was) = (r.d.items()[2], r.d.pointer.unwrap());
            r.d.set_jumps("b", all.clone(), &mut TextEngine::new());
            r.ms(300);
            let (x, y) = r.d.pointer.unwrap();
            assert_eq!(r.d.items()[r.d.part_at(x, y).unwrap()], what, "{edge:?} {was:?} {:?}", r.d.pointer);
            // (no room there: a click has to wait for the pointer)
            r.d.shifted = true;
            r.d.press();
            assert_eq!(r.d.release(), None);
            let l = Dock::line(r.d.panel().unwrap(), 1);
            r.d.set_pointer(Some((l.x + 9.0, l.y + 9.0)), r.t);
            r.d.press();
            assert_eq!(r.d.release(), Some(Act::Jump(all[0].clone())));
        }
        // a long name is there to its end, unless there is no end to it
        let mut text = TextEngine::new();
        let long = "caze-emailhandler-release [SSH: 192.168.100.117]";
        for (name, whole) in [(long.to_string(), true), (long.repeat(4), false)] {
            open(&mut r, 1.0);
            r.d.set_jumps("b", vec![Jump::test(&name, Kind::Recent)], &mut text);
            r.ms(300);
            let m = r.d.panel().unwrap();
            assert_eq!(text.width(&name, 9.5, false) <= Dock::line(m, 1).w - 24.0, whole);
            assert!(m.w > MENU_W && m.w <= MENU_WIDE.1 && m.x >= 0.0 && m.x + m.w <= r.d.window_size().0, "{m:?}");
            r.d.set_panel(Panel::None);
        }
        // a small screen: as many as fit
        r.d.set_place(Edge::Bottom, 1.0, Hide::Smart, (1000.0, 500.0), SCREEN);
        open(&mut r, 1.0);
        r.d.set_jumps("b", all, &mut TextEngine::new());
        assert!(r.d.window_size().1 <= 500.0 && r.d.jumps.len() > 2, "{:?}", r.d.window_size());
    }

    #[test]
    fn files_are_dropped() {
        let mut r = Run::new(three());
        r.d.set_folder(true);
        r.d.set_bin(true);
        r.d.set_previews(true, 1280.0);
        r.d.set_pins(&["group:x|y".to_string()], &[program("x"), program("y")]);
        r.ms(600);
        assert_eq!(keys(&r), ["group:x|y", "c", "b", "a", FOLDER, BIN]);
        let over = |r: &mut Run, i: f32| {
            let p = middle(r, i);
            r.d.files_at(Some(p), r.t);
            r.ms(1000);
            assert_eq!(r.d.panel, Panel::None, "nothing opens in the way");
            r.d.target()
        };
        let all: Vec<_> = (0..6).map(|i| over(&mut r, i as f32)).collect();
        let to = |k: &str| Some(Target::Program(k.into()));
        assert_eq!(all, [None, to("c"), to("b"), to("a"), None, Some(Target::Bin)]);
        r.d.files_at(None, r.t);
        assert_eq!(r.d.target(), None);
        // the bin can be moved like the others, but joins none of them
        assert_eq!((carry(&mut r, 5.0, 1.0, 400), at(&r, BIN), r.d.entries.len()), (Some(Act::Pins), 1, 6));
        assert_eq!((carry(&mut r, 1.0, 5.0, 400), at(&r, BIN)), (Some(Act::Pins), 5));
        // it opens with a click, and is not pinned
        let p = middle(&r, 5.0);
        r.d.set_pointer(Some(p), r.t);
        r.ms(300);
        r.d.press();
        assert_eq!(r.d.release(), Some(Act::Bin));
        assert_eq!(r.d.menu(), None);
        assert_eq!(r.d.items(), [Item::Add, Item::Tasks, Item::Settings]);
        // a new program comes before both, and without them they go
        r.d.set_folder(false);
        r.d.set_bin(false);
        r.d.set_pointer(None, r.t);
        r.ms(2500);
        assert_eq!(keys(&r), ["group:x|y", "c", "b", "a"]);
    }

    #[test]
    fn where_an_icon_rests() {
        for edge in [Edge::Bottom, Edge::Left, Edge::Right] {
            let mut r = Run::new(three());
            r.d.set_place(edge, 1.3, Hide::Smart, (1280.0, 800.0), SCREEN);
            r.d.set_pins(&["group:x|b".to_string()], &[program("x"), program("b")]);
            r.ms(600);
            for (i, key) in ["b", "c", "a"].into_iter().enumerate() {
                let (p, q) = (r.d.icon_at_rest(key).unwrap(), centre(&r, edge, i));
                assert!(p.contains(q.0, q.1) && (p.x + p.w / 2.0 - q.0).abs() < 6.0 && (p.y + p.h / 2.0 - q.1).abs() < 6.0, "{edge:?} {key} {p:?} {q:?}");
                // also while others are grown
                r.d.set_pointer(Some(q), r.t);
                r.ms(300);
                let s = r.d.window_size();
                let now = r.d.icon_at_rest(key).unwrap();
                assert!(now.x >= 0.0 && now.y >= 0.0 && now.x + now.w <= s.0 && now.y + now.h <= s.1);
                r.d.set_pointer(None, r.t);
                r.ms(900);
            }
            assert_eq!(r.d.icon_at_rest("nobody"), None);
        }
    }

    #[test]
    fn hides_as_one_likes() {
        let free = Area { h: 700, ..SCREEN };
        let place = Area { x: 300, y: 710, w: 400, h: 80 };
        let look = |hide: Hide, front: Area| {
            let mut s = state(vec![win(1, "a", false)], Some(1));
            s.windows[0].area = front;
            let mut r = Run::new(s);
            r.d.set_place(Edge::Bottom, 1.0, hide, (1000.0, 800.0), free);
            r.d.covered_at(place, SCREEN);
            r.ms(500).visible
        };
        let (beside, over, tall) = (Area { w: 200, h: 200, ..SCREEN }, Area { x: 300, y: 300, w: 300, h: 460 }, SCREEN);
        assert_eq!([beside, over, tall].map(|a| look(Hide::Smart, a)), [true, false, false]);
        assert_eq!([beside, over, tall].map(|a| look(Hide::Auto, a)), [false; 3]);
        assert_eq!([beside, over, tall].map(|a| look(Hide::Never, a)), [true, true, false], "only for what does not fit");
        assert_eq!([Hide::named("auto"), Hide::named("never"), Hide::named("?")], [Hide::Auto, Hide::Never, Hide::Smart]);
    }

    #[test]
    fn windows_show_above_their_icon() {
        let mut r = Run::new(three()); // c (two windows, 3 is put away), b, a
        r.d.set_previews(true, 1280.0);
        // only passing by
        r.point(0);
        assert_eq!(r.d.panel, Panel::None);
        r.ms(200);
        assert_eq!(r.d.panel, Panel::Preview("c".into()));
        assert_eq!(r.d.untitled(), [3, 4]);
        assert!(r.d.untitled().is_empty(), "asked once");
        r.d.set_titles(&[(3, "Letter".into()), (4, "Report".into())]);
        assert_eq!(r.d.pictures().iter().map(|p| p.0).collect::<Vec<_>>(), [4], "none of the one put away");
        let (w, h) = r.d.window_size();
        for (_, b) in r.d.pictures() {
            assert!(b.x > 0.0 && b.y > 0.0 && b.x + b.w < w && b.y + b.h < h - HEIGHT, "{b:?} on {w} x {h}");
        }
        assert!(r.ms(500).wake.is_none(), "it sleeps while they are shown");
        // to the next icon at once
        r.point(1);
        assert_eq!((r.d.panel.clone(), r.d.cards.len()), (Panel::Preview("b".into()), 1));
        r.point(0);
        // up to a window: the way there does not close it
        let card = |r: &Run, i: usize| r.d.card(r.d.panel().unwrap(), i);
        let (from, to) = (r.d.pointer.unwrap(), { let c = card(&r, 1); (c.x + 20.0, c.y + 60.0) });
        for i in 1..=20 {
            let k = i as f32 / 20.0;
            r.d.set_pointer(Some((from.0 + (to.0 - from.0) * k, from.1 + (to.1 - from.1) * k)), r.t);
            r.ms(20);
        }
        assert_eq!(r.d.panel, Panel::Preview("c".into()));
        // its cross closes one, and the other stays
        r.d.set_titles(&[(3, "Letter".into()), (4, "Report".into())]);
        let x = Dock::cross(card(&r, 1));
        r.d.set_pointer(Some((x.x + 5.0, x.y + 5.0)), r.t);
        r.d.press();
        assert_eq!(r.d.release(), Some(Act::Close(vec![Do::Close(4)])));
        r.d.set(state(vec![win(1, "a", false), win(3, "c", true), win(2, "b", false)], Some(1)));
        assert_eq!((r.d.cards.len(), r.d.cards[0].title.as_str()), (1, "Letter"));
        // a click shows it
        let c = card(&r, 0);
        r.d.set_pointer(Some((c.x + 20.0, c.y + 60.0)), r.t);
        r.d.press();
        assert_eq!(r.d.release(), window(Do::Show(3)));
        assert_eq!(r.d.panel, Panel::None);
    }

    #[test]
    fn a_picture_belongs_to_its_window() {
        let mut r = Run::new(three());
        let pic = Arc::new(Pixmap::new(20, 10).unwrap());
        r.d.set_previews(true, 1280.0);
        r.d.set_picture(4, &pic);
        r.point(0);
        r.ms(300);
        let has = |r: &Run| r.d.cards.iter().map(|c| c.picture.is_some()).collect::<Vec<_>>();
        assert_eq!(has(&r), [false, false], "none that came too early");
        r.d.set_picture(4, &pic);
        assert!(r.d.dirty);
        r.ms(300);
        r.d.set_picture(4, &Arc::new((*pic).clone()));
        r.d.set_picture(99, &pic);
        assert!(!r.d.dirty, "nothing new to see");
        r.d.set(three());
        assert_eq!(has(&r), [false, true], "it stays when other things change");
        r.d.set_panel(Panel::None);
        assert!(!has(&r).contains(&true), "nothing is kept");
    }

    #[test]
    fn previews_do_not_get_in_the_way() {
        let mut r = Run::new(three());
        r.d.set_previews(true, 1280.0);
        // a click on the icon: not again until the pointer was elsewhere
        r.point(1);
        r.d.press();
        assert_eq!(r.d.release(), window(Do::Show(2)));
        r.ms(1000);
        assert_eq!(r.d.panel, Panel::None);
        r.point(0);
        r.point(1);
        r.ms(300);
        assert_eq!(r.d.panel, Panel::Preview("b".into()));
        // the menu takes its place, and it goes with the pointer
        r.d.menu();
        assert_eq!(r.d.panel, Panel::Menu(Some("b".into())));
        r.d.menu();
        r.ms(500);
        assert_eq!(r.d.panel, Panel::Preview("b".into()));
        r.d.set_pointer(None, r.t);
        r.ms(200);
        assert_ne!(r.d.panel, Panel::None);
        assert!(r.ms(300).wake.is_none() && r.d.panel == Panel::None);
        // its last window closes
        r.point(1);
        r.ms(300);
        r.d.set(state(vec![win(1, "a", false)], Some(1)));
        r.ms(300);
        assert_eq!(r.d.panel, Panel::None);
        // turned off
        r.d.set_previews(false, 1280.0);
        r.point(0);
        assert!(r.ms(2000).wake.is_none() && r.d.panel == Panel::None);
        // an icon can be dragged also while its windows are shown
        let mut r = Run::new(three());
        r.d.set_previews(true, 1280.0);
        r.point(0);
        r.ms(300);
        assert_eq!(r.d.panel, Panel::Preview("c".into()));
        let x = r.d.pointer.unwrap().0; // (the window is wider now)
        r.d.press();
        for i in 1..=20 {
            r.d.set_pointer(Some((x + 2.0 * (ICON + GAP) * i as f32 / 20.0, r.d.high() - BELOW - HEIGHT / 2.0)), r.t);
            r.ms(20);
        }
        assert_eq!((r.d.release(), r.d.panel.clone(), keys(&r)), (Some(Act::Pins), Panel::None, vec!["b", "a", "c"]));
        // the pointer rests on the part of a grown icon that is above the Dock: its windows stay
        let mut r = Run::new(three());
        r.d.set_previews(true, 1280.0);
        r.point(1);
        let up = |r: &Run| r.d.high() - BELOW - HEIGHT - 8.0;
        let at = |r: &Run| (r.d.pointer.unwrap().0, up(r));
        r.d.set_pointer(Some(at(&r)), r.t);
        for _ in 0..20 {
            r.ms(100);
            let p = at(&r);
            r.d.set_pointer(Some(p), r.t);
            assert!(r.d.pointer.is_some(), "still on the icon");
        }
        assert_eq!(r.d.panel, Panel::Preview("b".into()));
        // when there are too many, those that were put away are left out first
        let mut r = Run::new(state((1..=30).map(|i| win(i, "a", i <= 20)).collect(), None));
        r.d.set_previews(true, 1280.0);
        r.point(0);
        r.ms(300);
        assert!((21..=30).all(|i| r.d.cards.iter().any(|c| c.id == i)), "{:?}", r.d.cards);
        // more windows than there is room for: narrower ones, and never wider than the screen
        for (n, room) in [(5, 1280.0), (9, 1280.0), (40, 1280.0), (40, 640.0)] {
            let mut r = Run::new(state((1..=n).map(|i| win(i, "a", false)).collect(), None));
            r.d.set_previews(true, room);
            r.point(0);
            r.ms(300);
            assert!(r.d.cards.len() >= 4 && r.d.window_size().0 <= room, "{n} on {room}: {} cards, {:?}", r.d.cards.len(), r.d.window_size());
        }
    }

    #[test]
    fn icons_can_be_moved() {
        let mut r = Run::new(three());
        r.d.set_folder(true);
        r.d.set_pins(&["a", "b"].map(String::from), &[program("a"), program("b")]);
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
        // one that is not pinned, too; and the folder
        assert_eq!(step(&mut r, 2, 0), Some(Act::Pins));
        assert_eq!((keys(&r), r.d.order()), (vec!["c", "b", "a", FOLDER], &["c", "b", "a", FOLDER].map(String::from)[..]));
        assert_eq!(step(&mut r, 0, 3), Some(Act::Pins));
        assert_eq!(keys(&r), ["b", "a", FOLDER, "c"]);
        assert_eq!(step(&mut r, 3, 2), Some(Act::Pins));
        assert_eq!(keys(&r), ["b", "a", "c", FOLDER]);
        // there and back again: nothing new
        let (x, y) = r.point(1);
        r.d.press();
        for to in [54.0, 0.0] {
            r.d.set_pointer(Some((x + to, y)), r.t);
            r.ms(20);
        }
        assert_eq!((r.d.release(), keys(&r)), (None, vec!["b", "a", "c", FOLDER]));
        // a little shaking is still a click
        let (x, y) = r.point(0);
        r.d.press();
        r.d.set_pointer(Some((x + 4.0, y)), r.t);
        assert_eq!(r.d.release(), window(Do::Show(2)));
    }

    /// Where something was put it is found again: after its program ended, after a restart, and on
    /// another screen.
    #[test]
    fn icons_stay_where_they_were_put() {
        let known = ["a", "b"].map(program);
        let pins = ["a", "b"].map(String::from);
        let new = |order: &[String]| {
            let mut r = Run::new(three());
            r.d.set_bin(true);
            r.d.set_order(order);
            r.d.set_pins(&pins, &known);
            r.ms(600);
            r
        };
        let mut r = new(&[]);
        assert_eq!(keys(&r), ["a", "b", "c", BIN]);
        carry(&mut r, 2.0, 1.0, 100);
        assert_eq!(carry(&mut r, 3.0, 0.0, 100), Some(Act::Pins));
        assert_eq!((keys(&r), r.d.pins()), (vec![BIN, "a", "c", "b"], pins.to_vec()));
        let order = r.d.order().to_vec();
        assert_eq!(keys(&new(&order)), [BIN, "a", "c", "b"]);
        // a Dock that is there already hears of it
        let mut other = new(&[]);
        other.d.set_order(&order);
        other.ms(600);
        assert_eq!(keys(&other), [BIN, "a", "c", "b"]);
        // its program ends, something else is moved, and it comes back; one that was never here is the last
        r.d.set(State::default());
        r.ms(600);
        assert_eq!(keys(&r), [BIN, "a", "b"]);
        assert_eq!(carry(&mut r, 0.0, 2.0, 100), Some(Act::Pins));
        assert_eq!((keys(&r), r.d.order()), (vec!["a", "b", BIN], &["a", "c", "b", BIN].map(String::from)[..]));
        r.d.set(state(vec![win(1, "z", false), win(2, "c", false)], None));
        r.ms(600);
        assert_eq!(keys(&r), ["a", "c", "b", "z", BIN]);
        // the bin may be put away for a while
        carry(&mut r, 4.0, 1.0, 100);
        r.d.set_bin(false);
        r.ms(2500);
        r.d.set_bin(true);
        r.ms(600);
        assert_eq!(keys(&r), ["a", BIN, "c", "b", "z"]);
    }

    #[test]
    fn what_is_not_here_keeps_its_place() {
        let all = |s: &str| s.split_whitespace().map(String::from).collect::<Vec<_>>();
        assert_eq!(merged(all("b a"), &[]), all("b a"));
        assert_eq!(merged(all("c a"), &all("x a group:p|q y z c")), all("x c a y z"));
        let many: Vec<String> = (0..500).map(|i| i.to_string()).collect();
        assert_eq!(merged(all("a"), &many).len(), REMEMBERS);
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
            r.d.set_pointer(Some((w / 2.0 + x, h - 30.0)), r.t);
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
        for (name, th) in theme::all() {
            let mut r = Run::new(s.clone());
            r.d.set_folder(true);
            r.d.set_background(s.programs.iter().cycle().take(6).cloned().collect());
            r.ms(500);
            let last = r.d.entries.len() - 1;
            for (what, i) in [("rest", None), ("grown", Some(1)), ("folder", Some(last)), ("menu", Some(1)), ("preview", Some(last - 1))] {
                if let Some(i) = i {
                    r.point(i);
                }
                if what == "preview" {
                    r.d.set_panel(Panel::None);
                    r.d.set_previews(true, 1280.0);
                    r.point(last - 1);
                    r.ms(400);
                    r.d.set_titles(&[(1, "A letter with a long title".into()), (2, "Report".into())]);
                    let c = r.d.card(r.d.panel().unwrap(), 0);
                    r.d.set_pointer(Some((c.x + 30.0, c.y + 40.0)), r.t);
                    r.ms(300);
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
            // what a program offers, and files held over the bin
            for what in ["jumps", "drop"] {
                let mut r = Run::new(s.clone());
                r.d.set_folder(true);
                r.d.set_bin(true);
                r.ms(600);
                let p = middle(&r, if what == "jumps" { 2.0 } else { 6.0 });
                if what == "jumps" {
                    r.d.set_pointer(Some(p), r.t);
                    r.ms(400);
                    let Some(Act::Jumps(key)) = r.d.menu() else { panic!() };
                    let one = |t: &str, k| Jump::test(t, k);
                    r.d.set_jumps(&key, vec![one("Plans.docx", Kind::Pinned), one("A very long name of a document that does not fit.pdf", Kind::Recent), one("Budget.xlsx", Kind::Recent), one("New window", Kind::Task)], &mut TextEngine::new());
                } else {
                    r.d.files_at(Some(p), r.t);
                    r.ms(400);
                }
                let (w, h) = r.d.window_size();
                let mut pm = Pixmap::new((w * 1.5) as u32, (h * 1.5) as u32).unwrap();
                r.d.draw(&mut Painter::new(pm.as_mut(), 1.5, &mut text), &th, true);
                let mut back = Pixmap::new(pm.width(), pm.height()).unwrap();
                back.fill(tiny_skia::Color::from_rgba8(90, 130, 170, 255));
                back.draw_pixmap(0, 0, pm.as_ref(), &Default::default(), Default::default(), None);
                image::save_buffer(dir.join(format!("dock-{name}-{what}.png")), back.data(), back.width(), back.height(), image::ColorType::Rgba8).unwrap();
            }
            // glass, with the icons as they are and all in the same shape
            for what in ["glass", "glass-even"] {
                let mut r = Run::new(s.clone());
                r.ms(600);
                let p = middle(&r, 1.0);
                r.d.set_pointer(Some(p), r.t);
                r.ms(400);
                if what == "glass-even" {
                    let all: Vec<_> = s.programs.iter().filter_map(|p| Some((p.key.clone(), crate::icons::plate(p.icon.as_ref()?, th.is_dark())))).collect();
                    r.d.set_looks(&all, true);
                }
                let (w, h) = r.d.window_size();
                let mut pm = Pixmap::new((w * 1.5) as u32, (h * 1.5) as u32).unwrap();
                let (pw, ph) = (pm.width(), pm.height());
                // (hills in the evening, or something like that)
                let colour = |x: f32, y: f32| [230.0 - 150.0 * x + 40.0 * (x * 9.0).sin(), 120.0 + 60.0 * (x * 5.0).cos() - 40.0 * y, 90.0 + 140.0 * x].map(|v: f32| v.clamp(0.0, 255.0) as u8);
                let fill = |w: u32, h: u32, y0: f32| {
                    let mut p = Pixmap::new(w, h).unwrap();
                    for (i, c) in p.data_mut().chunks_exact_mut(4).enumerate() {
                        let v = colour((i as u32 % w) as f32 / w as f32, y0 + (1.0 - y0) * (i as u32 / w) as f32 / h as f32);
                        c.copy_from_slice(&[v[0], v[1], v[2], 255]);
                    }
                    p
                };
                let part = Area { x: 0, y: ph as i32 - 110, w: pw as i32, h: 110 };
                let b = crate::glass::Behind::new(part, Arc::new(fill(pw.div_ceil(4), 28, 1.0 - 110.0 / ph as f32)));
                r.d.set_glass(crate::glass::clear(&b, &th).map(Arc::new));
                r.d.set_glass_at((part.x, part.y));
                r.d.draw(&mut Painter::new(pm.as_mut(), 1.5, &mut text), &th, true);
                let mut back = fill(pw, ph, 0.0);
                back.draw_pixmap(0, 0, pm.as_ref(), &Default::default(), Default::default(), None);
                image::save_buffer(dir.join(format!("dock-{name}-{what}.png")), back.data(), pw, ph, image::ColorType::Rgba8).unwrap();
            }
            // how an icon takes a press, a window that lands and one that sets out: a picture each 40 ms
            for what in ["press", "takes", "sends"] {
                let mut r = Run::new(state(vec![win(1, "b", false), win(2, "a", false)], Some(1)));
                let icons = s.programs.iter().filter(|p| p.icon.is_some()).take(2).map(|p| p.icon.clone());
                r.d.entries.iter_mut().zip(icons).for_each(|(e, i)| e.program.icon = i);
                r.ms(600);
                let p = middle(&r, 1.0);
                r.d.set_pointer(Some(p), r.t);
                r.ms(400);
                let (w, h) = ((r.d.window_size().0 * 1.5) as u32, (r.d.window_size().1 * 1.5) as u32);
                let part = 260;
                let mut back = Pixmap::new(part * 12, h).unwrap();
                back.fill(tiny_skia::Color::from_rgba8(90, 130, 170, 255));
                for i in 0..12 {
                    match (what, i) {
                        ("press", 1) => r.d.press(),
                        ("press", 5) => { r.d.release(); }
                        ("takes", 0) => r.d.flies(&[(1, Way::In)], &[1], r.t),
                        ("takes", 1) => r.d.flies(&[], &[], r.t),
                        ("sends", 1) => r.d.flies(&[(1, Way::Out)], &[1], r.t),
                        _ => {}
                    }
                    let mut pm = Pixmap::new(w, h).unwrap();
                    r.d.draw(&mut Painter::new(pm.as_mut(), 1.5, &mut text), &th, true);
                    let one = pm.clone_rect(tiny_skia::IntRect::from_xywh((w - part) as i32 / 2, 0, part, h).unwrap()).unwrap();
                    back.draw_pixmap((i * part) as i32, 0, one.as_ref(), &Default::default(), Default::default(), None);
                    r.ms(40);
                }
                image::save_buffer(dir.join(format!("dock-{name}-{what}.png")), back.data(), back.width(), back.height(), image::ColorType::Rgba8).unwrap();
            }
            // a group: closed, open, and an icon held over another one
            for what in ["group", "group-open", "group-join"] {
                let mut r = Run::new(s.clone());
                let keys: Vec<String> = s.programs.iter().map(|p| p.key.clone()).collect();
                let pin = if what == "group-join" { keys[0].clone() } else { format!("{GROUP}{}", keys[..3].join("|")) };
                r.d.set_pins(&[pin], &s.programs);
                r.ms(600);
                let p = middle(&r, 0.0);
                r.d.set_pointer(Some(p), r.t);
                r.ms(400);
                if what != "group" {
                    r.d.press();
                }
                if what == "group-open" {
                    r.d.release();
                    r.ms(300);
                }
                if what == "group-join" {
                    for i in 1..=10 {
                        let p = middle(&r, i as f32 / 10.0);
                        r.d.set_pointer(Some(p), r.t);
                        r.ms(16);
                    }
                    r.ms(500);
                }
                let (w, h) = r.d.window_size();
                let mut pm = Pixmap::new((w * 1.5) as u32, (h * 1.5) as u32).unwrap();
                r.d.draw(&mut Painter::new(pm.as_mut(), 1.5, &mut text), &th, true);
                let mut back = Pixmap::new(pm.width(), pm.height()).unwrap();
                back.fill(tiny_skia::Color::from_rgba8(90, 130, 170, 255));
                back.draw_pixmap(0, 0, pm.as_ref(), &Default::default(), Default::default(), None);
                image::save_buffer(dir.join(format!("dock-{name}-{what}.png")), back.data(), back.width(), back.height(), image::ColorType::Rgba8).unwrap();
            }
            // at the left edge, larger
            for what in ["rest", "name", "preview", "menu"] {
                let zoom = 1.3;
                let mut r = Run::new(s.clone());
                r.d.set_place(Edge::Left, zoom, Hide::Smart, (1280.0, 800.0), SCREEN);
                r.ms(600);
                let rest = r.d.resting();
                let at = (rest.x + rest.w / 2.0, rest.y + EDGE + ICON / 2.0 + ICON + GAP);
                if what != "rest" {
                    r.d.set_previews(what == "preview", 1280.0);
                    r.d.set_pointer(Some(at), r.t);
                    r.ms(500);
                    r.d.set_titles(&s.windows.iter().map(|w| (w.id, "A window".into())).collect::<Vec<_>>());
                }
                if what == "menu" {
                    r.d.menu();
                }
                let (w, h) = r.d.window_size();
                let mut pm = Pixmap::new((w * zoom * 1.5) as u32, (h * zoom * 1.5) as u32).unwrap();
                r.d.draw(&mut Painter::new(pm.as_mut(), 1.5 * zoom, &mut text), &th, true);
                let mut back = Pixmap::new(pm.width(), pm.height()).unwrap();
                back.fill(tiny_skia::Color::from_rgba8(90, 130, 170, 255));
                back.draw_pixmap(0, 0, pm.as_ref(), &Default::default(), Default::default(), None);
                image::save_buffer(dir.join(format!("dock-{name}-left-{what}.png")), back.data(), back.width(), back.height(), image::ColorType::Rgba8).unwrap();
            }
        }
    }
}
