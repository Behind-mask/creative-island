//! The Dock's window: at the bottom of the main screen, above what the system keeps there.

use std::time::{Duration, Instant};

use winit::event::{ElementState, MouseButton, TouchPhase, WindowEvent};
use winit::event_loop::ActiveEventLoop;
use winit::window::WindowId;

use super::App;
use crate::dock::{Act, Dock};
use crate::settings::Settings;
use crate::shell::{self, Area, Watch};
use crate::surface::{Kind, Place, Surface};
use crate::ui::theme;
use crate::platform::{self, thumbs::Picture};

/// How often to look whether the pointer is at the screen's edge, while the Dock is hidden.
const LOOK: Duration = Duration::from_millis(100);
/// So near (points) is at the edge.
const EDGE: f64 = 3.0;

pub struct Docked {
    pub id: WindowId,
    dock: Dock,
    _watch: Watch,
    next_look: Instant,
    /// The system's task bar makes way for it.
    alone: bool,
    /// It has a folder for programs without a window.
    folder: bool,
    /// The pins it was given; None: none yet.
    pins: Option<Vec<String>>,
    /// ... and they are in it: it takes a moment to look them up.
    ready: bool,
    /// The live pictures that are shown, by window.
    pictures: Vec<(u64, Picture)>,
}

/// The saved pins, and the new ones after them.
fn with_saved(saved: &[String], new: Vec<String>) -> Vec<String> {
    let more: Vec<String> = new.into_iter().filter(|k| !saved.contains(k)).collect();
    saved.iter().cloned().chain(more).collect()
}

#[cfg(test)]
#[test]
fn saved_pins_are_kept() {
    let all = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    assert_eq!(with_saved(&all(&["a", "b"]), all(&["c", "a"])), all(&["a", "b", "c"]));
}

impl App {
    /// Follow the setting, and let the Dock do what is due. Returns when it wants to be called
    /// again.
    pub(super) fn run_dock(&mut self, el: &ActiveEventLoop, now: Instant) -> Option<Instant> {
        let wanted = self.settings.dock && !self.no_dock;
        if wanted != self.dock.is_some() {
            if wanted { self.open_dock(el) } else { self.close_dock() }
        }
        let (d, full) = (self.dock.as_mut()?, self.island.fullscreen);
        if d.alone {
            platform::taskbar::keep_hidden();
        }
        let mon = el.primary_monitor().or_else(|| el.available_monitors().next())?;
        let (p, s, scale) = (mon.position(), mon.size(), mon.scale_factor());
        let room = platform::work_area(Area { x: p.x, y: p.y, w: s.width as i32, h: s.height as i32 });
        let px = |v: f32| (v as f64 * scale).ceil() as i32;
        let place = |dock: &Dock| {
            let (w, h) = dock.window_size();
            // an even difference, so that the middle stays the middle
            let (w, h) = (px(w) + (px(w) + room.w) % 2, px(h));
            Area { x: room.x + (room.w - w) / 2, y: room.y + room.h - h, w, h }
        };
        let (at, r) = (place(&d.dock), d.dock.resting());
        d.dock.set_full(full);
        d.dock.set_previews(self.settings.dock_previews, (room.w as f64 / scale) as f32);
        if d.pins.as_ref() != Some(&self.settings.dock_pins) {
            (d.pins, d.ready) = (Some(self.settings.dock_pins.clone()), false);
            shell::ask_programs(self.settings.dock_pins.clone(), self.tx.clone());
        }
        if d.folder != self.settings.dock_background {
            d.folder = self.settings.dock_background;
            d.dock.set_folder(d.folder);
            if d.folder {
                shell::ask_background(d.dock.keys(), self.tx.clone());
            }
        }
        d.dock.covered_at(Area { x: at.x + px(r.x), y: at.y + px(r.y), w: px(r.w), h: px(r.h) });
        let mut wake = None;
        if d.dock.waits_at_edge() {
            if now >= d.next_look {
                let edge = (room.y + room.h) as f64;
                let on = |(x, y): (f64, f64)| {
                    y >= edge - EDGE * scale && y < edge && x >= (at.x + px(r.x)) as f64 && x < (at.x + px(r.x + r.w)) as f64
                };
                d.dock.at_edge(platform::cursor_position(scale).is_some_and(on), now);
                d.next_look = now + LOOK;
            }
            wake = Some(d.next_look);
        }
        let step = d.dock.step(now);
        let ask = d.dock.untitled();
        if !ask.is_empty() {
            d.dock.set_titles(&ask.into_iter().map(|id| (id, shell::title(id))).collect::<Vec<_>>());
        }
        // (before the window changes: a picture stays where it is on it)
        let keep = d.dock.pictures();
        d.pictures.retain(|(id, _)| keep.iter().any(|(i, _)| i == id));
        let at = place(&d.dock); // (it may have become wider)
        let id = d.id;
        let areas = d.dock.click_areas();
        let w = self.surfaces.get_mut(&id)?;
        w.scale = scale;
        w.place(Place { x: at.x, y: at.y, w: at.w as u32, h: at.h as u32 });
        w.keep_place();
        w.click_areas(&areas, false);
        let shown = w.shown;
        if step.redraw || (shown && w.is_due()) {
            self.moves |= step.redraw;
            self.paint_dock(false);
        }
        if step.visible != shown {
            let w = self.surfaces.get_mut(&id)?;
            w.shown = step.visible;
            w.window.set_visible(step.visible);
            if step.visible {
                platform::prepare_window(&w.window, Kind::Overlay); // some systems reset these when showing
                w.click_areas_again();
                self.paint_dock(true);
            }
        }
        self.show_pictures(scale);
        [wake, step.wake].into_iter().flatten().min()
    }

    /// The live pictures of the windows in the preview: new ones, and the places of all.
    fn show_pictures(&mut self, scale: f64) {
        let Some(d) = &mut self.dock else { return };
        let all = d.dock.pictures();
        let Some(w) = self.surfaces.get(&d.id) else { return };
        let px = |v: f32| (v as f64 * scale).round() as i32;
        for (id, r) in all {
            if !d.pictures.iter().any(|(i, _)| *i == id) {
                d.pictures.extend(Picture::new(&w.window, id).map(|p| (id, p)));
            }
            if let Some((_, p)) = d.pictures.iter_mut().find(|(i, _)| *i == id) {
                p.place(px(r.x), px(r.y), px(r.w), px(r.h));
            }
        }
    }

    fn open_dock(&mut self, el: &ActiveEventLoop) {
        match Surface::overlay(el, "creative-island dock", None) {
            Ok(s) => {
                let alone = platform::taskbar::hide();
                if let Err(e) = &alone {
                    eprintln!("creative-island: the task bar stays: {e}");
                }
                let watch = Watch::start(self.tx.clone());
                self.dock = Some(Docked { id: s.id(), dock: Dock::new(), _watch: watch, next_look: Instant::now(), alone: alone.is_ok(), folder: false, pins: None, ready: false, pictures: Vec::new() });
                self.surfaces.insert(s.id(), s);
            }
            Err(e) => {
                eprintln!("creative-island: could not open the Dock: {e}");
                self.no_dock = true; // (not again and again)
            }
        }
    }

    fn close_dock(&mut self) {
        if let Some(d) = self.dock.take() {
            self.surfaces.remove(&d.id);
            platform::taskbar::restore();
        }
    }

    pub(super) fn shell_is(&mut self, s: shell::State) {
        if let Some(d) = &mut self.dock {
            d.dock.set(s);
            d.dock.warm_up(&mut self.text);
        }
    }

    pub(super) fn pinned_are(&mut self, all: Vec<shell::Program>) {
        if let Some(d) = &mut self.dock {
            // (they may have changed meanwhile)
            if d.pins.as_ref().is_some_and(|p| p.iter().eq(all.iter().map(|a| &a.key))) {
                d.dock.set_pins(all);
                d.ready = true;
                d.dock.warm_up(&mut self.text);
            }
        }
    }

    pub(super) fn background_is(&mut self, all: Vec<shell::Program>) {
        if let Some(d) = &mut self.dock {
            d.dock.set_background(all);
        }
    }

    fn dock_act(&mut self, a: Act) {
        match a {
            Act::Window(d) => shell::act(d),
            Act::Open(key) => shell::open(&key),
            Act::Close(all) => all.into_iter().for_each(shell::act),
            Act::Settings => self.show_section = Some(crate::settings_window::Section::General),
            Act::Pins => {
                let Some(d) = &mut self.dock else { return };
                let mut pins = d.dock.pins();
                if d.ready {
                    d.pins = Some(pins.clone());
                } else {
                    // (it does not know the saved ones yet: keep them, and look all of them up again)
                    pins = with_saved(&self.settings.dock_pins, pins);
                }
                self.change_settings(Settings { dock_pins: pins, ..self.settings.clone() });
            }
            Act::Look => {
                let open = self.dock.as_ref().map(|d| d.dock.keys()).unwrap_or_default();
                shell::ask_background(open, self.tx.clone());
            }
        }
    }

    /// `full`: also what has not changed (it was just shown or exposed).
    fn paint_dock(&mut self, full: bool) {
        let theme = theme::choose(&self.settings.theme, self.system_dark);
        let Some(d) = &mut self.dock else { return };
        let Some(s) = self.surfaces.get_mut(&d.id) else { return };
        let took = s.paint(full, &mut self.text, |p, full, _| d.dock.draw(p, &theme, full));
        if let Some(took) = took {
            self.count_frame(took);
        }
    }

    pub(super) fn dock_event(&mut self, ev: WindowEvent) {
        let now = Instant::now();
        let Some(d) = &mut self.dock else { return };
        let Some(s) = self.surfaces.get_mut(&d.id) else { return };
        let points = |x: f64, y: f64| ((x / s.scale) as f32, (y / s.scale) as f32);
        let what = match ev {
            WindowEvent::Resized(_) if s.as_painted() => return,
            WindowEvent::RedrawRequested | WindowEvent::Resized(_) => {
                s.click_areas_again();
                return self.paint_dock(true);
            }
            WindowEvent::CursorMoved { position: p, .. } => {
                d.dock.set_pointer(Some(points(p.x, p.y)), now);
                None
            }
            WindowEvent::CursorLeft { .. } => {
                d.dock.set_pointer(None, now);
                None
            }
            WindowEvent::MouseInput { state, button: MouseButton::Left, .. } => match state {
                ElementState::Pressed => {
                    d.dock.press();
                    None
                }
                ElementState::Released => d.dock.release(),
            },
            WindowEvent::MouseInput { state: ElementState::Released, button: MouseButton::Right, .. } => {
                d.dock.menu();
                None
            }
            WindowEvent::Touch(t) => {
                d.dock.set_pointer(Some(points(t.location.x, t.location.y)), now);
                match t.phase {
                    TouchPhase::Started => {
                        d.dock.press();
                        None
                    }
                    TouchPhase::Moved => None,
                    TouchPhase::Ended | TouchPhase::Cancelled => {
                        let what = d.dock.release().filter(|_| t.phase == TouchPhase::Ended);
                        d.dock.set_pointer(None, now);
                        what
                    }
                }
            }
            WindowEvent::Moved(p) => {
                s.pos = (p.x as f64, p.y as f64);
                None
            }
            _ => None,
        };
        if let Some(what) = what {
            self.dock_act(what);
        }
    }
}
