//! What is behind windows of glass that come and go (Search, the teleprompter, Standby, the Settings): the
//! wallpaper, blurred, and the other programs' windows on it. It is looked at before one of them
//! opens, so that none has to wait for it.

use std::sync::Arc;
use std::time::Duration;

use winit::event_loop::ActiveEventLoop;

use super::App;
use crate::glass::{self, Behind};
use crate::model::Tx;
use crate::shell::Area;
use crate::ui::theme::{self, Style, Theme};

/// Liquid glass, and the pixel of the window where its corner is.
pub(super) type Pane = (Arc<glass::Sheet>, (i32, i32));

/// How often the windows behind are looked at, where something changes: while glass is open over them, and else. (Not
/// more often for the Settings: for them it is the whole screen.)
const OPEN: Duration = Duration::from_millis(if cfg!(windows) { 200 } else { 125 });
/// (as soon as one opens they are looked at anew)
const CLOSED: Duration = Duration::from_secs(if cfg!(windows) { 3 } else { 1 });

/// Whether the middle of `at` is on this screen.
fn on(screen: &Area, at: Area) -> bool {
    let (x, y) = (at.x + at.w / 2, at.y + at.h / 2);
    (screen.x..screen.x + screen.w).contains(&x) && (screen.y..screen.y + screen.h).contains(&y)
}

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
    /// The windows behind the notch, and behind the others where they are (or would be).
    front: Option<Eye>,
    /// Where Search would open.
    search: Option<Area>,
    /// What the notch has now, before it was made glass.
    notch_has: Option<Behind>,
    /// What the notch has now: for this part of the screen, in this theme.
    notch: Option<(Area, (Style, bool))>,
    /// Its next glass is being made, beside the app; and something else is there to be seen by now.
    busy: bool,
    more: bool,
    /// The notch was open when it was looked at.
    open: bool,
}

/// So much of the screen is behind the closed pill and what it tells (wide, high, in points).
const NEAR: (f32, f32) = (460.0, 110.0);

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
        if !th.style.is_clear() {
            return None;
        }
        if let Some((_, _, p)) = self.ready.as_ref().filter(|r| r.0 == at && r.1 == th.key()) {
            return Some(p.clone());
        }
        let b = self.seen(at)?;
        Some((Arc::new(glass::calm(&b, th)?), (b.part.x - at.x, b.part.y - at.y)))
    }

    /// For a window that fills the screen.
    pub(super) fn whole(&self, th: &Theme, at: Area) -> Option<Pane> {
        let b = self.eyes.iter().find(|e| on(&e.part, at)).filter(|_| th.style.is_clear())?.behind.as_ref()?.cut(at)?;
        Some((Arc::new(glass::flat(&b, th)?), (b.part.x - at.x, b.part.y - at.y)))
    }

    /// For the notch, which hangs over other windows: as clear as it can be read. With the pixel of
    /// the screen where the picture's corner is.
    fn clear(b: &Behind, th: &Theme) -> Option<crate::island::Glass> {
        if !th.style.is_clear() {
            return None;
        }
        Some((Arc::new(glass::clear(b, th)?), (b.part.x, b.part.y)))
    }

    /// What is behind this part of the screen: with the windows there, or only the wallpaper.
    fn seen(&self, at: Area) -> Option<Behind> {
        let front = self.front.as_ref().and_then(|e| e.behind.as_ref()).filter(|b| glass::holds(b.part, at));
        front.or_else(|| self.eyes.iter().find(|e| on(&e.part, at))?.behind.as_ref())?.cut(at)
    }

    fn prepare(&mut self, th: &Theme, at: Area) {
        // (what the windows show may be another thing by then)
        if self.front.is_none() && self.ready.as_ref().is_none_or(|r| r.0 != at || r.1 != th.key()) {
            self.ready = None;
            self.ready = self.pane(th, at).map(|p| (at, th.key(), p));
        }
    }
}

impl App {
    /// The theme for a window of glass with this behind it. `was`: the one it had.
    pub(super) fn theme_over(&self, b: Option<&Behind>, was: Option<(Style, bool)>) -> Theme {
        let th = theme::choose(&self.settings.style, &self.settings.theme, self.system_dark);
        glass::suits(b, th, was == Some((Style::Glass, true)))
    }

    /// Once a second, and before a window opens on the pointer's screen.
    pub(super) fn look_behind(&mut self, el: &ActiveEventLoop) {
        if !Style::of(&self.settings.style).is_clear() || glass::saving_power() {
            if !self.backdrop.eyes.is_empty() {
                self.backdrop = Backdrop::default();
                self.windows_again();
            }
            return;
        }
        if let Some(m) = self.pointers_screen(el) {
            let all: Vec<_> = crate::platform::screens::all(el).iter().map(|s| s.area).collect();
            self.backdrop.ask(m.area, &all, &self.tx);
            // (the notch has its own screen)
            if let Some(on) = self.notch_on.filter(|on| all.contains(on)) {
                self.backdrop.ask(on, &all, &self.tx);
            }
            if let Some((_, screen)) = self.settings_at() {
                self.backdrop.ask(screen, &all, &self.tx);
            }
        }
        self.notch_glass(false);
        self.backdrop.search = self.search_place(el);
        self.look_through();
        if let Some(at) = self.backdrop.search {
            let th = theme::choose(&self.settings.style, &self.settings.theme, self.system_dark);
            self.backdrop.prepare(&th, at);
        }
    }

    /// Ask for the windows that are behind ours. To be called whenever one of ours may have opened: asking for
    /// the same costs nothing.
    pub(super) fn look_through(&mut self) {
        if self.backdrop.eyes.is_empty() {
            return;
        }
        let Some((notch, _)) = self.backdrop.notch else { return };
        // (the Settings can be moved about: all of their screen is there then)
        let others = [self.search_at().or(self.backdrop.search), self.clips_at(), self.teleprompter_at(), self.settings_at().map(|(_, screen)| screen)];
        let part = others.into_iter().flatten().fold(notch, |a, b| {
            let (x, y) = (a.x.min(b.x), a.y.min(b.y));
            Area { x, y, w: (a.x + a.w).max(b.x + b.w) - x, h: (a.y + a.h).max(b.y + b.h) - y }
        });
        let was = std::mem::replace(&mut self.backdrop.open, self.island.is_open());
        if !was && self.backdrop.open {
            self.notch_glass(false);
        }
        let open = self.island.is_open() || self.search_at().is_some() || self.clips_at().is_some() || self.teleprompter_at().is_some();
        let tx = &self.tx;
        let e = self.backdrop.front.get_or_insert_with(|| Eye { part, behind: None, watch: glass::Watch::start(tx.clone()) });
        e.part = part;
        // (nothing of ours is seen over a film: it is not to cost that anything)
        if cfg!(windows) && self.island.fullscreen && !open {
            e.watch.live(None);
            e.watch.ask(Area::default());
            return;
        }
        e.watch.ask(part);
        e.watch.live(Some(if open { OPEN } else { CLOSED }));
    }

    /// What was asked for is there; `live`: with the windows on the wallpaper. The Settings make both look at the
    /// whole screen, so the part alone does not tell whose it is.
    pub(super) fn backdrop_is(&mut self, part: Area, live: bool, b: &Option<Behind>) {
        if let Some(e) = self.backdrop.front.as_mut().filter(|e| live && e.part == part && !glass::same(&e.behind, b)) {
            e.behind = b.clone();
            let th = theme::choose(&self.settings.style, &self.settings.theme, self.system_dark);
            self.search_looks(&th);
            self.clips_looks(&th);
            self.teleprompter_looks(&th);
            self.settings_looks();
            self.notch_glass(false);
        }
        let Some(e) = self.backdrop.eyes.iter_mut().find(|e| !live && e.part == part && !glass::same(&e.behind, b)) else { return };
        e.behind = b.clone();
        self.backdrop.ready = None;
        self.windows_again();
    }

    /// Give the notch what is behind it; `again`: also when it has that for this place and theme.
    fn notch_glass(&mut self, again: bool) {
        let th = theme::choose(&self.settings.style, &self.settings.theme, self.system_dark);
        let (w, h) = self.island.most();
        let Some(n) = self.notch() else { return };
        let (size, scale) = (n.window.inner_size(), n.scale);
        let px = |v: f32| (v as f64 * scale).ceil() as i32;
        let at = Area { x: n.pos.0 as i32 + size.width as i32 / 2 - px(w) / 2, y: n.pos.1 as i32, w: px(w), h: px(h) };
        let seen = self.backdrop.seen(at);
        // (over a dark window light glass would be milk)
        let th = glass::suits(seen.as_ref(), th, self.backdrop.notch.is_some_and(|n| n.1 == (Style::Glass, true)));
        self.island.wears(th);
        // (while it is closed only what is behind the pill counts: the rest of its glass is made when it opens)
        let near = px(NEAR.0).min(at.w);
        let near = Area { x: at.x + (at.w - near) / 2, y: at.y, w: near, h: px(NEAR.1).min(at.h) };
        let same = if self.island.is_open() {
            glass::same(&self.backdrop.notch_has, &seen)
        } else {
            let part = |b: &Option<Behind>| b.as_ref().and_then(|b| b.cut(near));
            glass::same(&part(&self.backdrop.notch_has), &part(&seen))
        };
        if again || self.backdrop.notch != Some((at, th.key())) || !same {
            // (only another picture: nobody waits for it)
            if let Some(b) = seen.clone().filter(|_| !again && self.backdrop.notch == Some((at, th.key())) && self.backdrop.notch_has.is_some()) {
                self.backdrop.more = self.backdrop.busy;
                if !std::mem::replace(&mut self.backdrop.busy, true) {
                    let tx = self.tx.clone();
                    let made = std::thread::Builder::new().name("glazier".into()).spawn(move || {
                        let g = Backdrop::clear(&b, &th);
                        let _ = tx.send_event(crate::model::AppEvent::Glazed(at, b, th.key(), g));
                    });
                    self.backdrop.busy = made.is_ok();
                }
                return;
            }
            self.backdrop.notch = Some((at, th.key()));
            self.island.set_glass(seen.as_ref().and_then(|b| Backdrop::clear(b, &th)));
            self.backdrop.notch_has = seen;
        }
    }

    /// The notch's next glass is there.
    pub(super) fn glazed(&mut self, at: Area, b: Behind, key: (Style, bool), g: Option<crate::island::Glass>) {
        self.backdrop.busy = false;
        // (it may have another theme or place by now)
        if self.backdrop.notch == Some((at, key)) {
            self.island.set_glass(g);
            self.backdrop.notch_has = Some(b);
        }
        if std::mem::take(&mut self.backdrop.more) {
            self.notch_glass(false);
        }
    }

    /// Draw everything of these windows again: the theme, or what is behind them, is another one.
    pub(super) fn windows_again(&mut self) {
        let th = theme::choose(&self.settings.style, &self.settings.theme, self.system_dark);
        self.search_looks(&th);
        self.clips_looks(&th);
        self.teleprompter_looks(&th);
        self.standby_looks();
        self.settings_looks();
        self.note_again();
        self.notch_glass(true);
        if self.select.is_some() {
            self.paint_select(true);
        }
    }
}
