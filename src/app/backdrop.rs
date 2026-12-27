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

#[derive(Default)]
pub(super) struct Backdrop {
    watch: Option<glass::Watch>,
    /// The screen it looks at.
    part: Area,
    behind: Option<Behind>,
    /// Made before it is needed: Search opens at once.
    ready: Option<(Area, (Style, bool), Pane)>,
}

impl Backdrop {
    /// Look at this screen. Asking for the same costs nothing.
    fn ask(&mut self, screen: Area, tx: &Tx) {
        if screen != self.part {
            (self.part, self.behind, self.ready) = (screen, None, None);
        }
        self.watch.get_or_insert_with(|| glass::Watch::start(tx.clone())).ask(screen);
    }

    /// For a window here (pixels). None: not of glass, or nobody knows what is there.
    pub(super) fn pane(&self, th: &Theme, at: Area) -> Option<Pane> {
        let b = self.behind.as_ref().filter(|_| th.style == Style::Glass)?;
        if let Some((_, _, p)) = self.ready.as_ref().filter(|r| r.0 == at && r.1 == th.key()) {
            return Some(p.clone());
        }
        let (x, y) = (at.x + at.w / 2 - b.part.x, at.y + at.h / 2 - b.part.y);
        if !(0..b.part.w).contains(&x) || !(0..b.part.h).contains(&y) {
            return None;
        }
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
            if self.backdrop.watch.is_some() {
                self.backdrop = Backdrop::default();
                self.windows_again();
            }
            return;
        }
        // (what is open keeps its own)
        if self.backdrop.watch.is_some() && (self.search_is_open() || self.standby.is_some() || self.teleprompter.is_some()) {
            return;
        }
        if let Some(m) = self.pointers_screen(el) {
            let (p, s) = (m.position(), m.size());
            self.backdrop.ask(Area { x: p.x, y: p.y, w: s.width as i32, h: s.height as i32 }, &self.tx);
        }
        if let Some(at) = self.search_place(el) {
            let th = theme::choose(&self.settings.style, &self.settings.theme, self.system_dark);
            self.backdrop.prepare(&th, at);
        }
    }

    /// What was asked for is there.
    pub(super) fn backdrop_is(&mut self, part: Area, b: &Option<Behind>) {
        if self.backdrop.watch.is_some() && self.backdrop.part == part {
            (self.backdrop.behind, self.backdrop.ready) = (b.clone(), None);
            self.windows_again();
        }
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
