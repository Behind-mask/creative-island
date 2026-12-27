//! What is behind windows of glass that come and go (Search, the teleprompter, Standby): the
//! wallpaper, blurred. It is looked at before one of them opens, so that none has to wait for it.

use std::sync::Arc;

use tiny_skia::Pixmap;
use winit::event_loop::ActiveEventLoop;

use super::App;
use crate::glass::{self, Behind};
use crate::model::Tx;
use crate::shell::Area;
use crate::ui::theme::{self, Style, Theme};

/// A picture, and the pixel of the window where its corner is.
pub(super) type Pane = (Arc<Pixmap>, (i32, i32));

/// One screen that is looked at.
struct Eye {
    part: Area,
    behind: Option<Behind>,
    watch: glass::Watch,
}

#[derive(Default)]
pub(super) struct Backdrop {
    /// Each screen the pointer has been on: with one for all of them the wallpaper would be read
    /// anew on every change.
    eyes: Vec<Eye>,
    /// Made before it is needed: Search opens at once.
    ready: Option<(Area, (Style, bool), Pane)>,
}

impl Backdrop {
    /// Look at this screen, of those that are there. Asking for the same costs nothing.
    fn ask(&mut self, screen: Area, all: &[Area], tx: &Tx) {
        self.eyes.retain(|e| all.contains(&e.part));
        if !self.eyes.iter().any(|e| e.part == screen) {
            self.eyes.push(Eye { part: screen, behind: None, watch: glass::Watch::start(tx.clone()) });
        }
        self.eyes.iter().for_each(|e| e.watch.ask(e.part));
    }

    /// For a window here (pixels). None: not of glass, or nobody knows what is there.
    pub(super) fn pane(&self, th: &Theme, at: Area) -> Option<Pane> {
        if th.style != Style::Glass {
            return None;
        }
        if let Some((_, _, p)) = self.ready.as_ref().filter(|r| r.0 == at && r.1 == th.key()) {
            return Some(p.clone());
        }
        let (x, y) = (at.x + at.w / 2, at.y + at.h / 2);
        let on = |p: &Area| (p.x..p.x + p.w).contains(&x) && (p.y..p.y + p.h).contains(&y);
        let b = self.eyes.iter().find(|e| on(&e.part))?.behind.as_ref()?;
        let (b, (over, share)) = (b.cut(at)?, glass::tint(th));
        Some((Arc::new(glass::pane(&b, over, share)?), (b.part.x - at.x, b.part.y - at.y)))
    }

    fn prepare(&mut self, th: &Theme, at: Area) {
        if self.ready.as_ref().is_none_or(|r| r.0 != at || r.1 != th.key()) {
            self.ready = None;
            self.ready = self.pane(th, at).map(|p| (at, th.key(), p));
        }
    }
}

impl App {
    /// Once a second, and before a window opens on the pointer's screen.
    pub(super) fn look_behind(&mut self, el: &ActiveEventLoop) {
        if Style::of(&self.settings.style) != Style::Glass || glass::saving_power() {
            if !self.backdrop.eyes.is_empty() {
                self.backdrop = Backdrop::default();
                self.windows_again();
            }
            return;
        }
        let area = |m: &winit::monitor::MonitorHandle| {
            let (p, s) = (m.position(), m.size());
            Area { x: p.x, y: p.y, w: s.width as i32, h: s.height as i32 }
        };
        if let Some(m) = self.pointers_screen(el) {
            let all: Vec<_> = el.available_monitors().map(|m| area(&m)).collect();
            self.backdrop.ask(area(&m), &all, &self.tx);
        }
        if let Some(at) = self.search_place(el) {
            let th = theme::choose(&self.settings.style, &self.settings.theme, self.system_dark);
            self.backdrop.prepare(&th, at);
        }
    }

    /// What was asked for is there.
    pub(super) fn backdrop_is(&mut self, part: Area, b: &Option<Behind>) {
        let Some(e) = self.backdrop.eyes.iter_mut().find(|e| e.part == part && !glass::same(&e.behind, b)) else { return };
        e.behind = b.clone();
        self.backdrop.ready = None;
        self.windows_again();
    }

    /// Draw everything of these windows again: the theme, or what is behind them, is another one.
    pub(super) fn windows_again(&mut self) {
        let th = theme::choose(&self.settings.style, &self.settings.theme, self.system_dark);
        self.search_looks(&th);
        self.teleprompter_looks(&th);
        self.standby_looks();
        self.note_again();
        if self.select.is_some() {
            self.paint_select(true);
        }
    }
}
