//! The window of the Start menu. It has the keyboard while it is open.

use std::time::{Duration, Instant};

use winit::dpi::{LogicalPosition, LogicalSize};
use winit::event::{ElementState, Ime, MouseButton, MouseScrollDelta, TouchPhase, WindowEvent};
use winit::event_loop::ActiveEventLoop;
use winit::window::WindowId;

use super::topbar::beside;
use super::{latin_with, App};
use crate::control::{self, power};
use crate::platform;
use crate::shell::{self, Area, Program};
use crate::startmenu::{Act, Recent, StartMenu, AROUND, SIZE};
use crate::surface::{Place, Surface};
use crate::ui::textfield::Clip;
use crate::ui::{theme, Rect};

/// Someone has gone elsewhere when the keyboard has been away for so long.
const GONE: Duration = Duration::from_millis(150);
/// How often it looks whether someone clicked beside it.
const BESIDE: Duration = Duration::from_millis(70);
/// Between it and the edges of the screen (points).
const GAP: f32 = 10.0;

#[derive(Default)]
pub(super) struct Start {
    open: Option<Open>,
    /// The programs' names from the last time: they are there at once.
    apps: Vec<Program>,
}

struct Open {
    id: WindowId,
    menu: StartMenu,
    since: Instant,
    /// It has had the keyboard; and has been without since then.
    had: bool,
    lost: Option<Instant>,
    drawn: Option<Instant>,
    /// The mouse button is down in the field.
    marks: bool,
    pointer: (f32, f32),
}

/// Where it opens on what is free of the screen (pixels): at the side the settings say, at the bottom.
fn place(free: Area, side: &str, scale: f64) -> Place {
    let px = |v: f32| (v as f64 * scale).round() as i32;
    let (w, h, gap) = (px(SIZE.0 + 2.0 * AROUND), px(SIZE.1 + 2.0 * AROUND), px(GAP - AROUND));
    let x = match side {
        "left" => free.x + gap,
        "right" => free.x + free.w - w - gap,
        _ => free.x + (free.w - w) / 2,
    };
    // (on a small screen its top is what has to be seen)
    Place { x: x.max(free.x), y: (free.y + free.h - h - gap).max(free.y - px(AROUND)), w: w as u32, h: h as u32 }
}

impl App {
    pub(super) fn toggle_start(&mut self, el: &ActiveEventLoop) {
        if self.start.open.is_some() {
            return self.close_start();
        }
        let Some(mon) = self.pointers_screen(el) else { return };
        let (p, s, scale) = (mon.position(), mon.size(), mon.scale_factor());
        let free = platform::work_area(Area { x: p.x, y: p.y, w: s.width as i32, h: s.height as i32 });
        self.close_dock_panels();
        self.close_search();
        let groups = self.settings.dock_pins.iter().map(|p| crate::dock::members(p)).filter(|m| m.len() > 1);
        let groups = groups.map(|m| m.into_iter().map(String::from).collect()).collect();
        let c = &self.island.cx.control;
        let menu = StartMenu::new(std::mem::take(&mut self.start.apps), groups, !c.known || c.state.can_sleep);
        match Surface::overlay(el, "creative-island start menu", Some(place(free, &self.settings.start_side, scale))) {
            Ok(mut s) => {
                s.scale = scale;
                s.keep_place();
                let id = s.id();
                self.surfaces.insert(id, s);
                let now = Instant::now();
                self.start.open = Some(Open { id, menu, since: now, had: false, lost: None, drawn: None, marks: false, pointer: (0.0, 0.0) });
                if cfg!(windows) {
                    self.paint_start(now);
                }
                if let Some(s) = self.surfaces.get_mut(&id) {
                    s.show(true);
                    s.click_areas(&[Rect::new(AROUND, AROUND, SIZE.0, SIZE.1)], false);
                    s.window.set_ime_allowed(true);
                    platform::take_keyboard(&s.window);
                }
                self.start_again();
                shell::ask_apps(self.tx.clone());
                crate::jumps::ask_recent(self.tx.clone());
            }
            Err(e) => eprintln!("creative-island: could not open the Start menu: {e}"),
        }
    }

    pub(super) fn close_start(&mut self) {
        let Some(o) = self.start.open.take() else { return };
        self.start.apps = o.menu.into_apps();
        if let Some(s) = self.surfaces.remove(&o.id) {
            platform::release_keyboard(&s.window);
        }
    }

    /// Draw it again soon.
    fn start_again(&mut self) {
        if let Some(o) = &mut self.start.open {
            o.drawn = None;
        }
    }

    /// Returns when to be called again.
    pub(super) fn run_start(&mut self, now: Instant) -> Option<Instant> {
        let id = self.start.open.as_ref()?.id;
        // (marking text may lead beyond its edge)
        if self.start.open.as_ref().is_some_and(|o| !o.marks) && self.pressed_beside(|w| w == id || self.is_dock(w)) {
            self.close_start();
            return None;
        }
        let o = self.start.open.as_mut()?;
        let s = self.surfaces.get(&o.id)?;
        let mut wake = super::make_sure_of_keyboard(s, o.since, now);
        if platform::has_keyboard(&s.window) {
            (o.had, o.lost) = (true, None);
        } else if o.had && now >= *o.lost.get_or_insert(now) + GONE {
            self.close_start();
            return None;
        }
        let every = o.menu.field.frame_every().unwrap_or(BESIDE);
        if o.menu.dirty || o.drawn.is_none_or(|t| now >= t + every) || s.is_due() {
            self.paint_start(now);
        }
        wake = wake.into_iter().chain([now + BESIDE]).min();
        wake
    }

    fn paint_start(&mut self, now: Instant) {
        let theme = theme::choose(&self.settings.theme, self.system_dark);
        let Some(o) = &mut self.start.open else { return };
        o.drawn = Some(now);
        let Some(s) = self.surfaces.get_mut(&o.id) else { return };
        s.paint(true, &mut self.text, |p, _, _| o.menu.draw(p, &theme, now));
        let c = o.menu.field.caret();
        s.window.set_ime_cursor_area(LogicalPosition::new(c.x, c.y), LogicalSize::new(c.w, c.h));
    }

    pub(super) fn start_apps_are(&mut self, all: &[Program]) {
        if let Some(o) = &mut self.start.open {
            o.menu.set_apps(all.to_vec());
        }
    }

    pub(super) fn recent_files_are(&mut self, all: Vec<Recent>) {
        if let Some(o) = &mut self.start.open {
            o.menu.set_files(all);
        }
    }

    pub(super) fn is_start(&self, id: WindowId) -> bool {
        self.start.open.as_ref().is_some_and(|o| o.id == id)
    }

    pub(super) fn start_event(&mut self, ev: WindowEvent) {
        let now = Instant::now();
        let Some(o) = &mut self.start.open else { return };
        let Some(s) = self.surfaces.get_mut(&o.id) else { return };
        let scale = s.scale;
        let points = |x: f64, y: f64| ((x / scale) as f32, (y / scale) as f32);
        let mut act = None;
        match ev {
            WindowEvent::RedrawRequested | WindowEvent::Resized(_) => o.menu.dirty = true,
            WindowEvent::Moved(p) => s.pos = (p.x as f64, p.y as f64),
            WindowEvent::ModifiersChanged(m) => self.mods = m.state(),
            WindowEvent::KeyboardInput { event, is_synthetic: false, .. } if event.state == ElementState::Pressed => {
                let key = latin_with(&event, self.mods);
                act = o.menu.key(&key, event.text.as_deref(), self.mods, &mut self.clipboard, &mut self.text);
            }
            WindowEvent::Ime(Ime::Preedit(t, _)) => {
                o.menu.field.compose(&t);
                o.menu.dirty = true;
            }
            WindowEvent::Ime(Ime::Commit(t)) => o.menu.insert(&t, &mut self.text),
            WindowEvent::CursorMoved { position: p, .. } => {
                let (x, y) = points(p.x, p.y);
                o.pointer = (x, y);
                if o.marks {
                    o.menu.field.drag(x, y, &mut self.text);
                    o.menu.dirty = true;
                } else {
                    o.menu.moved(Some((x, y)));
                }
            }
            WindowEvent::CursorLeft { .. } => o.menu.moved(None),
            WindowEvent::MouseWheel { delta, .. } => o.menu.wheel(match delta {
                MouseScrollDelta::LineDelta(_, y) => -y,
                MouseScrollDelta::PixelDelta(p) => -(p.y / scale / 40.0) as f32,
            }),
            WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Left, .. } => {
                if !platform::has_keyboard(&s.window) {
                    platform::take_keyboard(&s.window);
                }
                let (x, y) = o.pointer;
                o.marks = o.menu.field.contains(x, y);
                if o.marks {
                    o.menu.field.press(x, y, self.mods.shift_key(), now, &mut self.text);
                    o.menu.dirty = true;
                } else {
                    o.menu.press();
                }
            }
            WindowEvent::MouseInput { state: ElementState::Released, button: MouseButton::Left, .. } => {
                o.marks = false;
                act = o.menu.release();
            }
            WindowEvent::Touch(f) => {
                o.menu.moved(Some(points(f.location.x, f.location.y)));
                match f.phase {
                    TouchPhase::Started => o.menu.press(),
                    TouchPhase::Ended => {
                        act = o.menu.release();
                        if let Some(o) = &mut self.start.open {
                            o.menu.moved(None);
                        }
                    }
                    _ => {}
                }
            }
            _ => return,
        }
        if let Some(a) = act {
            self.start_act(a);
        }
    }

    fn start_act(&mut self, a: Act) {
        // (the keyboard goes back first, so that what opens can have it)
        self.close_start();
        match a {
            Act::Open(key) => shell::open(&key),
            Act::File(f) => crate::sys::open_file(&f),
            Act::Copy(s) => self.clipboard.set(s),
            Act::Settings => self.show_section = Some(crate::settings_window::Section::General),
            Act::Lock => self.ask_control(control::Ask::Do(control::Do::Lock)),
            Act::Sleep => self.ask_control(control::Ask::Do(control::Do::Sleep)),
            Act::End(e) => {
                // (the system may not wait for us)
                self.island.cx.keep();
                beside(&self.tx, move || power::end(e));
            }
            Act::Close => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn at_the_side_that_is_chosen() {
        let free = Area { x: 1920, y: 28, w: 1366, h: 670 };
        let at = |side: &str, scale: f64| {
            let p = place(free, side, scale);
            (p.x, p.y, p.w, p.h)
        };
        assert_eq!(at("left", 1.0), (1920, 138, 600, 560));
        assert_eq!(at("right", 1.0), (1920 + 766, 138, 600, 560));
        assert_eq!(at("centre", 1.0), (1920 + 383, 138, 600, 560));
        assert_eq!(at("left", 1.5), (1920, 13, 900, 840), "its plate begins at the top of what is free");
    }
}
