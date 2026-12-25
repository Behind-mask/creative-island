//! The widgets' windows: one for each, on the desktop, below all others. Here they are moved, resized,
//! added and taken away; what is on them is drawn in `widgets/`.

use std::time::{Duration, Instant};

use tiny_skia::Pixmap;
use winit::dpi::{LogicalPosition, LogicalSize};
use winit::event::{ElementState, Ime, MouseButton, TouchPhase, WindowEvent};
use winit::event_loop::ActiveEventLoop;
use winit::window::{CursorIcon, WindowId};

use super::{latin_with, App};
use crate::glass::{self, Behind};
use crate::i18n::t;
use crate::pages::Action;
use crate::platform;
use crate::pick;
use crate::settings::Settings;
use crate::shell::{self, Area};
use crate::store::Store;
use crate::surface::{Place, Surface};
use crate::ui::textfield::{TextField, Typed};
use crate::ui::{hit_at, theme, Hit, Rect};
use crate::widgets::layout::{arrange, nearest_size, Screen};
use crate::widgets::menu::{Item, Menu};
use crate::widgets::{photos, Ask, Do, Kind, List, Row, Size, Widget};

/// Around the plate, for its shadow (points).
const AROUND: f32 = 5.0;
/// A press that moves less than this (points) is a click.
const CLICK: f64 = 5.0;
/// In the right lower corner: dragging it changes the size (points).
const HANDLE: f32 = 26.0;
/// Screens come and go, and what a widget shows changes. (A little less than a second: the app wakes
/// up once a second anyway.)
const LOOK: Duration = Duration::from_millis(900);
/// How often it is looked whether they still lie on the desktop, where that is not sure.
const KEEP: Duration = Duration::from_millis(200);
/// The least time between two steps of a movement, as for the Dock.
const FRAME: Duration = Duration::from_millis(16);
/// A finger that rests for so long asks for the menu.
const RESTS: Duration = Duration::from_millis(500);
/// How often it is looked whether the button is still down.
const HELD: Duration = Duration::from_millis(500);
/// Someone who writes has gone elsewhere when the keyboard has been away for so long.
const GONE: Duration = Duration::from_millis(150);

/// All of them.
#[derive(Default)]
pub(super) struct Host {
    list: Store<List>,
    all: Vec<One>,
    /// The main one first.
    screens: Vec<Screen>,
    looked: Option<Instant>,
    kept: Option<Instant>,
    /// The list or the screens are not what the windows show.
    changed: bool,
    held: Option<Held>,
    menu: Option<Open>,
    /// Open it for this one, here (pixels).
    wants_menu: Option<(u32, (f64, f64))>,
    asks: Vec<Ask>,
    /// One note is open; or it is to be.
    writes: Option<Writes>,
    wants_write: Option<u32>,
    /// A picture is being chosen for this one.
    choosing: Option<u32>,
    /// What is behind each screen's widgets.
    seen: Vec<Seen>,
    /// The programs that were asked for.
    pins: Option<Vec<String>>,
    /// A window could not be made: not again and again.
    failed: bool,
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
}

struct Pane {
    picture: Pixmap,
    /// Its corner in the window (pixels).
    corner: (i32, i32),
    made: (Area, bool),
}

/// A screen, seen by someone who looks at what is behind it.
struct Seen {
    part: Area,
    watch: glass::Watch,
    behind: Option<Behind>,
}

/// A note that is being written, in a window above the others that has the keyboard.
struct Writes {
    id: u32,
    window: WindowId,
    since: Instant,
    field: TextField,
    /// It has had the keyboard; and has been without since then.
    had: bool,
    lost: Option<Instant>,
    pointer: (f32, f32),
    pressed: bool,
    drawn: Option<Instant>,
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
}

fn apart(a: (f64, f64), b: (f64, f64)) -> f64 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

/// Where a widget goes that is held at `grip` (points from its corner) while the pointer is at `to`:
/// to the screen with the pointer, in that one's scale.
fn follow(to: (f64, f64), grip: (f64, f64), size: Size, screen: usize, screens: &[Screen], others: impl Fn(usize) -> Vec<Area>) -> (usize, Area) {
    let i = screens.iter().position(|s| s.contains(to)).unwrap_or(screen);
    let s = &screens[i];
    let (w, h) = s.size(size);
    let at = |v: f64, g: f64| (v - g * s.scale).round() as i32;
    (i, s.snap(Area { x: at(to.0, grip.0), y: at(to.1, grip.1), w, h }, &others(i)))
}

/// The size that is meant by dragging the corner of the plate `at` to there.
fn stretch(to: (f64, f64), grip: (f64, f64), at: Area, scale: f64, sizes: &[Size]) -> Option<Size> {
    nearest_size(sizes, ((to.0 - at.x as f64) / scale + grip.0, (to.1 - at.y as f64) / scale + grip.1))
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

    /// Where the others are on this screen.
    fn others(&self, id: u32, screen: usize) -> Vec<Area> {
        self.all.iter().filter(|o| o.id != id && o.screen == screen).map(|o| o.at).collect()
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
        self.seen.iter_mut().filter(|s| s.part == part).for_each(|s| s.behind = b.clone());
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

    /// Draw all of them again: the theme or the language is another one.
    pub(super) fn all_dirty(&mut self) {
        self.all.iter_mut().for_each(|o| o.dirty = true);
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
            self.close_note(&mut h);
            (h.seen, h.pins) = (Vec::new(), None);
            for o in std::mem::take(&mut h.all) {
                self.surfaces.remove(&o.window);
            }
            (h.held, h.looked, h.wants_menu) = (None, None, None);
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
            if !screens.is_empty() && (first || screens != h.screens) {
                (h.screens, h.changed, h.held) = (screens, true, None);
                self.refresh_settings_window();
            }
        }
        if h.screens.is_empty() {
            return None;
        }
        self.hold(h, now, &mut wake);
        if std::mem::take(&mut h.changed) {
            self.follow_list(el, h);
        }
        if look {
            h.look_behind(self.settings.widgets_glass && !glass::saving_power(), &self.tx);
            self.island.cx.now = now;
            h.all.iter_mut().for_each(|o| o.widget.refresh(&mut self.island.cx));
            if h.all.iter().any(|o| o.widget.wants_pins()) && h.pins.as_ref() != Some(&self.settings.dock_pins) {
                h.pins = Some(self.settings.dock_pins.clone());
                shell::ask_programs(super::dock::programs(&self.settings.dock_pins), self.tx.clone());
            }
        }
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
            wake.extend(o.wake.map(|w| now + Duration::from_secs_f64((w - time).clamp(0.0, 3600.0))));
            if o.dirty || self.surfaces.get(&o.window).is_some_and(|s| s.is_due()) {
                self.paint_widget(o);
            }
        }
        if cfg!(windows) && h.kept.is_none_or(|t| now >= t + KEEP) {
            h.kept = Some(now);
            let all: Vec<_> = h.all.iter().filter_map(|o| Some(&*self.surfaces.get(&o.window)?.window)).collect();
            platform::keep_on_desktop(&all);
        }
        if let Some((id, at)) = h.wants_menu.take() {
            self.open_menu(el, h, id, at, now);
        }
        if let Some(id) = h.wants_write.take() {
            self.open_note(el, h, id, now);
        }
        self.run_note(h, now, &mut wake);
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
        if let Some(to) = d.now {
            match d.stepped.map(|t| t + FRAME).filter(|t| now < *t) {
                Some(due) => wake.push(due),
                None => {
                    (d.now, d.stepped) = (None, Some(now));
                    self.step_held(h, &mut d, to);
                }
            }
        }
        h.held = Some(d);
    }

    /// It is held there now.
    fn step_held(&mut self, h: &mut Host, d: &mut Held, to: (f64, f64)) {
        let Some(i) = h.all.iter().position(|o| o.id == d.id) else { return };
        let (screen, at, size, sizes) = (h.all[i].screen, h.all[i].at, h.all[i].size, h.all[i].kind.sizes);
        if !d.moves {
            if apart(to, d.from) < CLICK * h.screens[screen].scale {
                return;
            }
            d.moves = true;
            self.close_menu(h);
            self.close_note(h);
        }
        let (screen, at, size) = if d.resizes {
            let s = &h.screens[screen];
            let size = stretch(to, d.grip, at, s.scale, sizes).unwrap_or(size);
            let (w, high) = s.size(size);
            (screen, s.moved_in(Area { w, h: high, ..at }), size)
        } else {
            let (screen, at) = follow(to, d.grip, size, screen, &h.screens, |s| h.others(d.id, s));
            (screen, at, size)
        };
        let o = &mut h.all[i];
        o.dirty |= size != o.size || o.behind.is_some() || h.screens[screen].scale != h.screens[o.screen].scale;
        (o.screen, o.at, o.size) = (screen, at, size);
        self.place_widget(o, &h.screens[screen]);
    }

    fn let_go(&mut self, h: &mut Host, at: Option<(f64, f64)>, now: Instant) {
        let Some(mut d) = h.held.take() else { return };
        if let Some(to) = at.or(d.now) {
            self.step_held(h, &mut d, to);
        }
        let Some(o) = h.one(d.id) else { return };
        if !d.moves {
            let hit = o.pointer.and_then(|(x, y)| Some((hit_at(&o.hits, x, y)?, x, y)));
            let what = hit.filter(|(h, ..)| Some(h.rect) == d.pressed && !d.resizes).map(|(h, x, y)| h.action(x, y));
            if let Some(Action::Widget(a)) = what {
                self.widget_do(h, d.id, a, now);
            } else if let Some(a) = what {
                let out = self.island.from_widget(a);
                self.outcome(out);
            }
            return;
        }
        let (size, screen, at) = (o.size, o.screen, o.at);
        self.settle(h, d.id, size, screen, at, now);
    }

    /// Give it this size and place, or the nearest one that is free. Without one, it stays as it was.
    fn settle(&mut self, h: &mut Host, id: u32, size: Size, screen: usize, at: Area, now: Instant) {
        h.changed = true;
        let (w, high) = h.screens[screen].size(size);
        match h.screens[screen].settle(Area { w, h: high, ..at }, &h.others(id, screen)) {
            Some(at) => h.keep(id, size, screen, at, now),
            None => self.announce(t("widgets.full"), "", "info", ""),
        }
        self.refresh_settings_window();
    }

    // -- the list -----------------------------------------------------------

    fn widget_ask(&mut self, el: &ActiveEventLoop, h: &mut Host, a: Ask, now: Instant) {
        h.changed = true;
        if h.screens.is_empty() || !self.settings.widgets {
            h.screens = screens(el);
        }
        match a {
            Ask::Remove(id) => h.list.change(now, |l| l.all.retain(|p| p.id != id)),
            Ask::Add(_) | Ask::Bring(_) if h.screens.is_empty() => {}
            Ask::Add(key) => {
                let Some(size) = crate::widgets::kind(key).map(|k| k.sizes[0]) else { return };
                match h.screens[0].free_place(size, &h.listed(0, 0)) {
                    Some(at) => {
                        let spot = h.screens[0].spot(at);
                        h.list.change(now, |l| l.add(key, size, spot));
                        h.failed = false;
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
        for o in std::mem::take(&mut h.all) {
            if there.iter().any(|(p, ..)| p.id == o.id) { h.all.push(o) } else { self.surfaces.remove(&o.window); }
        }
        if h.menu.as_ref().is_some_and(|m| !h.all.iter().any(|o| o.id == m.id)) {
            self.close_menu(h);
        }
        self.close_note(h);
        // (who is held stays with the pointer)
        let held = h.held.as_ref().filter(|d| d.moves).map(|d| d.id);
        for (p, kind, (screen, at)) in there.into_iter().filter(|(p, ..)| Some(p.id) != held) {
            let i = match h.all.iter().position(|o| o.id == p.id) {
                Some(i) => i,
                None => match Surface::desktop(el, "creative-island widget", window_place(at, h.screens[screen].scale)) {
                    Ok(s) => {
                        let window = s.id();
                        self.surfaces.insert(window, s);
                        h.all.push(One {
                            id: p.id, window, kind, widget: (kind.make)(), size: p.size, screen, at, pointer: None, hits: Vec::new(), looks: String::new(), wake: None, dirty: true,
                            behind: None, pane: None,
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
            self.place_widget(o, &h.screens[screen]);
            if self.surfaces.get(&o.window).is_some_and(|s| !s.shown) {
                // (on Windows it comes with its picture; elsewhere one can't paint on it before)
                if cfg!(windows) {
                    self.paint_widget(o);
                }
                if let Some(s) = self.surfaces.get_mut(&o.window) {
                    s.show(true);
                }
            }
        }
    }

    // -- windows ------------------------------------------------------------

    fn place_widget(&mut self, o: &One, screen: &Screen) {
        let Some(s) = self.surfaces.get_mut(&o.window) else { return };
        s.scale = screen.scale;
        s.place(window_place(o.at, screen.scale));
        s.keep_place();
        let (w, h) = (o.at.w as f64 / screen.scale, o.at.h as f64 / screen.scale);
        s.click_areas(&[Rect::new(AROUND, AROUND, w as f32, h as f32)], false);
    }

    fn paint_widget(&mut self, o: &mut One) {
        o.dirty = false;
        let theme = theme::choose(&self.settings.theme, self.system_dark);
        let Some(s) = self.surfaces.get_mut(&o.window) else { return };
        let cx = &self.island.cx;
        let made = (o.at, theme.bg_top.1 < 0.5);
        if o.pane.as_ref().is_none_or(|p| p.made != made) {
            let ((over, share), around) = (glass::tint(&theme), (AROUND as f64 * s.scale).round() as i32);
            o.pane = o.behind.as_ref().and_then(|b| b.cut(o.at)).and_then(|b| {
                Some(Pane { picture: glass::pane(&b, over, share)?, corner: (b.part.x - o.at.x + around, b.part.y - o.at.y + around), made })
            });
        }
        let glass = o.pane.as_ref().map(|p| (&p.picture, p.corner));
        let took = s.paint(true, &mut self.text, |p, _, (w, h)| {
            p.clear((0.0, 0.0, w, h));
            let r = Rect::new(AROUND, AROUND, w - 2.0 * AROUND, h - 2.0 * AROUND);
            o.hits = crate::widgets::draw(p, &theme, cx, o.widget.as_mut(), r, o.size, o.pointer, o.kind.sizes.len() > 1, glass);
            (0.0, 0.0, w, h)
        });
        if let Some(took) = took {
            self.count_frame(took);
        }
    }

    fn open_menu(&mut self, el: &ActiveEventLoop, h: &mut Host, id: u32, at: (f64, f64), now: Instant) {
        let again = h.menu.as_ref().is_some_and(|m| m.id == id);
        self.close_menu(h);
        let Some(o) = h.all.iter().find(|o| o.id == id).filter(|_| !again) else { return };
        let s = &h.screens[o.screen];
        let menu = Menu::new(o.kind.sizes, o.size, o.widget.chooses(), now, &mut self.text);
        let (w, high) = menu.size();
        let px = |v: f32| (v as f64 * s.scale).ceil() as i32;
        let p = menu_place(at, (px(w), px(high)), s.free);
        match Surface::overlay(el, "creative-island menu", Some(Place { x: p.x, y: p.y, w: p.w as u32, h: p.h as u32 })) {
            Ok(mut w) => {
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
        let theme = theme::choose(&self.settings.theme, self.system_dark);
        if let Some(s) = self.surfaces.get_mut(&m.window) {
            s.paint(true, &mut self.text, |p, _, _| m.menu.draw(p, &theme));
        }
    }

    // -- a note -------------------------------------------------------------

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
    fn open_note(&mut self, el: &ActiveEventLoop, h: &mut Host, id: u32, now: Instant) {
        self.close_note(h);
        let Some(o) = h.all.iter().find(|o| o.id == id) else { return };
        let text = h.list.get().all.iter().find(|p| p.id == id).map(|p| p.data.clone()).unwrap_or_default();
        let scale = h.screens[o.screen].scale;
        match Surface::overlay(el, "creative-island note", Some(window_place(o.at, scale))) {
            Ok(mut s) => {
                s.scale = scale;
                s.keep_place();
                let window = s.id();
                self.surfaces.insert(window, s);
                let mut field = TextField::new(t("widget.notes_hint"), true);
                field.set_text(&text, &mut self.text);
                field.focus(true);
                let mut w = Writes { id, window, since: now, field, had: false, lost: None, pointer: (0.0, 0.0), pressed: false, drawn: None };
                if cfg!(windows) {
                    self.paint_note(&mut w, now);
                }
                if let Some(s) = self.surfaces.get_mut(&window) {
                    s.show(true);
                    let (w, h) = (o.at.w as f64 / scale, o.at.h as f64 / scale);
                    s.click_areas(&[Rect::new(AROUND, AROUND, w as f32, h as f32)], false);
                    s.window.set_ime_allowed(true);
                    platform::take_keyboard(&s.window);
                }
                w.drawn = None;
                h.writes = Some(w);
            }
            Err(e) => eprintln!("creative-island: could not open the note: {e}"),
        }
    }

    fn run_note(&mut self, h: &mut Host, now: Instant, wake: &mut Vec<Instant>) {
        let Some(w) = &mut h.writes else { return };
        let Some(s) = self.surfaces.get(&w.window) else { return };
        wake.extend(super::make_sure_of_keyboard(s, w.since, now));
        if platform::has_keyboard(&s.window) {
            (w.had, w.lost) = (true, None);
        } else if w.had {
            let since = *w.lost.get_or_insert(now);
            if now >= since + GONE {
                return self.close_note(h);
            }
            wake.push(since + GONE);
        }
        let every = w.field.frame_every().unwrap_or(LOOK);
        if w.drawn.is_none_or(|t| now >= t + every) || s.is_due() {
            self.paint_note(w, now);
        }
        wake.extend(w.drawn.map(|t| t + every));
    }

    fn paint_note(&mut self, w: &mut Writes, now: Instant) {
        w.drawn = Some(now);
        let theme = theme::choose(&self.settings.theme, self.system_dark);
        let Some(s) = self.surfaces.get_mut(&w.window) else { return };
        s.paint(true, &mut self.text, |p, _, (wide, high)| {
            p.clear((0.0, 0.0, wide, high));
            let r = Rect::new(AROUND, AROUND, wide - 2.0 * AROUND, high - 2.0 * AROUND);
            crate::widgets::write_on(p, &theme, &mut w.field, r, now);
            (0.0, 0.0, wide, high)
        });
        let c = w.field.caret();
        s.window.set_ime_cursor_area(LogicalPosition::new(c.x, c.y), LogicalSize::new(c.w, c.h));
    }

    fn close_note(&mut self, h: &mut Host) {
        if let Some(s) = h.writes.take().and_then(|w| self.surfaces.remove(&w.window)) {
            platform::release_keyboard(&s.window);
        }
    }

    fn event_on_note(&mut self, h: &mut Host, ev: WindowEvent, now: Instant) {
        let Some(w) = &mut h.writes else { return };
        let Some(s) = self.surfaces.get(&w.window) else { return };
        let scale = s.scale;
        let points = |x: f64, y: f64| ((x / scale) as f32, (y / scale) as f32);
        match ev {
            WindowEvent::RedrawRequested => {}
            WindowEvent::ModifiersChanged(m) => self.mods = m.state(),
            WindowEvent::KeyboardInput { event, is_synthetic: false, .. } if event.state == ElementState::Pressed => {
                let key = latin_with(&event, self.mods);
                // (Enter begins a new line here, with Shift or without)
                let enter = key == winit::keyboard::Key::Named(winit::keyboard::NamedKey::Enter);
                if enter {
                    w.field.insert("\n", &mut self.text);
                } else if w.field.key(&key, event.text.as_deref(), self.mods, &mut self.clipboard, &mut self.text) == Typed::Leave {
                    return self.close_note(h);
                }
            }
            WindowEvent::Ime(Ime::Preedit(t, _)) => w.field.compose(&t),
            WindowEvent::Ime(Ime::Commit(t)) => w.field.insert(&t, &mut self.text),
            WindowEvent::CursorMoved { position: p, .. } => {
                let (x, y) = points(p.x, p.y);
                w.pointer = (x, y);
                if !w.pressed {
                    return;
                }
                w.field.drag(x, y, &mut self.text);
            }
            WindowEvent::MouseInput { state, button: MouseButton::Left, .. } => {
                w.pressed = state == ElementState::Pressed;
                if w.pressed {
                    if !platform::has_keyboard(&s.window) {
                        platform::take_keyboard(&s.window);
                    }
                    let (x, y) = w.pointer;
                    w.field.press(x, y, self.mods.shift_key(), now, &mut self.text);
                }
            }
            WindowEvent::Touch(f) if f.phase == TouchPhase::Started => {
                let (x, y) = points(f.location.x, f.location.y);
                w.field.press(x, y, false, now, &mut self.text);
            }
            _ => return,
        }
        w.drawn = None;
        let (id, text) = (w.id, w.field.text());
        if h.list.get().all.iter().any(|p| p.id == id && p.data != text) {
            h.set_data(id, text, now);
        }
    }

    // -- events -------------------------------------------------------------

    /// Whether this is the window of a widget, of its menu or of a note.
    pub(super) fn is_widget(&self, id: WindowId) -> bool {
        self.widgets.all.iter().any(|o| o.window == id) || self.widgets.menu.as_ref().is_some_and(|m| m.window == id) || self.widgets.writes.as_ref().is_some_and(|w| w.window == id)
    }

    pub(super) fn widget_event(&mut self, id: WindowId, ev: WindowEvent) {
        let now = Instant::now();
        let mut h = std::mem::take(&mut self.widgets);
        match h.all.iter().position(|o| o.window == id) {
            Some(i) => self.event_on_widget(&mut h, i, ev, now),
            None if h.writes.as_ref().is_some_and(|w| w.window == id) => self.event_on_note(&mut h, ev, now),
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
        let o = &mut h.all[i];
        match ev {
            WindowEvent::Resized(_) if s.as_painted() => {}
            WindowEvent::RedrawRequested | WindowEvent::Resized(_) => {
                s.click_areas_again();
                self.paint_widget(o);
            }
            // (winit gives it another size then)
            WindowEvent::ScaleFactorChanged { .. } => {
                s.place_again();
                (h.looked, h.changed) = (None, true);
            }
            WindowEvent::Moved(p) => s.pos = (p.x as f64, p.y as f64),
            WindowEvent::CursorMoved { position: p, .. } => {
                let at = Some(points(p.x, p.y));
                o.dirty |= o.under(at) != o.under(o.pointer) || o.pointer.is_none();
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
                o.dirty |= o.pointer.is_some();
                o.pointer = None;
            }
            WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Left, .. } => {
                if let Some(at) = platform::cursor_position(scale) {
                    self.press_widget(h, i, at, None, now);
                }
            }
            WindowEvent::MouseInput { state: ElementState::Released, button: MouseButton::Left, .. } => {
                self.let_go(h, platform::cursor_position(scale), now);
            }
            WindowEvent::MouseInput { state: ElementState::Released, button: MouseButton::Right, .. } => {
                if h.held.is_none() {
                    h.wants_menu = platform::cursor_position(scale).map(|at| (o.id, at));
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
        self.close_menu(h);
        self.close_note(h);
        let (o, scale) = (&h.all[i], h.screens[h.all[i].screen].scale);
        let resizes = o.on_handle(o.pointer);
        let a = o.at;
        let grip = if resizes {
            (((a.x + a.w) as f64 - at.0) / scale, ((a.y + a.h) as f64 - at.1) / scale)
        } else {
            ((at.0 - a.x as f64) / scale, (at.1 - a.y as f64) / scale)
        };
        h.held = Some(Held {
            id: o.id, from: at, grip, resizes, pressed: o.under(o.pointer), moves: false, finger, since: now, now: None, stepped: None, checked: now, missed: false,
        });
    }

    fn event_on_menu(&mut self, h: &mut Host, ev: WindowEvent, now: Instant) {
        let Some(m) = &mut h.menu else { return };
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
        match what {
            Item::Size(size) => {
                if let Some((screen, at)) = h.one(id).filter(|o| o.size != size).map(|o| (o.screen, o.at)) {
                    self.settle(h, id, size, screen, at, now);
                }
            }
            Item::Choose => self.widget_do(h, id, Do::Choose, now),
            Item::Add => self.show_section = Some(crate::settings_window::Section::Widgets),
            Item::Remove => h.asks.push(Ask::Remove(id)),
        }
    }
}

impl One {
    fn under(&self, at: Option<(f32, f32)>) -> Option<Rect> {
        at.and_then(|(x, y)| hit_at(&self.hits, x, y)).map(|h| h.rect)
    }

    fn on_handle(&self, at: Option<(f32, f32)>) -> bool {
        let (w, h) = self.size.points();
        let corner = Rect::new(AROUND + w as f32 - HANDLE, AROUND + h as f32 - HANDLE, HANDLE, HANDLE);
        self.kind.sizes.len() > 1 && at.is_some_and(|(x, y)| corner.contains(x, y))
    }
}

fn read_photo(path: std::path::PathBuf, size: (u32, u32), tx: crate::model::Tx) {
    let _ = std::thread::Builder::new().name("photo".into()).spawn(move || {
        let picture = photos::read(&path, size);
        let _ = tx.send_event(crate::model::AppEvent::PhotoRead(path, size, picture));
    });
}

/// The window around a plate: with room for its shadow.
fn window_place(a: Area, scale: f64) -> Place {
    let around = (AROUND as f64 * scale).round() as i32;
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
        let none = |_| Vec::new();
        assert_eq!(follow((900.0, 500.0), (60.0, 40.0), Size::Small, 0, &two, none), (0, Area { x: 840, y: 460, w: 160, h: 160 }));
        // held at the same point of it, which is twice as large there
        assert_eq!(follow((2500.0, 500.0), (60.0, 40.0), Size::Small, 0, &two, none), (1, Area { x: 2380, y: 420, w: 320, h: 320 }));
        // between the screens there may be nothing: it stays on its own
        assert_eq!(follow((900.0, 1500.0), (60.0, 40.0), Size::Small, 0, &two, none), (0, Area { x: 840, y: 904, w: 160, h: 160 }));
        // it snaps to those that are there
        let other = |i: usize| if i == 0 { vec![Area { x: 300, y: 300, w: 160, h: 160 }] } else { Vec::new() };
        assert_eq!(follow((480.0, 305.0), (0.0, 0.0), Size::Small, 0, &two, other).1, Area { x: 476, y: 300, w: 160, h: 160 });
    }

    #[test]
    fn its_corner_gives_the_size() {
        let (at, sizes) = (Area { x: 100, y: 100, w: 320, h: 320 }, [Size::Small, Size::Medium, Size::Large]);
        let to = |x: f64, y: f64| stretch((x, y), (10.0, 10.0), at, 2.0, &sizes);
        assert_eq!(to(400.0, 400.0), Some(Size::Small), "where it was taken");
        assert_eq!(to(700.0, 420.0), Some(Size::Medium));
        assert_eq!(to(700.0, 700.0), Some(Size::Large));
        assert_eq!(to(0.0, 0.0), Some(Size::Small));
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
