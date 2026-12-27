//! The widgets' windows: one for each, on the desktop, below all others. Here they are moved, resized,
//! added and taken away; what is on them is drawn in `widgets/`, how they move is in
//! `widgets/motion.rs`, and who makes way for whom in `widgets/layout.rs`.

mod by_keyboard;

use std::time::{Duration, Instant};

use tiny_skia::Pixmap;
use winit::event::{ElementState, MouseButton, TouchPhase, WindowEvent};
use winit::event_loop::ActiveEventLoop;
use winit::window::{CursorIcon, WindowId};

use super::writing::Whose;
use super::App;
use crate::glass::{self, Behind};
use crate::i18n::t;
use crate::pages::Action;
use crate::platform;
use crate::pick;
use crate::settings::Settings;
use crate::shell::{self, Area};
use crate::store::Store;
use crate::surface::{Place, Surface};
use crate::ui::access::Keys;
use crate::ui::{hit_at, theme, Hit, Rect};
use crate::widgets::layout::{arrange, nearest_size, Screen};
use crate::widgets::menu::{Item, Menu};
use crate::widgets::motion::{rubber, Goal, Motion};
use crate::widgets::{photos, Ask, Do, Kind, List, Moving, Row, Size, Widget};

/// Around the plate, for its shadow (points).
pub(super) const AROUND: f32 = 5.0;
/// A press that moves less than this (points) is a click.
const CLICK: f64 = 5.0;
/// In the right lower corner: dragging it changes the size (points).
const HANDLE: f32 = 26.0;
/// Screens come and go, and what a widget shows changes. (A little less than a second: the app wakes
/// up once a second anyway.)
const LOOK: Duration = Duration::from_millis(900);
/// How often it is looked whether they still lie on the desktop, where that is not sure.
const KEEP: Duration = Duration::from_millis(200);
/// The least time between two steps of a movement. (On Windows the screen gives the beat.)
const FRAME: Duration = Duration::from_millis(if cfg!(windows) { 4 } else { 16 });
/// Around one that is lifted or changes its size: its shadow, and what it swings beyond its place (points).
const ROOM: f32 = 34.0;
/// Others make way for one that is held over them for so long: not for each it passes.
const STAYS: Duration = Duration::from_millis(130);
/// ... and as long as it stays within this (points).
const STILL: f64 = 18.0;
/// So much (points) a corner can be dragged beyond the sizes there are.
const GIVES: f32 = 26.0;
/// A finger that rests for so long asks for the menu.
const RESTS: Duration = Duration::from_millis(500);
/// How often it is looked whether the button is still down.
const HELD: Duration = Duration::from_millis(500);
/// The desktop is shown for so long when a widget was put there, and after it was let go there.
const SHOWS: Duration = Duration::from_millis(1900);
const LANDS: Duration = Duration::from_millis(1100);
/// Windows says that the desktop is in front some 50 ms before it is: so long, and so often, it is looked for.
const UNCOVERS: Duration = Duration::from_millis(400);
const LOOKS: Duration = Duration::from_millis(8);
/// How quickly the windows go out of sight for that (a part of the way in a second).
const VEILS: f32 = 6.0;

/// All of them.
#[derive(Default)]
pub(super) struct Host {
    list: Store<List>,
    all: Vec<One>,
    /// The main one first.
    screens: Vec<Screen>,
    looked: Option<Instant>,
    kept: Option<Instant>,
    /// Windows went just now, and the desktop may come before the widgets.
    uncovered: Option<Instant>,
    /// The list or the screens are not what the windows show.
    changed: bool,
    held: Option<Held>,
    menu: Option<Open>,
    /// Open it for this one, here (pixels).
    wants_menu: Option<(u32, (f64, f64))>,
    menu_by_keys: bool,
    /// The one with the keyboard; and the screen whose widgets are above the windows for that.
    keys: Option<by_keyboard::Held>,
    lifted: Option<usize>,
    asks: Vec<Ask>,
    /// This one's note is to be opened.
    wants_write: Option<u32>,
    /// A picture is being chosen for this one.
    choosing: Option<u32>,
    /// What is behind each screen's widgets.
    seen: Vec<Seen>,
    /// The programs that were asked for.
    pins: Option<Vec<String>>,
    /// A window could not be made: not again and again.
    failed: bool,
    /// The last step of what moves.
    stepped: Option<Instant>,
    /// Where the one that is held will be.
    landing: Option<Landing>,
    /// This one is to lie above the others.
    top: Option<u32>,
    /// The first ones are there: from now on new ones come in gently.
    begun: bool,
    /// Someone has turned animations off.
    still: bool,
    /// The desktop is shown above all windows: someone puts a widget there.
    veil: Option<Veil>,
    /// This one comes from the gallery and is not let go yet; and whether widgets were off before.
    fresh: Option<u32>,
    was_off: bool,
    wants_veil: Option<(usize, Option<Instant>, Instant)>,
}

/// The wallpaper laid over all windows of a screen, below the widgets.
struct Veil {
    window: WindowId,
    screen: usize,
    part: Area,
    /// The wallpaper, blurred, in every theme: who looks at it as long as this is there, and what was seen.
    _watch: glass::Watch,
    behind: Option<Behind>,
    /// How much of it there is, and the picture for that.
    seen: f32,
    drawn: f32,
    picture: Option<Pixmap>,
    made: Option<Key>,
    /// It goes then; None: as long as something is held.
    until: Option<Instant>,
    stepped: Instant,
    /// The widgets are above it (how many that were).
    above: usize,
    /// It takes clicks: what is below it can't be seen.
    blocks: bool,
}

/// The outline where the one that is held will be, in a window below the others.
struct Landing {
    window: WindowId,
    motion: Motion,
    to: Area,
    scale: f64,
}

/// One of them.
struct One {
    id: u32,
    window: WindowId,
    kind: &'static Kind,
    widget: Box<dyn Widget>,
    size: Size,
    /// Which of the screens, and where its plate is there (pixels of the whole desktop).
    screen: usize,
    at: Area,
    /// Points, in its window.
    pointer: Option<(f32, f32)>,
    hits: Vec<Hit<Action>>,
    looks: String,
    wake: Option<f64>,
    dirty: bool,
    /// What is behind its screen; and behind the widget itself, made for this place and theme.
    behind: Option<Behind>,
    pane: Option<Pane>,
    /// On its way to `at`, or held.
    moving: bool,
    motion: Motion,
    /// Its window has room around it.
    roomy: bool,
    /// Its corner was dragged: it does not look larger then.
    stretched: bool,
    /// From the window's corner to the plate's (pixels).
    pad: i32,
    /// The same in points.
    around: f32,
    /// Pictures of what is on it, for while it moves: in its size, and in the one before.
    shot: Option<Pixmap>,
    before: Option<Pixmap>,
    /// The size that was drawn last.
    drawn: Size,
    /// It was taken away, and is on its way out of sight.
    leaves: bool,
}

/// Which theme something was made for.
type Key = (theme::Style, bool);

struct Pane {
    picture: Pixmap,
    /// Where its corner is on the desktop (pixels).
    corner: (i32, i32),
    made: (Area, Key),
}

/// A screen, seen by someone who looks at what is behind it.
struct Seen {
    part: Area,
    watch: glass::Watch,
    behind: Option<Behind>,
}

/// Its menu, in a window above the others.
struct Open {
    id: u32,
    window: WindowId,
    menu: Menu,
}

/// One that is held with the button or a finger.
struct Held {
    id: u32,
    /// Where that began (pixels), and how far it was from the plate's corner (points): the left upper
    /// one, or when it is resized the right lower one.
    from: (f64, f64),
    grip: (f64, f64),
    resizes: bool,
    /// What was pressed on it.
    pressed: Option<Rect>,
    /// It is on its way: no click any more.
    moves: bool,
    finger: Option<u64>,
    since: Instant,
    /// Where it is held now, when that is news.
    now: Option<(f64, f64)>,
    stepped: Option<Instant>,
    checked: Instant,
    /// The button was not down when it was looked: its release may still be on its way.
    missed: bool,
    /// Where it and all others were when it began to move.
    home: (usize, Area, Size),
    base: Vec<(u32, usize, Area)>,
    /// Its own corner now; or the size that is dragged out (pixels).
    hand: (f32, f32),
    /// Others are to make way, when it stays there.
    waits: Option<(Instant, Land)>,
    /// It is slow since here.
    slow: (f64, f64),
    /// There is no room for the size someone wants.
    full: bool,
}

/// Where the one that is held lands, and where the others on that screen are then.
#[derive(Clone, Debug, PartialEq)]
struct Land {
    screen: usize,
    at: Area,
    size: Size,
    others: Vec<(u32, Area)>,
}

fn apart(a: (f64, f64), b: (f64, f64)) -> f64 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

/// Where a widget is that is held at `grip` (points from its corner) while the pointer is at `to`:
/// on the screen with the pointer, in that one's scale.
fn follow(to: (f64, f64), grip: (f64, f64), size: Size, screen: usize, screens: &[Screen]) -> (usize, Area) {
    let i = screens.iter().position(|s| s.contains(to)).unwrap_or(screen);
    let s = &screens[i];
    let (w, h) = s.size(size);
    let at = |v: f64, g: f64| (v - g * s.scale).round() as i32;
    (i, Area { x: at(to.0, grip.0), y: at(to.1, grip.1), w, h })
}

/// The size that is meant by dragging the corner of the plate `at` to there, and how large the plate
/// is meanwhile (points): as the hand wants it, but not much beyond what there is.
fn stretch(to: (f64, f64), grip: (f64, f64), at: Area, scale: f64, sizes: &[Size], now: Size) -> (Size, (f32, f32)) {
    let want = ((to.0 - at.x as f64) / scale + grip.0, (to.1 - at.y as f64) / scale + grip.1);
    let ends = |f: fn(&Size) -> f64| sizes.iter().map(f).fold((f64::MAX, 0.0f64), |(a, b), v| (a.min(v), b.max(v)));
    let (w, h) = (ends(|s| s.points().0), ends(|s| s.points().1));
    let line = |v: f64, (a, b): (f64, f64)| rubber(v as f32, a as f32, b as f32, GIVES);
    (nearest_size(sizes, want, now).unwrap_or(now), (line(want.0, w), line(want.1, h)))
}

fn numbers(a: Area) -> [f32; 4] {
    [a.x as f32, a.y as f32, a.w as f32, a.h as f32]
}

/// At rest in its place.
fn at_rest(at: Area) -> Goal {
    Goal { at: numbers(at), lifted: false, seen: true }
}

/// Where a menu of this size opens for the pointer: beside it, on the screen.
fn menu_place((x, y): (f64, f64), (w, h): (i32, i32), screen: Area) -> Area {
    let line = |v: f64, long: i32, from: i32, room: i32| (v as i32).min(from + room - long).max(from);
    Area { x: line(x, w, screen.x, screen.w), y: line(y, h, screen.y, screen.h), w, h }
}

fn screens(el: &ActiveEventLoop) -> Vec<Screen> {
    let main = el.primary_monitor().or_else(|| el.available_monitors().next());
    let mut all: Vec<Screen> = Vec::new();
    for m in main.into_iter().chain(el.available_monitors()) {
        let (p, s) = (m.position(), m.size());
        let a = Area { x: p.x, y: p.y, w: s.width as i32, h: s.height as i32 };
        // (two that show the same)
        if a.w > 0 && !all.iter().any(|o| o.all == a) {
            all.push(Screen { name: platform::screen_name(&m), all: a, free: platform::work_area(a), scale: m.scale_factor() });
        }
    }
    all
}

impl Host {
    fn one(&mut self, id: u32) -> Option<&mut One> {
        self.all.iter_mut().find(|o| o.id == id)
    }

    /// Where the others are.
    fn others(&self, id: u32) -> Vec<(u32, usize, Area)> {
        self.all.iter().filter(|o| o.id != id && !o.leaves).map(|o| (o.id, o.screen, o.at)).collect()
    }

    /// The one that is held and on its way.
    fn carried(&self) -> Option<&Held> {
        self.held.as_ref().filter(|d| d.moves)
    }

    /// Where one goes now.
    fn goal(&self, o: &One) -> Goal {
        match self.carried().filter(|d| d.id == o.id) {
            Some(d) if d.resizes => Goal { at: [o.at.x as f32, o.at.y as f32, d.hand.0, d.hand.1], lifted: true, seen: true },
            Some(d) => Goal { at: [d.hand.0, d.hand.1, o.at.w as f32, o.at.h as f32], lifted: true, seen: true },
            None => Goal { seen: !o.leaves, ..at_rest(o.at) },
        }
    }

    /// All have the places they have when it lands there. (Those elsewhere are where they were.)
    fn give_way(&mut self, d: &Held, l: &Land) {
        for o in self.all.iter_mut().filter(|o| !o.leaves) {
            let to = if o.id == d.id {
                if o.screen != l.screen {
                    (o.dirty, o.before, o.shot) = (true, None, None); // (it may have another scale)
                }
                (o.screen, o.size) = (l.screen, l.size);
                l.at
            } else if let Some((_, a)) = l.others.iter().find(|(id, _)| *id == o.id) {
                *a
            } else if let Some((.., a)) = d.base.iter().find(|(id, ..)| *id == o.id) {
                *a
            } else {
                continue;
            };
            o.moving |= o.at != to;
            o.at = to;
        }
    }

    /// The same from the list: also while there are no windows.
    fn listed(&self, id: u32, screen: usize) -> Vec<Area> {
        let known: Vec<_> = self.list.get().known().filter(|(p, _)| p.id != id).map(|(p, _)| (&p.spot, p.size)).collect();
        arrange(&known, &self.screens).into_iter().flatten().filter(|(s, _)| *s == screen).map(|(_, a)| a).collect()
    }

    /// Keep where it is from now on.
    fn keep(&mut self, id: u32, size: Size, screen: usize, at: Area, now: Instant) {
        let spot = self.screens[screen].spot(at);
        self.list.change(now, |l| {
            if let Some(p) = l.all.iter_mut().find(|p| p.id == id) {
                (p.size, p.spot) = (size, spot);
            }
        });
        self.changed = true;
    }

    /// For the Settings window.
    pub(super) fn rows(&self) -> Vec<Row> {
        self.list.get().known().map(|(p, k)| {
            let at = self.screens.iter().position(|s| s.name == p.spot.screen);
            Row { id: p.id, title: k.title, size: p.size, screen: at.filter(|_| self.screens.len() > 1).map(|i| i + 1), gone: at.is_none() && !self.screens.is_empty() }
        }).collect()
    }

    /// One of them shows this month's events.
    pub(super) fn wants_month(&self) -> bool {
        self.all.iter().any(|o| o.widget.wants_month())
    }

    pub(super) fn behind_is(&mut self, part: Area, b: &Option<Behind>) {
        // (others look at the same screens: what is the same is no reason to draw)
        self.seen.iter_mut().filter(|s| s.part == part && !glass::same(&s.behind, b)).for_each(|s| s.behind = b.clone());
        if let Some(v) = self.veil.as_mut().filter(|v| v.part == part && !glass::same(&v.behind, b)) {
            (v.behind, v.picture, v.drawn) = (b.clone(), None, -1.0);
        }
    }

    pub(super) fn photo_is(&mut self, path: &std::path::Path, size: (u32, u32), picture: &Option<Pixmap>) {
        for o in &mut self.all {
            o.dirty |= o.widget.give(path, size, picture);
        }
    }

    /// A picture was chosen.
    pub(super) fn photo_chosen(&mut self, path: &std::path::Path) {
        if let Some(id) = self.choosing.take() {
            self.set_data(id, path.to_string_lossy().into_owned(), Instant::now());
        }
    }

    /// Someone writes on this one.
    pub(super) fn written(&mut self, id: u32, text: String, now: Instant) {
        if self.list.get().all.iter().any(|p| p.id == id && p.data != text) {
            self.set_data(id, text, now);
        }
    }

    fn set_data(&mut self, id: u32, data: String, now: Instant) {
        if let Some(o) = self.one(id) {
            o.widget.set(&data);
            o.dirty = true;
        }
        self.list.change(now, |l| l.all.iter_mut().filter(|p| p.id == id).for_each(|p| p.data = data.clone()));
    }

    /// Look at what is behind the screens that have widgets, when they are to be of glass.
    fn look_behind(&mut self, glass: bool, tx: &crate::model::Tx) {
        let used = |a: &Area| self.all.iter().any(|o| self.screens[o.screen].all == *a);
        self.seen.retain(|s| glass && used(&s.part));
        for s in &self.screens {
            if glass && used(&s.all) && !self.seen.iter().any(|o| o.part == s.all) {
                let watch = glass::Watch::start(tx.clone());
                watch.ask(s.all);
                self.seen.push(Seen { part: s.all, watch, behind: None });
            }
        }
        self.seen.iter().for_each(|s| s.watch.ask(s.part));
    }

    /// What is behind this one now.
    fn see(&mut self, i: usize) {
        let o = &mut self.all[i];
        let new = self.seen.iter().find(|s| s.part == self.screens[o.screen].all).and_then(|s| s.behind.clone());
        let same = match (&o.behind, &new) {
            (None, None) => true,
            (Some(a), Some(b)) => std::sync::Arc::ptr_eq(&a.picture, &b.picture),
            _ => false,
        };
        if !same {
            (o.behind, o.pane, o.dirty) = (new, None, true);
        }
    }

    /// Windows go: Windows may have put the desktop before the widgets, so look at once.
    pub(super) fn is_uncovered(&mut self) {
        (self.kept, self.uncovered) = (None, Some(Instant::now()));
    }

    /// Draw all of them again: the theme or the language is another one.
    pub(super) fn all_dirty(&mut self) {
        self.all.iter_mut().for_each(|o| (o.dirty, o.before, o.shot) = (true, None, None));
        self.menu.iter_mut().for_each(|m| m.menu.dirty = true);
        self.veil.iter_mut().for_each(|v| v.drawn = -1.0);
    }
}

impl App {
    /// Returns what is wrong with the file.
    pub(super) fn load_widgets(&mut self) -> Option<String> {
        let (list, wrong) = Store::load("widgets", 1);
        self.widgets.list = list;
        wrong
    }

    /// Write what has changed; `now`: at once, because the app ends.
    pub(super) fn keep_widgets(&mut self, now: bool) {
        let list = &mut self.widgets.list;
        let done = if now { list.save() } else { list.flush(Instant::now()).map(|_| ()) };
        if let Err(e) = done {
            eprintln!("creative-island: {e}");
        }
    }

    pub(super) fn ask_widgets(&mut self, a: Ask) {
        self.widgets.asks.push(a); // (a new one needs the event loop)
    }

    /// Follow the setting and the list, and do what is due. Returns when to be called again.
    pub(super) fn run_widgets(&mut self, el: &ActiveEventLoop, now: Instant) -> Option<Instant> {
        let mut h = std::mem::take(&mut self.widgets);
        for a in std::mem::take(&mut h.asks) {
            self.widget_ask(el, &mut h, a, now);
        }
        let wake = if self.settings.widgets && !h.failed {
            self.run_shown(el, &mut h, now)
        } else {
            self.close_menu(&mut h);
            self.close_widgets_note();
            (h.seen, h.pins) = (Vec::new(), None);
            for o in std::mem::take(&mut h.all) {
                self.surfaces.remove(&o.window);
            }
            if let Some(l) = h.landing.take() {
                self.surfaces.remove(&l.window);
            }
            if let Some(v) = h.veil.take() {
                self.surfaces.remove(&v.window);
            }
            (h.held, h.looked, h.wants_menu, h.stepped, h.begun) = (None, None, None, None, false);
            if h.uncovered.take().is_some() {
                platform::genie::widgets_are_back();
            }
            (h.keys, h.lifted, h.menu_by_keys) = (None, None, false);
            h.failed &= self.settings.widgets;
            None
        };
        self.widgets = h;
        wake
    }

    fn run_shown(&mut self, el: &ActiveEventLoop, h: &mut Host, now: Instant) -> Option<Instant> {
        let mut wake: Vec<Instant> = Vec::new();
        let look = h.looked.is_none_or(|t| now >= t + LOOK);
        if look {
            let first = h.looked.replace(now).is_none();
            let screens = screens(el);
            h.still = !platform::genie::allowed();
            if !screens.is_empty() && (first || screens != h.screens) {
                if screens != h.screens {
                    h.held = None;
                    if let Some(v) = h.veil.take() {
                        self.surfaces.remove(&v.window);
                    }
                }
                (h.screens, h.changed) = (screens, true);
                self.refresh_settings_window();
            }
        }
        if h.screens.is_empty() {
            return None;
        }
        self.hold(h, now, &mut wake);
        if std::mem::take(&mut h.changed) {
            self.follow_list(el, h);
            if h.failed {
                return None; // (the next time all windows go)
            }
        }
        if look {
            h.look_behind(self.settings.widgets_glass && theme::Style::of(&self.settings.style) == theme::Style::Glass && !glass::saving_power(), &self.tx);
            self.island.cx.now = now;
            h.all.iter_mut().for_each(|o| o.widget.refresh(&mut self.island.cx));
            if h.all.iter().any(|o| o.widget.wants_pins()) && h.pins.as_ref() != Some(&self.settings.dock_pins) {
                h.pins = Some(self.settings.dock_pins.clone());
                shell::ask_programs(super::dock::programs(&self.settings.dock_pins), self.tx.clone());
            }
        }
        h.settle_keys();
        self.lift_widgets(h, now);
        let time = self.island.cx.time;
        // (the Calendar page may show another month: then this one's events are not here)
        let other = self.island.cx.calendar.loaded.is_some_and(|m| m != crate::days::month(crate::days::date(time), 0));
        for i in 0..h.all.len() {
            h.see(i);
            let o = &mut h.all[i];
            if let Some(path) = o.widget.wants((o.at.w as u32, o.at.h as u32)) {
                read_photo(path, (o.at.w as u32, o.at.h as u32), self.tx.clone());
            }
            if other && o.widget.wants_month() && !o.looks.is_empty() {
                o.wake = None;
            } else if look || o.wake.is_some_and(|w| time >= w) {
                let looks = o.widget.looks(&self.island.cx, o.size);
                o.dirty |= looks != o.looks;
                (o.looks, o.wake) = (looks, o.widget.wake(&self.island.cx).filter(|w| *w > time));
            }
            if o.moving {
                continue;
            }
            wake.extend(o.wake.map(|w| now + Duration::from_secs_f64((w - time).clamp(0.0, 3600.0))));
            if o.dirty || self.surfaces.get(&o.window).is_some_and(|s| s.is_due()) {
                let keys = h.keys.filter(|k| k.id == o.id).map(|k| k.keys);
                self.paint_widget(o, keys);
            }
        }
        self.animate(el, h, now, &mut wake);
        self.run_veil(el, h, now, &mut wake);
        h.uncovered = h.uncovered.filter(|t| now < *t + UNCOVERS && platform::desktop_in_front());
        let every = if h.uncovered.is_some() { LOOKS } else { KEEP };
        let keeps = cfg!(windows) && h.veil.is_none() && h.kept.is_none_or(|t| now >= t + every);
        if keeps || h.top.is_some() {
            // (the one that is held above the others, and the outline below them)
            let top = h.top.take().or(h.carried().map(|d| d.id));
            let mut order: Vec<_> = h.all.iter().filter(|o| Some(o.id) == top).chain(h.all.iter().filter(|o| Some(o.id) != top)).map(|o| o.window).collect();
            order.extend(h.landing.as_ref().map(|l| l.window));
            let all: Vec<_> = order.iter().filter_map(|w| Some(&*self.surfaces.get(w)?.window)).collect();
            if keeps {
                h.kept = Some(now);
                // (without any there is nothing to wait for)
                if platform::keep_on_desktop(&all) || h.uncovered.is_some() && all.is_empty() {
                    h.uncovered = None;
                    platform::genie::widgets_are_back();
                }
            }
            if top.is_some() && h.veil.is_none() {
                platform::stack(&all);
            }
        }
        wake.extend(h.uncovered.map(|_| now + LOOKS));
        if let Some((id, at)) = h.wants_menu.take() {
            self.open_menu(el, h, id, at, now);
        }
        if let Some(id) = h.wants_write.take() {
            if let Some(o) = h.all.iter().find(|o| o.id == id) {
                let text = h.list.get().all.iter().find(|p| p.id == id).map(|p| p.data.clone()).unwrap_or_default();
                self.open_note(el, Whose::Widget(id), &text, o.at, h.screens[o.screen].scale, now);
            }
        }
        if h.menu.as_ref().and_then(|m| m.menu.ends()).is_some_and(|t| now >= t) {
            self.close_menu(h);
        }
        if let Some(m) = &mut h.menu {
            wake.extend(m.menu.ends());
            if m.menu.dirty {
                self.paint_menu(m);
            }
        }
        wake.into_iter().min()
    }

    // -- the desktop above everything ----------------------------------------

    /// Show the desktop of this screen, with its widgets, above all windows. `until`: that long.
    fn unveil(&mut self, h: &mut Host, screen: usize, until: Option<Instant>, now: Instant) {
        // (window managers on Linux keep widgets below everything, also below this)
        if !cfg!(windows) {
            return;
        }
        match &mut h.veil {
            Some(v) if v.screen == screen => v.until = until,
            old => {
                if let Some(v) = old.take() {
                    self.surfaces.remove(&v.window);
                    // (those on that screen go back below its windows)
                    let held = h.held.as_ref().map(|d| d.id);
                    let all: Vec<_> = h.all.iter().filter(|o| Some(o.id) != held).filter_map(|o| Some(&*self.surfaces.get(&o.window)?.window)).collect();
                    platform::keep_on_desktop(&all);
                }
                h.wants_veil = Some((screen, until, now));
            }
        }
    }

    fn run_veil(&mut self, el: &ActiveEventLoop, h: &mut Host, now: Instant, wake: &mut Vec<Instant>) {
        if let Some((screen, until, _)) = h.wants_veil.take() {
            let Some(s) = h.screens.get(screen) else { return };
            let a = s.all;
            match Surface::overlay(el, "creative-island desktop", Some(Place { x: a.x, y: a.y, w: a.w as u32, h: a.h as u32 })) {
                Ok(mut w) => {
                    w.scale = s.scale;
                    w.keep_place();
                    let behind = h.seen.iter().find(|o| o.part == a).and_then(|o| o.behind.clone());
                    let watch = glass::Watch::start(self.tx.clone());
                    watch.ask(a);
                    h.veil = Some(Veil { window: w.id(), screen, part: a, _watch: watch, behind, seen: 0.0, drawn: -1.0, picture: None, made: None, until, stepped: now, above: 0, blocks: false });
                    self.surfaces.insert(w.id(), w);
                }
                Err(e) => eprintln!("creative-island: could not show the desktop: {e}"),
            }
        }
        let Some(v) = &mut h.veil else { return };
        let on = v.until.is_none_or(|t| now < t);
        let dt = (now - v.stepped).as_secs_f32().min(0.05);
        v.stepped = now;
        let to = on as u8 as f32;
        v.seen = if h.still { to } else if on { (v.seen + dt * VEILS).min(1.0) } else { (v.seen - dt * VEILS).max(0.0) };
        if !on && v.seen <= 0.0 {
            self.surfaces.remove(&v.window);
            (h.veil, h.kept) = (None, None); // (they go back to the desktop at once)
            return;
        }
        if v.seen != v.drawn {
            v.drawn = v.seen;
            let theme = theme::choose(&self.settings.style, &self.settings.theme, self.system_dark);
            if let Some(s) = self.surfaces.get_mut(&v.window) {
                if v.picture.is_none() || v.made != Some(theme.key()) {
                    // (behind the Dock it looks the same: made of the wallpaper)
                    let (over, share) = glass::tint(&theme);
                    v.made = Some(theme.key());
                    v.picture = v.behind.as_ref().and_then(|b| glass::pane(b, over, share.min(0.72) * 0.6));
                }
                let k = v.seen * v.seen * (3.0 - 2.0 * v.seen);
                let took = s.paint(true, &mut self.text, |p, _, (w, h)| {
                    let same = v.picture.as_ref().filter(|q| q.data().len() == p.pm.data_mut().len());
                    match same {
                        Some(q) => p.pm.data_mut().copy_from_slice(q.data()),
                        None => {
                            p.clear((0.0, 0.0, w, h));
                            p.round_rect(0.0, 0.0, w, h, 0.0, theme.bg_bottom, 0.86);
                        }
                    }
                    crate::widgets::motion::dim(&mut p.pm, k);
                    (0.0, 0.0, w, h)
                });
                if !s.shown {
                    s.show(true);
                    s.click_areas(&[], false);
                    platform::raise(&s.window);
                    v.above = 0;
                }
                if let Some(took) = took {
                    self.count_frame(took);
                }
            }
        }
        let blocks = on && v.until.is_some();
        if let Some(s) = self.surfaces.get_mut(&v.window).filter(|_| blocks != v.blocks) {
            let a = h.screens.get(v.screen).map(|s| s.all).unwrap_or_default();
            let all = Rect::new(0.0, 0.0, (a.w as f64 / s.scale) as f32, (a.h as f64 / s.scale) as f32);
            s.click_areas(if blocks { std::slice::from_ref(&all) } else { &[] }, false);
            v.blocks = blocks;
        }
        // (the outline, the widgets, what is held, and the Dock above them all)
        let number = h.all.len() + 1 + h.landing.is_some() as usize * 1000;
        if v.above != number || h.top.is_some() {
            v.above = number;
            let held = h.held.as_ref().map(|d| d.id);
            let on_it = |o: &&One| o.screen == v.screen || Some(o.id) == held;
            let mut order: Vec<WindowId> = h.landing.iter().map(|l| l.window).collect();
            order.extend(h.all.iter().filter(on_it).filter(|o| Some(o.id) != held).map(|o| o.window));
            order.extend(h.all.iter().filter(|o| Some(o.id) == held).map(|o| o.window));
            order.extend(self.dock_windows());
            order.extend(self.notch);
            for w in order.iter().filter_map(|w| self.surfaces.get(w)).filter(|s| s.shown) {
                platform::raise(&w.window);
            }
        }
        if v.seen != to {
            self.moves = true;
            wake.push(now + FRAME);
        }
        wake.extend(v.until.filter(|t| now < *t));
    }

    /// Take a new one from the gallery: it is held where the pointer is.
    fn take_new(&mut self, el: &ActiveEventLoop, h: &mut Host, key: &'static str, now: Instant) {
        let Some(size) = crate::widgets::kind(key).map(|k| k.sizes[0]) else { return };
        let to = platform::cursor_position(h.screens[0].scale).unwrap_or_default();
        let i = h.screens.iter().position(|s| s.contains(to)).unwrap_or(0);
        let Some(at) = h.screens[i].free_place(size, &h.listed(0, i)) else { return self.announce(t("widgets.full"), "", "info", "") };
        let spot = h.screens[i].spot(at);
        h.was_off = !self.settings.widgets;
        let id = h.list.change(now, |l| l.add(key, size, spot));
        (h.fresh, h.failed, h.begun) = (Some(id), false, true);
        if h.was_off {
            self.change_settings(Settings { widgets: true, ..self.settings.clone() });
        }
        self.follow_list(el, h);
        h.changed = false;
        let (w, high) = size.points();
        let grip = (w / 2.0, high / 2.0);
        let (screen, there) = follow(to, grip, size, i, &h.screens);
        let base = h.others(id);
        let Some(o) = h.one(id) else { return };
        // (it comes out of the hand)
        (o.motion, o.moving) = (Motion::new(numbers(there), false), true);
        h.held = Some(Held {
            id, from: to, grip, resizes: false, pressed: None, moves: true, finger: None, since: now, now: Some(to), stepped: None, checked: now, missed: false,
            home: (i, at, size), base, hand: (there.x as f32, there.y as f32), waits: None, slow: to, full: false,
        });
        h.top = Some(id);
        self.unveil(h, screen, None, now);
    }

    // -- one that is held ---------------------------------------------------

    fn hold(&mut self, h: &mut Host, now: Instant, wake: &mut Vec<Instant>) {
        let Some(mut d) = h.held.take() else { return };
        if d.finger.is_some() && !d.moves {
            if now >= d.since + RESTS {
                h.wants_menu = Some((d.id, d.from));
                return;
            }
            wake.push(d.since + RESTS);
        }
        if d.finger.is_none() {
            if now >= d.checked + HELD {
                let down = platform::button_held();
                if !down && d.missed {
                    h.changed = true; // (back to where it was)
                    return;
                }
                (d.checked, d.missed) = (now, !down);
            }
            wake.push(d.checked + HELD);
        }
        if let Some((due, land)) = d.waits.take() {
            if now >= due {
                h.give_way(&d, &land);
            } else {
                wake.push(due);
                d.waits = Some((due, land));
            }
        }
        if let Some(to) = d.now {
            match d.stepped.map(|t| t + FRAME).filter(|t| now < *t) {
                Some(due) => wake.push(due),
                None => {
                    (d.now, d.stepped) = (None, Some(now));
                    self.step_held(h, &mut d, to, Some(now));
                    wake.extend(d.waits.as_ref().map(|w| w.0));
                }
            }
        }
        h.held = Some(d);
    }

    /// It is held there now. `now`: others wait a moment before they make way; None: it is let go.
    fn step_held(&mut self, h: &mut Host, d: &mut Held, to: (f64, f64), now: Option<Instant>) {
        let Some(i) = h.all.iter().position(|o| o.id == d.id) else { return };
        if !d.moves {
            if apart(to, d.from) < CLICK * h.screens[h.all[i].screen].scale {
                return;
            }
            d.moves = true;
            self.close_menu(h);
            self.close_note();
            let o = &mut h.all[i];
            (o.moving, o.stretched, d.home) = (true, d.resizes, (o.screen, o.at, o.size));
            d.base = h.others(d.id);
            h.top = Some(d.id);
        }
        let near = |screen: usize| -> (Vec<u32>, Vec<Area>) { d.base.iter().filter(|(_, s, _)| *s == screen).map(|(id, _, a)| (*id, *a)).unzip() };
        let sizes = h.all[i].kind.sizes;
        if d.resizes {
            let (screen, home, _) = d.home;
            let s = &h.screens[screen];
            let (size, (w, high)) = stretch(to, d.grip, home, s.scale, sizes, h.all[i].size);
            d.hand = (w * s.scale as f32, high * s.scale as f32);
            d.full = false;
            if size != h.all[i].size {
                let (w, high) = s.size(size);
                let (ids, all) = near(screen);
                let at = s.moved_in(Area { w, h: high, ..home });
                match s.make_way(at, &all, Some(home)) {
                    Some(way) => {
                        let l = Land { screen, at, size, others: ids.into_iter().zip(way).collect() };
                        h.give_way(d, &l);
                    }
                    None => d.full = true,
                }
            }
            return;
        }
        let (screen, raw) = follow(to, d.grip, d.home.2, h.all[i].screen, &h.screens);
        d.hand = (raw.x as f32, raw.y as f32);
        let (ids, all) = near(screen);
        let home = Some(d.home.1).filter(|_| d.home.0 == screen);
        let land = match h.screens[screen].land(raw, &all, home) {
            Some((at, others)) => Land { screen, at, size: d.home.2, others: ids.into_iter().zip(others).collect() },
            None => Land { screen: d.home.0, at: d.home.1, size: d.home.2, others: Vec::new() },
        };
        let shoves = land.others.iter().any(|(id, a)| d.base.iter().any(|(b, _, c)| b == id && a != c));
        let same = land.others.iter().all(|(id, a)| h.all.iter().any(|o| o.id == *id && o.at == *a));
        if apart(to, d.slow) > STILL * h.screens[screen].scale {
            (d.slow, d.waits) = (to, None);
        }
        d.waits = match now {
            // (it is above the same one for a while already)
            Some(now) if shoves && !same => Some(match d.waits.take() {
                Some((due, l)) if l == land => (due, l),
                _ => (now + STAYS, land),
            }),
            _ => {
                h.give_way(d, &land);
                None
            }
        };
    }

    fn let_go(&mut self, h: &mut Host, at: Option<(f64, f64)>, now: Instant) {
        let Some(mut d) = h.held.take() else { return };
        if let Some(to) = at.or(d.now) {
            self.step_held(h, &mut d, to, None);
        }
        let Some(o) = h.one(d.id) else { return };
        if !d.moves {
            let hit = o.pointer.and_then(|(x, y)| Some((hit_at(&o.hits, x, y)?, x, y)));
            let what = hit.filter(|(h, ..)| Some(h.rect) == d.pressed && !d.resizes).map(|(h, x, y)| h.action(x, y));
            if let Some(a) = what {
                self.widget_act(h, d.id, a, false, now);
            }
            return;
        }
        if d.full {
            self.announce(t("widgets.full"), "", "info", "");
        }
        self.keep_places(h, d.id, &d.base, now);
    }

    /// Save where this one is, and those that made way for it. (They glide there meanwhile.)
    fn keep_places(&mut self, h: &mut Host, id: u32, base: &[(u32, usize, Area)], now: Instant) {
        let here = h.one(id).map(|o| o.screen);
        // (also those that are not where the list has them, on a smaller screen say: else they and
        // the ones that moved would change places again)
        let elsewhere = |o: &One| h.list.get().known().any(|(p, _)| p.id == o.id && h.screens[o.screen].place(&p.spot, p.size) != o.at);
        let moved: Vec<_> = h.all.iter().filter(|o| !o.leaves)
            .filter(|o| o.id == id || base.iter().any(|(b, _, a)| *b == o.id && *a != o.at) || Some(o.screen) == here && elsewhere(o))
            .map(|o| (o.id, o.size, o.screen, o.at)).collect();
        for (id, size, screen, at) in moved {
            h.keep(id, size, screen, at, now);
        }
        self.refresh_settings_window();
    }

    /// Give it another size where it is; the others make way. Without room for that, it stays as it was.
    fn resize(&mut self, h: &mut Host, id: u32, size: Size, now: Instant) {
        let Some((screen, home)) = h.one(id).map(|o| (o.screen, o.at)) else { return };
        let base = h.others(id);
        let (ids, all): (Vec<u32>, Vec<Area>) = base.iter().filter(|(_, s, _)| *s == screen).map(|(id, _, a)| (*id, *a)).unzip();
        let s = &h.screens[screen];
        let (w, high) = s.size(size);
        let at = s.moved_in(Area { w, h: high, ..home });
        let Some(way) = s.make_way(at, &all, Some(home)) else { return self.announce(t("widgets.full"), "", "info", "") };
        for o in &mut h.all {
            let to = if o.id == id { Some(at) } else { ids.iter().position(|i| *i == o.id).map(|i| way[i]) };
            if let Some(to) = to {
                o.moving |= o.at != to;
                o.at = to;
            }
            if o.id == id {
                (o.size, o.stretched) = (size, true);
            }
        }
        h.top = Some(id);
        self.keep_places(h, id, &base, now);
    }

    // -- on their way -------------------------------------------------------

    /// One step for all that move.
    fn animate(&mut self, el: &ActiveEventLoop, h: &mut Host, now: Instant, wake: &mut Vec<Instant>) {
        let target = h.carried().filter(|d| !d.resizes).and_then(|d| h.all.iter().find(|o| o.id == d.id)).map(|o| (o.at, h.screens[o.screen].scale));
        if h.landing.is_none() && target.is_none() && !h.all.iter().any(|o| o.moving) {
            h.stepped = None;
            return;
        }
        if let Some(due) = h.stepped.map(|t| t + FRAME).filter(|t| now < *t) {
            return wake.push(due);
        }
        // (the first step is as long as a picture is shown; and after a pause nothing leaps)
        let dt = h.stepped.replace(now).map_or(1.0 / 60.0, |t| (now - t).as_secs_f32()).clamp(0.001, 0.05);
        let mut all = std::mem::take(&mut h.all);
        for o in all.iter_mut().filter(|o| o.moving) {
            let (goal, held) = (h.goal(o), h.carried().filter(|d| d.id == o.id).map(|d| d.resizes));
            let news = if h.still && held.is_none() {
                o.motion.jump(&goal);
                true
            } else {
                o.motion.step(&goal, held == Some(false), held == Some(true), dt)
            };
            if held.is_none() && o.motion.is_at(&goal) && !o.leaves {
                let keys = h.keys.filter(|k| k.id == o.id).map(|k| k.keys);
                self.rest(o, &h.screens[o.screen], keys);
            } else if news || o.dirty || o.drawn != o.size || self.surfaces.get(&o.window).is_some_and(|s| s.is_due()) {
                o.roomy |= !o.motion.only_glides(&goal);
                self.paint_moving(o, &h.screens[o.screen]);
            }
        }
        all.retain(|o| {
            let gone = o.leaves && o.motion.gone();
            if gone {
                self.surfaces.remove(&o.window);
            }
            !gone
        });
        h.all = all;
        self.show_landing(el, h, target, dt);
        if h.landing.is_some() || h.all.iter().any(|o| o.moving) {
            self.moves = true;
            wake.push(if cfg!(windows) { now } else { now + FRAME });
        }
    }

    /// It is where it belongs, and is drawn there as ever.
    fn rest(&mut self, o: &mut One, screen: &Screen, keys: Option<Keys>) {
        (o.moving, o.roomy, o.stretched, o.shot, o.before, o.dirty) = (false, false, false, None, None, true);
        self.place_widget(o, screen);
        self.paint_widget(o, keys);
    }

    /// The outline goes where it will be; without `to` it fades.
    fn show_landing(&mut self, el: &ActiveEventLoop, h: &mut Host, to: Option<(Area, f64)>, dt: f32) {
        if let (None, Some((at, scale))) = (&h.landing, to) {
            match Surface::desktop(el, "creative-island widget place", window_place(at, scale)) {
                Ok(mut s) => {
                    s.scale = scale;
                    s.keep_place();
                    h.landing = Some(Landing { window: s.id(), motion: Motion::new(numbers(at), false), to: at, scale });
                    h.top = h.carried().map(|d| d.id);
                    self.surfaces.insert(s.id(), s);
                }
                Err(e) => return eprintln!("creative-island: could not show where a widget goes: {e}"),
            }
        }
        let Some(l) = &mut h.landing else { return };
        if let Some((at, scale)) = to {
            if scale != l.scale {
                l.motion = Motion::new(numbers(at), false);
            }
            (l.to, l.scale) = (at, scale);
        }
        let goal = Goal { seen: to.is_some(), ..at_rest(l.to) };
        let news = if h.still { l.motion.jump(&goal); true } else { l.motion.step(&goal, false, false, dt) };
        let gone = to.is_none() && l.motion.gone();
        if let Some(s) = self.surfaces.get_mut(&l.window).filter(|_| news && !gone) {
            let [x, y, ..] = l.motion.at();
            s.scale = l.scale;
            s.place(window_place(Area { x: x.round() as i32, y: y.round() as i32, ..l.to }, l.scale));
            let (r, seen) = (plate(l.to, pad(AROUND, l.scale), l.scale), l.motion.seen());
            let theme = theme::choose(&self.settings.style, &self.settings.theme, self.system_dark);
            s.paint(true, &mut self.text, |p, _, (w, h)| {
                p.clear((0.0, 0.0, w, h));
                crate::widgets::draw_landing(p, &theme, r, seen);
                (0.0, 0.0, w, h)
            });
            if !s.shown {
                s.show(true);
                s.click_areas(&[], false);
                h.top = h.held.as_ref().map(|d| d.id);
            }
        }
        if gone {
            self.surfaces.remove(&l.window);
            h.landing = None;
        }
    }

    /// Draw one where it is on its way: its plate, with pictures of what is on it.
    fn paint_moving(&mut self, o: &mut One, screen: &Screen) {
        let theme = theme::choose(&self.settings.style, &self.settings.theme, self.system_dark);
        let scale = screen.scale;
        let [x, y, w, high] = o.motion.at();
        let cx = &self.island.cx;
        if o.drawn != o.size {
            let old = o.shot.take().or_else(|| crate::widgets::content(&mut self.text, &theme, cx, o.widget.as_mut(), o.drawn, scale as f32));
            // (in the middle of the last change it goes on from what is to be seen)
            o.before = match (o.before.take(), old) {
                (Some(b), Some(a)) if o.motion.mix() < 1.0 => crate::widgets::motion::blend(&b, &a, o.motion.mix()),
                (_, old) => old,
            };
            o.drawn = o.size;
            o.motion.mix_anew();
        }
        if o.shot.is_none() || o.dirty {
            o.shot = crate::widgets::content(&mut self.text, &theme, cx, o.widget.as_mut(), o.size, scale as f32);
        }
        if o.motion.mix() >= 1.0 {
            o.before = None;
        }
        o.dirty = false;
        let Some(s) = self.surfaces.get_mut(&o.window) else { return };
        s.scale = scale;
        let at = Area { x: x.round() as i32, y: y.round() as i32, w: w.round() as i32, h: high.round() as i32 };
        // (its window keeps one size on the way: another one takes time)
        let (pad, room) = if o.roomy {
            let all = o.kind.sizes.iter().map(|s| screen.size(*s)).fold((o.at.w, o.at.h), |a, b| (a.0.max(b.0), a.1.max(b.1)));
            o.hits.clear();
            (pad(ROOM, scale), all)
        } else {
            (pad(AROUND, scale), (o.at.w, o.at.h))
        };
        o.pads(pad, scale);
        s.place(Place { x: at.x - pad, y: at.y - pad, w: (room.0 + 2 * pad) as u32, h: (room.1 + 2 * pad) as u32 });
        s.keep_place();
        let r = Rect::new(pad as f32 / scale as f32, pad as f32 / scale as f32, w / scale as f32, high / scale as f32);
        s.click_areas(&[r], false);
        let (key, clear) = (theme.key(), theme.style == theme::Style::Glass);
        if clear && o.pane.as_ref().is_none_or(|p| p.made.1 != key || !covers(p.made.0, wider(at, pad.min(16)))) {
            let ((over, share), made) = (glass::tint(&theme), wider(at, 110));
            o.pane = o.behind.as_ref().and_then(|b| b.cut(made)).and_then(|b| Some(Pane { picture: glass::pane(&b, over, share)?, corner: (b.part.x, b.part.y), made: (made, key) }));
        }
        let glass = o.pane.as_ref().filter(|_| clear).map(|p| (&p.picture, (p.corner.0 - at.x + pad, p.corner.1 - at.y + pad)));
        let Some(shot) = &o.shot else { return };
        let look = Moving {
            plate: r, zoom: if o.stretched { 1.0 } else { o.motion.zoom() }, lift: o.motion.lift(), seen: o.motion.seen(), content: shot,
            before: o.before.as_ref().map(|b| (b, o.motion.mix())), fills: o.widget.fills(), stretched: o.stretched && o.motion.lift() > 0.0, glass,
        };
        let took = s.paint(true, &mut self.text, |p, _, (w, h)| {
            p.clear((0.0, 0.0, w, h));
            crate::widgets::draw_moving(p, &theme, &look);
            (0.0, 0.0, w, h)
        });
        if let Some(took) = took {
            self.count_frame(took);
        }
    }

    // -- the list -----------------------------------------------------------

    fn widget_ask(&mut self, el: &ActiveEventLoop, h: &mut Host, a: Ask, now: Instant) {
        h.changed = true;
        if h.screens.is_empty() || !self.settings.widgets {
            h.screens = screens(el);
        }
        match a {
            Ask::Remove(id) => h.list.change(now, |l| l.all.retain(|p| p.id != id)),
            Ask::Add(_) | Ask::Bring(_) | Ask::Carry(_) if h.screens.is_empty() => {}
            Ask::Carry(key) => {
                h.looked.get_or_insert(now);
                self.take_new(el, h, key, now);
            }
            Ask::To(x, y) => {
                h.changed = false;
                if let Some(d) = h.held.as_mut().filter(|d| Some(d.id) == h.fresh) {
                    d.now = Some((x, y));
                    let on = h.screens.iter().position(|s| s.contains((x, y)));
                    if let Some(i) = on.filter(|i| h.veil.as_ref().is_some_and(|v| v.screen != *i)) {
                        self.unveil(h, i, None, now);
                    }
                }
                return;
            }
            Ask::Release => {
                if h.fresh.take().is_some() {
                    self.let_go(h, platform::cursor_position(1.0), now);
                    if let Some(v) = &mut h.veil {
                        v.until = Some(now + LANDS);
                    }
                }
            }
            Ask::Back => {
                if let Some(id) = h.fresh.take() {
                    h.held = None;
                    h.list.change(now, |l| l.all.retain(|p| p.id != id));
                    if let Some(v) = &mut h.veil {
                        v.until = Some(now);
                    }
                    if std::mem::take(&mut h.was_off) {
                        self.change_settings(Settings { widgets: false, ..self.settings.clone() });
                    }
                }
            }
            Ask::Add(key) => {
                let Some(size) = crate::widgets::kind(key).map(|k| k.sizes[0]) else { return };
                match h.screens[0].free_place(size, &h.listed(0, 0)) {
                    Some(at) => {
                        let spot = h.screens[0].spot(at);
                        h.list.change(now, |l| _ = l.add(key, size, spot));
                        (h.failed, h.begun) = (false, true);
                        // (it would come behind the windows, and nobody would know)
                        self.unveil(h, 0, Some(now + SHOWS), now);
                        if !self.settings.widgets {
                            self.change_settings(Settings { widgets: true, ..self.settings.clone() });
                        }
                    }
                    None => self.announce(t("widgets.full"), "", "info", ""),
                }
            }
            Ask::Bring(id) => {
                let Some(size) = h.list.get().all.iter().find(|p| p.id == id).map(|p| p.size) else { return };
                match h.screens[0].free_place(size, &h.listed(id, 0)) {
                    Some(at) => h.keep(id, size, 0, at, now),
                    None => self.announce(t("widgets.full"), "", "info", ""),
                }
            }
        }
        self.refresh_settings_window();
    }

    /// A window for each in the list whose screen is there, where it belongs.
    fn follow_list(&mut self, el: &ActiveEventLoop, h: &mut Host) {
        let known: Vec<_> = h.list.get().known().map(|(p, k)| (p.clone(), k)).collect();
        let places = arrange(&known.iter().map(|(p, _)| (&p.spot, p.size)).collect::<Vec<_>>(), &h.screens);
        let there: Vec<_> = known.into_iter().zip(places).filter_map(|((p, k), a)| Some((p, k, a?))).collect();
        let known: Vec<u32> = h.list.get().known().map(|(p, _)| p.id).collect();
        for mut o in std::mem::take(&mut h.all) {
            if there_is(&there, o.id) {
                o.leaves = false;
                h.all.push(o);
            } else if !known.contains(&o.id) && h.screens.get(o.screen).is_some_and(|s| s.contains((o.at.x as f64, o.at.y as f64))) {
                // (taken away by someone: it fades. With its screen it just goes.)
                (o.leaves, o.moving) = (true, true);
                h.all.push(o);
            } else {
                self.surfaces.remove(&o.window);
            }
        }
        if h.held.as_ref().is_some_and(|d| !h.all.iter().any(|o| o.id == d.id && !o.leaves)) {
            h.held = None;
        }
        if h.menu.as_ref().is_some_and(|m| !h.all.iter().any(|o| o.id == m.id && !o.leaves)) {
            self.close_menu(h);
        }
        self.close_note();
        // (who is held stays with the pointer)
        let held = h.carried().map(|d| d.id);
        let comes = h.begun && !h.still;
        h.begun = true;
        for (p, kind, (screen, at)) in there.into_iter().filter(|(p, ..)| Some(p.id) != held) {
            let i = match h.all.iter().position(|o| o.id == p.id) {
                Some(i) => i,
                None => match Surface::desktop(el, "creative-island widget", window_place(at, h.screens[screen].scale)) {
                    Ok(mut s) => {
                        s.accessible(el, &self.tx);
                        let window = s.id();
                        self.surfaces.insert(window, s);
                        h.all.push(One {
                            id: p.id, window, kind, widget: (kind.make)(), size: p.size, screen, at, pointer: None, hits: Vec::new(), looks: String::new(), wake: None, dirty: true,
                            behind: None, pane: None, moving: comes, motion: Motion::new(numbers(at), !comes), roomy: comes, stretched: false, pad: 0, around: 0.0,
                            shot: None, before: None, drawn: p.size, leaves: false,
                        });
                        h.looked = None; // (find out how it looks)
                        h.all.len() - 1
                    }
                    Err(e) => {
                        eprintln!("creative-island: could not open a widget: {e}");
                        h.failed = true;
                        return;
                    }
                },
            };
            let o = &mut h.all[i];
            (o.size, o.screen, o.at, o.dirty) = (p.size, screen, at, true);
            o.widget.set(&p.data);
            h.see(i);
            let o = &mut h.all[i];
            o.moving |= !o.motion.is_at(&at_rest(at)) || o.drawn != o.size;
            if !o.moving {
                self.place_widget(o, &h.screens[screen]);
            }
            if self.surfaces.get(&o.window).is_some_and(|s| !s.shown) {
                // (on Windows it comes with its picture; elsewhere one can't paint on it before)
                if o.moving && cfg!(windows) {
                    self.paint_moving(o, &h.screens[screen]);
                } else if cfg!(windows) {
                    self.paint_widget(o, None);
                }
                if let Some(s) = self.surfaces.get_mut(&o.window) {
                    s.show(true);
                }
            }
        }
        // (one that has just come is to make way, too)
        if let Some(id) = held {
            let all = h.others(id);
            h.held.iter_mut().for_each(|d| d.base = all.clone());
        }
    }

    // -- windows ------------------------------------------------------------

    fn place_widget(&mut self, o: &mut One, screen: &Screen) {
        o.pads(pad(AROUND, screen.scale), screen.scale);
        let Some(s) = self.surfaces.get_mut(&o.window) else { return };
        s.scale = screen.scale;
        s.place(window_place(o.at, screen.scale));
        s.keep_place();
        s.click_areas(&[plate(o.at, o.pad, screen.scale)], false);
    }

    /// `keys`: the keyboard is there.
    fn paint_widget(&mut self, o: &mut One, keys: Option<Keys>) {
        if o.moving {
            o.dirty = true; // (its next step is on its way)
            return;
        }
        (o.dirty, o.drawn) = (false, o.size);
        let theme = theme::choose(&self.settings.style, &self.settings.theme, self.system_dark);
        let Some(s) = self.surfaces.get_mut(&o.window) else { return };
        let cx = &self.island.cx;
        let (made, clear) = ((o.at, theme.key()), theme.style == theme::Style::Glass);
        if clear && o.pane.as_ref().is_none_or(|p| p.made != made) {
            let (over, share) = glass::tint(&theme);
            o.pane = o.behind.as_ref().and_then(|b| b.cut(o.at)).and_then(|b| {
                Some(Pane { picture: glass::pane(&b, over, share)?, corner: (b.part.x, b.part.y), made })
            });
        }
        let glass = o.pane.as_ref().filter(|_| clear).map(|p| (&p.picture, (p.corner.0 - o.at.x + o.pad, p.corner.1 - o.at.y + o.pad)));
        let r = plate(o.at, o.pad, s.scale);
        self.text.said = s.listened().then(Vec::new);
        let mut size = (0.0, 0.0);
        let took = s.paint(true, &mut self.text, |p, _, (w, h)| {
            size = (w * p.scale, h * p.scale);
            p.clear((0.0, 0.0, w, h));
            o.hits = crate::widgets::draw(p, &theme, cx, o.widget.as_mut(), r, o.size, o.pointer, o.kind.sizes.len() > 1, glass);
            if let Some(k) = keys {
                crate::widgets::draw_keys(p, &theme, r, k.at.map(|s| s.rect));
            }
            (0.0, 0.0, w, h)
        });
        if let Some(said) = self.text.said.take() {
            let scale = s.scale as f32;
            s.tell(|| o.tree(&said, scale, size, keys));
        }
        if let Some(took) = took {
            self.count_frame(took);
        }
    }

    fn open_menu(&mut self, el: &ActiveEventLoop, h: &mut Host, id: u32, at: (f64, f64), now: Instant) {
        let again = h.menu.as_ref().is_some_and(|m| m.id == id);
        let keys = std::mem::take(&mut h.menu_by_keys) && h.keys.is_some_and(|k| k.id == id);
        self.close_menu(h);
        let Some(o) = h.all.iter().find(|o| o.id == id).filter(|_| !again) else { return };
        let s = &h.screens[o.screen];
        let mut menu = Menu::new(o.kind.sizes, o.size, o.widget.chooses(), now, &mut self.text);
        (menu.keys.on, menu.title) = (keys, t(o.kind.title));
        let (w, high) = menu.size();
        let px = |v: f32| (v as f64 * s.scale).ceil() as i32;
        let p = menu_place(at, (px(w), px(high)), s.free);
        match Surface::overlay(el, "creative-island menu", Some(Place { x: p.x, y: p.y, w: p.w as u32, h: p.h as u32 })) {
            Ok(mut w) => {
                w.accessible(el, &self.tx);
                w.scale = s.scale;
                w.keep_place();
                let window = w.id();
                self.surfaces.insert(window, w);
                let mut m = Open { id, window, menu };
                if cfg!(windows) {
                    self.paint_menu(&mut m);
                }
                if let Some(w) = self.surfaces.get_mut(&window) {
                    w.show(true);
                    w.click_areas(&[m.menu.plate()], false);
                }
                m.menu.dirty = true;
                h.menu = Some(m);
            }
            Err(e) => eprintln!("creative-island: could not open the widget's menu: {e}"),
        }
    }

    fn close_menu(&mut self, h: &mut Host) {
        if let Some(m) = h.menu.take() {
            self.surfaces.remove(&m.window);
        }
    }

    fn paint_menu(&mut self, m: &mut Open) {
        let theme = theme::choose(&self.settings.style, &self.settings.theme, self.system_dark);
        if let Some(s) = self.surfaces.get_mut(&m.window) {
            s.paint(true, &mut self.text, |p, _, _| m.menu.draw(p, &theme));
            let scale = s.scale as f32;
            s.tell(|| m.menu.tree(scale));
        }
    }

    // -- a note -------------------------------------------------------------

    /// Something on this one was pressed. `keys`: by keyboard.
    fn widget_act(&mut self, h: &mut Host, id: u32, a: Action, keys: bool, now: Instant) {
        match a {
            Action::Widget(a) => self.widget_do(h, id, a, now),
            a => self.do_from_widget(a, keys),
        }
        // (what came of it is seen at once, not up to a second later)
        h.one(id).into_iter().for_each(|o| o.wake = Some(0.0));
    }

    fn widget_do(&mut self, h: &mut Host, id: u32, what: Do, now: Instant) {
        match what {
            Do::Write => h.wants_write = Some(id),
            Do::Choose => {
                h.choosing = Some(id);
                pick::start(pick::What::Photo, self.tx.clone());
            }
            Do::Next => {
                let old = h.list.get().all.iter().find(|p| p.id == id).map(|p| p.data.clone()).unwrap_or_default();
                if let Some(p) = photos::next(std::path::Path::new(&old)) {
                    h.set_data(id, p.to_string_lossy().into_owned(), now);
                }
            }
            Do::Open(key) => shell::open(&key),
        }
    }

    /// Lay a window with a text field over the widget: its own never has the keyboard.
    // -- events -------------------------------------------------------------

    /// Whether this is the window of a widget or of its menu.
    pub(super) fn is_widget(&self, id: WindowId) -> bool {
        self.widgets.all.iter().any(|o| o.window == id) || self.widgets.veil.as_ref().is_some_and(|v| v.window == id) || self.widgets.landing.as_ref().is_some_and(|l| l.window == id) || self.widgets.menu.as_ref().is_some_and(|m| m.window == id)
    }

    pub(super) fn widget_event(&mut self, id: WindowId, ev: WindowEvent) {
        let now = Instant::now();
        let mut h = std::mem::take(&mut self.widgets);
        match h.all.iter().position(|o| o.window == id) {
            Some(i) if h.all[i].leaves => {}
            Some(i) => self.event_on_widget(&mut h, i, ev, now),
            None if h.landing.as_ref().is_some_and(|l| l.window == id) => {}
            None if h.veil.as_ref().is_some_and(|v| v.window == id) => {
                // (a click on it: back to the windows)
                if let (WindowEvent::MouseInput { state: ElementState::Pressed, .. } | WindowEvent::Touch(_), Some(v)) = (&ev, &mut h.veil) {
                    v.until = v.until.map(|t| t.min(now));
                }
            }
            None => self.event_on_menu(&mut h, ev, now),
        }
        // (what was asked for meanwhile)
        h.asks.append(&mut self.widgets.asks);
        self.widgets = h;
    }

    fn event_on_widget(&mut self, h: &mut Host, i: usize, ev: WindowEvent, now: Instant) {
        let Some(s) = self.surfaces.get_mut(&h.all[i].window) else { return };
        let (scale, pos) = (s.scale, s.pos);
        let points = |x: f64, y: f64| ((x / scale) as f32, (y / scale) as f32);
        let id = h.all[i].id;
        match &ev {
            WindowEvent::KeyboardInput { event, is_synthetic: false, .. } => return self.key_on_widget(h, i, event, now),
            WindowEvent::Focused(false) => {
                let window = h.all[i].window;
                return self.keys_maybe_lost(window, now);
            }
            _ => {}
        }
        let o = &mut h.all[i];
        match ev {
            WindowEvent::Resized(_) if s.as_painted() => {}
            WindowEvent::RedrawRequested | WindowEvent::Resized(_) => {
                s.click_areas_again();
                let keys = h.keys.filter(|k| k.id == id).map(|k| k.keys);
                self.paint_widget(o, keys);
            }
            // (winit gives it another size then)
            WindowEvent::ScaleFactorChanged { .. } => {
                s.place_again();
                (h.looked, h.changed) = (None, true);
            }
            WindowEvent::Moved(p) => s.pos = (p.x as f64, p.y as f64),
            WindowEvent::CursorMoved { position: p, .. } => {
                let at = Some(points(p.x, p.y));
                o.dirty |= !o.moving && (o.under(at) != o.under(o.pointer) || o.pointer.is_none());
                if o.on_handle(at) != o.on_handle(o.pointer) {
                    s.window.set_cursor(if o.on_handle(at) { CursorIcon::NwseResize } else { CursorIcon::Default });
                }
                o.pointer = at;
                // (inside its own window the pointer says nothing while that follows it)
                if let Some(d) = h.held.as_mut().filter(|d| d.id == o.id && d.finger.is_none()) {
                    d.now = platform::cursor_position(scale);
                }
            }
            WindowEvent::CursorLeft { .. } => {
                o.dirty |= !o.moving && o.pointer.is_some();
                o.pointer = None;
            }
            WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Left, .. } => {
                if let Some(at) = platform::cursor_position(scale) {
                    self.press_widget(h, i, at, None, now);
                }
            }
            WindowEvent::MouseInput { state: ElementState::Released, button: MouseButton::Left, .. } => {
                if h.held.as_ref().is_some_and(|d| d.finger.is_none()) {
                    self.let_go(h, platform::cursor_position(scale), now);
                }
            }
            WindowEvent::MouseInput { state: ElementState::Released, button: MouseButton::Right, .. } => {
                if h.carried().is_some() {
                    (h.held, h.changed) = (None, true); // (thought better of it: all go back)
                } else if h.held.is_none() {
                    h.wants_menu = platform::cursor_position(scale).map(|at| (id, at));
                }
            }
            WindowEvent::Touch(f) => {
                let at = (pos.0 + f.location.x, pos.1 + f.location.y);
                let mine = h.held.as_ref().is_some_and(|d| d.finger == Some(f.id));
                match f.phase {
                    TouchPhase::Started if h.held.is_none() => {
                        o.pointer = Some(points(f.location.x, f.location.y));
                        self.press_widget(h, i, at, Some(f.id), now);
                    }
                    TouchPhase::Moved if mine => h.held.iter_mut().for_each(|d| d.now = Some(at)),
                    TouchPhase::Ended if mine => {
                        self.let_go(h, Some(at), now);
                        h.all.iter_mut().for_each(|o| o.pointer = None);
                    }
                    TouchPhase::Cancelled if mine => (h.held, h.changed) = (None, true),
                    _ => {}
                }
            }
            _ => {}
        }
    }

    fn press_widget(&mut self, h: &mut Host, i: usize, at: (f64, f64), finger: Option<u64>, now: Instant) {
        // (nobody saw how the last one was let go: that one goes back)
        h.changed |= h.carried().is_some();
        self.close_menu(h);
        self.close_note();
        let (o, scale) = (&h.all[i], h.screens[h.all[i].screen].scale);
        let resizes = o.on_handle(o.pointer);
        // (caught on its way it is held where it is)
        let a = if o.moving && !resizes { let [x, y, ..] = o.motion.at(); Area { x: x as i32, y: y as i32, ..o.at } } else { o.at };
        let grip = if resizes {
            (((a.x + a.w) as f64 - at.0) / scale, ((a.y + a.h) as f64 - at.1) / scale)
        } else {
            ((at.0 - a.x as f64) / scale, (at.1 - a.y as f64) / scale)
        };
        h.held = Some(Held {
            id: o.id, from: at, grip, resizes, pressed: o.under(o.pointer), moves: false, finger, since: now, now: None, stepped: None, checked: now, missed: false,
            home: (o.screen, o.at, o.size), base: Vec::new(), hand: (0.0, 0.0), waits: None, slow: at, full: false,
        });
    }

    fn event_on_menu(&mut self, h: &mut Host, ev: WindowEvent, now: Instant) {
        if let WindowEvent::KeyboardInput { event, is_synthetic: false, .. } = &ev {
            return self.key_on_menu(h, event, now);
        }
        let Some(m) = &mut h.menu else { return };
        if let WindowEvent::Focused(false) = ev {
            let window = m.window;
            return self.keys_maybe_lost(window, now);
        }
        let scale = self.surfaces.get(&m.window).map_or(1.0, |s| s.scale);
        let points = |x: f64, y: f64| Some(((x / scale) as f32, (y / scale) as f32));
        let mut chosen = None;
        match ev {
            WindowEvent::RedrawRequested => return self.paint_menu(m),
            WindowEvent::CursorMoved { position: p, .. } => m.menu.moved(points(p.x, p.y), now),
            WindowEvent::CursorLeft { .. } => m.menu.moved(None, now),
            WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Left, .. } => m.menu.press(),
            WindowEvent::MouseInput { state: ElementState::Released, button: MouseButton::Left, .. } => chosen = m.menu.release(),
            WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Right, .. } => return self.close_menu(h),
            WindowEvent::Touch(f) => {
                m.menu.moved(points(f.location.x, f.location.y), now);
                match f.phase {
                    TouchPhase::Started => m.menu.press(),
                    TouchPhase::Moved => {}
                    TouchPhase::Ended => chosen = m.menu.release(),
                    TouchPhase::Cancelled => m.menu.moved(None, now),
                }
            }
            _ => {}
        }
        let (Some(what), id) = (chosen, m.id) else { return };
        self.close_menu(h);
        self.choose_in_menu(h, id, what, now);
    }

    fn choose_in_menu(&mut self, h: &mut Host, id: u32, what: Item, now: Instant) {
        match what {
            Item::Size(size) => {
                if h.one(id).is_some_and(|o| o.size != size) {
                    self.resize(h, id, size, now);
                }
            }
            Item::Choose => {
                h.keys = None; // (the dialog has it)
                self.widget_do(h, id, Do::Choose, now);
            }
            Item::Add => {
                // (from here the keyboard goes along; else to the Dock where the pointer is)
                let from = h.keys.take().and_then(|_| h.one(id)).map(|o| (o.at.x as f64, o.at.y as f64));
                let at = from.or(platform::cursor_position(1.0)).unwrap_or_default();
                if !self.open_gallery(at, from.is_some()) {
                    self.show_section = Some(crate::settings_window::Section::Widgets);
                }
            }
            Item::Remove => h.asks.push(Ask::Remove(id)),
        }
    }
}

impl One {
    /// Its plate is there in its window from now on; so is the pointer, which rests.
    fn pads(&mut self, pad: i32, scale: f64) {
        let around = pad as f32 / scale as f32;
        if let Some((x, y)) = self.pointer.as_mut().filter(|_| around != self.around) {
            (*x, *y) = (*x + around - self.around, *y + around - self.around);
        }
        (self.pad, self.around) = (pad, around);
    }

    fn under(&self, at: Option<(f32, f32)>) -> Option<Rect> {
        at.and_then(|(x, y)| hit_at(&self.hits, x, y)).map(|h| h.rect)
    }

    fn on_handle(&self, at: Option<(f32, f32)>) -> bool {
        let (w, h) = self.size.points();
        let corner = Rect::new(self.around + w as f32 - HANDLE, self.around + h as f32 - HANDLE, HANDLE, HANDLE);
        self.kind.sizes.len() > 1 && at.is_some_and(|(x, y)| corner.contains(x, y))
    }
}

fn read_photo(path: std::path::PathBuf, size: (u32, u32), tx: crate::model::Tx) {
    let _ = std::thread::Builder::new().name("photo".into()).spawn(move || {
        let picture = photos::read(&path, size);
        let _ = tx.send_event(crate::model::AppEvent::PhotoRead(path, size, picture));
    });
}

fn there_is(all: &[(crate::widgets::Placed, &'static Kind, (usize, Area))], id: u32) -> bool {
    all.iter().any(|(p, ..)| p.id == id)
}

/// Around a plate, in whole pixels.
pub(super) fn pad(points: f32, scale: f64) -> i32 {
    (points as f64 * scale).round() as i32
}

/// The plate in its window (points).
pub(super) fn plate(a: Area, pad: i32, scale: f64) -> Rect {
    let p = |v: i32| (v as f64 / scale) as f32;
    Rect::new(p(pad), p(pad), p(a.w), p(a.h))
}

fn wider(a: Area, by: i32) -> Area {
    Area { x: a.x - by, y: a.y - by, w: a.w + 2 * by, h: a.h + 2 * by }
}

fn covers(a: Area, b: Area) -> bool {
    a.x <= b.x && a.y <= b.y && a.x + a.w >= b.x + b.w && a.y + a.h >= b.y + b.h
}

/// The window around a plate: with room for its shadow.
pub(super) fn window_place(a: Area, scale: f64) -> Place {
    let around = pad(AROUND, scale);
    Place { x: a.x - around, y: a.y - around, w: (a.w + 2 * around) as u32, h: (a.h + 2 * around) as u32 }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen(x: i32, scale: f64) -> Screen {
        let all = Area { x, y: 0, w: 1920, h: 1080 };
        Screen { name: format!("{x}"), all, free: all, scale }
    }

    #[test]
    fn to_the_screen_with_the_pointer() {
        let two = [screen(0, 1.0), screen(1920, 2.0)];
        assert_eq!(follow((900.0, 500.0), (60.0, 40.0), Size::Small, 0, &two), (0, Area { x: 840, y: 460, w: 160, h: 160 }));
        // held at the same point of it, which is twice as large there
        assert_eq!(follow((2500.0, 500.0), (60.0, 40.0), Size::Small, 0, &two), (1, Area { x: 2380, y: 420, w: 320, h: 320 }));
        // between the screens there may be nothing: it stays on its own
        assert_eq!(follow((900.0, 1500.0), (60.0, 40.0), Size::Small, 0, &two), (0, Area { x: 840, y: 1460, w: 160, h: 160 }));
    }

    #[test]
    fn its_corner_gives_the_size() {
        let (at, sizes) = (Area { x: 100, y: 100, w: 320, h: 320 }, [Size::Small, Size::Medium, Size::Large]);
        let to = |x: f64, y: f64| stretch((x, y), (10.0, 10.0), at, 2.0, &sizes, Size::Small);
        assert_eq!(to(400.0, 400.0), (Size::Small, (160.0, 160.0)), "where it was taken");
        assert_eq!(to(700.0, 420.0), (Size::Medium, (310.0, 170.0)), "the plate is where the hand is");
        assert_eq!(to(700.0, 700.0).0, Size::Large);
        let (size, (w, h)) = to(0.0, 3000.0);
        assert!(size == Size::Large || size == Size::Small);
        assert!((134.0..160.0).contains(&w) && (336.0..=362.0).contains(&h), "it gives way a little: {w} {h}");
    }

    #[test]
    fn the_menu_is_on_the_screen() {
        let s = Area { x: 1920, y: 30, w: 1000, h: 700 };
        assert_eq!(menu_place((2000.0, 100.0), (200, 150), s), Area { x: 2000, y: 100, w: 200, h: 150 });
        assert_eq!(menu_place((2915.0, 725.0), (200, 150), s), Area { x: 2720, y: 580, w: 200, h: 150 });
    }

    #[test]
    fn room_for_the_shadow() {
        assert_eq!(window_place(Area { x: 32, y: 32, w: 320, h: 320 }, 2.0), Place { x: 22, y: 22, w: 340, h: 340 });
    }

    #[test]
    fn what_the_settings_show() {
        let mut h = Host { screens: vec![screen(0, 1.0)], ..Host::default() };
        let now = Instant::now();
        let spot = h.screens[0].spot(Area { x: 20, y: 20, w: 160, h: 160 });
        h.list.change(now, |l| {
            l.add("clock", Size::Small, spot.clone());
            l.add("clock", Size::Large, crate::widgets::layout::Spot { screen: "elsewhere".into(), ..spot });
            l.add("hologram", Size::Small, Default::default());
        });
        let rows: Vec<_> = h.rows().iter().map(|r| (r.id, r.screen, r.gone)).collect();
        assert_eq!(rows, [(1, None, false), (2, None, true)]);
        h.screens.push(screen(1920, 1.0));
        assert_eq!(h.rows()[0].screen, Some(1));
        // brought here it is kept there
        h.keep(2, Size::Large, 1, Area { x: 2000, y: 100, w: 336, h: 336 }, now);
        assert_eq!((h.rows()[1].screen, h.rows()[1].gone), (Some(2), false));
        // off, nobody knows
        h.screens.clear();
        assert!(h.rows().iter().all(|r| !r.gone));
    }
}
