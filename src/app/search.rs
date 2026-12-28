//! The window of Search. It has the keyboard while it is open; what it finds is in `search/`.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use winit::dpi::{LogicalPosition, LogicalSize};
use winit::event::{ElementState, Ime, MouseButton, MouseScrollDelta, TouchPhase, WindowEvent};
use winit::event_loop::ActiveEventLoop;
use winit::window::WindowId;

use super::{latin_with, App};
use crate::commands::Command as Order;
use crate::pages::{Outcome, PageId};
use crate::platform;
use crate::search::files::Files;
use crate::search::rank::Used;
use crate::search::view::{Now, Out, View, AROUND, SIZE};
use crate::search::{answers, Act, Known, Recent, Window};
use crate::settings::Settings;
use crate::shell::{self, Area, Art, Program};
use crate::store::Store;
use crate::surface::{Place, Surface};
use crate::ui::textfield::Clip;
use crate::ui::{theme, Rect};

/// Someone has gone elsewhere when the keyboard has been away for so long.
const GONE: Duration = Duration::from_millis(150);
/// How often it looks whether someone clicked beside it.
const BESIDE: Duration = Duration::from_millis(70);
/// At the left of the field: there the window can be dragged.
const HANDLE: Rect = Rect { x: AROUND, y: AROUND, w: 44.0, h: 60.0 };

#[derive(Default)]
pub(super) struct Search {
    open: Option<Open>,
    /// The programs' names, and icons of what is used often: they are there at once.
    apps: Vec<Program>,
    icons: HashMap<String, Option<Arc<Art>>>,
    used: Option<Store<Used>>,
}

struct Open {
    id: WindowId,
    view: View,
    files: Files,
    since: Instant,
    /// It has had the keyboard; and has been without since then.
    had: bool,
    lost: Option<Instant>,
    drawn: Option<Instant>,
    /// The mouse button is down in the field.
    marks: bool,
    pointer: (f32, f32),
    /// It is dragged: where in the window it is held (pixels), and what is free of the screen.
    held: Option<(f64, f64)>,
    free: Area,
    /// Where the window is (pixels).
    at: Area,
    /// It has moved: something else is behind it.
    moved: bool,
    plate: f32,
}

/// Where the window is: its middle and the top of its plate are so far across what is free.
fn place(free: Area, at: [f64; 2], scale: f64) -> Place {
    let px = |v: f32| (v as f64 * scale).round() as i32;
    let (w, h) = (px(SIZE.0), px(SIZE.1));
    let x = free.x + (free.w as f64 * at[0].clamp(0.0, 1.0)).round() as i32 - w / 2;
    let y = free.y + (free.h as f64 * at[1].clamp(0.0, 0.9)).round() as i32 - px(AROUND);
    // (all of its width is to be seen, and the field)
    Place { x: x.clamp(free.x - px(AROUND), (free.x + free.w - w + px(AROUND)).max(free.x - px(AROUND))), y, w: w as u32, h: h as u32 }
}

fn area(p: Place) -> Area {
    Area { x: p.x, y: p.y, w: p.w as i32, h: p.h as i32 }
}

/// The way back.
fn share(p: (i32, i32), free: Area, scale: f64) -> [f64; 2] {
    let px = |v: f32| v as f64 * scale;
    let to = |v: f64, all: i32| (v / all.max(1) as f64 * 1000.0).round() / 1000.0;
    [to(p.0 as f64 + px(SIZE.0) / 2.0 - free.x as f64, free.w).clamp(0.0, 1.0), to(p.1 as f64 + px(AROUND) - free.y as f64, free.h).clamp(0.0, 0.9)]
}

impl App {
    /// Do something with what is open, and with what it needs to know.
    fn with_search<R>(&mut self, f: impl FnOnce(&mut Open, &Now, &mut crate::draw::TextEngine) -> R) -> Option<R> {
        let o = self.search.open.as_mut()?;
        let rates = &self.island.cx.tools.saved().currency.rates;
        let own = self.island.cx.finance.currency.code;
        let used = self.search.used.get_or_insert_with(|| Store::load("search", 1).0);
        let none = Used::default();
        let used = if self.settings.search_learns { used.get() } else { &none };
        Some(f(o, &Now { used, time: self.island.cx.time, own, convert: &|v, a, b| rates.convert(v, a, b) }, &mut self.text))
    }

    pub(super) fn toggle_search(&mut self, el: &ActiveEventLoop) {
        if self.search.open.is_some() {
            return self.close_search();
        }
        if !self.settings.search {
            return;
        }
        let Some(mon) = self.pointers_screen(el) else { return };
        let (p, s, scale) = (mon.position(), mon.size(), mon.scale_factor());
        let free = platform::work_area(Area { x: p.x, y: p.y, w: s.width as i32, h: s.height as i32 });
        self.close_dock_panels();
        let used = self.search.used.get_or_insert_with(|| Store::load("search", 1).0);
        let c = &self.island.cx.control;
        let known = Known {
            apps: std::mem::take(&mut self.search.apps), windows: Vec::new(), recent: Vec::new(), pages: self.island.cx.pages.clone(),
            can_sleep: !c.known || c.state.can_sleep, dock: self.settings.dock, outside: self.settings.search_outside, words: self.settings.search_words.clone(), inside: self.settings.search_files && self.settings.search_contents, pins: self.settings.dock_pins.clone(),
        };
        let none = Used::default();
        let now = Now { used: if self.settings.search_learns { used.get() } else { &none }, time: self.island.cx.time, own: "", convert: &|_, _, _| None };
        let mut view = View::new(known, std::mem::take(&mut self.search.icons), &now);
        let at = place(free, self.settings.search_at, scale);
        self.look_behind(el);
        view.glass = self.backdrop.pane(&theme::choose(&self.settings.style, &self.settings.theme, self.system_dark), area(at));
        match Surface::overlay(el, "creative-island search", Some(at)) {
            Ok(mut s) => {
                s.scale = scale;
                s.keep_place();
                let (id, now) = (s.id(), Instant::now());
                self.surfaces.insert(id, s);
                self.search.open = Some(Open { id, view, files: Files::start(self.tx.clone()), since: now, had: false, lost: None, drawn: None, marks: false, pointer: (0.0, 0.0), held: None, free, at: area(at), moved: false, plate: 0.0 });
                if cfg!(windows) {
                    self.paint_search(now);
                }
                if let Some(s) = self.surfaces.get_mut(&id) {
                    s.show(true);
                    s.window.set_ime_allowed(true);
                    platform::take_keyboard(&s.window);
                }
                if let Some(o) = &mut self.search.open {
                    o.drawn = None;
                }
                shell::ask_names(self.tx.clone());
                shell::ask_windows(self.tx.clone());
                crate::jumps::ask_recent(self.tx.clone());
            }
            Err(e) => eprintln!("creative-island: could not open Search: {e}"),
        }
    }

    pub(super) fn close_search(&mut self) {
        let Some(mut o) = self.search.open.take() else { return };
        self.search.apps = std::mem::take(&mut o.view.known.apps);
        if let Some(u) = &self.search.used {
            self.search.icons = o.view.into_icons(u.get(), self.island.cx.time);
        }
        if let Some(s) = self.surfaces.remove(&o.id) {
            platform::release_keyboard(&s.window);
        }
    }

    /// What was opened is remembered no longer.
    pub(super) fn forget_searches(&mut self) {
        let u = self.search.used.get_or_insert_with(|| Store::load("search", 1).0);
        u.change(Instant::now(), |u| u.all.clear());
        if let Err(e) = u.save() {
            eprintln!("creative-island: {e}");
        }
        self.search.icons.clear();
    }

    /// Where it would open now (pixels).
    pub(super) fn search_place(&self, el: &ActiveEventLoop) -> Option<Area> {
        let mon = self.pointers_screen(el).filter(|_| self.settings.search)?;
        let (p, s) = (mon.position(), mon.size());
        let free = platform::work_area(Area { x: p.x, y: p.y, w: s.width as i32, h: s.height as i32 });
        Some(area(place(free, self.settings.search_at, mon.scale_factor())))
    }

    /// Where it is, if it is open (pixels).
    pub(super) fn search_at(&self) -> Option<Area> {
        self.search.open.as_ref().map(|o| o.at)
    }

    /// The theme, or what is behind it, is another one.
    pub(super) fn search_looks(&mut self, th: &theme::Theme) {
        if let Some(o) = &mut self.search.open {
            (o.view.glass, o.view.dirty) = (self.backdrop.pane(th, o.at), true);
        }
    }

    /// Its programs, so that the first search has them.
    pub(super) fn prepare_search(&mut self) {
        if self.settings.search && self.search.apps.is_empty() && self.search.open.is_none() {
            shell::ask_names(self.tx.clone());
        }
    }

    /// Returns when to be called again.
    pub(super) fn run_search(&mut self, now: Instant) -> Option<Instant> {
        let id = self.search.open.as_ref()?.id;
        // (not while it is dragged, or text in it is marked)
        if self.search.open.as_ref().is_some_and(|o| o.held.is_none() && !o.marks) && self.pressed_beside(|w| w == id) {
            self.close_search();
            return None;
        }
        let still = !platform::genie::allowed();
        let o = self.search.open.as_mut()?;
        let s = self.surfaces.get(&o.id)?;
        let wake = super::make_sure_of_keyboard(s, o.since, now);
        if platform::has_keyboard(&s.window) {
            (o.had, o.lost) = (true, None);
        } else if o.had && now >= *o.lost.get_or_insert(now) + GONE {
            self.close_search();
            return None;
        }
        if let Some((n, wanted)) = o.view.wants_files() {
            if self.settings.search_files {
                o.files.ask(n, &wanted, self.settings.search_contents);
            }
            if answers::wants_rates(&wanted) {
                self.island.cx.ask_rates();
            }
        }
        if let Some(f) = o.view.wants_peek() {
            crate::search::peek::ask(f, self.tx.clone());
        }
        let icons = o.view.wants_icons();
        if !icons.is_empty() {
            shell::ask_icons(icons, self.tx.clone());
        }
        let moves = o.view.step(now, still);
        let every = o.view.field.frame_every().unwrap_or(Duration::from_secs(1));
        if moves || o.view.dirty || o.drawn.is_none_or(|t| now >= t + every) || s.is_due() {
            self.paint_search(now);
        }
        self.moves |= moves;
        wake.into_iter().chain([now + if moves { Duration::from_millis(if cfg!(windows) { 4 } else { 16 }) } else { BESIDE }]).min()
    }

    fn paint_search(&mut self, now: Instant) {
        let theme = theme::choose(&self.settings.style, &self.settings.theme, self.system_dark);
        let Some(o) = &mut self.search.open else { return };
        o.drawn = Some(now);
        if std::mem::take(&mut o.moved) {
            o.view.glass = self.backdrop.pane(&theme, o.at);
        }
        let Some(s) = self.surfaces.get_mut(&o.id) else { return };
        let took = s.paint(true, &mut self.text, |p, _, _| o.view.draw(p, &theme, now));
        let (c, plate) = (o.view.field.caret(), o.view.plate());
        if plate.h != o.plate {
            o.plate = plate.h;
            s.click_areas(&[plate], false);
        }
        s.window.set_ime_cursor_area(LogicalPosition::new(c.x, c.y), LogicalSize::new(c.w, c.h));
        if let Some(took) = took {
            self.count_frame(took);
        }
    }

    // -- what came ----------------------------------------------------------

    pub(super) fn names_are(&mut self, all: Vec<Program>) {
        if self.search.open.is_none() {
            self.search.apps = all;
            return;
        }
        self.with_search(|o, now, _| {
            if o.view.known.apps != all {
                o.view.known.apps = all;
                o.view.look(now);
            }
        });
    }

    pub(super) fn open_windows_are(&mut self, all: Vec<Window>) {
        self.with_search(|o, now, _| {
            o.view.known.windows = all;
            o.view.look(now);
        });
    }

    pub(super) fn search_recent_are(&mut self, all: Vec<Recent>) {
        self.with_search(|o, now, _| {
            o.view.known.recent = all;
            o.view.look(now);
        });
    }

    pub(super) fn files_are(&mut self, number: u64, all: Vec<PathBuf>, inside: bool) {
        self.with_search(|o, now, _| o.view.set_files(number, all, inside, now));
    }

    pub(super) fn search_peek_is(&mut self, file: &std::path::Path, p: crate::search::peek::Peek) {
        self.with_search(|o, _, _| o.view.set_peek(file, p));
    }

    /// What uninstalling this would be: ask first. What we don't know, Windows' own list may.
    pub(super) fn search_removable_is(&mut self, key: &str, found: Option<crate::search::remove::Found>) {
        // (someone may have gone on meanwhile)
        if !self.search.open.as_ref().is_some_and(|o| o.view.is_on(key)) {
            return;
        }
        match found {
            Some(f) => _ = self.with_search(|o, _, _| o.view.ask_removal(key, f)),
            None => {
                self.close_search();
                crate::sys::open_settings_page("appsfeatures");
            }
        }
    }

    pub(super) fn icon_is(&mut self, key: String, icon: Option<Arc<Art>>) {
        self.with_search(|o, _, _| o.view.set_icon(key, icon));
    }

    /// The exchange rates are others: what was worked out may be, too.
    pub(super) fn search_again(&mut self) {
        self.with_search(|o, now, _| o.view.look(now));
    }

    // -- events -------------------------------------------------------------

    pub(super) fn is_search(&self, id: WindowId) -> bool {
        self.search.open.as_ref().is_some_and(|o| o.id == id)
    }

    pub(super) fn search_event(&mut self, ev: WindowEvent) {
        let now = Instant::now();
        let Some(o) = &mut self.search.open else { return };
        let Some(s) = self.surfaces.get_mut(&o.id) else { return };
        let scale = s.scale;
        let points = |x: f64, y: f64| ((x / scale) as f32, (y / scale) as f32);
        let mut out = None;
        match ev {
            WindowEvent::RedrawRequested | WindowEvent::Resized(_) => {
                s.click_areas_again();
                o.view.dirty = true;
            }
            WindowEvent::Moved(p) => s.pos = (p.x as f64, p.y as f64),
            WindowEvent::ModifiersChanged(m) => self.mods = m.state(),
            WindowEvent::KeyboardInput { event, is_synthetic: false, .. } if event.state == ElementState::Pressed => {
                let (key, mods) = (latin_with(&event, self.mods), self.mods);
                // (a held one would open and close it all the time, and start what comes to lie there)
                use winit::keyboard::{Key, NamedKey};
                if event.repeat && (key == Key::Named(NamedKey::Enter) || key == Key::Named(NamedKey::Space) && o.view.space_looks()) {
                    return;
                }
                let mut clip = std::mem::replace(&mut self.clipboard, super::Clipboard(None));
                out = self.with_search(|o, now, e| o.view.key(&key, event.text.as_deref(), mods, &mut clip, e, now)).flatten();
                self.clipboard = clip;
            }
            WindowEvent::Ime(Ime::Preedit(t, _)) => {
                o.view.field.compose(&t);
                o.view.dirty = true;
            }
            WindowEvent::Ime(Ime::Commit(t)) => _ = self.with_search(|o, now, e| o.view.insert(&t, e, now)),
            WindowEvent::CursorMoved { position: p, .. } => {
                let (x, y) = points(p.x, p.y);
                o.pointer = (x, y);
                if let Some((gx, gy)) = o.held {
                    if let Some((px, py)) = platform::cursor_position(scale) {
                        let at = share(((px - gx) as i32, (py - gy) as i32), o.free, scale);
                        let to = place(o.free, at, scale);
                        s.place(to);
                        o.at = area(to);
                        // (made once for each picture, not for each step of the pointer)
                        o.moved = o.view.glass.is_some();
                        o.view.dirty = true;
                    }
                } else if o.marks {
                    o.view.field.drag(x, y, &mut self.text);
                    o.view.dirty = true;
                } else {
                    o.view.moved(Some((x, y)));
                }
            }
            WindowEvent::CursorLeft { .. } => o.view.moved(None),
            WindowEvent::MouseWheel { delta, .. } => o.view.wheel(match delta {
                MouseScrollDelta::LineDelta(_, y) => -y * 3.0,
                MouseScrollDelta::PixelDelta(p) => -(p.y / scale) as f32 / crate::search::view::LINE,
            }),
            WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Left, .. } => {
                if !platform::has_keyboard(&s.window) {
                    platform::take_keyboard(&s.window);
                }
                let (x, y) = o.pointer;
                if HANDLE.contains(x, y) {
                    o.held = Some((x as f64 * scale, y as f64 * scale));
                    return;
                }
                o.marks = o.view.field.contains(x, y);
                if o.marks {
                    o.view.field.press(x, y, self.mods.shift_key(), now, &mut self.text);
                    o.view.dirty = true;
                } else {
                    o.view.press();
                }
            }
            WindowEvent::MouseInput { state: ElementState::Released, button: MouseButton::Left, .. } => {
                o.marks = false;
                if let Some((gx, gy)) = o.held.take() {
                    if let Some((px, py)) = platform::cursor_position(scale) {
                        let search_at = share(((px - gx) as i32, (py - gy) as i32), o.free, scale);
                        self.change_settings(Settings { search_at, ..self.settings.clone() });
                    }
                    return;
                }
                out = self.with_search(|o, now, e| o.view.release(e, now)).flatten();
            }
            WindowEvent::MouseInput { state: ElementState::Released, button: MouseButton::Right, .. } => o.view.other(),
            WindowEvent::Touch(f) => {
                o.view.moved(Some(points(f.location.x, f.location.y)));
                match f.phase {
                    TouchPhase::Started => o.view.press(),
                    TouchPhase::Ended => {
                        out = self.with_search(|o, now, e| {
                            let out = o.view.release(e, now);
                            o.view.moved(None);
                            out
                        }).flatten();
                    }
                    _ => {}
                }
            }
            _ => return,
        }
        match out {
            Some(Out::Close) => self.close_search(),
            Some(Out::Do(a, key)) => self.search_act(a, &key),
            None => {}
        }
    }

    fn search_act(&mut self, a: Act, key: &str) {
        let (now, time) = (Instant::now(), self.island.cx.time);
        if let (Act::Forget(k), Some(u)) = (&a, &mut self.search.used) {
            u.change(now, |u| _ = u.all.remove(k));
            if let Err(e) = u.save() {
                eprintln!("creative-island: {e}");
            }
            self.with_search(|o, now, _| o.view.back(now));
            return;
        }
        if let Act::Learn(w, _) | Act::Unlearn(w) = &a {
            let mut search_words = self.settings.search_words.clone();
            match &a {
                Act::Learn(_, to) => {
                    search_words.retain(|k, _| !crate::search::short::is_same(k, w));
                    search_words.insert(w.clone(), to.clone());
                }
                _ => _ = search_words.remove(w),
            }
            // (it stays open: there it is, or it is gone)
            self.with_search(|o, now, e| {
                o.view.known.words = search_words.clone();
                o.view.set_typed(w, e, now);
            });
            self.change_settings(Settings { search_words, ..self.settings.clone() });
            return;
        }
        if let Act::Remove(k) = a {
            let name = self.search.open.as_ref().and_then(|o| o.view.known.apps.iter().find(|p| p.key == k)).map(|p| p.name.clone()).unwrap_or_default();
            return crate::search::remove::ask(k, name, self.tx.clone());
        }
        // (the keyboard goes back first, so that what opens can have it)
        self.close_search();
        // (only what was opened, not what was done with it besides)
        let opens = matches!(a, Act::Open(_) | Act::Admin(_) | Act::File(_) | Act::Settings(_) | Act::Do(_) | Act::App(_) | Act::Gallery);
        if let Some(u) = self.search.used.as_mut().filter(|_| opens && self.settings.search_learns && !key.is_empty()) {
            u.change(now, |u| u.note(key, time));
            if let Err(e) = u.save() {
                eprintln!("creative-island: {e}");
            }
        }
        match a {
            Act::Open(k) => shell::open(&k),
            Act::Admin(k) => crate::sys::open_as_admin(k.strip_prefix("file:").unwrap_or(&k)),
            Act::Window(id) => shell::act(shell::Do::Show(id)),
            Act::CloseWindow(id) => shell::act(shell::Do::Close(id)),
            Act::File(f) => crate::sys::open_file(&f),
            Act::Folder(f) => crate::sys::show_in_folder(&f),
            Act::Shelf(f) => {
                self.island.cx.shelf.add(now, &f);
                self.island.open_on(PageId::Shelf);
            }
            Act::Pin(k) => {
                let mut dock_pins = self.settings.dock_pins.clone();
                match dock_pins.iter().position(|p| *p == k) {
                    Some(i) => _ = dock_pins.remove(i),
                    None => dock_pins.push(k),
                }
                self.change_settings(Settings { dock_pins, ..self.settings.clone() });
            }
            Act::Copy(s) => self.clipboard.set(s),
            Act::Settings(page) => crate::sys::open_settings_page(page),
            Act::Do(a) => {
                let out = self.island.from_widget(a);
                self.outcome(out);
            }
            Act::App(c) => _ = self.tx.send_event(crate::model::AppEvent::Command(c)),
            Act::Gallery => _ = self.open_gallery(platform::cursor_position(1.0).unwrap_or_default(), false),
            Act::Order(o) => match o {
                Order::Volume(v) => self.outcome(Some(Outcome::Volume(crate::volume::Set { level: Some(v), muted: Some(false) }))),
                Order::Mute(m) => self.outcome(Some(Outcome::Volume(crate::volume::Set { level: None, muted: Some(m) }))),
                Order::Media(c) => self.outcome(Some(Outcome::Media(c))),
                Order::Timer(s) => self.island.start_timer(s),
                _ => {}
            },
            Act::Ask(q) => {
                self.island.open_on(PageId::Ask);
                self.island.cx.talk.ask(&q, crate::ask::Wish::Answer, time);
                self.island.touch();
            }
            Act::End(e) => {
                // (the system may not wait for us)
                self.island.cx.keep();
                super::topbar::beside(&self.tx, move || crate::control::power::end(e));
            }
            Act::Url(u) => crate::sys::open_url(&u),
            Act::Uninstall(f) => crate::search::remove::run(f.how, f.name, self.tx.clone()),
            Act::Forget(_) | Act::Sure(_) | Act::Back | Act::Peek(_) | Act::Name | Act::Programs | Act::Learn(..) | Act::Unlearn(_) | Act::Remove(_) => {}
            Act::Web(q) => crate::sys::open_url(&crate::capture::search_page(&q)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn where_it_was_dragged_to() {
        let free = Area { x: 1920, y: 40, w: 1600, h: 1000 };
        for scale in [1.0, 1.5] {
            let p = place(free, [0.5, 0.2], scale);
            assert_eq!(p.x + p.w as i32 / 2, 1920 + 800);
            assert_eq!(p.y + (AROUND as f64 * scale) as i32, 240);
            // there and back
            let at = [0.45, 0.4];
            let p = place(free, at, scale);
            let back = share((p.x, p.y), free, scale);
            assert!((back[0] - at[0]).abs() < 0.002 && (back[1] - at[1]).abs() < 0.002, "{back:?}");
            // never out of sight, whatever the file says
            for at in [[-5.0, -5.0], [9.0, 9.0], [0.0, 0.0]] {
                let p = place(free, at, scale);
                assert!(p.x >= free.x - 20 && p.x + p.w as i32 <= free.x + free.w + 20 && p.y >= free.y - 20 && p.y < free.y + free.h - 50, "{p:?}");
            }
        }
    }
}
