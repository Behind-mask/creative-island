//! The pages of the opened notch. A page draws itself with the shared controls (`ui`) and
//! says what they do; the shell (`island`) does the rest: size, header, dots, arrows.
//!
//! A new page is one file here and one line in `all`.

mod calendar;
mod focus;
mod music;
mod typing;

#[cfg(test)]
pub use typing::Typing;

use std::time::{Duration, Instant};

use crate::draw::{Align, Icon, Rgb};
use crate::i18n::t;
use crate::model::{MediaCmd, MediaInfo, Meeting};
use crate::ui::textfield::TextField;
use crate::ui::{Rect, Ui};

pub const PAGE: (f32, f32) = (690.0, 247.0);
const MEETING_AHEAD: f64 = 12.0 * 3600.0; // meetings this far ahead are shown

/// Every page there is going to be, in their usual order.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PageId {
    Home,
    Music,
    Focus,
    Water,
    Shelf,
    Tasks,
    Calendar,
    Prayer,
    Finance,
    Control,
    Reminder,
    Weather,
}

impl PageId {
    pub const ALL: [PageId; 12] = [
        PageId::Home, PageId::Music, PageId::Focus, PageId::Water, PageId::Shelf, PageId::Tasks,
        PageId::Calendar, PageId::Prayer, PageId::Finance, PageId::Control, PageId::Reminder, PageId::Weather,
    ];

    /// Its name in the settings file.
    pub fn key(self) -> &'static str {
        match self {
            PageId::Home => "home",
            PageId::Music => "music",
            PageId::Focus => "focus",
            PageId::Water => "water",
            PageId::Shelf => "shelf",
            PageId::Tasks => "tasks",
            PageId::Calendar => "calendar",
            PageId::Prayer => "prayer",
            PageId::Finance => "finance",
            PageId::Control => "control",
            PageId::Reminder => "reminder",
            PageId::Weather => "weather",
        }
    }

    pub fn from_key(key: &str) -> Option<PageId> {
        PageId::ALL.into_iter().find(|p| p.key() == key)
    }

    pub fn title(self) -> &'static str {
        t(match self {
            PageId::Home => "page.home",
            PageId::Music => "page.music",
            PageId::Focus => "page.focus",
            PageId::Water => "page.water",
            PageId::Shelf => "page.shelf",
            PageId::Tasks => "page.tasks",
            PageId::Calendar => "page.calendar",
            PageId::Prayer => "page.prayer",
            PageId::Finance => "page.finance",
            PageId::Control => "page.control",
            PageId::Reminder => "page.reminder",
            PageId::Weather => "page.weather",
        })
    }
}

/// What a control in the opened notch does.
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    // the shell's own
    GoTo(PageId),
    Turn(i32),
    Unpin,
    // the pages'
    Media(MediaCmd),
    Join(String),
    StartTimer(f64),
    CancelTimer,
    DismissDone,
}

/// What a click asks of the app.
#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    Media(MediaCmd),
    OpenUrl(String),
}

/// The countdown started from the notch, the tray or the command line.
#[derive(Default)]
pub struct Timer {
    pub end: Option<Instant>,
    pub length: f64,
    /// When it rang, until that is dismissed.
    pub done: Option<Instant>,
}

impl Timer {
    pub fn start(&mut self, now: Instant, seconds: f64) {
        self.length = seconds.max(1.0);
        self.end = Some(now + Duration::from_secs_f64(self.length));
        self.done = None;
    }

    pub fn cancel(&mut self) {
        self.end = None;
        self.done = None;
    }

    /// Seconds left while it runs.
    pub fn left(&self, now: Instant) -> Option<f64> {
        self.end.map(|e| e.saturating_duration_since(now).as_secs_f64())
    }
}

/// What the pages show: shared, so that two pages never disagree.
pub struct Cx {
    pub now: Instant,
    /// Unix seconds.
    pub time: f64,
    pub media: Option<MediaInfo>,
    pub meetings: Vec<Meeting>,
    pub timer: Timer,
    /// Charge from 0 to 1 and whether it is charging; None without a battery.
    pub battery: Option<(f32, bool)>,
}

impl Cx {
    pub fn playing(&self) -> bool {
        self.media.as_ref().is_some_and(|m| m.playing)
    }

    /// Meetings that are on now or come soon, the first one first.
    pub fn upcoming(&self) -> impl Iterator<Item = &Meeting> {
        self.meetings.iter().filter(|e| e.end > self.time && e.start - self.time < MEETING_AHEAD)
    }
}

pub trait Page {
    fn id(&self) -> PageId;

    fn size(&self, _cx: &Cx) -> (f32, f32) {
        PAGE
    }

    /// Draw inside `area`: what header, dots and arrows leave free.
    fn draw(&mut self, ui: &mut Ui<Action>, cx: &Cx, area: Rect);

    fn act(&mut self, a: Action, cx: &mut Cx) -> Option<Outcome>;

    /// Fields to type in. The one that is `focused` gets the keyboard.
    fn fields(&mut self) -> Vec<&mut TextField> {
        Vec::new()
    }

    /// Enter was pressed in the focused field.
    fn submitted(&mut self, _cx: &mut Cx) -> Option<Outcome> {
        None
    }

    /// What changes in the frames it draws on its own, when that is only a part of `area`.
    fn moving_part(&self, _cx: &Cx, _area: Rect) -> Option<Rect> {
        None
    }

    /// How often it needs drawing on its own. None: nothing moves.
    fn frame_every(&self, _cx: &Cx) -> Option<Duration> {
        None
    }
}

/// The pages that exist.
pub fn all() -> Vec<Box<dyn Page>> {
    let mut all: Vec<Box<dyn Page>> = vec![Box::new(music::Music), Box::new(focus::Focus), Box::new(calendar::Calendar)];
    if std::env::var_os("CREATIVE_ISLAND_TRY_TYPING").is_some() {
        all.push(Box::new(typing::Typing::new()));
    }
    all
}

/// The pages to show: `order` first, then the ones it does not name, without `hidden`.
/// Names of pages that don't exist (yet) are passed over. One page always stays.
pub fn arrange(have: &[PageId], order: &[String], hidden: &[String]) -> Vec<PageId> {
    let mut out: Vec<PageId> = Vec::new();
    let listed = order.iter().filter_map(|k| PageId::from_key(k));
    for p in listed.chain(PageId::ALL) {
        if have.contains(&p) && !out.contains(&p) {
            out.push(p);
        }
    }
    let shown: Vec<PageId> = out.iter().copied().filter(|p| !hidden.iter().any(|h| h == p.key())).collect();
    if shown.is_empty() {
        let keep = out.iter().copied().find(|p| *p == PageId::Home).or(out.first().copied());
        return keep.into_iter().collect();
    }
    shown
}

/// A page with nothing to show: a picture and a line or two in the middle.
fn empty(ui: &mut Ui<Action>, area: Rect, icon: Icon, rgb: Rgb, title: &str, text: &str) {
    let (cx, cy) = (area.x + area.w / 2.0, area.y + area.h / 2.0);
    let (fg, dim) = (ui.theme.text, ui.theme.dim);
    ui.p.icon(icon, cx - 16.0, cy - 50.0, 32.0, rgb, ui.a);
    ui.label(title, cx, cy + 6.0, 12.0, true, fg, Some(area.w), Align::Center);
    ui.label(text, cx, cy + 28.0, 9.5, false, dim, Some(area.w), Align::Center);
}

fn local(t: f64) -> Option<chrono::DateTime<chrono::Local>> {
    use chrono::TimeZone;
    chrono::Local.timestamp_opt(t.floor() as i64, 0).earliest()
}

/// The time of day of a Unix time, here: "14:05".
pub fn clock_time(t: f64) -> String {
    local(t).map(|d| d.format("%H:%M").to_string()).unwrap_or_default()
}

/// The day of a Unix time, here: "Tue 22 Dec 2026".
pub fn day(t: f64) -> String {
    local(t).map(|d| crate::i18n::date(&d)).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn order_and_hiding() {
        use PageId::*;
        let have = [Music, Focus, Calendar];
        let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        assert_eq!(arrange(&have, &[], &[]), [Music, Focus, Calendar]);
        assert_eq!(arrange(&have, &s(&["calendar", "weather", "nonsense", "calendar"]), &[]), [Calendar, Music, Focus]);
        assert_eq!(arrange(&have, &[], &s(&["music", "water"])), [Focus, Calendar]);
        assert_eq!(arrange(&have, &s(&["focus"]), &s(&["music", "focus", "calendar"])), [Focus], "one always stays");
        assert_eq!(arrange(&[Music, Home], &s(&["music"]), &s(&["music", "home"])), [Home]);
        for p in PageId::ALL {
            assert_eq!(PageId::from_key(p.key()), Some(p));
        }
    }
}
