//! A note while someone writes on it, one on the desktop or one of the Dock's: a window above the
//! others that has the keyboard, which those two never have.

use std::time::{Duration, Instant};

use tiny_skia::{BlendMode, Color, FillRule, Paint, Transform};
use winit::dpi::{LogicalPosition, LogicalSize};
use winit::event::{ElementState, Ime, MouseButton, TouchPhase, WindowEvent};
use winit::event_loop::ActiveEventLoop;
use winit::keyboard::{Key, NamedKey};
use winit::window::WindowId;

use super::widgets::{pad, plate, window_place, AROUND};
use super::{latin_with, App};
use crate::dock::modules::notes;
use crate::draw::{rounded, Painter};
use crate::i18n::t;
use crate::platform;
use crate::shell::Area;
use crate::surface::Surface;
use crate::ui::textfield::{TextField, Typed};
use crate::ui::theme::{self, Style};
use crate::ui::Rect;

/// Someone who writes has gone elsewhere when the keyboard has been away for so long.
const GONE: Duration = Duration::from_millis(150);
/// How often the field is drawn when nothing blinks.
const LOOK: Duration = Duration::from_millis(900);

/// The corners of a widget, whose place it takes.
const ROUND: f32 = 22.0;

/// Which note.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Whose {
    /// The widget with this number.
    Widget(u32),
    /// The one with this number in the Dock's module.
    Dock(u64),
}

pub(super) struct Writes {
    whose: Whose,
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

/// The sheet one writes on: one colour all over, and a quiet line round it that says someone writes there.
fn draw_sheet(p: &mut Painter, th: &theme::Theme, field: &mut TextField, r: Rect, now: Instant) {
    let one = crate::teleprompter::written_on(th);
    crate::widgets::write_on(p, &one, field, r, now);
    // (all of it as solid as the field on it, or that would show)
    if let Some(path) = rounded(r.x * p.scale, r.y * p.scale, r.w * p.scale, r.h * p.scale, ROUND * p.scale) {
        let mut paint = Paint { anti_alias: true, blend_mode: BlendMode::DestinationOver, ..Paint::default() };
        let c = one.bg_top;
        paint.set_color(Color::from_rgba(c.0, c.1, c.2, 1.0).unwrap_or(Color::BLACK));
        p.pm.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
    }
    match th.style {
        Style::Glass | Style::Gradient => theme::rim(p, th, (r.x, r.y, r.w, r.h), ROUND),
        Style::Matte => p.frame(r.x + 0.5, r.y + 0.5, r.w - 1.0, r.h - 1.0, ROUND - 0.5, 1.0, th.accents.control, 0.7),
        Style::Colour => p.frame(r.x + 0.75, r.y + 0.75, r.w - 1.5, r.h - 1.5, ROUND - 0.75, 1.5, th.blocks.map_or(th.accents.control, |b| b.control.fill), 1.0),
    }
}

impl App {
    /// Open it here (pixels, on a screen with this scale).
    pub(super) fn open_note(&mut self, el: &ActiveEventLoop, whose: Whose, text: &str, at: Area, scale: f64, now: Instant) {
        self.close_note();
        match Surface::overlay(el, "creative-island note", Some(window_place(at, scale))) {
            Ok(mut s) => {
                s.scale = scale;
                s.keep_place();
                let window = s.id();
                self.surfaces.insert(window, s);
                let mut field = TextField::new(t("widget.notes_hint"), true);
                field.set_text(text, &mut self.text);
                field.focus(true);
                self.writes = Some(Writes { whose, window, since: now, field, had: false, lost: None, pointer: (0.0, 0.0), pressed: false, drawn: None });
                if cfg!(windows) {
                    self.paint_note(now);
                }
                if let Some(s) = self.surfaces.get_mut(&window) {
                    s.show(true);
                    s.click_areas(&[plate(at, pad(AROUND, scale), scale)], false);
                    s.window.set_ime_allowed(true);
                    platform::take_keyboard(&s.window);
                }
                self.note_again();
            }
            Err(e) => eprintln!("creative-island: could not open the note: {e}"),
        }
    }

    /// Draw it again soon.
    pub(super) fn note_again(&mut self) {
        if let Some(w) = &mut self.writes {
            w.drawn = None;
        }
    }

    /// Returns when to be called again.
    pub(super) fn run_note(&mut self, now: Instant) -> Option<Instant> {
        let w = self.writes.as_mut()?;
        let s = self.surfaces.get(&w.window)?;
        let mut wake = super::make_sure_of_keyboard(s, w.since, now);
        if platform::has_keyboard(&s.window) {
            (w.had, w.lost) = (true, None);
        } else if w.had {
            let since = *w.lost.get_or_insert(now);
            if now >= since + GONE {
                self.close_note();
                return None;
            }
            wake = wake.into_iter().chain([since + GONE]).min();
        }
        let every = w.field.frame_every().unwrap_or(LOOK);
        if w.drawn.is_none_or(|t| now >= t + every) || s.is_due() {
            self.paint_note(now);
        }
        wake.into_iter().chain([now + every]).min()
    }

    fn paint_note(&mut self, now: Instant) {
        let theme = theme::choose(&self.settings.style, &self.settings.theme, self.system_dark);
        let Some(w) = &mut self.writes else { return };
        w.drawn = Some(now);
        let Some(s) = self.surfaces.get_mut(&w.window) else { return };
        s.paint(true, &mut self.text, |p, _, (wide, high)| {
            p.clear((0.0, 0.0, wide, high));
            let around = pad(AROUND, p.scale as f64) as f32 / p.scale;
            let r = Rect::new(around, around, wide - 2.0 * around, high - 2.0 * around);
            draw_sheet(p, &theme, &mut w.field, r, now);
            (0.0, 0.0, wide, high)
        });
        let c = w.field.caret();
        s.window.set_ime_cursor_area(LogicalPosition::new(c.x, c.y), LogicalSize::new(c.w, c.h));
    }

    pub(super) fn close_note(&mut self) {
        if let Some(s) = self.writes.take().and_then(|w| self.surfaces.remove(&w.window)) {
            platform::release_keyboard(&s.window);
        }
    }

    /// ... if it is a widget's.
    pub(super) fn close_widgets_note(&mut self) {
        if self.writes.as_ref().is_some_and(|w| matches!(w.whose, Whose::Widget(_))) {
            self.close_note();
        }
    }

    pub(super) fn is_note(&self, id: WindowId) -> bool {
        self.writes.as_ref().is_some_and(|w| w.window == id)
    }

    pub(super) fn note_event(&mut self, ev: WindowEvent) {
        let now = Instant::now();
        let Some(w) = &mut self.writes else { return };
        let Some(s) = self.surfaces.get(&w.window) else { return };
        let scale = s.scale;
        let points = |x: f64, y: f64| ((x / scale) as f32, (y / scale) as f32);
        match ev {
            WindowEvent::RedrawRequested => {}
            WindowEvent::ModifiersChanged(m) => self.mods = m.state(),
            WindowEvent::KeyboardInput { event, is_synthetic: false, .. } if event.state == ElementState::Pressed => {
                let key = latin_with(&event, self.mods);
                // (Enter begins a new line here, with Shift or without)
                if key == Key::Named(NamedKey::Enter) {
                    w.field.insert("\n", &mut self.text);
                } else if w.field.key(&key, event.text.as_deref(), self.mods, &mut self.clipboard, &mut self.text) == Typed::Leave {
                    return self.close_note();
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
        let text = w.field.text();
        match w.whose {
            Whose::Widget(id) => self.widgets.written(id, text, now),
            Whose::Dock(id) => notes::set(&mut self.island.cx.tools, now, id, text),
        }
    }
}

#[cfg(test)]
mod tests {
    use tiny_skia::Pixmap;

    use super::*;
    use crate::draw::TextEngine;

    /// UI_GALLERY=/some/folder cargo test note_gallery -- --ignored
    #[test]
    #[ignore]
    fn note_gallery() {
        let Some(dir) = std::env::var_os("UI_GALLERY").map(std::path::PathBuf::from) else { return };
        let mut e = TextEngine::new();
        for (look, th) in theme::all() {
            let mut all = crate::settings_window::paper(&mut e, 400, 400, th.is_dark());
            let mut field = TextField::new(t("widget.notes_hint"), true);
            field.set_text("Bread, milk\nCall the library\nWater the plants", &mut e);
            field.focus(true);
            let mut pm = Pixmap::new(400, 400).unwrap();
            draw_sheet(&mut Painter::new(pm.as_mut(), 2.0, &mut e), &th, &mut field, Rect::new(20.0, 20.0, 160.0, 160.0), Instant::now());
            all.draw_pixmap(0, 0, pm.as_ref(), &tiny_skia::PixmapPaint::default(), tiny_skia::Transform::identity(), None);
            all.save_png(dir.join(format!("note-{look}.png"))).unwrap();
        }
    }
}
