//! The window with what was copied. It has the keyboard while it is open; when something was chosen, the
//! program that had it before gets it back, and then Ctrl+V.

use std::time::{Duration, Instant};

use winit::dpi::{LogicalPosition, LogicalSize};
use winit::event::{ElementState, Ime, MouseButton, MouseScrollDelta, TouchPhase, WindowEvent};
use winit::event_loop::ActiveEventLoop;
use winit::keyboard::{Key, NamedKey};
use winit::window::WindowId;

use super::{latin_with, App};
use crate::clips::{Out, View, LINE, SIZE};
use crate::i18n::t;
use crate::platform;
use crate::settings::Settings;
use crate::shell::Area;
use crate::surface::{Place, Surface};
use crate::ui::textfield::Clip;
use crate::ui::theme;

/// Someone has gone elsewhere when the keyboard has been away for so long.
const GONE: Duration = Duration::from_millis(150);
/// How often it looks whether someone clicked beside it.
const BESIDE: Duration = Duration::from_millis(70);
/// The other program needs a moment to see that it has the keyboard; and longer than that nobody waits.
const SETTLES: Duration = Duration::from_millis(60);
const WAITS: Duration = Duration::from_millis(1500);
const LOOK: Duration = Duration::from_millis(15);

#[derive(Default)]
pub(super) struct Clips {
    open: Option<Open>,
    paste: Option<Paste>,
}

struct Open {
    id: WindowId,
    view: View,
    since: Instant,
    /// It has had the keyboard; and has been without since then.
    had: bool,
    lost: Option<Instant>,
    drawn: Option<Instant>,
    /// The mouse button is down in the field.
    marks: bool,
    pointer: (f32, f32),
    at: Area,
}

/// What was chosen is in the clipboard, and is to go into this window.
struct Paste {
    to: Option<usize>,
    since: Instant,
    /// The keyboard is there since then.
    there: Option<Instant>,
}

#[derive(Debug, PartialEq)]
enum Next {
    Wait,
    Now,
    /// Too late, or someone is elsewhere by now: it only stays in the clipboard.
    Never,
}

impl Paste {
    /// `front`: the window that has the keyboard; `held`: a key that would make something else of Ctrl+V.
    fn next(&mut self, front: Option<usize>, held: bool, now: Instant) -> Next {
        let here = self.to.is_some() && front == self.to;
        if !here {
            self.there = None;
        }
        if self.to.is_none() || now >= self.since + WAITS {
            return Next::Never;
        }
        if here && now >= *self.there.get_or_insert(now) + SETTLES && !held {
            return Next::Now;
        }
        Next::Wait
    }
}

/// In the middle of what is free of the screen.
fn place(free: Area, scale: f64) -> Place {
    let px = |v: f32| (v as f64 * scale).round() as i32;
    let (w, h) = (px(SIZE.0), px(SIZE.1));
    Place { x: free.x + (free.w - w) / 2, y: free.y + ((free.h - h) / 2).max(0), w: w as u32, h: h as u32 }
}

impl App {
    pub(super) fn toggle_clips(&mut self, el: &ActiveEventLoop) {
        if self.clips.open.is_some() {
            return self.close_clips();
        }
        let Some(mon) = self.pointers_screen(el) else { return };
        let scale = mon.scale;
        self.close_dock_panels();
        self.close_search();
        self.clips.paste = None;
        let p = place(platform::work_area(mon.area), scale);
        let at = Area { x: p.x, y: p.y, w: p.w as i32, h: p.h as i32 };
        let mut view = View::new(&self.island.cx.clips, &mut self.text);
        self.look_behind(el);
        view.glass = self.backdrop.pane(&theme::choose(&self.settings.style, &self.settings.theme, self.system_dark), at);
        match Surface::overlay(el, "creative-island clipboard", Some(p)) {
            Ok(mut s) => {
                s.scale = scale;
                s.keep_place();
                let (id, now) = (s.id(), Instant::now());
                self.surfaces.insert(id, s);
                self.clips.open = Some(Open { id, view, since: now, had: false, lost: None, drawn: None, marks: false, pointer: (0.0, 0.0), at });
                if cfg!(windows) {
                    self.paint_clips(now);
                }
                if let (Some(s), Some(o)) = (self.surfaces.get_mut(&id), &mut self.clips.open) {
                    s.show(true);
                    s.click_areas(&[o.view.plate()], false);
                    s.window.set_ime_allowed(true);
                    platform::take_keyboard(&s.window);
                    o.drawn = None;
                }
                self.look_through();
            }
            Err(e) => eprintln!("creative-island: could not open the clipboard: {e}"),
        }
    }

    pub(super) fn close_clips(&mut self) {
        let Some(o) = self.clips.open.take() else { return };
        if let Some(s) = self.surfaces.remove(&o.id) {
            platform::release_keyboard(&s.window);
        }
    }

    pub(super) fn is_clips(&self, id: WindowId) -> bool {
        self.clips.open.as_ref().is_some_and(|o| o.id == id)
    }

    /// Where it is, if it is open (pixels).
    pub(super) fn clips_at(&self) -> Option<Area> {
        self.clips.open.as_ref().map(|o| o.at)
    }

    /// The theme, or what is behind it, is another one.
    pub(super) fn clips_looks(&mut self, th: &theme::Theme) {
        if let Some(o) = &mut self.clips.open {
            (o.view.glass, o.view.dirty) = (self.backdrop.pane(th, o.at), true);
        }
    }

    /// Something was copied, or is gone.
    pub(super) fn clips_changed(&mut self) {
        self.island.touch();
        if let Some(o) = &mut self.clips.open {
            o.view.look(&self.island.cx.clips, &mut self.text);
        }
    }

    /// Returns when to be called again.
    pub(super) fn run_clips(&mut self, now: Instant) -> Option<Instant> {
        if let Some(p) = &mut self.clips.paste {
            match p.next(platform::in_front(), platform::holds_modifier(), now) {
                Next::Wait => return Some(now + LOOK),
                next => {
                    self.clips.paste = None;
                    if next == Next::Never || !platform::paste() {
                        self.announce(t("clip.copied"), "", "clipboard", "");
                    }
                }
            }
        }
        let id = self.clips.open.as_ref()?.id;
        // (not while text in it is marked)
        if self.clips.open.as_ref().is_some_and(|o| !o.marks) && self.pressed_beside(|w| w == id) {
            self.close_clips();
            return None;
        }
        let still = !platform::genie::allowed();
        let o = self.clips.open.as_mut()?;
        let s = self.surfaces.get(&o.id)?;
        let wake = super::make_sure_of_keyboard(s, o.since, now);
        if platform::has_keyboard(&s.window) {
            (o.had, o.lost) = (true, None);
        } else if o.had && now >= *o.lost.get_or_insert(now) + GONE {
            self.close_clips();
            return None;
        }
        let moves = o.view.step(now, still);
        let every = o.view.field.frame_every().unwrap_or(Duration::from_secs(1));
        if moves || o.view.dirty || o.drawn.is_none_or(|t| now >= t + every) || s.is_due() {
            self.paint_clips(now);
        }
        self.moves |= moves;
        wake.into_iter().chain([now + if moves { Duration::from_millis(if cfg!(windows) { 4 } else { 16 }) } else { BESIDE }]).min()
    }

    fn paint_clips(&mut self, now: Instant) {
        let theme = theme::choose(&self.settings.style, &self.settings.theme, self.system_dark);
        let Some(o) = &mut self.clips.open else { return };
        o.drawn = Some(now);
        let Some(s) = self.surfaces.get_mut(&o.id) else { return };
        let took = s.paint(true, &mut self.text, |p, _, _| o.view.draw(p, &theme, now, &self.island.cx.clips));
        let c = o.view.field.caret();
        s.window.set_ime_cursor_area(LogicalPosition::new(c.x, c.y), LogicalSize::new(c.w, c.h));
        if let Some(took) = took {
            self.count_frame(took);
        }
    }

    pub(super) fn clips_event(&mut self, ev: WindowEvent) {
        let now = Instant::now();
        let Some(o) = &mut self.clips.open else { return };
        let Some(s) = self.surfaces.get_mut(&o.id) else { return };
        let (scale, h) = (s.scale, &self.island.cx.clips);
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
                let key = latin_with(&event, self.mods);
                // (a held one would paste more than was meant, and take away all of them)
                if event.repeat && matches!(key, Key::Named(NamedKey::Enter | NamedKey::Delete)) && (key != Key::Named(NamedKey::Delete) || o.view.deletes()) {
                    return;
                }
                out = o.view.key(&key, event.text.as_deref(), self.mods, &mut self.clipboard, &mut self.text, h);
            }
            WindowEvent::Ime(Ime::Preedit(t, _)) => {
                o.view.field.compose(&t);
                o.view.dirty = true;
            }
            WindowEvent::Ime(Ime::Commit(t)) => o.view.insert(&t, &mut self.text, h),
            WindowEvent::CursorMoved { position: p, .. } => {
                let (x, y) = points(p.x, p.y);
                o.pointer = (x, y);
                if o.marks {
                    o.view.field.drag(x, y, &mut self.text);
                    o.view.dirty = true;
                } else {
                    o.view.moved(Some((x, y)));
                }
            }
            WindowEvent::CursorLeft { .. } => o.view.moved(None),
            WindowEvent::MouseWheel { delta, .. } => o.view.wheel(match delta {
                MouseScrollDelta::LineDelta(_, y) => -y * 3.0,
                MouseScrollDelta::PixelDelta(p) => -(p.y / scale) as f32 / LINE,
            }),
            WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Left, .. } => {
                if !platform::has_keyboard(&s.window) {
                    platform::take_keyboard(&s.window);
                }
                let (x, y) = o.pointer;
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
                out = o.view.release(self.mods.shift_key(), h, &mut self.text);
            }
            WindowEvent::Touch(f) => {
                o.view.moved(Some(points(f.location.x, f.location.y)));
                match f.phase {
                    TouchPhase::Started => o.view.press(),
                    TouchPhase::Ended => {
                        out = o.view.release(false, h, &mut self.text);
                        o.view.moved(None);
                    }
                    _ => {}
                }
            }
            _ => return,
        }
        if let Some(out) = out {
            self.clips_do(out, now);
        }
    }

    fn clips_do(&mut self, what: Out, now: Instant) {
        match what {
            Out::Close => self.close_clips(),
            Out::Paste(id) | Out::Copy(id) => {
                let Some(c) = self.island.cx.clips.get(id) else { return };
                match c.picture.clone() {
                    Some(p) => self.clipboard.set_png(&p.png),
                    None => {
                        let text = c.text.clone();
                        self.clipboard.set(text);
                    }
                }
                let to = platform::gets_it_back();
                self.close_clips();
                if matches!(what, Out::Paste(_)) {
                    self.clips.paste = Some(Paste { to, since: now, there: None });
                } else {
                    self.announce(t("clip.copied"), "", "clipboard", "");
                }
            }
            Out::Keep(id, on) => {
                if !self.island.cx.clips.keep(id, on) {
                    self.announce(t("clip.not_kept"), "", "", "");
                }
                self.clips_changed();
            }
            Out::Forget(id) => {
                self.island.cx.clips.remove(id);
                self.clips_changed();
            }
            Out::Clear => {
                self.island.cx.clips.clear();
                self.clips_changed();
            }
            Out::TurnOn => {
                self.change_settings(Settings { clipboard_history: true, ..self.settings.clone() });
                self.clips_changed();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pasted_only_where_it_belongs() {
        let t0 = Instant::now();
        let at = |ms: u64| t0 + Duration::from_millis(ms);
        let new = |to| Paste { to, since: t0, there: None };
        let mut p = new(Some(7));
        assert_eq!([p.next(Some(1), false, at(0)), p.next(Some(7), false, at(20)), p.next(Some(7), false, at(50))], [Next::Wait, Next::Wait, Next::Wait], "it has just come to the front");
        assert_eq!([p.next(Some(7), true, at(90)), p.next(Some(7), false, at(100))], [Next::Wait, Next::Now], "Shift is still held");
        // it was away again meanwhile
        let mut p = new(Some(7));
        let _ = (p.next(Some(7), false, at(0)), p.next(None, false, at(30)));
        assert_eq!(p.next(Some(7), false, at(70)), Next::Wait);
        // another program is in front
        let mut p = new(Some(7));
        assert_eq!([p.next(Some(1), false, at(100)), p.next(Some(1), false, at(1500))], [Next::Wait, Next::Never]);
        assert_eq!(new(None).next(None, false, at(0)), Next::Never, "nobody had the keyboard");
    }

    #[test]
    fn in_the_middle_and_never_above_the_screen() {
        let p = place(Area { x: 1920, y: 40, w: 1600, h: 1000 }, 1.0);
        assert_eq!((p.x + p.w as i32 / 2, p.y + p.h as i32 / 2), (1920 + 800, 540));
        assert_eq!(place(Area { x: 0, y: 30, w: 800, h: 300 }, 1.0).y, 30);
    }
}
