//! The window of the Teleprompter.

use std::time::Instant;

use winit::dpi::{LogicalPosition, LogicalSize};
use winit::event::{ElementState, Ime, MouseButton, MouseScrollDelta, TouchPhase, WindowEvent};
use winit::event_loop::ActiveEventLoop;
use winit::window::WindowId;

use super::{latin_with, make_sure_of_keyboard, App};
use crate::platform;
use crate::store::Store;
use crate::surface::{Place, Surface};
use crate::teleprompter::{Do, Prompter, SIZE};
use crate::shell::Area;
use crate::ui::theme;

/// Below the notch (points).
const DOWN: f64 = 52.0;

pub struct Shows {
    id: WindowId,
    since: Instant,
    prompter: Prompter,
    /// Its left upper corner (pixels).
    at: (i32, i32),
    /// Where it was taken hold of, on the screen, and where it was then.
    drag: Option<((f64, f64), (i32, i32))>,
    /// It asked to be called again then.
    next: Option<Instant>,
}

fn place((x, y): (i32, i32), scale: f64) -> Place {
    let px = |v: f32| (v as f64 * scale).ceil() as u32;
    Place { x, y, w: px(SIZE.0), h: px(SIZE.1) }
}

fn area(at: (i32, i32), scale: f64) -> Area {
    let p = place(at, scale);
    Area { x: p.x, y: p.y, w: p.w as i32, h: p.h as i32 }
}

impl App {
    /// Open it, or close it.
    pub(super) fn toggle_teleprompter(&mut self, el: &ActiveEventLoop) {
        if self.teleprompter.is_some() {
            return self.close_teleprompter();
        }
        let (file, wrong) = Store::load("teleprompter", 1);
        if let Some(w) = wrong {
            eprintln!("creative-island: {w}");
        }
        let prompter = Prompter::new(file, &mut self.text);
        let mut all: Vec<_> = el.primary_monitor().into_iter().collect();
        all.extend(el.available_monitors());
        // where it was, when its middle is on a screen there; or in the middle of the main one
        let was = prompter.file.get().at.and_then(|at| {
            let there = |m: &&winit::monitor::MonitorHandle| {
                let (p, s, a) = (m.position(), m.size(), place(at, m.scale_factor()));
                let (x, y) = (at.0.saturating_add(a.w as i32 / 2), at.1.saturating_add(a.h as i32 / 2));
                (p.x..p.x + s.width as i32).contains(&x) && (p.y..p.y + s.height as i32).contains(&y)
            };
            all.iter().find(there).map(|m| (at, m.scale_factor()))
        });
        let Some((at, scale)) = was.or_else(|| {
            let m = all.first()?;
            let (p, k) = (m.position(), m.scale_factor());
            Some(((p.x + (m.size().width as i32 - place((0, 0), k).w as i32) / 2, p.y + (DOWN * k) as i32), k))
        }) else { return };
        let mut s = match Surface::overlay(el, "creative-island teleprompter", Some(place(at, scale))) {
            Ok(s) => s,
            Err(e) => return eprintln!("creative-island: could not open the teleprompter: {e}"),
        };
        s.scale = scale;
        s.keep_place();
        let id = s.id();
        self.surfaces.insert(id, s);
        self.look_behind(el);
        self.teleprompter = Some(Shows { id, since: Instant::now(), prompter, at, drag: None, next: None });
        self.teleprompter_looks(&theme::choose(&self.settings.style, &self.settings.theme, self.system_dark));
        if cfg!(windows) {
            self.paint_teleprompter();
        }
        if let Some(s) = self.surfaces.get_mut(&id) {
            s.show(true);
            s.click_areas(&[Prompter::plate()], false);
            s.window.set_ime_allowed(true);
            platform::take_keyboard(&s.window);
        }
        self.paint_teleprompter();
    }

    /// (what was written is saved with it)
    pub(super) fn close_teleprompter(&mut self) {
        let Some(t) = self.teleprompter.take() else { return };
        if let Some(s) = self.surfaces.remove(&t.id) {
            platform::release_keyboard(&s.window);
        }
        self.text.forget();
    }

    /// Where it is, if it is open (pixels).
    pub(super) fn teleprompter_at(&self) -> Option<Area> {
        let t = self.teleprompter.as_ref()?;
        Some(area(t.at, self.surfaces.get(&t.id)?.scale))
    }

    /// The theme, or what is behind it, is another one.
    pub(super) fn teleprompter_looks(&mut self, th: &theme::Theme) {
        let Some(t) = &mut self.teleprompter else { return };
        let Some(s) = self.surfaces.get(&t.id) else { return };
        t.prompter.set_glass(self.backdrop.pane(th, area(t.at, s.scale)));
        t.prompter.dirty = true;
        t.next = None;
    }

    fn paint_teleprompter(&mut self) {
        let theme = theme::choose(&self.settings.style, &self.settings.theme, self.system_dark);
        let Some(t) = &mut self.teleprompter else { return };
        let Some(s) = self.surfaces.get_mut(&t.id) else { return };
        let prompter = &mut t.prompter;
        let took = s.paint(true, &mut self.text, |p, _, size| {
            prompter.draw(p, &theme, Instant::now());
            (0.0, 0.0, size.0, size.1)
        });
        if let Some(c) = prompter.caret() {
            s.window.set_ime_cursor_area(LogicalPosition::new(c.x, c.y), LogicalSize::new(c.w, c.h));
        }
        if let Some(took) = took {
            self.count_frame(took);
        }
    }

    pub(super) fn run_teleprompter(&mut self, now: Instant) -> Option<Instant> {
        let t = self.teleprompter.as_mut()?;
        // (the screen may answer each picture, and that wakes the app)
        if t.next.is_none_or(|n| now >= n) {
            t.next = t.prompter.step(now);
        }
        let saved = match t.prompter.file.flush(now) {
            Ok(at) => at,
            Err(e) => {
                eprintln!("creative-island: {e}");
                None
            }
        };
        let opens = self.surfaces.get(&t.id).and_then(|s| make_sure_of_keyboard(s, t.since, now));
        let wake = [t.next, saved, opens].into_iter().flatten().min();
        if t.prompter.dirty || self.surfaces.get(&t.id).is_some_and(|s| s.is_due()) {
            self.paint_teleprompter();
        }
        wake
    }

    pub(super) fn is_teleprompter(&self, id: WindowId) -> bool {
        self.teleprompter.as_ref().is_some_and(|t| t.id == id)
    }

    pub(super) fn teleprompter_event(&mut self, ev: WindowEvent) {
        let now = Instant::now();
        let Some(t) = &mut self.teleprompter else { return };
        let Some(s) = self.surfaces.get_mut(&t.id) else { return };
        let (scale, pos, p) = (s.scale, s.pos, &mut t.prompter);
        let points = |x: f64, y: f64| Some(((x / scale) as f32, (y / scale) as f32));
        let mut goes = None; // where the pointer or finger is on the screen, while it is held
        let mut done = None;
        let mut stays = true;
        let had_drag = t.drag.is_some();
        match ev {
            WindowEvent::RedrawRequested => p.dirty = true,
            WindowEvent::Resized(_) => {
                s.click_areas_again();
                p.dirty |= !s.as_painted();
            }
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                s.scale = scale_factor;
                s.place_again();
                s.place(place(t.at, scale_factor));
                s.click_areas(&[Prompter::plate()], false);
                p.dirty = true;
            }
            WindowEvent::CloseRequested => stays = false,
            WindowEvent::ModifiersChanged(m) => self.mods = m.state(),
            WindowEvent::KeyboardInput { event, is_synthetic: false, .. } if event.state == ElementState::Pressed => {
                let key = latin_with(&event, self.mods);
                stays = p.key(&key, event.text.as_deref(), self.mods, now, &mut self.clipboard, &mut self.text);
            }
            WindowEvent::Ime(Ime::Preedit(text, _)) => p.input_method(&text, false, now, &mut self.text),
            WindowEvent::Ime(Ime::Commit(text)) => p.input_method(&text, true, now, &mut self.text),
            WindowEvent::MouseWheel { delta, .. } => p.wheel(match delta {
                MouseScrollDelta::LineDelta(_, y) => -y,
                MouseScrollDelta::PixelDelta(d) => -(d.y / scale / 40.0) as f32,
            }),
            WindowEvent::CursorMoved { position: at, .. } => {
                p.moved(points(at.x, at.y), self.prompter_held && t.drag.is_none(), &mut self.text);
                goes = t.drag.and_then(|_| platform::cursor_position(scale));
            }
            WindowEvent::CursorLeft { .. } => p.moved(None, false, &mut self.text),
            WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Left, .. } => {
                if !platform::has_keyboard(&s.window) {
                    platform::take_keyboard(&s.window);
                }
                self.prompter_held = true;
                if p.press(self.mods.shift_key(), now, &mut self.text) {
                    t.drag = platform::cursor_position(scale).map(|c| (c, t.at));
                }
            }
            WindowEvent::MouseInput { state: ElementState::Released, button: MouseButton::Left, .. } => {
                (self.prompter_held, done) = (false, p.release());
                t.drag = None;
            }
            WindowEvent::Touch(f) => {
                let on = (pos.0 + f.location.x, pos.1 + f.location.y);
                match f.phase {
                    TouchPhase::Started => {
                        p.moved(points(f.location.x, f.location.y), false, &mut self.text);
                        if p.press(false, now, &mut self.text) {
                            t.drag = Some((on, t.at));
                        }
                    }
                    TouchPhase::Moved => goes = t.drag.map(|_| on),
                    TouchPhase::Ended => {
                        p.moved(points(f.location.x, f.location.y), false, &mut self.text);
                        (done, t.drag) = (p.release(), None);
                        p.moved(None, false, &mut self.text);
                    }
                    TouchPhase::Cancelled => t.drag = None,
                }
            }
            WindowEvent::Moved(m) => s.pos = (m.x as f64, m.y as f64),
            _ => return,
        }
        if let (Some(to), Some((from, was))) = (goes, t.drag) {
            t.at = (was.0 + (to.0 - from.0) as i32, was.1 + (to.1 - from.1) as i32);
            s.place(place(t.at, s.scale));
            let at = Some(t.at);
            t.prompter.file.change(now, |f| f.at = at);
        }
        // (where it was put down something else is behind it)
        if had_drag && t.drag.is_none() {
            let th = theme::choose(&self.settings.style, &self.settings.theme, self.system_dark);
            t.prompter.set_glass(self.backdrop.pane(&th, area(t.at, s.scale)));
        }
        if let Some(what) = done {
            stays = t.prompter.act(what, now);
            t.next = None;
        }
        if t.prompter.dirty {
            t.next = None;
        }
        if !stays || matches!(done, Some(Do::Close)) {
            self.close_teleprompter();
        }
    }
}
