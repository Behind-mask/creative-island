//! The window of Standby, over the whole screen the pointer is on.

use std::time::{Duration, Instant};

use winit::event::{ElementState, TouchPhase, WindowEvent};
use winit::event_loop::ActiveEventLoop;
use winit::keyboard::{Key, NamedKey};
use winit::window::WindowId;

use super::{make_sure_of_keyboard, App};
use crate::platform;
use crate::standby::{self, Next, Style};
use crate::surface::{Place, Surface};
use crate::shell::Area;
use crate::ui::theme::{self, Theme};
use crate::ui::Rect;

/// What opened it may still move the pointer or let go of a key.
const GRACE: Duration = Duration::from_millis(600);
/// So far (pixels, in a point each) the pointer has to go: a table shakes.
const FAR: f64 = 12.0;
/// Between two pictures of something that moves.
const FRAME: Duration = Duration::from_millis(33);

pub struct Standby {
    id: WindowId,
    /// The screen it is on (pixels), and what is behind it when it is of glass.
    at: Area,
    behind: Option<super::backdrop::Pane>,
    since: Instant,
    from: Option<(f64, f64)>,
    /// It had the keyboard: when that goes elsewhere, something else is wanted.
    had: bool,
    looks: String,
    drawn: Option<Instant>,
    moved: bool,
}

/// Sound and the like are not meant for this.
fn is_media(k: &Key) -> bool {
    use NamedKey::*;
    matches!(k, Key::Named(AudioVolumeUp | AudioVolumeDown | AudioVolumeMute | MediaPlayPause | MediaPlay | MediaPause | MediaStop
        | MediaTrackNext | MediaTrackPrevious | BrightnessUp | BrightnessDown))
}

impl App {
    /// Open it, or close it.
    pub(super) fn toggle_standby(&mut self, el: &ActiveEventLoop) {
        if self.standby.is_some() {
            return self.close_standby();
        }
        self.island.close();
        let pointer = platform::cursor_position(self.scale());
        let on = |m: &winit::monitor::MonitorHandle| {
            let (p, s) = (m.position(), m.size());
            pointer.is_some_and(|(x, y)| (p.x..p.x + s.width as i32).contains(&(x as i32)) && (p.y..p.y + s.height as i32).contains(&(y as i32)))
        };
        let Some(mon) = el.available_monitors().find(on).or_else(|| el.primary_monitor()) else { return };
        let (p, s) = (mon.position(), mon.size());
        let at = Place { x: p.x, y: p.y, w: s.width, h: s.height };
        let mut s = match Surface::overlay(el, "creative-island standby", Some(at)) {
            Ok(s) => s,
            Err(e) => return eprintln!("creative-island: could not open Standby: {e}"),
        };
        s.scale = mon.scale_factor();
        s.keep_place();
        let id = s.id();
        self.surfaces.insert(id, s);
        self.look_behind(el);
        self.standby = Some(Standby { id, at: Area { x: at.x, y: at.y, w: at.w as i32, h: at.h as i32 }, behind: None, since: Instant::now(), from: None, had: false, looks: String::new(), drawn: None, moved: false });
        self.island.fullscreen = true;
        self.island.touch();
        self.standby_looks();
        if let Some(s) = self.surfaces.get_mut(&id) {
            s.show(true);
            s.click_areas(&[Rect::new(0.0, 0.0, at.w as f32 / s.scale as f32, at.h as f32 / s.scale as f32)], false);
            s.window.set_cursor_visible(false);
            platform::take_keyboard(&s.window);
        }
        self.paint_standby();
    }

    pub(super) fn close_standby(&mut self) {
        let Some(b) = self.standby.take() else { return };
        if let Some(s) = self.surfaces.remove(&b.id) {
            platform::release_keyboard(&s.window);
        }
        self.island.fullscreen = false; // (looked at again within a second)
        self.island.touch();
        self.text.forget();
    }

    /// The theme, or what is behind it, is another one.
    pub(super) fn standby_looks(&mut self) {
        let Some(b) = &mut self.standby else { return };
        let th = Theme { share: standby::SHARE, ..Theme::of(theme::Style::of(&self.settings.style), true) };
        b.behind = self.backdrop.pane(&th, b.at);
        self.paint_standby();
    }

    fn paint_standby(&mut self) {
        let Some(b) = &self.standby else { return };
        let (id, look) = (b.id, theme::Style::of(&self.settings.style));
        let (cx, style) = (&self.island.cx, Style::from_key(&self.settings.standby_lyrics));
        let Some(s) = self.surfaces.get_mut(&id) else { return };
        s.paint(true, &mut self.text, |p, _, size| {
            standby::draw(p, look, b.behind.as_ref().map(|b| &*b.0), cx, style, size);
            (0.0, 0.0, size.0, size.1)
        });
    }

    /// Draw it again when something else is to be seen. Returns when to look again.
    pub(super) fn run_standby(&mut self, now: Instant) -> Option<Instant> {
        let b = self.standby.as_mut()?;
        let s = self.surfaces.get(&b.id)?;
        let opens = make_sure_of_keyboard(s, b.since, now);
        if platform::has_keyboard(&s.window) {
            b.had = true;
        } else if b.had && now >= b.since + GRACE {
            self.close_standby();
            return None;
        }
        let due = s.is_due();
        // (nobody has opened a page that would ask for these)
        let cx = &mut self.island.cx;
        cx.lyrics_ask = cx.lyrics_ask.take().or_else(|| cx.lyrics.due(cx.media.as_ref()));
        if let Some(home) = cx.places.home().cloned() {
            cx.ask_weather(home);
        }
        cx.ask_prayer();
        let style = Style::from_key(&self.settings.standby_lyrics);
        let (looks, next) = (standby::looks(cx, style), standby::next(cx, style));
        let moves = next == Next::Now;
        // (once more after a movement: its end)
        if due || looks != b.looks || moves || b.moved {
            if let Some(t) = b.drawn.map(|t| t + FRAME).filter(|t| now < *t && !due) {
                return Some(t);
            }
            (b.looks, b.drawn, b.moved) = (looks, Some(now), moves);
            self.paint_standby();
        }
        let wake = now + match next {
            Next::Now => FRAME,
            Next::In(d) => d,
        };
        Some(opens.map_or(wake, |t| t.min(wake)))
    }

    pub(super) fn standby_is(&self, id: WindowId) -> bool {
        self.standby.as_ref().is_some_and(|b| b.id == id)
    }

    pub(super) fn standby_event(&mut self, ev: WindowEvent) {
        let Some(b) = &mut self.standby else { return };
        let Some(s) = self.surfaces.get(&b.id) else { return };
        let over = Instant::now() >= b.since + GRACE;
        let leaves = match ev {
            WindowEvent::RedrawRequested => return self.paint_standby(),
            WindowEvent::ScaleFactorChanged { .. } | WindowEvent::Resized(_) => {
                s.keep_place();
                return self.paint_standby();
            }
            WindowEvent::CloseRequested => true,
            WindowEvent::KeyboardInput { event, is_synthetic: false, .. } => {
                event.state == ElementState::Pressed && !event.repeat && !is_media(&event.logical_key)
            }
            // (once it is let go: else that would reach the window below)
            WindowEvent::MouseInput { state: ElementState::Released, .. } | WindowEvent::MouseWheel { .. } => over,
            WindowEvent::Touch(t) => over && t.phase == TouchPhase::Ended,
            WindowEvent::CursorMoved { position: p, .. } => {
                let from = *b.from.get_or_insert((p.x, p.y));
                if !over {
                    b.from = Some((p.x, p.y));
                }
                over && (p.x - from.0).hypot(p.y - from.1) > FAR * s.scale
            }
            _ => false,
        };
        if leaves {
            self.close_standby();
        }
    }
}
