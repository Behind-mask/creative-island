//! The pill itself: what it shows, how it grows and shrinks, and what a click on it does.
//! It knows nothing about windows or operating systems: the app feeds it what is going on
//! and where the pointer is, calls `step` for each frame and `draw` to paint it.
//!
//! At rest it shows a clock, and the rest of `idle` (or nothing at all, a setting). It grows when
//! something is going on:
//!   - music or a video playing: the cover on the left, moving bars on the right
//!   - a timer you started (counts down; chimes when it is done), or the Pomodoro cycle
//!   - a meeting from your calendar starting within 10 minutes: a bar that is full when it begins
//!     (then Join, when it has a link)
//!   - the volume or the brightness changing (a level bar in the pill)
//!   - the charger going in or out, and the battery running low
//!   - what other programs tell (`notify`)
//! Rest the pointer on the pill (or tap it) and it opens, flush with the top of the screen:
//! one page at a time (`pages`), changed with the arrows, the dots or the wheel.

use std::collections::VecDeque;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use tiny_skia::Pixmap;
use winit::keyboard::{Key, ModifiersState, NamedKey};

use crate::battery::{Alert, Reading};
use crate::draw::{hex_rgb, Back, mmss, pt, Align, Icon, NotchLook, NotchPart, Through, Painter, Rgb, TextEngine, BLACK, BLUE, WHITE};
use crate::i18n::{duration, t, tf};
use crate::idle::{Face, Glance, Idle, Times};
use crate::model::{MediaInfo, Meeting};
use crate::focus::{self, phase_word};
use crate::pages::{self, clock_time, day, Action, Cx, Outcome, Page, PageId, SPINNER};
use crate::remind::{self, Bell};
use crate::rhythm::{self, Rhythm};
use crate::timer::{Phase, Plan};
use crate::ui::access::{self, Field, Is, Said, Scene, Stop, What, Wish};
use crate::ui::textfield::{Clip, TextField, Typed};
use crate::ui::theme::{Style, Theme};
use crate::ui::{away, blend, hit_at, Hit, Rect, Ui};

const IDLE: (f32, f32) = (126.0, 24.0); // at rest
const SLIM: (f32, f32) = (72.0, 8.0); // at rest for long
const COMPACT: (f32, f32) = (232.0, 26.0); // something live
/// Room for the sign of the camera or the microphone at the pill's end.
const SIGN: f32 = 17.0;
const SINGS: (f32, f32) = (330.0, 40.0); // ... with the words of the song
const SONG_LINE: f32 = 15.0;
const TURNS: Duration = Duration::from_millis(320); // the next words come
const EVENT_W: f32 = 440.0; // the widest message
const BELL_W: f32 = 460.0; // ... with buttons
const RESULT_W: f32 = 620.0; // ... with our own title beside wide ones
const BELL: Duration = Duration::from_secs(30);
const BELL_LEFT: Duration = Duration::from_secs(3); // after the pointer was on it
const NOTE: Duration = Duration::from_secs(6);
const RESULT: Duration = Duration::from_secs(12);
const NOTE_WAITS: Duration = Duration::from_secs(600); // for a page to close; later it is no news any more
const NOTES: usize = 5; // so many wait
const NOTE_LINE: f32 = 15.0; // a second line of text
const ASK_W: f32 = 420.0; // what an agent asks leave for,
const ASK_HEAD: f32 = 52.0; // ... from the top to the box with it,
const ASK_LINE: f32 = 15.0;
const ASK_LINES: usize = 5; // ... of which there are so many at most
const TOLD: Duration = Duration::from_secs(10); // an agent is done
const LOW: f32 = 50.0; // what is no higher is a pill, not a page
const CLOSED_WIN: (f32, f32) = (480.0, 60.0); // the window while closed, without the gap above
const RADIUS: f32 = 40.0; // of the opened notch
const SIDE: f32 = 44.0; // left and right of a page: the arrows
const HEADER: f32 = 44.0;
const FOOTER: f32 = 26.0; // the dots
const LOW_END: f32 = 20.0; // ... without them
const DOTS: f32 = 14.0; // their middle, from the lower edge
const HUD: Duration = Duration::from_millis(1600);
const BATTERY: Duration = Duration::from_millis(3000);
const BATTERY_LOW: Duration = Duration::from_secs(8);
const EVENT: Duration = Duration::from_millis(3400);
const HOVER_OPEN: Duration = Duration::from_millis(220);
const LEAVE_CLOSE: Duration = Duration::from_millis(450);
const SAME_SPOT: f32 = 12.0; // a hand at rest moves the pointer less than this
/// On Linux they only bounce by themselves; on Windows they follow the sound, in step with the screen.
const BARS: Duration = Duration::from_millis(if cfg!(windows) { 16 } else { 33 });
/// While the pill moves.
const FRAME: Duration = Duration::from_millis(16);
const BARS_END: f32 = 26.0; // from the pill's right end to their left one
const TASK_TICK: Duration = Duration::from_secs(10);
const PING: Duration = Duration::from_secs(8); // so long the task that runs is seen now and then
const LINES: f32 = 48.0; // a list moves this far with one turn of the wheel
const ROLL_REST: Duration = Duration::from_millis(500); // at its end the wheel stops this long
const PULL: f32 = 6.0; // a finger that goes this far up or down moves a list
const DRAG: f32 = 8.0; // a file moved this far is dragged out
const SWIPE: f32 = 40.0; // a finger that goes this far turns the page
const DONE_SHOWN: Duration = Duration::from_secs(60);
const MEETING_SOON: f64 = 10.0 * 60.0;
const MEETING_TICK: Duration = Duration::from_secs(2); // its bar grows by less than a pixel
const WHEEL_REST: Duration = Duration::from_millis(250); // one page per turn of the wheel

pub fn unix_now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0)
}

/// The words of the song in the closed pill.
struct Sung {
    text: String,
    since: Instant,
    before: Option<String>, // they go as these come
}

/// Words of a song in the middle of `r`, `down` from there: in one line or two, a little smaller
/// when there are many.
fn song_line(p: &mut Painter, text: &str, r: Rect, down: f32, rgb: Rgb, a: f32) {
    let sizes = [10.0, 9.0, 8.0];
    let size = sizes.into_iter().find(|s| p.wrapped_bold(text, r.w, 3, *s).len() < 3).unwrap_or(8.0);
    let lines = p.wrapped_bold(text, r.w, 2, size);
    let step = SONG_LINE * size / 10.0;
    let back = crate::standby::rtl(text);
    let (x, align) = if back { (r.x + r.w, Align::Right) } else { (r.x, Align::Left) };
    let top = r.y + (r.h - step * lines.len() as f32) / 2.0 + down;
    for (i, line) in lines.iter().enumerate() {
        p.text(line, x, top + step * i as f32 - 0.05 * size, size, true, rgb, a, Some(r.w), align);
    }
}

/// A finger on the notch.
struct Finger {
    id: u64,
    at: (f32, f32), // where it came down
    last: (f32, f32),
    opens: bool,   // it came down on the closed pill
    scrolls: bool, // it moves a list
}

/// The page changed under the pointer. Pages differ in size, so the pointer may be beside the new
/// one without having moved: where the old page was still counts as on it.
struct Stay {
    size: (f32, f32), // of the old page
    at: (f32, f32),   // the pointer then
    by: Option<i32>,  // it pressed an arrow: pressing again there turns again
}

impl Stay {
    fn same_spot(&self, x: f32, y: f32) -> bool {
        (x - self.at.0).hypot(y - self.at.1) <= SAME_SPOT
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Mode {
    Idle,
    Glance,
    Live,
    Hud,
    Event,
    Open,
}

/// The control the keyboard is on.
#[derive(Clone, Copy)]
struct Spot {
    stop: Stop,
    page: PageId,
}

/// Whether a level is good or bad news.
#[derive(Clone, Copy, PartialEq)]
enum Tone {
    Plain,
    Good,
    Bad,
}

struct Hud {
    icon: Icon,
    tone: Tone,
    label: String, // before the bar; may be empty
    level: Option<f64>, // None: only the words
    until: Instant,
}

#[derive(Clone)]
struct Announcement {
    icon: Icon,
    colour: Rgb,
    title: String,
    body: String,
    width: f32,
    until: Instant,
    /// A reminder's: what they say, how wide they are and what they do.
    buttons: Vec<(&'static str, f32, Action)>,
    /// From another program.
    note: Option<NoteLook>,
    /// From an agent that writes code.
    agent: Option<AgentLook>,
}

#[derive(Clone)]
enum AgentLook {
    Asks { id: u64, place: String, lines: Vec<(crate::agents::Kind, String)>, runs: bool, readable: bool, always: bool },
    /// It is done, or has a question that is answered there: where, what is said about it (what is most important first),
    /// and how long it took.
    Tells { place: String, first: String, then: String, time: String },
}

#[derive(Clone)]
struct NoteLook {
    /// Another program told it; otherwise it came of something one has just done here.
    told: bool,
    app: String,
    art: Option<std::sync::Arc<Pixmap>>,
    /// The text, as it fits.
    lines: Vec<String>,
    /// What its picture is of: it can be dragged out.
    file: Option<std::path::PathBuf>,
    /// Who told it, as `apps::open_id` knows it.
    from: String,
}

impl Announcement {
    /// The question it is about.
    fn asks(&self) -> Option<u64> {
        if let Some(AgentLook::Asks { id, .. }) = self.agent { Some(id) } else { None }
    }

    fn height(&self) -> f32 {
        if let Some(AgentLook::Asks { lines, .. }) = &self.agent {
            return ASK_HEAD + lines.len() as f32 * ASK_LINE + 14.0 + 10.0 + pages::agents::BUTTON + 14.0;
        }
        44.0 + if self.note.as_ref().is_some_and(|n| n.lines.len() > 1) { NOTE_LINE } else { 0.0 }
    }
}

/// What the app should do after a step.
pub struct Step {
    /// The window should be on screen.
    pub visible: bool,
    /// Paint a new frame now.
    pub redraw: bool,
    /// Call `step` again by then at the latest.
    pub wake: Instant,
    /// The timer has just rung.
    pub chime: bool,
    /// Announce this (title, text, colour): the next step of the Pomodoro cycle has begun.
    pub notice: Option<(String, String, &'static str)>,
    /// Reminders to show, with `Island::ring`.
    pub bells: Vec<Bell>,
    /// The pill has just opened: a good moment to ask the player where it is.
    pub opened: bool,
    /// It has just closed.
    pub closed: bool,
    /// Still growing, shrinking or fading.
    pub moving: bool,
}

pub struct Island {
    cur: [f32; 4], // drawn width, height, corner radius, gap above
    target: [f32; 4],
    alpha: f32,
    target_alpha: f32,
    mode: Option<Mode>,
    content: Option<Mode>, // what the pill shows (kept while it shrinks away)
    last: Instant,
    next_frame: Instant,
    dirty: bool,
    hud: Option<Hud>,
    event: Option<Announcement>,
    /// The seconds its clock shows, while there is one.
    agent_second: Option<u64>,
    sung: Option<Sung>,
    /// Who was told to use the microphone or the camera.
    uses: crate::sensors::News,
    /// What agents ask leave for, until it has an answer.
    asked: Vec<Announcement>,
    waiting: VecDeque<Announcement>, // reminders, one after the other
    notes: VecDeque<Announcement>, // from other programs; `until` is when they came
    low: f32, // the height up to which it counts as a pill: more while a long note is there
    expanded: bool,
    was_open: bool, // at the last step
    inside: bool,
    hover_since: Option<Instant>,
    leave_since: Option<Instant>,
    stay: Option<Stay>,
    finger: Option<Finger>,
    hits: Vec<Hit<Action>>,
    fields: Vec<Field>,
    /// So many of the `hits` are the header's.
    head: usize,
    /// It was opened by a shortcut: it has the keyboard, also when nobody types.
    keys: bool,
    /// Where that is on the page, and on a message with buttons.
    at: Option<Spot>,
    at_event: Option<Spot>,
    /// A screen reader wants to know what is on it, and these texts are new to it.
    pub listened: bool,
    said: Option<Vec<Said>>,
    gripped: bool, // the page wants to know where the pointer goes
    grab: Option<(std::path::PathBuf, (f32, f32))>, // a file that may be dragged out, and where it was taken
    dragged: bool, // it was: letting go is no click
    before: PageId, // the page to go back to from Ask
    reach: f32, // how much higher than the pill the opened notch is
    held: Option<Hit<Action>>, // a slider that follows the pointer
    selecting: bool,           // the pointer selects text in a field
    pinned: bool,              // stays open whatever the pointer does
    summoned: bool,            // opened by a shortcut: stays until the pointer has been here
    pointer: Option<(f32, f32)>,
    bars_phase: f32,
    beat: crate::audio_meter::Bars,
    /// How loud the computer is; None: nobody knows.
    pub loud: Option<f32>,
    /// How fast the size changes, a second; and whether something moved with the last step.
    speed: [f32; 4],
    moving: bool,
    /// The page as it is going to be, while the notch grows around it: drawing it again and again
    /// takes too long for that.
    still: Option<Still>,
    /// The blurred wallpaper with the theme's colour over it, and the pixel of the screen where its
    /// corner is. None: not of glass, or nobody knows what is there.
    glass: Option<Glass>,
    dye: Dye,
    /// The pixel of the screen where the window's corner is.
    corner: (i32, i32),
    /// How dark its shadow is: more over what is full of things, less over a plain light one.
    shade: f32,
    /// The light in the glass that follows the pointer (page's measures), how strong it is, and when it goes on.
    spot: (f32, f32, f32),
    spot_next: Instant,
    /// What was pressed last (page's measures), how far it gives way, and how fast.
    push: Option<(Rect, f32, f32)>,
    /// How much each page of the row is the current one, and how fast that changes.
    tabs: Vec<(PageId, f32, f32)>,
    /// It opens: the page comes into sight as the notch grows.
    opening: bool,
    /// Keep the next picture that is painted over: it goes while something else comes.
    keep_old: bool,
    old: Option<Old>,
    /// Something on the page is different since it was made.
    changed: bool,
    minute: i64, // the one on the header's clock
    pages: Vec<Box<dyn Page>>,
    shown: Vec<PageId>, // in order
    page: PageId,
    slide: f32, // a page coming in: from 1 (right) or -1 (left) to 0
    wheel: f32,
    wheel_rest: Option<Instant>,
    rolled: Option<Instant>, // the wheel last moved a list
    theme: Theme,
    pub cx: Cx,
    idle: Idle,
    was_done: bool, // the timer had rung, at the last step
    /// At rest it shows a clock; otherwise nothing.
    pub clock: bool,
    /// Show a glance now and then over a full-screen program.
    pub glances: bool,
    /// The add-on's task that runs, while the notch is closed.
    pub task_shown: crate::addon::Shown,
    /// It is seen just now, until then.
    ping: Option<Instant>,
    /// Which task that is, and when it was last seen.
    pinged: Option<(String, Option<Instant>)>,
    pub fullscreen: bool,
    #[cfg(test)]
    epoch: Option<(Instant, f64)>, // the time of day follows the test's clock
    /// Open by resting the pointer on it, not only by a click.
    pub open_on_hover: bool,
    /// When the screen shows its pictures, if that is known.
    pub rhythm: Option<Rhythm>,
    /// Open on the page used last, not on the one that fits what is going on.
    pub open_last_page: bool,
    pub arrows: Arrows,
    /// ... and a dot for each.
    pub dots: bool,
    pub top: f32, // gap between the screen's top edge and the pill
    /// The window (points): the pill is in the middle of it.
    pub win: (f32, f32),
    /// The widest the opened notch may be on this screen.
    pub max_w: f32,
    /// ... and the most it can be high.
    pub max_h: f32,
    /// The window keeps the size of the opened notch all the time.
    pub fixed_window: bool,
    drawn: Option<(f32, f32, f32, f32)>, // the area painted last time
    painted: (f32, f32, f32, f32, f32), // the pill there
    only_moving: bool,
    /// The open page gets another size, and is to be seen meanwhile (`Page::flows`).
    flows: bool, // the frame to draw now is only due to what moves by itself on a page
    parts: Vec<Pixmap>, // where that is painted
    beneath: Vec<Beneath>, // what is behind the parts of a page that is `apart`
    in_part: bool,      // only a part is painted now
    under: Vec<Under>,  // the turning rings, with what is behind them
    born: Instant,
}

pub type Glass = (std::sync::Arc<crate::glass::Sheet>, (i32, i32));

/// The notch's glass takes on the colours of a cover, or lets them go, in so many seconds.
const DYES: f32 = 0.24;
/// A song's cover may come a little after its name: so long the last one's colours stay.
const COVER_COMES: Duration = Duration::from_millis(700);

/// A cover whose colours are in the glass.
struct Cover {
    art: std::sync::Arc<Pixmap>,
    /// The size of the notch they are spread over (points).
    size: (f32, f32),
    colours: Option<((Style, bool), crate::glass::cover::Colours)>,
    /// The glass with them in it: made of this one, for this part of it.
    made: Option<(std::sync::Arc<crate::glass::Sheet>, [i32; 4], std::sync::Arc<crate::glass::Sheet>)>,
}

impl Cover {
    /// Made once for a cover, and again when something else is behind it.
    fn sheet(&mut self, (plain, at): &Glass, corner: (i32, i32), win: f32, scale: f32, t: &Theme) -> std::sync::Arc<crate::glass::Sheet> {
        let (w, h) = (self.size.0 * scale, self.size.1 * scale);
        let part = [((win * scale - w) / 2.0) as i32 - (at.0 - corner.0), corner.1 - at.1, w as i32, h as i32];
        if self.colours.as_ref().is_none_or(|c| c.0 != t.key()) {
            self.colours = crate::glass::cover::Colours::of(&self.art, t).map(|c| (t.key(), c));
            self.made = None;
        }
        if let Some((_, _, s)) = self.made.as_ref().filter(|(of, p, _)| std::sync::Arc::ptr_eq(of, plain) && *p == part) {
            return s.clone();
        }
        let Some((_, c)) = &self.colours else { return plain.clone() };
        let s = std::sync::Arc::new(c.on(plain, (part[0] as f32, part[1] as f32, part[2] as f32, part[3] as f32)));
        self.made = Some((plain.clone(), part, s.clone()));
        s
    }
}

/// The cover in the glass now, and the one before while that goes. None: plain glass.
#[derive(Default)]
struct Dye {
    from: Option<Cover>,
    to: Option<Cover>,
    /// How far it has got from the one to the other; what is left is 0 when nothing changes.
    left: f32,
    /// The page has had no cover since.
    none: Option<Instant>,
}

/// What is seen through the notch: perhaps another one is taking its place.
struct Seen {
    glass: Glass,
    next: Option<(std::sync::Arc<crate::glass::Sheet>, f32)>,
}

/// How dark a shadow over this must be to be seen: 0.7 over a plain light place, up to 1.8 where there is much.
fn busy(of: &Pixmap) -> f32 {
    let (w, n) = (of.width() as usize, of.data().len() / 4);
    let some: Vec<f32> = (0..n).step_by((w * 12 + 12).max(1)).chain((n / 2..n).step_by(w * 9 + 31)).map(|i| {
        let c = &of.data()[i * 4..];
        (0.3 * c[0] as f32 + 0.6 * c[1] as f32 + 0.1 * c[2] as f32) / 255.0
    }).collect();
    let mean = some.iter().sum::<f32>() / some.len().max(1) as f32;
    let far = (some.iter().map(|v| (v - mean).powi(2)).sum::<f32>() / some.len().max(1) as f32).sqrt();
    (1.1 - 0.8 * mean + 6.0 * far).clamp(0.7, 1.8)
}

/// The notch as it was before another page, or none, was shown.
struct Old {
    what: Pixmap,
    /// What there was inside its round corners.
    part: Rect,
    /// How much of it is still to be seen.
    a: f32,
    /// Another page takes its place: that way it goes.
    way: f32,
}

/// What of a notch surely lies inside its round corners.
fn inner((x, y, w, h, r): (f32, f32, f32, f32, f32)) -> Rect {
    let d = 0.3 * r + 2.0;
    Rect::new(x + d, y, (w - 2.0 * d).max(0.0), (h - d).max(0.0))
}

/// A picture of a page, and what can be clicked on it.
struct Still {
    page: PageId,
    scale: f32,
    what: Pixmap,
    hits: Vec<Hit<Action>>,
    fields: Vec<Field>,
}

/// Where the arrows to the other pages are.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Arrows {
    Sides,
    /// Beside the dots.
    Bottom,
    Hidden,
}

impl Arrows {
    pub fn named(name: &str) -> Arrows {
        match name {
            "bottom" => Arrows::Bottom,
            "hidden" => Arrows::Hidden,
            _ => Arrows::Sides,
        }
    }
}

/// How the pill moves.
fn spring(at: f32, speed: f32, to: f32, dt: f32) -> (f32, f32) {
    crate::ui::spring(at, speed, to, 24.0, dt)
}

/// The room around a page: left and right of it, and below; and the middle of the dots in that.
#[derive(Clone, Copy)]
struct Rim {
    side: f32,
    foot: f32,
    dots: f32,
}

impl Rim {
    /// Pages say how large they are with this one.
    const USUAL: Rim = Rim { side: SIDE, foot: FOOTER, dots: DOTS };
    /// Without arrows at the sides a page begins below its name; beside the dots they need more
    /// room than those.
    const BELOW: Rim = Rim { side: 30.0, foot: 38.0, dots: 19.0 };
    const BARE: Rim = Rim { side: 30.0, ..Rim::USUAL };
}

/// Where a page draws, in a notch of (w, h) at (x, y).
fn page_area(page: &dyn Page, rim: Rim, x: f32, y: f32, w: f32, h: f32) -> Rect {
    if page.bare() {
        return Rect::new(x + 24.0, y + 12.0, w - 48.0, h - 24.0);
    }
    Rect::new(x + rim.side, y + HEADER, w - 2.0 * rim.side, h - HEADER - rim.foot)
}

/// The arrows beside a page of a notch at `x`, `w` wide: the middles of the left and the right one,
/// and how large they are.
fn side_arrows(x: f32, w: f32, page: Rect) -> (f32, f32, f32, f32) {
    (x + 22.0, x + w - 22.0, page.y + page.h / 2.0, 24.0)
}

fn arrows(ui: &mut Ui<Action>, (left, right, cy, d): (f32, f32, f32, f32)) {
    ui.quiet_button(Icon::ChevronLeft, left, cy, d, t("shell.previous_page"), Action::Turn(-1));
    ui.quiet_button(Icon::ChevronRight, right, cy, d, t("shell.next_page"), Action::Turn(1));
}

fn union(a: (f32, f32, f32, f32), b: (f32, f32, f32, f32)) -> (f32, f32, f32, f32) {
    let (x0, y0) = (a.0.min(b.0), a.1.min(b.1));
    let (x1, y1) = ((a.0 + a.2).max(b.0 + b.2), (a.1 + a.3).max(b.1 + b.3));
    (x0, y0, x1 - x0, y1 - y0)
}

/// The whole pixels of the window that `r` is on, in the page's own measures (`f` to a window point):
/// left, top, width, height.
fn pixels(p: &Painter, f: f32, r: Rect) -> Option<(usize, usize, usize, usize)> {
    let s = p.scale * f;
    let (low, high) = (|v: f32| (v * s).floor().max(0.0) as usize, |v: f32, most: u32| ((v * s).ceil().max(0.0) as usize).min(most as usize));
    let (x0, y0) = (low(r.x), low(r.y));
    let (x1, y1) = (high(r.x + r.w, p.pm.width()), high(r.y + r.h, p.pm.height()));
    (x0 < x1 && y0 < y1).then(|| (x0, y0, x1 - x0, y1 - y0))
}

/// A turning ring's middle, in the page's own measures, and the picture behind it.
struct Under {
    middle: (f32, f32),
    /// Its left upper pixel.
    at: (usize, usize),
    what: Pixmap,
}

/// A moving part of a page, and the picture behind it.
struct Beneath {
    /// The part, or the place it moves about in; and that in whole pixels: left, top.
    part: Rect,
    at: (usize, usize),
    /// What the page said (`Page::behind`).
    look: u32,
    what: Pixmap,
}

impl Under {
    fn keep(p: &Painter, f: f32, middle: (f32, f32), half: f32) -> Option<Under> {
        let s = p.scale * f;
        let (full, high) = (p.pm.width() as usize, p.pm.height() as usize);
        let (x0, y0) = (((middle.0 - half) * s).floor().max(0.0) as usize, ((middle.1 - half) * s).floor().max(0.0) as usize);
        let (x1, y1) = (((middle.0 + half) * s).ceil().max(0.0) as usize, ((middle.1 + half) * s).ceil().max(0.0) as usize);
        let (x1, y1) = (x1.min(full), y1.min(high));
        let mut what = Pixmap::new(x1.checked_sub(x0)? as u32, y1.checked_sub(y0)? as u32)?;
        let w = (x1 - x0) * 4;
        for (i, row) in what.data_mut().chunks_exact_mut(w).enumerate() {
            let from = ((y0 + i) * full + x0) * 4;
            row.copy_from_slice(&p.pm.as_ref().data()[from..from + w]);
        }
        Some(Under { middle, at: (x0, y0), what })
    }

    fn put_back(&self, p: &mut Painter) {
        let (full, w) = (p.pm.width() as usize, self.what.width() as usize * 4);
        for (i, row) in self.what.data().chunks_exact(w).enumerate() {
            let to = ((self.at.1 + i) * full + self.at.0) * 4;
            if let Some(there) = p.pm.data_mut().get_mut(to..to + w) {
                there.copy_from_slice(row);
            }
        }
    }
}

impl Island {
    pub fn new() -> Island {
        Island::with_pages(pages::all())
    }

    fn with_pages(pages: Vec<Box<dyn Page>>) -> Island {
        let now = Instant::now();
        let have: Vec<PageId> = pages.iter().map(|p| p.id()).collect();
        let shown = pages::arrange(&have, &[], &[PageId::Agents.key().into()]);
        let mut cx = Cx::new(now, unix_now());
        cx.pages = shown.clone();
        let start = [IDLE.0, IDLE.1, IDLE.1 / 2.0, 3.0];
        Island {
            cur: start,
            target: start,
            alpha: 0.0,
            target_alpha: 0.0,
            mode: None,
            content: None,
            last: now,
            next_frame: now,
            dirty: true,
            hud: None,
            event: None,
            agent_second: None,
            sung: None,
            uses: Default::default(),
            asked: Vec::new(),
            waiting: VecDeque::new(),
            expanded: false,
            was_open: false,
            inside: false,
            hover_since: None,
            leave_since: None,
            stay: None,
            finger: None,
            hits: Vec::new(),
            fields: Vec::new(), head: 0,
            keys: false, at: None, at_event: None,
            listened: false, said: None,
            gripped: false, grab: None,
            dragged: false,
            before: shown[0],
            reach: 60.0,
            held: None,
            selecting: false,
            pinned: false,
            summoned: false,
            pointer: None,
            bars_phase: 0.0, beat: Default::default(), loud: None,
            speed: [0.0; 4],
            moving: false,
            still: None,
            glass: None, dye: Dye::default(), corner: (0, 0), shade: 1.0, spot: (0.0, 0.0, 0.0), spot_next: now, push: None,
            tabs: Vec::new(),
            opening: false, keep_old: false, old: None,
            changed: true,
            minute: 0,
            page: shown[0],
            shown,
            pages,
            slide: 0.0,
            wheel: 0.0,
            wheel_rest: None,
            rolled: None,
            theme: Theme::dark(),
            cx,
            idle: Idle::new(now),
            was_done: false,
            clock: true,
            glances: true,
            task_shown: crate::addon::Shown::named("every", 15.0),
            ping: None,
            pinged: None,
            #[cfg(test)]
            epoch: None,
            fullscreen: false,
            open_on_hover: true, rhythm: None,
            open_last_page: false, arrows: Arrows::Sides, dots: true,
            top: 3.0,
            notes: VecDeque::new(),
            low: LOW,
            win: CLOSED_WIN,
            max_w: f32::INFINITY, max_h: f32::INFINITY,
            fixed_window: false,
            drawn: None, painted: (0.0, 0.0, 0.0, 0.0, 0.0),
            only_moving: false, flows: false,
            parts: Vec::new(),
            beneath: Vec::new(),
            in_part: false,
            under: Vec::new(),
            born: now,
        }
    }

    /// Draw every page once where nobody sees it: the first time takes longest, as the
    /// letters have to be made.
    pub fn warm_up(&mut self, scale: f32, text: &mut TextEngine) {
        let (page, win) = (self.page, self.win);
        self.win = self.pages.iter().map(|p| self.scaled(self.framed(p.as_ref(), p.largest(&self.cx)))).fold((1.0, 1.0), |a, (w, h, _)| (w.max(a.0), h.max(a.1)));
        let size = |v: f32| (v * scale).ceil() as u32;
        if let Some(mut pm) = Pixmap::new(size(self.win.0), size(self.win.1)) {
            for p in self.shown.clone() {
                self.page = p;
                self.draw_open(&mut Painter::new(pm.as_mut(), scale, text), 1.0);
            }
        }
        (self.page, self.win) = (page, win);
        self.hits.clear();
    }

    /// Which pages there are and in what order; `last`: the one used last.
    pub fn arrange_pages(&mut self, order: &[String], hidden: &[String], last: &str) {
        let have: Vec<PageId> = self.pages.iter().map(|p| p.id()).collect();
        self.shown = pages::arrange(&have, order, hidden);
        self.cx.pages = self.shown.clone();
        if let (false, Some(p)) = (self.expanded, PageId::from_key(last)) {
            self.page = p;
        }
        if !self.shown.contains(&self.page) {
            self.page = self.shown[0];
        }
        self.dirty = true;
    }

    pub fn page(&self) -> PageId {
        self.page
    }

    fn current(&self) -> &dyn Page {
        let i = self.pages.iter().position(|p| p.id() == self.page).unwrap_or(0);
        self.pages[i].as_ref()
    }

    /// A page's size on this screen, and how much it is scaled down for that.
    fn fitted(&self, page: &dyn Page) -> (f32, f32, f32) {
        self.scaled(self.framed(page, page.size(&self.cx)))
    }

    /// Whether it is one of several, with dots below it.
    fn in_row(&self, page: &dyn Page) -> bool {
        self.shown.len() > 1 && !page.bare() && self.shown.contains(&page.id())
    }

    fn rim(&self, page: &dyn Page) -> Rim {
        if !self.dots && self.arrows != Arrows::Bottom && self.in_row(page) {
            // (nothing is below it)
            return Rim { foot: LOW_END, ..if self.arrows == Arrows::Sides { Rim::USUAL } else { Rim::BARE } };
        }
        match self.arrows {
            Arrows::Bottom if self.in_row(page) => Rim::BELOW,
            Arrows::Hidden if self.in_row(page) => Rim::BARE,
            _ => Rim::USUAL,
        }
    }

    /// The size of the notch for a page of this size: what the page has for itself stays the same.
    fn framed(&self, page: &dyn Page, (w, h): (f32, f32)) -> (f32, f32) {
        let rim = self.rim(page);
        (w - 2.0 * (SIDE - rim.side), h - FOOTER + rim.foot)
    }

    fn scaled(&self, (w, h): (f32, f32)) -> (f32, f32, f32) {
        let f = (self.max_w / w).min(self.max_h / h).min(1.0);
        (w * f, h * f, f)
    }

    /// The window this needs now (points): room for any page while open or closing, a strip
    /// for the pill otherwise.
    pub fn window_size(&self) -> (f32, f32) {
        let closed = (CLOSED_WIN.0, CLOSED_WIN.1 + self.top + self.low - LOW);
        if !self.fixed_window && !self.expanded && self.hover_since.is_none() && self.cur[1] < self.low && self.cur[0] <= BELL_W {
            return closed;
        }
        self.room(self.fixed_window)
    }

    pub fn is_open(&self) -> bool {
        self.mode == Some(Mode::Open)
    }

    /// Room for all of it, whatever it shows.
    pub fn most(&self) -> (f32, f32) {
        self.room(true)
    }

    fn room(&self, largest: bool) -> (f32, f32) {
        let closed = (CLOSED_WIN.0, CLOSED_WIN.1 + self.top + self.low - LOW);
        // (the open page may grow at any moment)
        let size = |p: &dyn Page| if largest || p.id() == self.page { p.largest(&self.cx) } else { p.size(&self.cx) };
        self.pages.iter().map(|p| self.scaled(self.framed(p.as_ref(), size(p.as_ref())))).fold(closed, |a, (w, h, _)| (a.0.max(w + 20.0), a.1.max(h + 16.0)))
    }

    /// Open it, on the page that fits what the pill shows.
    fn open(&mut self) {
        self.expanded = true;
        self.leave_since = None;
        let agent = self.agent_in_pill().is_some() && !self.fullscreen && self.shown.contains(&PageId::Agents);
        let task = self.pings() && self.shown.contains(&PageId::AddOn);
        if !self.shown.contains(&self.page) {
            self.page = if self.shown.contains(&self.before) { self.before } else { self.shown[0] };
        }
        if !self.open_last_page {
            let fits = if self.cx.timer.busy() {
                Some(PageId::Focus)
            } else if self.meeting().is_some() {
                Some(PageId::Calendar)
            } else if self.cx.playing() {
                Some(PageId::Music)
            } else {
                None
            };
            self.page = fits.filter(|p| self.shown.contains(p)).unwrap_or(self.shown[0]);
        }
        if agent {
            self.page = PageId::Agents;
        }
        if task {
            self.page = PageId::AddOn;
        }
        self.slide = 0.0;
        self.dirty = true;
    }

    /// Questions for web services, as many as there are now.
    pub fn asks(&mut self) -> Vec<crate::online::Ask> {
        if self.expanded {
            self.cx.refresh(self.page);
            let page = self.page;
            if let Some(p) = self.pages.iter_mut().find(|p| p.id() == page) {
                p.refresh(&mut self.cx);
            }
        }
        self.cx.refresh_prayer();
        std::mem::take(&mut self.cx.asks)
    }

    /// The camera is wanted: how large its picture is, in pixels.
    pub fn wants_camera(&self, scale: f32) -> Option<(u32, u32)> {
        let open = self.expanded && self.page == PageId::Mirror;
        let (.., f) = self.fitted(self.current());
        let px = |v: f32| (v * f * scale).round().max(1.0) as u32;
        open.then(|| (px(pages::mirror::PICTURE.0), px(pages::mirror::PICTURE.1)))
    }

    /// What it shows now.
    pub fn mirror(&mut self, v: crate::mirror::View) {
        use crate::mirror::View::Picture;
        if self.page != PageId::Mirror || !self.expanded {
            return;
        }
        // one picture after the other: nothing else on the page has changed
        let same = matches!((&self.cx.mirror, &v), (Picture(_), Picture(_)));
        self.cx.mirror = v;
        self.dirty |= !same;
        self.next_frame = self.cx.now;
    }

    /// The app has just started: look once for the Control Center, so that it is there at once when
    /// someone opens it.
    pub fn warm_control(&mut self) -> bool {
        self.has(PageId::Control) && self.cx.control.first(self.cx.now)
    }

    /// Time to look how the Control Center's switches stand: while it is open, and once before,
    /// as soon as the notch is open.
    pub fn wants_control(&mut self) -> bool {
        let (c, now) = (&mut self.cx.control, self.cx.now);
        self.expanded && self.shown.contains(&PageId::Control) && if self.page == PageId::Control { c.due(now) } else { c.first(now) }
    }

    /// How they stand.
    pub fn control(&mut self, s: crate::control::State) {
        self.cx.control.answer(self.cx.now, s);
        self.dirty |= self.expanded && self.page == PageId::Control;
    }

    /// What to ask about networks and devices now: only while their list is open. Call it often:
    /// it also says when to stop.
    pub fn ask_near(&mut self) -> Vec<crate::control::Near> {
        let shown = self.expanded && self.page == PageId::Control;
        self.cx.control.near(self.cx.now, shown)
    }

    /// The same for the outputs, the programs' volumes and the microphone, and once before, as
    /// soon as the notch is open.
    pub fn ask_sound(&mut self) -> Option<crate::control::Near> {
        let (s, now) = (&mut self.cx.control.sound, self.cx.now);
        let here = self.expanded && self.shown.contains(&PageId::Control);
        let ask = if !here { None } else if self.page == PageId::Control { s.due(now) } else { s.first(now) };
        ask.map(crate::control::Near::Sound)
    }

    /// News of the sound. Returns what went wrong with a change.
    pub fn sound(&mut self, n: crate::control::sound::News) -> Option<String> {
        let news = self.cx.control.sound.answer(self.cx.now, n.0);
        self.dirty |= news && self.expanded && self.page == PageId::Control;
        n.1
    }

    /// News of the Wi-Fi networks. Returns what went wrong when nobody is looking at them.
    pub fn wifi(&mut self, n: crate::control::wifi::News) -> Option<String> {
        use crate::control::{radio::Kind, wifi::News};
        let looking = self.looking_at(Kind::Wifi);
        let missed = match &n {
            News::Joined(_, Err(f)) if !looking => Some(f.text().to_string()),
            _ => None,
        };
        if matches!(n, News::Joined(..)) {
            self.cx.control.hurry(); // the name on the overview
        }
        self.dirty |= self.cx.control.wifi.news(n) && looking;
        missed
    }

    /// The same for Bluetooth.
    pub fn bluetooth(&mut self, n: crate::control::bluetooth::News) -> Option<String> {
        use crate::control::{bluetooth::News, fault::Fault, radio::Kind};
        let looking = self.looking_at(Kind::Bluetooth);
        let missed = match &n {
            News::Done(_, Err(f)) if !looking && *f != Fault::Cancelled => Some(f.text().to_string()),
            _ => None,
        };
        if matches!(n, News::Done(..)) {
            self.cx.control.hurry();
        }
        self.dirty |= self.cx.control.bluetooth.news(n) && looking;
        missed
    }

    fn looking_at(&self, list: crate::control::radio::Kind) -> bool {
        self.expanded && self.page == PageId::Control && self.cx.control.open == Some(list)
    }

    /// The month the Calendar page (or Home) shows, while one of them is open.
    /// Else this one, if a `widget` shows it.
    pub fn wants_month(&self, widget: bool) -> Option<chrono::NaiveDate> {
        let shows = self.expanded && matches!(self.page, PageId::Calendar | PageId::Home);
        let this = || crate::days::month(crate::days::date(self.cx.time), 0);
        shows.then(|| self.cx.calendar.month(self.cx.time)).or_else(|| widget.then(this))
    }

    /// Keep it open whatever the pointer does, or no longer. Not kept for the next start.
    pub fn toggle_pin(&mut self) {
        self.pinned = !self.pinned;
        if self.pinned && !self.expanded {
            self.open();
        }
        self.dirty = true;
    }

    /// Open it from the keyboard, or close it.
    pub fn toggle_open(&mut self) {
        if self.expanded {
            (self.expanded, self.pinned) = (false, false);
        } else {
            self.open();
            self.summoned = true;
        }
        self.dirty = true;
    }

    /// Open it, if it is not.
    pub fn show(&mut self) {
        if !self.expanded {
            self.toggle_open();
        }
    }

    /// Out of the way.
    pub fn close(&mut self) {
        (self.expanded, self.summoned, self.dirty) = (false, false, true);
    }

    /// Open it on this page, or go there.
    pub fn open_on(&mut self, to: PageId) {
        if !self.expanded {
            self.open();
            self.summoned = true;
        }
        self.go(to);
        self.dirty = true;
    }

    /// Something on a widget was clicked. What belongs to a page opens the notch there.
    pub fn from_widget(&mut self, a: Action) -> Option<Outcome> {
        self.dirty = true;
        if self.cx.act(&a) {
            return None;
        }
        match a {
            Action::GoTo(p) => self.open_on(p),
            Action::Tasks(_) if self.has(PageId::Tasks) => {
                self.open_on(PageId::Tasks);
                return self.act(a);
            }
            Action::StartTimer(s) => self.cx.timer.start(self.cx.now, s),
            Action::StartPomodoro => self.cx.timer.start_pomodoro(self.cx.now, ""),
            Action::PauseTimer => self.cx.timer.pause(self.cx.now),
            Action::Capture => return Some(Outcome::Capture),
            Action::TaskManager => return Some(Outcome::TaskManager),
            Action::Settings(s) => return Some(Outcome::Settings(s)),
            Action::Pick(what) => return Some(Outcome::Pick(what)),
            Action::Control(d) => return Some(Outcome::Control(d)),
            Action::Media(c) => return Some(Outcome::Media(c)),
            _ => {}
        }
        None
    }

    /// Open the Control Center, or close it.
    pub fn toggle_control(&mut self) {
        if self.shows(PageId::Control) { self.toggle_open() } else { self.open_on(PageId::Control) }
    }

    /// The same with what other programs have told.
    pub fn toggle_notes(&mut self) {
        if self.shows(PageId::Notes) { self.toggle_open() } else { self.open_on(PageId::Notes) }
    }

    /// All that nobody has cleared yet.
    pub fn set_notes(&mut self, all: Vec<crate::notify::Kept>) {
        if all != self.cx.notes {
            self.cx.notes = all;
            self.touch();
        }
    }

    /// The Control Center's tiles from the settings. What was just held is let go where it was.
    pub fn set_tiles(&mut self, saved: &[String]) {
        let new = pages::control::tiles(saved);
        if new != self.cx.tiles {
            self.release(false);
            self.cx.tiles = new;
        }
    }

    /// The same for Home.
    pub fn set_home(&mut self, daily: &[String], work: &[String]) {
        let new = pages::home::read(daily, work);
        if new != self.cx.home {
            self.release(false);
            (self.cx.home, self.dirty) = (new, true);
        }
    }

    /// Someone has not hidden this page.
    pub fn has(&self, p: PageId) -> bool {
        self.shown.contains(&p)
    }

    /// Open Ask, or close it.
    pub fn toggle_ask(&mut self) {
        if self.expanded && self.page == PageId::Ask { self.toggle_open() } else { self.open_on(PageId::Ask) }
    }

    /// Someone holds files over the notch, or no longer.
    pub fn files_above(&mut self, on: bool) {
        if on && !self.cx.dropping && self.shown.contains(&PageId::Shelf) {
            self.open_on(PageId::Shelf);
            self.summoned = false;
        }
        self.dirty |= self.cx.dropping != on;
        self.cx.dropping = on;
    }

    /// ... and has let go of this one.
    pub fn drop_file(&mut self, path: &std::path::Path) {
        self.cx.dropping = false;
        if self.shown.contains(&PageId::Shelf) {
            self.cx.shelf.add(self.cx.now, path);
        }
        self.dirty = true;
    }

    /// The notch is open on this page.
    pub fn shows(&self, p: PageId) -> bool {
        self.expanded && self.page == p
    }

    /// What someone said goes where they would have typed it.
    pub fn heard(&mut self, said: &str, e: &mut TextEngine) {
        if std::mem::take(&mut self.cx.listening) {
            if let Some(f) = self.typing_in() {
                f.insert(said, e);
            }
        }
        self.dirty = true;
    }

    // -- typing -----------------------------------------------------------

    fn fields(&mut self) -> Vec<&mut TextField> {
        let page = self.page;
        self.pages.iter_mut().find(|p| p.id() == page).map(|p| p.fields(&self.cx)).unwrap_or_default()
    }

    fn typing_in(&mut self) -> Option<&mut TextField> {
        self.fields().into_iter().find(|f| f.focused)
    }

    /// It stays open whatever the pointer does.
    pub fn pinned(&self) -> bool {
        self.pinned
    }

    /// The pages that exist, shown or not.
    pub fn all_pages(&self) -> Vec<PageId> {
        self.pages.iter().map(|p| p.id()).collect()
    }

    /// A field is waiting for text.
    pub fn types(&mut self) -> bool {
        self.expanded && self.typing_in().is_some()
    }

    /// The window needs the keyboard.
    pub fn wants_keyboard(&mut self) -> bool {
        self.expanded && (self.keys || self.typing_in().is_some())
    }

    /// It was opened by a shortcut (if it is open): Tab and the like are for it, until it closes or
    /// another window gets the keyboard.
    pub fn take_keys(&mut self) {
        self.keys = self.expanded;
    }

    fn stop_typing(&mut self) {
        for p in &mut self.pages {
            for f in p.fields(&self.cx) {
                if f.focused {
                    f.focus(false);
                    self.dirty = true;
                }
            }
        }
        self.selecting = false;
    }

    /// Another window has the keyboard now.
    pub fn lost_keyboard(&mut self) {
        // (someone who has only opened it may go on elsewhere, and look at it)
        let used = self.types() || self.at.is_some();
        self.stop_typing();
        (self.keys, self.at, self.at_event) = (false, None, None);
        self.dirty = true;
        if used && !self.pinned {
            self.expanded = false;
        }
    }

    pub fn key(&mut self, key: &Key, text: Option<&str>, m: ModifiersState, clip: &mut dyn Clip, e: &mut TextEngine) -> Option<Outcome> {
        self.dirty = true;
        let tab = *key == Key::Named(NamedKey::Tab);
        if tab && m.control_key() {
            self.turn(if m.shift_key() { -1 } else { 1 });
            return None;
        }
        // (a message lies over the page: the keys are for that)
        if self.typing_in().is_none() || self.content == Some(Mode::Event) {
            return self.move_key(key, m);
        }
        let i = self.pages.iter().position(|p| p.id() == self.page)?;
        let from = self.pages[i].chooses().and_then(|of| self.choice(of)).or_else(|| self.typing_stop());
        if self.pages[i].key(key, m, &mut self.cx) {
            return None;
        }
        if tab {
            (self.keys, self.at) = (true, from.map(|stop| Spot { stop, page: self.page }));
            self.step_on(m.shift_key());
            return None;
        }
        match self.typing_in()?.key(key, text, m, clip, e) {
            Typed::Submit => {
                let what = self.pages[i].submitted(&mut self.cx);
                return self.done(what);
            }
            Typed::Leave => {
                self.stop_typing();
                let what = self.pages[i].escaped(&mut self.cx);
                return self.done(what);
            }
            Typed::Yes | Typed::No => {}
        }
        None
    }

    // -- moving about with the keyboard -------------------------------------

    fn stops(&self) -> Vec<Stop> {
        access::stops(&self.hits, &self.fields, self.head)
    }

    fn spot(&mut self) -> &mut Option<Spot> {
        if self.content == Some(Mode::Event) { &mut self.at_event } else { &mut self.at }
    }

    /// The field someone types in.
    fn typing_stop(&self) -> Option<Stop> {
        self.stops().into_iter().find(|s| matches!(s.what, What::Field(i) if self.fields[i].focused))
    }

    /// What is chosen now, of the choices that belong to `of`; or the first button that does.
    fn choice(&self, of: &str) -> Option<Stop> {
        let hit = |s: &Stop| if let What::Hit(i) = s.what { Some(&self.hits[i]) } else { None };
        let all = self.stops();
        let chosen = all.iter().find(|s| hit(s).is_some_and(|h| h.of == of && h.is == Is::Choice(true)));
        chosen.or_else(|| all.iter().find(|s| hit(s).is_some_and(|h| h.of.strip_prefix(of).is_some_and(|r| r.starts_with(','))))).copied()
    }

    /// The control the keyboard is on is somewhere else now, or gone: then the nearest one.
    fn find_spot(&mut self) {
        let (page, typing) = (self.page, self.typing_stop());
        let all = self.stops();
        let keys = self.keys;
        let at = self.spot();
        if let (Some(stop), true) = (typing, keys) {
            *at = Some(Spot { stop, page });
            return;
        }
        let Some(was) = at.take().filter(|s| s.page == page) else { return };
        let mid = |r: Rect| (r.x + r.w / 2.0, r.y + r.h / 2.0);
        let far = |s: &Stop| {
            let ((ax, ay), (bx, by)) = (mid(s.rect), mid(was.stop.rect));
            (ax - bx).hypot(ay - by)
        };
        let same = all.iter().find(|s| s.id == was.stop.id);
        // (a field is only gone to by someone who wants to type)
        let near = || all.iter().filter(|s| matches!(s.what, What::Hit(i) if self.hits[i].is != Is::Thing)).min_by(|a, b| far(a).total_cmp(&far(b)));
        let stop = same.or_else(near).copied();
        *self.spot() = stop.map(|stop| Spot { stop, page });
    }

    /// A line around it. `f`: the scale it is drawn at.
    fn draw_spot(&self, p: &mut Painter, f: f32, a: f32) {
        let at = if self.content == Some(Mode::Event) { &self.at_event } else { &self.at };
        if let Some(Spot { stop: Stop { rect: r, what: What::Hit(_), .. }, .. }) = at {
            let r = Rect::new(r.x / f, r.y / f, r.w / f, r.h / f);
            p.frame(r.x - 2.0, r.y - 2.0, r.w + 4.0, r.h + 4.0, 11.0_f32.min(r.h / 2.0 + 2.0), 2.0, self.theme.text, a);
        }
    }

    /// The keyboard goes to this control.
    fn go_to(&mut self, stop: Stop) {
        self.stop_typing();
        let page = self.page;
        *self.spot() = Some(Spot { stop, page });
        if let What::Field(_) = stop.what {
            let f = self.fitted(self.current()).2;
            let (x, y) = ((stop.rect.x + stop.rect.w / 2.0) / f, (stop.rect.y + stop.rect.h / 2.0) / f);
            if let Some(field) = self.fields().into_iter().find(|t| t.contains(x, y)) {
                field.focus(true);
            }
        }
        self.dirty = true;
    }

    fn step_on(&mut self, back: bool) {
        let from = self.spot().map(|s| s.stop.id);
        if let Some(to) = access::next(&self.hits, &self.stops(), from, back) {
            self.go_to(to);
        }
    }

    /// A key while nobody types.
    fn move_key(&mut self, key: &Key, m: ModifiersState) -> Option<Outcome> {
        if !self.keys {
            return None;
        }
        let Key::Named(key) = key else { return None };
        let at = self.spot().map(|s| s.stop);
        let hit = at.and_then(|s| if let What::Hit(i) = s.what { self.hits.get(i).cloned() } else { None });
        let side = match key {
            NamedKey::ArrowLeft => (-1.0, 0.0),
            NamedKey::ArrowRight => (1.0, 0.0),
            NamedKey::ArrowUp => (0.0, -1.0),
            NamedKey::ArrowDown => (0.0, 1.0),
            _ => (0.0, 0.0),
        };
        match key {
            NamedKey::Tab => self.step_on(m.shift_key()),
            NamedKey::Enter | NamedKey::Space => return self.use_it(&hit?),
            NamedKey::Escape if self.content == Some(Mode::Event) => self.event = None,
            NamedKey::Escape if self.fields().is_empty() => {
                // (one that is to stay open only gives the keyboard back)
                (self.keys, self.at) = (false, None);
                if !self.pinned {
                    self.close();
                }
            }
            NamedKey::Escape => {
                let i = self.pages.iter().position(|p| p.id() == self.page)?;
                let what = self.pages[i].escaped(&mut self.cx);
                return self.done(what);
            }
            NamedKey::ArrowLeft | NamedKey::ArrowRight | NamedKey::ArrowUp | NamedKey::ArrowDown => {
                if let Some(to) = at.and_then(|s| access::beside(&self.hits, &self.stops(), s.id, side)) {
                    self.go_to(to);
                } else if let Some(to) = hit.as_ref().and_then(|h| h.stepped((side.0 - side.1) as i32)) {
                    return self.set(&hit?, to);
                } else if side.1 != 0.0 {
                    self.move_list(side.1 * LINES, at);
                }
            }
            NamedKey::PageUp => self.move_list(-3.0 * LINES, at),
            NamedKey::PageDown => self.move_list(3.0 * LINES, at),
            _ => {}
        }
        None
    }

    /// Where the keyboard is, or in the middle of the page.
    fn move_list(&mut self, by: f32, at: Option<Stop>) {
        let (x, y, w, h, _) = self.pill_rect();
        let mid = (x + w / 2.0, y + h / 2.0);
        let on = at.map_or(mid, |s| (s.rect.x + s.rect.w / 2.0, s.rect.y + s.rect.h / 2.0));
        if self.scroll(on, by).or_else(|| self.scroll(mid, by)).is_none() && self.content == Some(Mode::Open) {
            let page = self.page;
            if let Some(p) = self.pages.iter_mut().find(|p| p.id() == page) {
                p.wheel(by / LINES);
            }
        }
    }

    /// Press this one. (Not where it is: something may lie above it there.)
    fn use_it(&mut self, h: &Hit<Action>) -> Option<Outcome> {
        if h.is_drag() || h.is == Is::Thing {
            return None;
        }
        let a = h.action(h.rect.x + h.rect.w / 2.0, h.rect.y + h.rect.h / 2.0);
        self.dirty = true;
        if self.content == Some(Mode::Event) { self.answer(Some(a)) } else { self.act(a) }
    }

    /// A slider goes to this place, from 0 to 1, as if it had been pulled there and let go.
    fn set(&mut self, h: &Hit<Action>, to: f32) -> Option<Outcome> {
        let a = h.to(to)?;
        self.held = Some(h.clone());
        let now = self.act(a);
        let then = self.release(true).1;
        // (the next key may come before the next picture)
        for other in &mut self.hits {
            if let (true, Is::Slider { at, .. }) = (other.name() == h.name(), &mut other.is) {
                *at = to;
            }
        }
        now.or(then)
    }

    // -- for screen readers -------------------------------------------------

    /// It is closed, and this opens it.
    fn opener(&self) -> Hit<Action> {
        let (x, y, w, h, _) = self.pill_rect();
        Hit::new(Rect::new(x, y, w, h), crate::ui::HitKind::Click(Action::GoTo(self.page)), t("shell.open"))
    }

    /// What is on it, when that is news. `scale`: pixels in a point.
    pub fn tree(&mut self, scale: f32) -> Option<accesskit::TreeUpdate> {
        let said = self.said.take()?;
        const NAME: &str = "creative-island";
        let Some(content) = self.content.filter(|_| self.alpha > 0.01) else { return Some(access::nothing(NAME)) };
        let open = content == Mode::Open;
        let own = [self.opener()];
        let hits = if open || content == Mode::Event { &self.hits[..] } else { &own[..] };
        let at = match content {
            // (the caret stays in the line, but the keys are for something else)
            Mode::Open if self.typing_stop().is_some() => {
                let chosen = self.current().chooses().and_then(|of| self.choice(of));
                chosen.or_else(|| self.typing_stop()).map(|s| s.id)
            }
            Mode::Open => self.at.map(|s| s.stop.id),
            Mode::Event => self.at_event.map(|s| s.stop.id),
            _ => None,
        };
        let news = content == Mode::Event || self.hud.as_ref().is_some_and(|h| content == Mode::Hud && !h.label.is_empty());
        Some(access::tree(&Scene {
            window: NAME, title: if open { self.page.title() } else { "" }, news, hits, fields: if open { &self.fields } else { &[] },
            head: if open { self.head } else { 0 }, said: &said, scale, size: (self.win.0 * scale, self.win.1 * scale), at,
        }))
    }

    /// A screen reader asks for something.
    pub fn wish(&mut self, id: u64, wish: Wish, e: &mut TextEngine) -> Option<Outcome> {
        self.dirty = true;
        if !matches!(self.content, Some(Mode::Open | Mode::Event)) {
            if wish == Wish::Press && self.content.is_some() && access::stops(&[self.opener()], &[], 0)[0].id == id {
                self.open();
                self.summoned = true;
                self.take_keys();
            }
            return None;
        }
        let stop = self.stops().into_iter().find(|s| s.id == id)?;
        let hit = if let What::Hit(i) = stop.what { self.hits.get(i).cloned() } else { None };
        if self.expanded {
            self.keys = true;
            self.go_to(stop);
        }
        match (wish, hit) {
            (Wish::Press, Some(h)) => self.use_it(&h),
            (Wish::Step(by), Some(h)) => self.set(&h, h.stepped(by)?),
            (Wish::To(v), Some(h)) => {
                let Is::Slider { most, .. } = h.is else { return None };
                self.set(&h, (v as f32 / most).clamp(0.0, 1.0))
            }
            (Wish::Write(text), None) => {
                self.typing_in()?.set_text(&text, e);
                None
            }
            _ => None,
        }
    }

    /// Finished text from an input method, or text it is still working on.
    pub fn input_method(&mut self, text: &str, finished: bool, e: &mut TextEngine) {
        self.dirty = true;
        if let Some(f) = self.typing_in() {
            if finished { f.insert(text, e) } else { f.compose(text) }
        }
    }

    /// The caret in window points: x, y, width, height.
    pub fn caret(&mut self) -> Option<(f32, f32, f32, f32)> {
        let f = self.fitted(self.current()).2;
        self.typing_in().map(|t| t.caret()).map(|c| (c.x * f, c.y * f, c.w * f, c.h * f))
    }

    fn go(&mut self, to: PageId) {
        let at = |p| self.shown.iter().position(|x| *x == p);
        // (Ask and Mirror have no place among them: they come in from the right)
        let to_ask = to.apart() && self.pages.iter().any(|p| p.id() == to);
        let Some(i) = at(to).or(to_ask.then_some(usize::MAX)) else { return };
        let from = at(self.page).unwrap_or(usize::MAX);
        let other = self.page != to;
        self.keep_old |= other && self.mode == Some(Mode::Open);
        if to_ask && other && self.shown.contains(&self.page) {
            self.before = self.page;
        }
        if other {
            self.slide = if i >= from { 1.0 } else { -1.0 };
            if let Some(at) = self.pointer.filter(|_| self.inside && self.expanded) {
                let old = self.stay.as_ref().map_or((0.0, 0.0), |s| s.size);
                self.stay = Some(Stay { size: (self.cur[0].max(old.0), self.cur[1].max(old.1)), at, by: None });
            }
            self.stop_typing();
            self.leave_page();
            self.page = to;
            (self.held, self.cx.press) = (None, None);
            self.dirty = true;
        }
    }

    fn leave_page(&mut self) {
        if let Some(p) = self.pages.iter_mut().find(|p| p.id() == self.page) {
            p.left(&mut self.cx);
        }
    }

    /// Some pages on or back, round at the ends.
    fn turn(&mut self, by: i32) {
        let n = self.shown.len() as i32;
        let i = self.shown.iter().position(|p| *p == self.page).unwrap_or(0) as i32;
        if n > 1 {
            self.go(self.shown[(i + by).rem_euclid(n) as usize]);
            self.slide = by.signum() as f32; // also from the last page to the first
        }
    }

    /// Something changed from outside: look again at the next step.
    pub fn touch(&mut self) {
        self.dirty = true;
    }

    pub fn set_media(&mut self, m: Option<MediaInfo>) {
        self.cx.media = m;
        self.dirty = true;
    }

    pub fn set_theme(&mut self, t: Theme) {
        if self.theme.key() != t.key() {
            // (all that is kept as a picture has the old colours)
            (self.still, self.changed, self.only_moving) = (None, true, false);
            self.beneath.clear();
            self.under.clear();
        }
        self.theme = t;
        self.dirty = true;
    }

    /// What is seen through it, with its place on the screen.
    pub fn set_glass(&mut self, g: Option<Glass>) {
        if self.glass.is_none() && g.is_none() {
            return;
        }
        self.shade = g.as_ref().map_or(1.0, |(s, _)| busy(&s.soft));
        self.glass = g;
        (self.only_moving, self.dirty) = (false, true);
        self.beneath.clear();
        self.under.clear();
    }

    /// The window's corner is there (pixels): what is behind it is seen from there.
    pub fn stands_at(&mut self, corner: (i32, i32)) {
        if std::mem::replace(&mut self.corner, corner) != corner && self.glass.is_some() {
            self.only_moving = false;
            self.beneath.clear();
        }
    }

    /// Whether the pages are in a row above, with their signs. Without it the header says what page it is.
    fn has_tabs(&self) -> bool {
        self.dots && self.in_row(self.current())
    }

    pub fn set_idle_times(&mut self, t: Times) {
        self.idle.times = t;
    }

    pub fn set_battery(&mut self, b: Option<(f32, bool)>) {
        self.dirty |= self.cx.battery != b;
        self.cx.battery = b;
    }

    /// Where the pointer is, also outside the window (window points): the eyes follow it.
    pub fn look_toward(&mut self, at: Option<(f32, f32)>) {
        let (x, y, w, h, _) = self.pill_rect();
        let at = at.map(|(px, py)| (px - x - w / 2.0, py - y - h / 2.0));
        self.dirty |= self.idle.look_toward(at) && self.mode == Some(Mode::Idle);
    }

    /// The pointer is so near that it may soon be on the pill, or be looked at.
    pub fn near(&self, x: f32, y: f32) -> bool {
        let idle = self.mode == Some(Mode::Idle);
        let (px, _, w, h, _) = self.pill_rect();
        // (the eyes look at it from further away; the window may be much larger than the pill)
        let far = match self.idle.face() {
            Face::Slim if idle => 60.0,
            Face::Eyes if idle => 500.0,
            _ => 150.0,
        };
        let (left, right, below) = (px - far, px + w + far, h + far);
        (left..right).contains(&x) && y < below
    }

    /// Unix seconds, for the clocks.
    fn time_of_day(&self, _now: Instant) -> f64 {
        #[cfg(test)]
        if let Some((from, t)) = self.epoch {
            return t + (_now - from).as_secs_f64();
        }
        unix_now()
    }

    /// The meeting that starts soon or has just begun (one that goes on for longer doesn't hide the next).
    fn meeting(&self) -> Option<&Meeting> {
        let t = self.cx.time;
        self.cx.upcoming().find(|e| e.start - MEETING_SOON <= t && t < e.end.min(e.start + 600.0))
    }

    // -- what other parts of the app hand over ---------------------------

    /// The volume (or brightness) changed: a level bar in the pill for a moment.
    pub fn level(&mut self, kind: &str, value: f64, muted: bool) {
        let icon = if kind == "brightness" { Icon::Sun } else { Icon::speaker(value, muted) };
        let level = if muted { 0.0 } else { value };
        self.hud = Some(Hud { icon, tone: Tone::Plain, label: String::new(), level: Some(level), until: Instant::now() + HUD });
        self.dirty = true;
    }

    /// The built-in screen's brightness is now this (0..100): a level bar, unless the page
    /// that is open shows it anyway.
    pub fn brightness(&mut self, level: f64, news: bool) {
        self.cx.control.brightness(self.cx.now, level);
        if self.expanded && self.page == PageId::Control {
            self.dirty = true;
        } else if news {
            self.level("brightness", level, false);
        }
    }

    /// The volume is now this (0..100). `news`: say so with a level bar, unless the page
    /// that is open shows it anyway.
    pub fn volume(&mut self, level: f64, muted: bool, news: bool) {
        if !self.held.as_ref().is_some_and(|h| matches!(h.action(0.0, 0.0), Action::Volume(_))) {
            // (while the slider is held it is ahead of the system)
            self.cx.volume = Some(((level / 100.0) as f32, muted));
        }
        if self.expanded && self.page == PageId::Control {
            self.dirty = true;
        } else if news {
            self.level("volume", level, muted);
        }
    }

    /// The bars are to be seen and move.
    pub fn shows_bars(&self) -> bool {
        self.mode == Some(Mode::Live) && self.cx.playing() && self.alpha > 0.0
            && !self.cx.timer.busy() && self.cx.timer.done.is_none() && self.meeting().is_none()
            && !self.cx.volume.is_some_and(|v| v.1)
    }

    /// A short notice has a place now. (An open page is not covered: someone may type there.)
    pub fn can_tell(&self) -> bool {
        !self.expanded || self.pinned && self.fullscreen
    }

    /// How full mice, headsets and the like are.
    pub fn charges(&mut self, all: Vec<crate::accessories::Charge>) {
        self.dirty |= self.cx.control.charges != all && self.expanded && self.page == PageId::Control;
        self.cx.control.charges = all;
    }

    /// One of them runs low.
    pub fn runs_low(&mut self, c: crate::accessories::Charge) {
        self.hud = Some(Hud { icon: c.kind.icon(), tone: Tone::Bad, label: c.name, level: Some(c.percent as f64), until: Instant::now() + BATTERY_LOW });
        self.dirty = true;
    }

    /// That can be told now: no other notice shows, and nobody just opened a page. (A pinned one
    /// stays open: it would never be told.)
    pub fn can_warn(&self) -> bool {
        self.hud.is_none() && (self.can_tell() || self.pinned)
    }

    /// Caps Lock, Num Lock or the keyboard's language has changed.
    pub fn keyboard(&mut self, k: crate::model::Keyboard) {
        use crate::model::Keyboard::*;
        if !self.can_tell() {
            return;
        }
        let (on, label) = match k {
            Caps(on) => (on, t(if on { "keys.caps_on" } else { "keys.caps_off" }).to_string()),
            Num(on) => (on, t(if on { "keys.num_on" } else { "keys.num_off" }).to_string()),
            Language(name) => (true, name),
        };
        self.hud = Some(Hud { icon: Icon::Keyboard, tone: if on { Tone::Good } else { Tone::Plain }, label, level: None, until: Instant::now() + HUD });
        self.dirty = true;
    }

    /// The charger went in or out, or the battery is running low.
    pub fn battery(&mut self, alert: Alert, r: Reading) {
        let (tone, label, shown) = match alert {
            Alert::Low => (Tone::Bad, "battery.low", BATTERY_LOW),
            Alert::Unplugged => (Tone::Plain, "battery.unplugged", BATTERY),
            Alert::Plugged if r.charging => (Tone::Good, "battery.charging", BATTERY),
            Alert::Plugged => (Tone::Good, "battery.plugged", BATTERY),
        };
        let icon = Icon::Battery(alert == Alert::Plugged);
        self.hud = Some(Hud { icon, tone, label: t(label).into(), level: Some(r.percent as f64), until: Instant::now() + shown });
        self.dirty = true;
    }

    /// A short message in the pill.
    pub fn announce(&mut self, title: &str, body: &str, icon: &str, colour: &str, text: &mut TextEngine) {
        let width = 58.0 + text.width(title, 10.0, true).max(text.width(body, 9.0, false)) + 22.0;
        self.event = Some(Announcement {
            icon: Icon::from_name(icon),
            colour: if colour.trim().is_empty() { BLUE } else { hex_rgb(colour) },
            title: title.into(),
            body: body.into(),
            width: width.max(COMPACT.0 + 40.0).min(EVENT_W),
            until: Instant::now() + EVENT,
            buttons: Vec::new(),
            note: None,
            agent: None,
        });
        self.dirty = true;
    }

    /// A reminder in the pill. It waits for the one that is there now.
    pub fn ring(&mut self, b: Bell, text: &mut TextEngine) {
        let wide = |(label, act): (&'static str, Action)| (label, (text.width(label, 9.5, true) + 28.0).max(60.0), act);
        let buttons: Vec<_> = b.buttons.into_iter().map(wide).collect();
        let room = buttons.iter().map(|(_, w, _)| w + 8.0).sum::<f32>();
        let width = 58.0 + text.width(&b.title, 10.0, true).max(text.width(&b.body, 9.0, false)) + 14.0 + room;
        self.waiting.push_back(Announcement {
            icon: b.icon, colour: b.colour, title: b.title, body: b.body, width: width.min(BELL_W), until: Instant::now(), buttons, note: None, agent: None,
        });
        self.dirty = true;
    }

    /// Whether the pill shows what other programs tell: the system's own popup does so meanwhile,
    /// where a page is kept open or a program fills the screen.
    pub fn shows_notes(&self) -> bool {
        !self.pinned && !self.fullscreen
    }

    /// What another program tells. It waits for the ones before it and for an open page, and is
    /// not shown while the pill can't: the system does it then.
    pub fn notify(&mut self, n: crate::notify::Note, text: &mut TextEngine) {
        if !self.shows_notes() {
            return;
        }
        let from = n.open.clone().unwrap_or_default();
        let open = n.open.map(|id| (t("notify.open"), Action::OpenApp(id)));
        let app = if n.app == n.title { String::new() } else { n.app };
        let mut one = self.with_look((Icon::Bell, n.art), n.title, &n.body, app, open.into_iter().collect(), BELL_W, text);
        if let Some(look) = &mut one.note {
            (look.told, look.from) = (true, from);
        }
        self.notes.push_back(one);
        if self.notes.len() > NOTES {
            self.notes.pop_front();
        }
        self.dirty = true;
    }

    /// These use the microphone or the camera now.
    pub fn sensors(&mut self, all: Vec<crate::sensors::User>, text: &mut TextEngine) {
        let on = (all.iter().any(|u| u.camera), all.iter().any(|u| u.microphone));
        self.changed |= self.expanded && on != (self.cx.camera, self.cx.microphone);
        (self.cx.camera, self.cx.microphone) = on;
        for u in self.uses.hear(&all, self.cx.now) {
            let what = t(if u.camera && u.microphone { "sensors.both" } else if u.camera { "sensors.camera" } else { "sensors.microphone" });
            let icon = if u.camera { Icon::Camera } else { Icon::Mic };
            let one = self.with_look((icon, None), u.name, what, String::new(), Vec::new(), BELL_W, text);
            self.notes.push_back(Announcement { colour: if u.camera { self.theme.good } else { self.theme.alarm }, ..one });
        }
        self.dirty = true;
    }

    /// The signs for the camera and the microphone in the closed pill, and how wide they are.
    fn signs(&self) -> (Vec<(Icon, Rgb)>, f32) {
        let all: Vec<_> = [(self.cx.camera, Icon::Camera, self.theme.good), (self.cx.microphone, Icon::Mic, self.theme.alarm)].into_iter().filter(|s| s.0).map(|s| (s.1, s.2)).collect();
        let wide = if all.is_empty() { 0.0 } else { all.len() as f32 * SIGN + 6.0 };
        (all, wide)
    }

    /// What came of something one has just asked for: at once, whatever else is there.
    pub fn result(
        &mut self, look: (Icon, Option<std::sync::Arc<Pixmap>>), title: &str, body: &str, buttons: Vec<(&'static str, Action)>, text: &mut TextEngine,
    ) {
        let one = self.with_look(look, title.into(), body, String::new(), buttons, RESULT_W, text);
        self.event = Some(Announcement { until: Instant::now() + RESULT, ..one });
        self.dirty = true;
    }

    /// A picture of the screen: like a result, and its file can be dragged out.
    pub fn shot(&mut self, small: std::sync::Arc<Pixmap>, file: std::path::PathBuf, body: &str, buttons: Vec<(&'static str, Action)>, text: &mut TextEngine) {
        self.result((Icon::Crop, Some(small)), t("capture"), body, buttons, text);
        if let Some(n) = self.event.as_mut().and_then(|e| e.note.as_mut()) {
            n.file = Some(file);
        }
    }

    /// What this program tells is not needed any more: the pill says the same.
    pub fn forget_notes_of(&mut self, program: &str) {
        let theirs = |e: &Announcement| e.note.as_ref().is_some_and(|n| n.told && n.from.starts_with(program));
        self.notes.retain(|e| !theirs(e));
        if self.event.as_ref().is_some_and(theirs) {
            self.event = None;
            self.dirty = true;
        }
    }

    /// As wide as an ordinary message, or up to `most` where the title needs it.
    #[allow(clippy::too_many_arguments)]
    fn with_look(
        &self, (icon, art): (Icon, Option<std::sync::Arc<Pixmap>>), title: String, body: &str, app: String, buttons: Vec<(&'static str, Action)>,
        most: f32, text: &mut TextEngine,
    ) -> Announcement {
        let buttons: Vec<_> = buttons.into_iter().map(|(label, act)| (label, (text.width(label, 9.5, true) + 28.0).max(60.0), act)).collect();
        let taken = 48.0 + 18.0 + buttons.iter().map(|(_, w, _)| w + 8.0).sum::<f32>();
        let head = text.width(&title, 10.0, true) + if app.is_empty() { 0.0 } else { 8.0 + text.width(&app, 8.5, false) };
        let widest = (taken + head + 2.0).clamp(BELL_W, most);
        let room = widest - taken;
        let lines: Vec<String> = if body.is_empty() { Vec::new() } else { text.split(body, pt(9.0), false, room - 4.0, 2) };
        let wide = lines.iter().map(|l| text.width(l, 9.0, false)).fold(head, f32::max);
        Announcement {
            icon, colour: BLUE, title, body: String::new(),
            width: (taken + wide.min(room) + 2.0).clamp(COMPACT.0 + 40.0, widest), until: self.cx.now, buttons,
            note: Some(NoteLook { told: false, app, art, lines, file: None, from: String::new() }), agent: None,
        }
    }

    /// What an agent tells. Returns whether that is worth a sound.
    pub fn agent(&mut self, h: crate::agents::Heard, text: &mut TextEngine) -> bool {
        use crate::agents::{does, Does, News};
        self.dirty = true;
        // (whoever has asked for something new knows that the last thing is done)
        if matches!(h.what, crate::agents::What::Prompt(_)) {
            let old = |e: &Announcement| matches!(e.agent, Some(AgentLook::Tells { .. }));
            self.waiting.retain(|e| !old(e));
            self.event = self.event.take().filter(|e| !old(e));
        }
        match self.cx.agents.hear(self.cx.now, h) {
            None => false,
            Some(News::Asks(id)) => {
                let Some(a) = self.cx.agents.asks.iter().find(|a| a.id == id) else { return false };
                // (letters are as wide as they are: a little room is left, as they are not quite as wide at each size)
                let mut lines: Vec<_> = Vec::new();
                for (kind, l) in a.lines.iter().take(ASK_LINES + 1) {
                    lines.extend(text.split_mono(l, pt(9.0), ASK_W - 32.0 - 28.0 - 14.0 - 8.0, ASK_LINES + 2).into_iter().map(|l| (*kind, l)));
                }
                // (nobody is to say yes to what they can't read here)
                let readable = a.whole && lines.len() <= ASK_LINES;
                if !readable {
                    lines.truncate(ASK_LINES - 1);
                    lines.push((crate::agents::Kind::Said, "…".into()));
                    // (the last one of many may hold all the rest)
                    let most = ((ASK_W - 82.0) / text.width_mono("0", 9.0)) as usize;
                    lines.iter_mut().filter(|l| l.1.chars().count() > most).for_each(|l| l.1 = l.1.chars().take(most - 1).chain(['…']).collect());
                }
                let look = AgentLook::Asks { id, place: a.place.clone(), lines, runs: does(&a.name) == Does::Runs, readable, always: a.always.is_some() };
                let title = pages::agents::wants(a.tool, &a.name);
                self.asked.push(Announcement {
                    icon: Icon::Prompt, colour: self.theme.alarm, title, body: String::new(), width: ASK_W, until: a.until, buttons: Vec::new(), note: None,
                    agent: Some(look),
                });
                true
            }
            Some(News::Question(tool, place)) => {
                let first = tf("agents.question", &[("name", tool.name())]);
                self.agent_tells(place, first, String::new(), String::new(), self.theme.alarm, text)
            }
            Some(News::Done(tool, place, about, took)) => {
                let place = if place.is_empty() { tool.name().into() } else { place };
                self.agent_tells(place, t("agents.finished").into(), about, mmss(took.as_secs_f64()), self.theme.info, text)
            }
        }
    }

    fn agent_tells(&mut self, place: String, first: String, then: String, time: String, colour: Rgb, text: &mut TextEngine) -> bool {
        if self.expanded && self.page == PageId::Agents {
            return true;
        }
        let head = text.width(&place, 10.5, true) + 20.0 + text.width(&time, 9.5, true);
        let below = text.width(&first, 9.0, true) + if then.is_empty() { 0.0 } else { text.width(&format!(" · {then}"), 9.0, false) };
        let title = format!("{place}: {first}");
        self.waiting.push_back(Announcement {
            icon: Icon::Prompt, colour, title, body: then.clone(), width: (48.0 + head.max(below) + 22.0).clamp(COMPACT.0 + 60.0, BELL_W), until: self.cx.now,
            buttons: Vec::new(), note: None, agent: Some(AgentLook::Tells { place, first, then, time }),
        });
        true
    }

    /// Questions come and go: the first one is in the pill, unless the page with it is open.
    fn step_asked(&mut self, now: Instant) {
        self.dirty |= self.cx.agents.tidy(now);
        let all = &self.cx.agents.asks;
        self.asked.retain(|a| all.iter().any(|b| Some(b.id) == a.asks()));
        let front = self.cx.agents.front().map(|a| a.id);
        let page = self.expanded && self.page == PageId::Agents;
        if self.event.as_ref().is_some_and(|e| e.asks().is_some() && (page || e.asks() != front)) {
            self.event = None;
            self.dirty = true;
        }
        let Some(id) = front else { return };
        if !page && self.event.is_none() && !self.types() {
            self.event = self.asked.iter().find(|a| a.asks() == front).cloned();
            self.dirty = true;
        }
        // (from when it can really be seen)
        let there = if page { self.mode == Some(Mode::Open) } else { self.mode == Some(Mode::Event) && self.event.as_ref().is_some_and(|e| e.asks() == front) };
        if there {
            self.cx.agents.shown(now, id, page);
        }
    }

    /// They were turned off, or a program fills the screen: none any more.
    pub fn no_notes(&mut self) {
        self.notes.clear();
        if self.event.as_ref().and_then(|e| e.note.as_ref()).is_some_and(|n| n.told) {
            self.event = None;
            self.dirty = true;
        }
    }

    pub fn start_timer(&mut self, seconds: f64) {
        self.cx.timer.start(Instant::now(), seconds);
        self.dirty = true;
    }

    /// Pause the timer, or let it go on.
    pub fn pause_timer(&mut self) {
        self.cx.timer.pause(Instant::now());
        self.dirty = true;
    }

    pub fn start_pomodoro(&mut self) {
        self.cx.timer.start_pomodoro(Instant::now(), "");
        self.dirty = true;
    }

    /// The next step of the Pomodoro cycle, now.
    pub fn skip_phase(&mut self) {
        self.cx.timer.skip(Instant::now());
        self.dirty = true;
    }

    /// The Pomodoro cycle from its next step on.
    pub fn set_plan(&mut self, plan: Plan) {
        self.cx.timer.plan = plan;
        self.dirty = true;
    }

    pub fn cancel_timer(&mut self) {
        self.cx.timer.cancel();
        self.dirty = true;
    }

    // -- what to show -----------------------------------------------------

    /// The agent whose work the closed pill shows, when nothing has to be there before it.
    fn agent_in_pill(&self) -> Option<&crate::agents::Session> {
        self.cx.agents.working().filter(|_| !self.pings() && self.cx.timer.done.is_none() && self.meeting().is_none() && !self.cx.timer.busy())
    }

    /// The closed pill is about the music, and has nothing to show before it.
    fn music_in_pill(&self) -> bool {
        let busy = self.timed() || self.cx.agents.working().is_some() || self.pings();
        self.cx.playing() && !busy && !self.fullscreen
    }

    /// A meeting or a timer: what goes by the minute stays in the closed pill.
    fn timed(&self) -> bool {
        self.cx.timer.done.is_some() || self.meeting().is_some() || self.cx.timer.busy()
    }

    /// A task of the add-on runs, and the closed pill has nothing to show before it.
    fn task_in_pill(&self) -> Option<&crate::addon::Running> {
        let busy = self.cx.playing() || self.timed() || self.cx.agents.working().is_some();
        self.cx.addon.runs().filter(|_| self.pings() || self.task_shown == crate::addon::Shown::Always && !busy)
    }

    /// It is there for a moment, also in place of the music or an agent.
    fn pings(&self) -> bool {
        self.ping.is_some() && !self.timed() && !self.fullscreen && self.cx.addon.runs().is_some()
    }

    /// See to it that the task that runs is seen when it begins, and now and then.
    fn step_ping(&mut self, now: Instant) {
        let was = self.ping;
        let id = self.cx.addon.runs().map(|r| r.id.clone());
        let (crate::addon::Shown::Every(every), Some(id)) = (self.task_shown, id) else {
            (self.ping, self.pinged) = (None, None);
            self.dirty |= was.is_some();
            return;
        };
        if self.pinged.as_ref().is_none_or(|p| p.0 != id) {
            self.pinged = Some((id, None));
        }
        if self.expanded || self.fullscreen || self.ping.is_some_and(|until| now >= until) {
            self.ping = None;
        }
        // (while something else is there it waits, and comes after that)
        let free = !self.expanded && !self.fullscreen && !self.timed() && self.event.is_none() && self.hud.is_none();
        if let Some((_, last)) = self.pinged.as_mut() {
            if self.expanded && self.page == PageId::AddOn {
                *last = Some(now); // (it was seen on its page)
            } else if free && last.is_none_or(|l| now >= l + every) {
                (*last, self.ping) = (Some(now), Some(now + PING));
            }
        }
        self.dirty |= was != self.ping;
    }

    /// The words that are sung now, for the closed pill. True: they change just now.
    fn sings(&mut self, now: Instant) -> bool {
        use crate::lyrics::State;
        if !self.cx.lyrics.pill || !self.music_in_pill() {
            self.dirty |= self.sung.take().is_some();
            return false;
        }
        self.cx.ask_words();
        let text = match (self.cx.words(), &self.cx.media) {
            (Some(State::Found(l)), Some(m)) => l.heard(m.position_now(now)),
            _ => None,
        };
        if text != self.sung.as_ref().map(|s| s.text.as_str()) {
            let text = text.map(String::from);
            let before = self.sung.take().map(|s| s.text);
            self.sung = text.map(|text| Sung { text, since: now, before });
            self.dirty = true;
        }
        let turns = !self.cx.calm && self.sung.as_ref().is_some_and(|s| s.before.is_some() && now < s.since + TURNS);
        if let Some(s) = self.sung.as_mut().filter(|s| !turns && s.before.is_some()) {
            s.before = None;
            self.dirty = true;
        }
        turns && self.mode == Some(Mode::Live)
    }

    /// The line round the notch while an agent works, waits or is done.
    fn agent_edge(&self) -> Option<Rgb> {
        match self.content? {
            Mode::Event => self.event.as_ref().filter(|e| e.agent.is_some()).map(|e| e.colour),
            Mode::Live => self.agent_in_pill().map(|_| self.theme.alarm),
            Mode::Open if self.page == PageId::Agents && self.cx.agents.working().is_some() => Some(self.theme.alarm),
            _ => None,
        }
    }

    fn draw_agent_edge(&self, p: &mut Painter) {
        let Some(rgb) = self.agent_edge() else { return };
        let (x, y, w, h, r) = self.pill_rect();
        // (at the edge of the screen it is open above)
        let (y, h) = if self.top < 0.5 || self.content == Some(Mode::Open) { (y - r, h + r) } else { (y, h) };
        for (i, width, a) in [(0.7, 1.4, 0.95), (2.0, 4.0, 0.16), (3.5, 7.0, 0.07)] {
            p.frame(x + i, y + i, w - 2.0 * i, h - 2.0 * i, (r - i).max(1.0), width, rgb, a * self.alpha);
        }
    }

    fn decide(&self, now: Instant) -> (Option<Mode>, (f32, f32)) {
        if self.hud.as_ref().is_some_and(|h| h.until > now) {
            return (Some(Mode::Hud), ((COMPACT.0 + 60.0).max(290.0), 30.0));
        }
        if let Some(ev) = self.event.as_ref().filter(|e| e.until > now) {
            return (Some(Mode::Event), (ev.width, ev.height()));
        }
        if self.expanded && !(self.pinned && self.fullscreen) {
            let (w, h, _) = self.fitted(self.current());
            return (Some(Mode::Open), (w, h));
        }
        let timer = &self.cx.timer;
        let live = timer.busy() || self.meeting().is_some() || self.cx.playing() || self.cx.agents.working().is_some() || self.task_in_pill().is_some();
        if live && !self.fullscreen {
            let (w, h) = if self.sung.is_some() { SINGS } else { COMPACT };
            return (Some(Mode::Live), (w + self.signs().1, h));
        }
        if self.clock && !self.fullscreen {
            return (Some(Mode::Idle), if self.idle.face() == Face::Slim { SLIM } else { (IDLE.0 + self.signs().1, IDLE.1) });
        }
        // (also where nothing is to be seen at rest: someone may be listening)
        if self.cx.camera || self.cx.microphone {
            if !self.fullscreen {
                return (Some(Mode::Idle), (self.signs().1 + 22.0, IDLE.1));
            }
        }
        if self.idle.glance().is_some() {
            return (Some(Mode::Glance), IDLE);
        }
        (None, IDLE)
    }

    /// Something moves on its own: the bars while music plays, a running timer, the open view.
    fn frame_every(&self) -> Option<Duration> {
        if self.mode.is_none() {
            return None;
        }
        match self.content {
            Some(Mode::Open) => self.current().frame_every(&self.cx),
            Some(Mode::Hud) => Some(Duration::from_millis(250)),
            Some(Mode::Idle) => self.idle.frame_every(),
            _ if self.cx.timer.end().is_some() || self.cx.timer.stopwatch.running() => Some(focus::TICK),
            Some(Mode::Live) if self.meeting().is_some() => Some(MEETING_TICK),
            Some(Mode::Live) if self.agent_in_pill().is_some() => None, // (once a second: `step`)
            Some(Mode::Live) if self.task_in_pill().is_some() => Some(TASK_TICK),
            Some(Mode::Live) if self.cx.playing() => Some(if self.cx.frugal { BARS * 2 } else { BARS }),
            _ => None,
        }
    }

    /// Whether frames come so often that they should keep to the screen's rhythm.
    pub fn keeps_time(&self) -> bool {
        self.moving || self.frame_every().is_some_and(|e| e < rhythm::RARE)
    }

    /// Something glides on the open page.
    pub fn glides(&self) -> bool {
        self.expanded && self.frame_every().is_some_and(|e| e < Duration::from_millis(40))
    }

    /// Nothing but the bars moves on the pill.
    fn only_bars(&self) -> bool {
        let busy = self.meeting().is_some() || self.cx.timer.busy() || self.cx.agents.working().is_some() || self.pings();
        self.mode == Some(Mode::Live) && self.content == self.mode && self.cx.playing() && !busy && !self.cx.camera && !self.cx.microphone && self.cx.timer.done.is_none() && self.alpha == 1.0
    }

    /// A clock is on it: it changes every minute.
    fn shows_the_time(&self) -> bool {
        match self.mode {
            Some(Mode::Open) => true,
            Some(Mode::Idle) => self.idle.face() == Face::Clock,
            Some(Mode::Glance) => self.idle.glance() == Some(Glance::Time),
            _ => false,
        }
    }

    pub fn step(&mut self, now: Instant) -> Step {
        let mut chime = false;
        self.cx.now = now;
        self.cx.time = self.time_of_day(now);
        let mut notice = None;
        if self.cx.timer.end().is_some_and(|e| now >= e) {
            if self.cx.timer.pomodoro().is_some_and(|p| p.phase == Phase::Focus) {
                self.cx.timer.round_done(now, self.cx.time);
            }
            let next = self.cx.timer.next(now);
            self.cx.timer.set(next);
            match next.and_then(|n| n.pomodoro.map(|p| (p, n.len))) {
                Some((p, len)) => {
                    let (title, colour) = match p.phase {
                        Phase::Focus => ("pomodoro.focus_begins", "#ff9e0a"),
                        Phase::Break => ("pomodoro.break_begins", "#30d158"),
                        Phase::LongBreak => ("pomodoro.long_break_begins", "#30d158"),
                    };
                    let text = format!("{} · {}", self.cx.timer.phase_name(p), duration(len));
                    notice = Some((t(title).to_string(), text, colour));
                }
                None => self.cx.timer.done = Some(now),
            }
            chime = true;
            self.dirty = true;
        }
        if self.cx.timer.done.is_some_and(|d| now >= d + DONE_SHOWN) {
            self.cx.timer.done = None;
            self.dirty = true;
        }
        if self.hud.as_ref().is_some_and(|h| h.until <= now) {
            self.hud = None;
            self.dirty = true;
        }
        if let Some(e) = self.event.as_mut().filter(|e| self.inside && e.asks().is_none() && (!e.buttons.is_empty() || e.note.is_some() || e.agent.is_some())) {
            e.until = e.until.max(now + BELL_LEFT); // someone is reading it
        }
        if self.event.as_ref().is_some_and(|e| e.until <= now) {
            self.event = None;
            self.dirty = true;
        }
        if self.fullscreen {
            self.no_notes(); // (also those that came before it)
        }
        self.step_asked(now);
        // its clock
        let second = self.cx.agents.working().filter(|_| self.agent_edge().is_some() && self.event.is_none()).map(|s| s.time(now).as_secs());
        if second != self.agent_second {
            self.agent_second = second;
            self.dirty = true;
        }
        if self.event.is_none() && !self.types() {
            if let Some(b) = self.waiting.pop_front() {
                self.event = Some(Announcement { until: now + if b.agent.is_some() { TOLD } else { BELL }, ..b });
                self.dirty = true;
            } else if !self.expanded && self.hud.is_none() {
                self.notes.retain(|n| now < n.until + NOTE_WAITS);
                if let Some(n) = self.notes.pop_front() {
                    self.event = Some(Announcement { until: now + NOTE, ..n });
                    self.dirty = true;
                }
            }
        }
        let (time, timer) = (self.cx.time, &mut self.cx.timer);
        self.cx.addon.step(now, time, timer);
        let bells = remind::due(&mut self.cx);
        // hover: open after a short rest on the pill, close a little after leaving it
        if let Some(since) = self.hover_since {
            if now >= since + HOVER_OPEN {
                self.hover_since = None;
                if matches!(self.mode, Some(Mode::Idle) | Some(Mode::Live)) && !self.expanded {
                    self.open();
                }
            }
        }
        if self.pinned && !self.fullscreen && !self.expanded {
            self.expanded = true; // also after a full-screen program
            self.dirty = true;
        }
        self.summoned &= self.expanded && !self.inside;
        self.cx.full = self.fullscreen;
        self.cx.side = self.rim(self.current()).side;
        self.cx.tabs = self.has_tabs();
        self.cx.glass = self.theme.style.is_clear();
        let stays = self.pinned || self.summoned || self.selecting || self.held.is_some() || self.finger.is_some() || self.cx.dropping || self.types() || (self.keys && self.at.is_some()) || (self.expanded && self.current().holds(&self.cx));
        if self.expanded && (stays || self.mode != Some(Mode::Open)) {
            self.leave_since = None; // or a level or message is in its place: wait for it to end
        } else if self.expanded && !self.inside {
            let since = *self.leave_since.get_or_insert(now);
            if now >= since + LEAVE_CLOSE {
                self.leave_since = None;
                self.expanded = false;
                self.dirty = true;
            }
        }

        // at rest: from when it last did something else or had the pointer on it
        let done = self.cx.timer.done.is_some();
        if std::mem::replace(&mut self.was_done, done) && !done && self.cx.timer.timer.is_none() {
            self.idle.cheer(now);
        }
        if self.mode != Some(Mode::Idle) || self.inside {
            self.idle.touch(now);
        }
        self.dirty |= self.idle.step(now);
        let (battery, timer) = (self.cx.battery.is_some(), self.cx.timer.timer.is_some());
        let tasks = self.fullscreen && self.cx.tasks.count(self.cx.time).1 > 0;
        let water = self.fullscreen && self.cx.water.used(self.cx.time);
        self.dirty |= self.idle.step_glance(now, self.fullscreen && self.clock && self.glances, |g| match g {
            Glance::Time => true,
            Glance::Battery => battery,
            Glance::Focus => timer,
            Glance::Water => water,
            Glance::Tasks => tasks,
        });

        self.step_ping(now);
        let turns = self.sings(now);
        let (mode, size) = self.decide(now);
        // (it was open and at rest, on this page)
        let stands = mode == Some(Mode::Open) && self.mode == mode && self.slide == 0.0;
        self.flows = stands && self.current().flows(&self.cx) && (self.flows || !self.moving);
        if mode.is_some() {
            self.content = mode;
        }
        if mode != self.mode {
            self.dirty = true;
            self.keep_old |= self.mode == Some(Mode::Open);
            self.opening = mode == Some(Mode::Open);
        }
        self.mode = mode;
        let (radius, gap) = if mode == Some(Mode::Open) { (RADIUS, 0.0) } else { ((size.1 / 2.0).min(24.0), self.top) };
        if mode == Some(Mode::Event) && size.1 > 44.0 {
            self.low = LOW + size.1 - 44.0;
        } else if self.expanded || self.cur[1] <= 44.0 {
            self.low = LOW;
        }
        self.target = [size.0, size.1, radius, gap];
        let ticks = self.shows_the_time();
        if ticks {
            let minute = (self.cx.time / 60.0).floor() as i64;
            if minute != self.minute {
                self.minute = minute;
                self.dirty = true;
            }
        }
        let was_hidden = self.target_alpha == 0.0 && self.alpha == 0.0;
        self.target_alpha = if mode.is_some() { 1.0 } else { 0.0 };
        if mode.is_some() && was_hidden {
            // appearing: start small
            self.cur = [IDLE.0 * 0.6, IDLE.1 * 0.7, IDLE.1 * 0.35, self.top];
            self.speed = [0.0; 4];
        }

        let dt = now.saturating_duration_since(self.last).as_secs_f32().min(0.05);
        self.last = now;
        let k = 1.0 - (-dt * 16.0).exp(); // quick spring-like ease
        // (nothing moved yet: the time since the last look is not part of the movement)
        let first = if self.moving { dt } else { dt.min(0.016) };
        let mut moving = false;
        // never larger than the window is by now
        let room = [self.win.0 - 8.0, self.win.1 - 2.0, f32::MAX, f32::MAX];
        for i in 0..4 {
            let to = self.target[i].min(room[i]);
            if self.cx.calm {
                self.dirty |= self.cur[i] != to;
                (self.cur[i], self.speed[i]) = (to, 0.0);
            } else if (to - self.cur[i]).abs() > 0.3 || self.speed[i].abs() > 20.0 {
                (self.cur[i], self.speed[i]) = spring(self.cur[i], self.speed[i], to, first);
                moving = true;
            } else {
                (self.cur[i], self.speed[i]) = (to, 0.0);
            }
        }
        if self.expanded && !self.was_open {
            self.slide = 0.0; // there is no page yet that it could follow
        }
        if self.slide != 0.0 {
            self.slide -= self.slide * k;
            if self.slide.abs() < 0.02 || self.cx.calm {
                self.slide = 0.0;
            }
            self.dirty = true;
            moving = true;
        }
        // the row of pages: the pill glides to the current one
        if self.tabs.len() != self.shown.len() || self.tabs.iter().zip(&self.shown).any(|(t, p)| t.0 != *p) || (self.expanded && !self.was_open) {
            self.tabs = self.shown.iter().map(|p| (*p, if *p == self.page { 1.0 } else { 0.0 }, 0.0)).collect();
        }
        for (p, at, speed) in &mut self.tabs {
            let to = if *p == self.page { 1.0 } else { 0.0 };
            if (to - *at).abs() > 0.004 || speed.abs() > 0.05 {
                (*at, *speed) = crate::ui::spring(*at, *speed, to, 32.0, first);
                (self.dirty, moving) = (true, true);
            } else {
                (*at, *speed) = (to, 0.0);
            }
        }
        if !self.theme.style.is_clear() {
            self.push = None;
        }
        if let Some((_, at, speed)) = &mut self.push {
            let to = if self.cx.press.is_some() { 1.0 } else { 0.0 };
            if (to - *at).abs() > 0.02 || speed.abs() > 0.2 {
                (*at, *speed) = crate::ui::spring(*at, *speed, to, 38.0, first);
                (self.dirty, moving) = (true, true);
            } else if to == 0.0 {
                self.push = None;
            }
        }
        if turns {
            (self.dirty, moving) = (true, true);
        }
        let light = self.light_goes_on(now);
        if self.dyes(now, dt) {
            (self.dirty, moving) = (true, true);
        }
        if let Some(o) = &mut self.old {
            o.a -= dt / if o.way == 0.0 { 0.10 } else { 0.13 };
            if o.a <= 0.0 {
                self.old = None;
            }
            (self.dirty, moving) = (true, true);
        }
        if !self.expanded || (!moving && self.pointer.is_some_and(|(x, y)| self.hit_pill(x, y))) {
            self.stay = None; // it is on the new page: from now on only that one counts
        }
        let da = self.target_alpha - self.alpha;
        if self.cx.calm {
            self.dirty |= da != 0.0;
            self.alpha = self.target_alpha;
        } else if da.abs() > 0.02 {
            self.alpha += da * (k * 1.4).min(1.0);
            moving = true;
        } else {
            self.alpha = self.target_alpha;
        }
        self.bars_phase += dt;
        if self.cx.playing() {
            // (muted: nobody hears it)
            let loud = if self.cx.volume.is_some_and(|v| v.1) { Some(0.0).filter(|_| cfg!(windows)) } else { self.loud };
            self.beat.step(loud, self.bars_phase, dt);
        }
        // (at rest it is drawn once more: at its exact size, and itself instead of its picture)
        self.dirty |= !moving && self.moving;
        self.moving = moving;
        self.opening &= moving;
        let visible = !(self.alpha == 0.0 && self.mode.is_none());
        if !visible {
            self.content = None;
            self.expanded = false;
        }

        let (opened, closed) = (self.expanded && !self.was_open, !self.expanded && self.was_open);
        self.was_open = self.expanded;
        if closed {
            (self.keys, self.at, self.at_event) = (false, None, None);
            self.stop_typing();
            self.leave_page();
        }

        // frames: 60 a second while moving, perhaps slower when only something on the page or the
        // pill does, and right away when something changed (whatever else wakes the app)
        let every = if moving { Some(FRAME) } else { self.frame_every() };
        if let Some(e) = every {
            self.next_frame = self.next_frame.min(rhythm::next(self.rhythm, now, now, e)); // (it may have begun to move with the last frame)
        }
        let redraw = self.dirty || (every.is_some() && now >= self.next_frame);
        if redraw {
            self.only_moving = !self.dirty && !moving && (self.mode == Some(Mode::Open) || self.only_bars());
            self.changed |= std::mem::take(&mut self.dirty);
            let due = if self.only_moving { self.next_frame } else { now };
            self.next_frame = every.map_or(now + Duration::from_secs(3600), |e| rhythm::next(self.rhythm, due, now, e));
        } else if every.is_none() {
            self.next_frame = now + Duration::from_secs(3600); // nothing moves: no frames due
        }
        let mut wake = self.next_frame;
        let mut soonest = |t: Instant| {
            if t < wake {
                wake = t.max(now + Duration::from_millis(5));
            }
        };
        if light {
            soonest(self.spot_next);
        }
        if let Some(t) = self.dye.none.filter(|_| self.dye.to.is_some()) {
            soonest(t + COVER_COMES);
        }
        if let Some(s) = self.hover_since {
            soonest(s + HOVER_OPEN);
        }
        if let Some(s) = self.leave_since {
            soonest(s + LEAVE_CLOSE);
        }
        if let Some(h) = &self.hud {
            soonest(h.until);
        }
        if let Some(e) = &self.event {
            soonest(e.until);
        }
        if let Some(a) = self.cx.agents.asks.iter().map(|a| a.until).min() {
            soonest(a);
        }
        if let Some(s) = self.cx.agents.working() {
            // (one that has stopped without a word is to be found out also when its clock is not seen)
            let gone = s.time(now);
            soonest(now + if self.agent_second.is_some() { Duration::from_secs(gone.as_secs() + 1) - gone } else { Duration::from_secs(30) });
        }
        if let Some(e) = self.cx.timer.end() {
            soonest(e);
        }
        if self.mode == Some(Mode::Idle) {
            soonest(self.idle.wake(now));
        }
        if let Some(t) = self.idle.wake_glance() {
            soonest(t);
        }
        if let (crate::addon::Shown::Every(every), Some((_, Some(last)))) = (self.task_shown, &self.pinged) {
            // (when it had to wait: something else ends then, and that is a step as well)
            self.ping.into_iter().chain([*last + every]).filter(|t| *t > now).for_each(&mut soonest);
        }
        if let Some(at) = remind::wake(&self.cx) {
            soonest(now + Duration::from_secs_f64((at - self.cx.time).clamp(0.01, 3600.0)));
        }
        if ticks {
            soonest(now + Duration::from_secs_f64(60.05 - self.cx.time.rem_euclid(60.0))); // the clock
        }
        if let Some(d) = self.cx.timer.done {
            soonest(d + DONE_SHOWN);
        }
        if !self.cx.meetings.is_empty() {
            soonest(now + Duration::from_secs(20)); // meetings come and go
        }
        Step { visible, redraw, wake, chime, notice, bells, opened, closed, moving }
    }

    /// The colours in the glass are those of the open page's cover. True: they change just now.
    fn dyes(&mut self, now: Instant, dt: f32) -> bool {
        let clear = self.glass.is_some() && self.theme.style.is_clear();
        // (or of the song whose words are in the closed pill)
        let sings = clear && self.mode == Some(Mode::Live) && self.sung.is_some();
        let open = self.mode == Some(Mode::Open) && clear;
        let page = self.page;
        let mut art = self.pages.iter().find(|p| open && p.id() == page).and_then(|p| p.cover(&self.cx));
        if sings {
            art = self.cx.media.as_ref().and_then(|m| m.art.clone());
        }
        let same = |c: &Option<Cover>, art: &Option<std::sync::Arc<Pixmap>>| match (c, art) {
            (Some(c), Some(a)) => std::sync::Arc::ptr_eq(&c.art, a),
            (None, None) => true,
            _ => false,
        };
        if art.is_some() || !open || page != PageId::Music || self.cx.media.is_none() {
            self.dye.none = None;
        } else if now < *self.dye.none.get_or_insert(now) + COVER_COMES {
            art = self.dye.to.as_ref().map(|c| c.art.clone());
        }
        let d = &mut self.dye;
        if !same(&d.to, &art) {
            // (back again before it was gone: from where it is)
            if d.left > 0.0 && same(&d.from, &art) {
                std::mem::swap(&mut d.from, &mut d.to);
                d.left = 1.0 - d.left;
            } else {
                let new = art.map(|art| Cover { art, size: (0.0, 0.0), colours: None, made: None });
                (d.from, d.left) = (std::mem::replace(&mut d.to, new), 1.0);
            }
            if self.cx.calm {
                d.left = 0.0;
            }
            self.dirty = true;
        }
        if let Some(c) = d.to.as_mut().filter(|_| open || sings) {
            c.size = (self.target[0], self.target[1]);
        }
        let changes = d.left > 0.0;
        d.left = (d.left - dt / DYES).max(0.0);
        if d.left == 0.0 {
            d.from = None;
        }
        changes
    }

    /// What is seen through the notch now, with a cover's colours in it.
    fn seen(&mut self, scale: f32) -> Option<Seen> {
        let g = self.glass.clone()?;
        let (corner, win, t) = (self.corner, self.win.0, self.theme);
        let of = |c: &mut Option<Cover>| c.as_mut().map_or(g.0.clone(), |c| c.sheet(&g, corner, win, scale, &t));
        let to = of(&mut self.dye.to);
        if self.dye.left <= 0.0 {
            return Some(Seen { glass: (to, g.1), next: None });
        }
        let from = of(&mut self.dye.from);
        // (gently at both ends)
        let k = 1.0 - self.dye.left;
        Some(Seen { glass: (from, g.1), next: Some((to, k * k * (3.0 - 2.0 * k))) })
    }

    /// The light in the glass follows the pointer, a little behind it. True: it has not arrived.
    fn light_goes_on(&mut self, now: Instant) -> bool {
        const EVERY: Duration = Duration::from_millis(33);
        if self.theme.style != Style::Glass || self.mode != Some(Mode::Open) {
            self.spot.2 = 0.0;
            return false;
        }
        let f = self.fitted(self.current()).2;
        let on = self.pointer.filter(|(x, y)| self.hits.iter().any(|h| h.rect.contains(*x, *y))).map(|(x, y)| (x / f, y / f));
        let to = if self.cx.press.is_some() { 1.0 } else { 0.7 };
        let there = match on {
            Some((x, y)) => (x - self.spot.0).hypot(y - self.spot.1) < 3.0 && (self.spot.2 - to).abs() < 0.03,
            None => self.spot.2 == 0.0,
        };
        if there {
            return false;
        }
        if now >= self.spot_next {
            self.spot_next = now + EVERY;
            match on {
                Some((x, y)) => {
                    let k = if self.spot.2 == 0.0 { 1.0 } else { 0.6 };
                    self.spot = (self.spot.0 + (x - self.spot.0) * k, self.spot.1 + (y - self.spot.1) * k, self.spot.2 + (to - self.spot.2) * 0.4);
                }
                None => self.spot.2 = if self.spot.2 < 0.1 { 0.0 } else { self.spot.2 * 0.6 },
            }
            self.dirty = true;
        }
        true
    }

    /// For CREATIVE_ISLAND_DEBUG: the animation's state.
    pub fn debug_state(&self) -> String {
        format!("mode {:?} size {:?} -> {:?} alpha {:.3} -> {:.1}", self.mode, self.cur, self.target, self.alpha, self.target_alpha)
    }

    // -- where things are -------------------------------------------------

    /// The pill's rectangle in window points: x, y, width, height, corner radius.
    pub fn pill_rect(&self) -> (f32, f32, f32, f32, f32) {
        let [w, h, r, top] = self.cur;
        ((self.win.0 - w) / 2.0, top, w, h, r)
    }

    /// Whether the pointer at (x, y) (window points) is on the pill as it is drawn.
    pub fn hit_pill(&self, x: f32, y: f32) -> bool {
        if self.alpha < 0.05 || self.content == Some(Mode::Glance) {
            return false; // a glance is only to look at: the program below gets the clicks
        }
        let (px, py, w, h, _) = self.pill_rect();
        // the slim pill is easy to miss: up to the edge of the screen counts too
        let py = if h < IDLE.1 - 2.0 { 0.0 } else { py };
        px <= x && x <= px + w && py <= y && y <= py + h
    }

    /// Whether clicks and the wheel at (x, y) are for this and not for the window below.
    pub fn takes(&self, x: f32, y: f32) -> bool {
        self.hit_pill(x, y) || self.stay.as_ref().is_some_and(|s| s.same_spot(x, y))
    }

    /// Where clicks and touches are for this (the rest is for the window below), and whether the
    /// pointer is over the window but beside that.
    pub fn click_areas(&self) -> (Vec<Rect>, bool) {
        if self.mode.is_none() || self.alpha < 0.05 || self.content == Some(Mode::Glance) {
            return (Vec::new(), false);
        }
        let (x, y, w, h, _) = self.pill_rect();
        let on = self.pointer.is_some_and(|(x, y)| self.takes(x, y));
        let mut all = vec![Rect::new(x, 0.0, w, y + h)];
        if h < IDLE.1 - 2.0 {
            // the slim pill is small for a finger. Not for the mouse: there it is as big as it looks
            let big = Rect::new((self.win.0 - IDLE.0) / 2.0, 0.0, IDLE.0, self.top + IDLE.1);
            if on || !self.pointer.is_some_and(|(x, y)| big.contains(x, y)) {
                all[0] = big;
            }
        } else if y > 0.0 {
            all[0] = Rect::new(x, y, w, h);
        }
        if let Some(s) = &self.stay {
            all.push(Rect::new(s.at.0 - SAME_SPOT, s.at.1 - SAME_SPOT, SAME_SPOT * 2.0, SAME_SPOT * 2.0));
        }
        (all, self.pointer.is_some() && !on && !self.holding() && self.finger.is_none())
    }

    fn on_old_page(&self, x: f32, y: f32) -> bool {
        self.stay.as_ref().is_some_and(|s| (x - self.win.0 / 2.0).abs() <= s.size.0 / 2.0 && (0.0..=s.size.1).contains(&y))
    }

    /// Where the pointer is now (window points), None when it is elsewhere.
    pub fn set_pointer(&mut self, at: Option<(f32, f32)>, now: Instant) {
        let inside = at.is_some_and(|(x, y)| self.hit_pill(x, y) || self.on_old_page(x, y));
        if !inside {
            self.stay = None;
        }
        if (self.expanded || self.event.is_some()) && at != self.pointer {
            // only a control that lights up or goes dark is worth a new frame
            let over = |at: Option<(f32, f32)>| at.and_then(|(x, y)| self.hits.iter().rposition(|h| h.rect.contains(x, y)));
            if over(at) != over(self.pointer) {
                self.dirty = true;
            }
        }
        self.pointer = at;
        if inside != self.inside {
            self.inside = inside;
            if inside {
                self.leave_since = None;
                if self.open_on_hover && matches!(self.mode, Some(Mode::Idle) | Some(Mode::Live)) {
                    self.hover_since = Some(now);
                }
            } else {
                self.hover_since = None;
                if self.expanded {
                    self.leave_since = Some(now);
                }
            }
            self.dirty = true;
        }
    }

    /// The button goes down at (x, y): a slider there follows the pointer from now on.
    pub fn press(&mut self, x: f32, y: f32, shift: bool, e: &mut TextEngine) -> Option<Outcome> {
        (self.held, self.at) = (None, None);
        self.selecting = false;
        (self.grab, self.dragged) = (None, false);
        if self.content == Some(Mode::Event) && hit_at(&self.hits, x, y).is_none() {
            // (all of it but the buttons)
            self.grab = self.event.as_ref().and_then(|e| Some((e.note.as_ref()?.file.clone()?, (x, y))));
        }
        if self.content != Some(Mode::Open) {
            return None;
        }
        let (now, f) = (self.cx.now, self.fitted(self.current()).2);
        let hit = hit_at(&self.hits, x, y).cloned();
        self.gripped = self.page_mut().is_some_and(|p| p.grip((x / f, y / f), now));
        let mut on = false;
        for field in self.fields() {
            if hit.is_none() && field.contains(x / f, y / f) {
                field.press(x / f, y / f, shift, now, e);
                on = true;
            } else if field.focused && hit.is_none() {
                field.focus(false);
            }
        }
        if on {
            // only one at a time
            for field in self.fields() {
                if field.focused && !field.contains(x / f, y / f) {
                    field.focus(false);
                }
            }
            self.selecting = true;
            self.dirty = true;
            return None;
        }
        if let (Some(Action::Shelf(pages::shelf::Do::Open(path))), None) = (hit.as_ref().map(|h| h.action(x, y)), &self.finger) {
            self.grab = Some((path, (x, y)));
        }
        // (what is pressed may show it)
        self.cx.press = hit.as_ref().filter(|h| !h.is_drag()).map(|_| (x / f, y / f));
        self.dirty |= self.cx.press.is_some();
        self.push = hit.as_ref().filter(|h| !h.is_drag()).map(|h| (Rect::new(h.rect.x / f, h.rect.y / f, h.rect.w / f, h.rect.h / f), 0.0, 0.0));
        self.held = hit.filter(|h| h.is_drag());
        self.pull(x, y, e)
    }

    /// The pointer moves to (x, y) with the button down.
    pub fn pull(&mut self, x: f32, y: f32, e: &mut TextEngine) -> Option<Outcome> {
        if self.selecting {
            let f = self.fitted(self.current()).2;
            self.typing_in()?.drag(x / f, y / f, e);
            self.dirty = true;
            return None;
        }
        if let Some((path, _)) = self.grab.take_if(|(_, at)| (x - at.0).hypot(y - at.1) > DRAG) {
            self.dragged = true;
            return Some(Outcome::DragOut(vec![path]));
        }
        if self.gripped {
            let f = self.fitted(self.current()).2;
            if self.page_mut().is_some_and(|p| p.pulled((x / f, y / f))) {
                (self.dragged, self.dirty, self.push) = (true, true, None);
                return None;
            }
        }
        let a = self.held.as_ref()?.action(x, y);
        self.act(a)
    }

    fn page_mut(&mut self) -> Option<&mut Box<dyn Page>> {
        let page = self.page;
        self.pages.iter_mut().find(|p| p.id() == page)
    }

    /// Two fingers go to the side on the touchpad, by so many points. False: nothing there takes that.
    pub fn pan(&mut self, by: f32, now: Instant) -> bool {
        let Some(at) = self.pointer.filter(|_| self.content == Some(Mode::Open)) else { return false };
        let f = self.fitted(self.current()).2;
        let took = self.page_mut().is_some_and(|p| p.pan((at.0 / f, at.1 / f), by / f, now));
        self.dirty |= took;
        took
    }

    /// What has come of something that moved on the page.
    pub fn rests(&mut self, now: Instant) -> Option<Outcome> {
        let page = self.page;
        let what = self.pages.iter_mut().find(|p| p.id() == page)?.rests(now, &mut self.cx);
        self.dirty |= what.is_some();
        what
    }

    /// The button is up again (`done`), or the touch was called off. True when it held a
    /// slider or selected text: then it is no click.
    pub fn release(&mut self, done: bool) -> (bool, Option<Outcome>) {
        let mut what = None;
        self.dirty |= self.cx.press.take().is_some();
        let held = self.held.take().is_some();
        if held {
            self.dirty = true;
            // (all of them: the page may have changed meanwhile)
            for p in &mut self.pages {
                what = p.let_go(done, &mut self.cx).or(what);
            }
        }
        if std::mem::take(&mut self.gripped) {
            let page = self.page;
            if let Some(p) = self.pages.iter_mut().find(|p| p.id() == page) {
                let (moved, came) = p.let_loose(done, &mut self.cx);
                (self.dragged, what) = (self.dragged | moved, came.or(what));
                self.dirty = true;
            }
        }
        self.grab = None;
        (std::mem::take(&mut self.selecting) | std::mem::take(&mut self.dragged) | held, what)
    }

    pub fn finger_down(&mut self, id: u64, at: (f32, f32), e: &mut TextEngine) -> Option<Outcome> {
        if self.finger.is_some() {
            return None; // one at a time
        }
        self.finger = Some(Finger { id, at, last: at, scrolls: false, opens: self.content != Some(Mode::Open) });
        self.press(at.0, at.1, false, e)
    }

    pub fn finger_moves(&mut self, id: u64, at: (f32, f32), e: &mut TextEngine) -> Option<Outcome> {
        let f = self.finger.as_ref().filter(|f| f.id == id)?;
        let (from, last, scrolls, opens) = (f.at, f.last, f.scrolls, f.opens);
        if opens || self.holding() {
            return self.pull(at.0, at.1, e);
        }
        if self.gripped && !scrolls {
            self.pull(at.0, at.1, e);
            if self.dragged {
                return None;
            }
        }
        let (dx, dy) = (at.0 - from.0, at.1 - from.1);
        let begins = dy.abs() >= PULL && dy.abs() > dx.abs() && self.scroll(from, 0.0).is_some();
        if scrolls || begins {
            self.scroll(from, last.1 - at.1);
            if let Some(f) = &mut self.finger {
                (f.last, f.scrolls) = (at, true);
            }
        }
        None
    }

    /// Move the list at this place, if the page has one there (see `Page::scroll`).
    fn scroll(&mut self, at: (f32, f32), by: f32) -> Option<bool> {
        if self.content != Some(Mode::Open) {
            return None;
        }
        let f = self.fitted(self.current()).2;
        let page = self.pages.iter_mut().find(|p| p.id() == self.page)?;
        let moved = page.scroll((at.0 / f, at.1 / f), by / f)?;
        self.dirty |= moved;
        Some(moved)
    }

    /// Called off: the system took the touch for something else.
    pub fn finger_off(&mut self, id: u64) {
        if self.finger.take_if(|f| f.id == id).is_some() {
            self.release(false);
        }
    }

    /// The finger is up again: it moved a slider, swiped to another page or closed the notch
    /// (upwards), or tapped.
    pub fn finger_up(&mut self, id: u64, at: (f32, f32)) -> Option<Outcome> {
        let f = self.finger.take_if(|f| f.id == id)?;
        let (held, what) = self.release(true);
        if held || f.scrolls {
            return what;
        }
        if f.opens && self.content == Some(Mode::Open) {
            return None; // it opened while the finger rested on it
        }
        let (dx, dy) = (at.0 - f.at.0, at.1 - f.at.1);
        if !f.opens && dx.hypot(dy) > SWIPE / 2.0 {
            if dx.abs() >= SWIPE && dx.abs() > dy.abs() * 1.5 {
                self.dirty = true;
                self.turn(if dx < 0.0 { 1 } else { -1 });
            } else if -dy >= SWIPE && !self.pinned {
                self.expanded = false;
                self.dirty = true;
            }
            return None; // it slid: no tap
        }
        let what = self.click(at.0, at.1, true);
        // where touches don't move the pointer it isn't here: that must not close it at once
        self.summoned |= f.opens && self.expanded && !self.inside;
        what
    }

    pub fn holding(&self) -> bool {
        self.held.is_some() || self.selecting
    }

    /// The wheel turns up or down: a list under the pointer moves. At its end the wheel rests,
    /// and only then turns the page.
    pub fn roll(&mut self, turns: f32, now: Instant) {
        let moved = match (self.mode, self.pointer) {
            (Some(Mode::Open), Some(at)) if self.wheel_rest.is_none_or(|t| now >= t) => self.scroll(at, turns * LINES),
            _ => None,
        };
        let resting = self.rolled.is_some_and(|t| now < t + ROLL_REST);
        if moved == Some(true) || (moved == Some(false) && resting) {
            self.rolled = Some(now);
        } else {
            self.wheel(turns, now);
        }
    }

    /// The wheel, in turns of one notch each; forward is towards the next page.
    pub fn wheel(&mut self, turns: f32, now: Instant) {
        if self.mode == Some(Mode::Open) {
            let page = self.page;
            if self.pages.iter_mut().find(|p| p.id() == page).is_some_and(|p| p.wheel(turns)) {
                self.dirty = true;
                return;
            }
        }
        if self.mode != Some(Mode::Open) || self.wheel_rest.is_some_and(|t| now < t) {
            self.wheel = 0.0;
            return;
        }
        if self.wheel * turns < 0.0 {
            self.wheel = 0.0;
        }
        self.wheel += turns;
        if self.wheel.abs() >= 0.999 {
            self.turn(self.wheel.signum() as i32);
            self.wheel = 0.0;
            self.wheel_rest = Some(now + WHEEL_REST);
        }
    }

    /// A click or tap at (x, y), window points.
    pub fn click(&mut self, x: f32, y: f32, touch: bool) -> Option<Outcome> {
        self.dirty = true;
        match self.content {
            Some(Mode::Open) => {
                if let Some(h) = hit_at(&self.hits, x, y) {
                    let a = h.action(x, y);
                    let by = if let Action::Turn(by) = a { Some(by) } else { None };
                    let what = self.act(a);
                    if let Some(s) = &mut self.stay {
                        s.by = by;
                    }
                    return what;
                }
                if !self.hit_pill(x, y) && self.takes(x, y) {
                    let by = self.stay.as_ref().and_then(|s| s.by);
                    if let Some(by) = by {
                        self.turn(by);
                        if let Some(s) = &mut self.stay {
                            s.by = Some(by);
                        }
                    }
                    return None;
                }
                if !self.pinned && !touch && !self.hit_pill(x, y) {
                    self.expanded = false;
                }
                None
            }
            Some(Mode::Event) => {
                let mut what = hit_at(&self.hits, x, y).map(|h| h.action(x, y));
                if what.is_none() && self.event.as_ref().is_some_and(|e| e.agent.is_some()) {
                    what = Some(Action::GoTo(PageId::Agents)); // (a question can't be waved away: someone waits)
                }
                self.answer(what)
            }
            _ if self.cx.timer.done.is_some() => {
                self.cx.timer.done = None;
                None
            }
            _ => {
                self.hover_since = None;
                self.open();
                None
            }
        }
    }

    /// The message has been clicked, or this button of it.
    fn answer(&mut self, what: Option<Action>) -> Option<Outcome> {
        self.event = None;
        if let Some(Action::AddOn(d)) = what {
            if pages::addon::from_afar(d, &mut self.cx) {
                self.open();
                self.page = PageId::AddOn;
            }
            return None;
        }
        if let Some(Action::GoTo(p)) = what {
            self.open();
            self.page = p;
        }
        self.act(what?)
    }

    fn act(&mut self, a: Action) -> Option<Outcome> {
        self.dirty = true;
        if let Action::Agents(pages::agents::Do::Always(id)) = a {
            return self.cx.agents.answer_always(self.cx.now, id).map(Outcome::AllowAlways);
        }
        if self.cx.act(&a) {
            return None;
        }
        match a {
            Action::GoTo(p) => self.go(p),
            Action::Turn(by) => self.turn(by),
            Action::Unpin => self.toggle_pin(),
            Action::Silence => return Some(Outcome::Silence),
            Action::Settings(s) => return self.done(Some(Outcome::Settings(s))),
            Action::OpenApp(id) => return Some(Outcome::OpenApp(id)),
            Action::After(a) => return Some(Outcome::After(a)),
            Action::Back => return self.done(Some(Outcome::Back)),
            a => {
                let i = self.pages.iter().position(|p| p.id() == self.page)?;
                let out = self.pages[i].act(a, &mut self.cx);
                return self.done(out);
            }
        }
        None
    }

    /// Do the shell's part of what a page asks for; the rest is for the app.
    fn done(&mut self, out: Option<Outcome>) -> Option<Outcome> {
        match out {
            Some(Outcome::Settings(_)) => (self.expanded, self.pinned) = (false, false), // (or it would cover them)
            Some(Outcome::OpenUrl(_) | Outcome::Panel(_) | Outcome::Pick(_) | Outcome::OpenPath(_) | Outcome::Start(_)) => self.expanded = false,
            // (what Windows shows then is not to be covered)
            Some(Outcome::TaskManager | Outcome::Control(crate::control::Do::Cast | crate::control::Do::Project)) => self.expanded = false,
            Some(Outcome::GoTo(p)) => {
                self.go(p);
                return None;
            }
            Some(Outcome::Back) => {
                if self.pinned {
                    self.go(self.before);
                } else {
                    (self.expanded, self.summoned) = (false, false);
                }
                return None;
            }
            _ => {}
        }
        out
    }

    // -- drawing ----------------------------------------------------------

    /// Paint the pill. Only the area around it (now and last time) is cleared and painted;
    /// that area is returned (points: x, y, width, height) so only it needs to go to screen.
    pub fn draw(&mut self, p: &mut Painter, whole: bool) -> (f32, f32, f32, f32) {
        if std::mem::take(&mut self.only_moving) && !whole && self.drawn.is_some() {
            if let Some(r) = self.draw_part(p) {
                return r;
            }
        }
        self.beneath.clear();
        // (a window that is painted as a whole may just have got its picture: there is nothing old on it)
        if std::mem::take(&mut self.keep_old) && !whole && self.painted.4 > 0.0 {
            let way = if self.mode == Some(Mode::Open) { if self.slide < 0.0 { -1.0 } else { 1.0 } } else { 0.0 };
            self.old = Some(Old { what: p.pm.as_ref().to_owned(), part: inner(self.painted), a: 1.0, way });
        }
        self.painted = self.pill_rect();
        let now = if self.alpha > 0.01 {
            let (x, y, w, h, _) = self.pill_rect();
            Some((x - 10.0, 0.0, w + 20.0, y + h + 14.0)) // with the shadow
        } else {
            None
        };
        let damage = match (now, self.drawn) {
            (Some(a), Some(b)) => union(a, b),
            (Some(a), None) | (None, Some(a)) => a,
            (None, None) => (0.0, 0.0, 0.0, 0.0),
        };
        self.drawn = now;
        p.clear(damage);
        // (what is told is how it is once it stands still)
        let tells = self.listened && !self.moving;
        p.text.said = tells.then(Vec::new);
        self.paint(p, false);
        self.draw_old(p);
        if tells {
            self.said = p.text.said.take();
        }
        damage
    }

    /// Make the picture of the page as it will be, once.
    fn keep_still(&mut self, p: &mut Painter) {
        let changed = std::mem::take(&mut self.changed);
        if !changed && self.still.as_ref().is_some_and(|s| s.page == self.page && s.scale == p.scale && (s.what.width(), s.what.height()) == (p.pm.width(), p.pm.height())) {
            return;
        }
        let Some(mut what) = Pixmap::new(p.pm.width(), p.pm.height()) else { return };
        let cur = std::mem::replace(&mut self.cur, self.target);
        self.draw_open(&mut Painter::new(what.as_mut(), p.scale, p.text), 1.0);
        self.cur = cur;
        // (they belong to that picture)
        self.under.clear();
        self.still = Some(Still { page: self.page, scale: p.scale, what, hits: std::mem::take(&mut self.hits), fields: std::mem::take(&mut self.fields) });
    }

    /// Paint only what moves by itself on the page, when the page says where that is.
    fn draw_part(&mut self, p: &mut Painter) -> Option<(f32, f32, f32, f32)> {
        if self.mode == Some(Mode::Live) {
            if self.glass.is_some() {
                return None; // (there it has not; all of the pill is soon painted)
            }
            // the pill has one colour behind them
            let (x, y, w, h, _) = self.pill_rect();
            let r = (x + w - 28.5, y + h / 2.0 - 8.0, 19.0, 16.0);
            p.round_rect(r.0, r.1, r.2, r.3, 0.0, self.theme.pill, 1.0);
            self.bars(p, x + w - BARS_END, y + h / 2.0 - 7.0, 14.0, 1.0, self.theme.good);
            return Some(r);
        }
        let (x, y, w, _, _) = self.pill_rect();
        let (_, _, f) = self.fitted(self.current());
        let (pw, ph) = self.framed(self.current(), self.current().size(&self.cx));
        let area = page_area(self.current(), self.rim(self.current()), (x + w / 2.0) / f - pw / 2.0, y / f, pw, ph);
        let rects = self.current().moving_parts(&self.cx, area);
        let grounds = self.current().grounds(&self.cx, area);
        // (one that began or ended needs the page around it, too)
        if self.current().spinners(&self.cx).len() != self.under.len() {
            return None;
        }
        if rects.is_empty() && self.under.is_empty() && self.current().apart() {
            return Some((0.0, 0.0, 0.0, 0.0));
        }
        let mut all = std::mem::take(&mut self.parts);
        all.resize_with(rects.len(), || Pixmap::new(1, 1).expect("not empty"));
        self.in_part = true;
        let done = rects.into_iter().zip(&mut all).map(|(r, to)| self.draw_rect(p, f, r, &grounds, to, area)).collect::<Option<Vec<_>>>();
        self.in_part = false;
        self.parts = all;
        let turned = self.turn_rings(p, f);
        p.changed = done?.into_iter().chain(turned).collect();
        p.changed.iter().copied().reduce(union)
    }

    /// Keep what is behind the page's rings, and draw them. After the rest of the page.
    fn begin_turning(&mut self, p: &mut Painter, f: f32, a: f32) {
        let half = SPINNER / 2.0;
        self.under = self.current().spinners(&self.cx).into_iter().filter_map(|(x, y)| Under::keep(p, f, (x, y), half)).collect();
        self.draw_rings(p, f, a);
    }

    /// The next place of the rings; everything else stays. Returns where, for each.
    fn turn_rings(&mut self, p: &mut Painter, f: f32) -> Vec<(f32, f32, f32, f32)> {
        for u in &self.under {
            u.put_back(p);
        }
        self.draw_rings(p, f, 1.0);
        let s = p.scale;
        self.under.iter().map(|u| (u.at.0 as f32 / s, u.at.1 as f32 / s, u.what.width() as f32 / s, u.what.height() as f32 / s)).collect()
    }

    fn draw_rings(&self, p: &mut Painter, f: f32, a: f32) {
        const TURNS: f64 = 1.1; // in a second
        let angle = (self.last.saturating_duration_since(self.born).as_secs_f64() * TURNS).fract() as f32 * 360.0;
        for u in &self.under {
            let (x, y) = u.middle;
            p.arc(x * f, y * f, 7.0 * f, angle, 270.0, 2.0 * f, self.theme.accents.control, a);
        }
    }

    /// Paint what is inside `r`, in the page's own measures (`f` to a window point).
    fn draw_rect(&mut self, p: &mut Painter, f: f32, r: Rect, grounds: &[Rect], part: &mut Pixmap, area: Rect) -> Option<(f32, f32, f32, f32)> {
        // whole pixels, inside the window
        let full = p.pm.width() as usize;
        let (x0, y0, w, h) = pixels(p, f, r)?;
        if (part.width() as usize, part.height() as usize) == (w, h) {
            part.data_mut().fill(0);
        } else {
            *part = Pixmap::new(w as u32, h as u32)?;
        }
        let at = (x0 as i32, y0 as i32);
        if self.current().apart() {
            let ground = grounds.iter().copied().find(|g| pixels(p, f, *g).is_some_and(|(x, y, gw, gh)| x <= x0 && y <= y0 && x0 + w <= x + gw && y0 + h <= y + gh));
            let b = self.keep_beneath(p, f, ground.unwrap_or(r))?;
            let (wide, dx, dy) = (b.what.width() as usize, x0 - b.at.0, y0 - b.at.1);
            for (i, row) in part.data_mut().chunks_exact_mut(w * 4).enumerate() {
                let from = ((dy + i) * wide + dx) * 4;
                row.copy_from_slice(b.what.data().get(from..from + w * 4)?);
            }
            self.draw_over(&mut Painter::part(part.as_mut(), at, p.scale * f, p.text), f, area);
        } else {
            self.paint(&mut Painter::part(part.as_mut(), at, p.scale, p.text), true);
        }
        let to = p.pm.data_mut();
        for (i, row) in part.data().chunks_exact(w * 4).enumerate() {
            let at = ((y0 + i) * full + x0) * 4;
            to[at..at + w * 4].copy_from_slice(row);
        }
        let s = p.scale;
        Some((x0 as f32 / s, y0 as f32 / s, w as f32 / s, h as f32 / s))
    }

    /// The light under the pointer, and what gives way there: for a page of glass.
    #[allow(clippy::type_complexity)]
    fn light_and_push(&self) -> (Option<(f32, f32, f32)>, Option<(Rect, f32)>) {
        if !self.theme.style.is_clear() {
            return (None, None);
        }
        (Some(self.spot).filter(|s| s.2 > 0.0), self.push.map(|(r, k, _)| (r, k)))
    }

    /// The picture of what stands still in `r`, made once.
    fn keep_beneath(&mut self, p: &mut Painter, f: f32, r: Rect) -> Option<&Beneath> {
        let (x, y, w, h) = pixels(p, f, r)?;
        let look = self.current().behind(&self.cx);
        self.beneath.retain(|b| b.look == look);
        let there = self.beneath.iter().position(|b| b.part == r && b.at == (x, y) && (b.what.width(), b.what.height()) == (w as u32, h as u32));
        let i = match there {
            Some(i) => i,
            None => {
                let mut what = Pixmap::new(w as u32, h as u32)?;
                let (hits, fields) = (self.hits.clone(), self.fields.clone());
                self.cx.only_still = true;
                self.paint(&mut Painter::part(what.as_mut(), (x as i32, y as i32), p.scale, p.text), true);
                self.cx.only_still = false;
                (self.hits, self.fields) = (hits, fields);
                self.beneath.push(Beneath { part: r, at: (x, y), look, what });
                self.beneath.len() - 1
            }
        };
        self.beneath.get(i)
    }

    /// What moves on the page, and the arrows beside it: they lie above. In the page's own measures.
    fn draw_over(&mut self, p: &mut Painter, f: f32, area: Rect) {
        let theme = self.theme;
        p.behind = self.back();
        let mut ui = Ui::new(p, &theme, 1.0, self.pointer.map(|(x, y)| (x / f, y / f)));
        (ui.spot, ui.push) = self.light_and_push();
        let page = self.page;
        if let Some(p) = self.pages.iter_mut().find(|p| p.id() == page) {
            p.draw_moving(&mut ui, &self.cx, area);
        }
        if self.arrows == Arrows::Sides && self.in_row(self.current()) {
            let side = self.rim(self.current()).side;
            let (left, right, cy, d) = side_arrows(area.x - side, area.w + 2.0 * side, area);
            // (most parts are beside neither)
            if [left, right].iter().any(|x| ui.p.shows(x - d / 2.0 - 1.0, cy - d / 2.0 - 1.0, d + 2.0, d + 2.0)) {
                arrows(&mut ui, (left, right, cy, d));
            }
        }
        self.draw_spot(p, f, 1.0);
    }

    fn paint(&mut self, p: &mut Painter, whole: bool) {
        self.hits.clear();
        self.fields.clear();
        if self.alpha <= 0.01 {
            return;
        }
        let alpha = self.alpha;
        let (x, y, w, h, r) = self.pill_rect();
        // the content fades in once the pill has (nearly) its new size
        let (tw, th) = (self.target[0], self.target[1]);
        let off = ((tw - w).abs() / tw.max(1.0)).max((th - h).abs() / th.max(1.0));
        let page = self.mode == Some(Mode::Open) && self.content == self.mode;
        let a = if self.flows || page && !self.opening {
            alpha
        } else if page {
            // early, while it grows: what is already inside is to be seen
            let k = ((1.0 - off - 0.25) / 0.5).clamp(0.0, 1.0);
            alpha * k * k * (3.0 - 2.0 * k)
        } else {
            alpha * (1.0 - off * 2.0).max(0.0)
        };
        let cut = self.content == Some(Mode::Open) && a > 0.02 && ((tw - w).abs() > 0.5 || (th - h).abs() > 0.5);
        // from the black pill to the notch: how far it is open
        if self.mode == Some(Mode::Open) {
            self.reach = (th - LOW).clamp(10.0, 60.0); // (a low page is open sooner)
        }
        let open = ((h - self.low) / self.reach).clamp(0.0, 1.0);
        let tint = if open > 0.0 {
            let page = self.page;
            self.pages.iter_mut().find(|p| p.id() == page).and_then(|p| p.tint(&self.cx))
        } else {
            None
        };
        // without a gap above, it hangs from the edge of the screen: flat at the top
        let flush = self.top < 0.5;
        let top_r = if flush { 0.0 } else { r * (1.0 - open) };
        let glass = self.seen(p.scale);
        if open > 0.0 || glass.is_some() {
            let part = if cut { NotchPart::Inside } else { NotchPart::All };
            p.notch_shape(x, y, w, h, top_r, r, self.look(open, tint, glass.as_ref()), part);
        } else if h > 40.0 {
            // soft shadow under a message
            for (i, a) in [(6.0, 0.05), (3.0, 0.08)] {
                p.round_rect(x - i, y, w + 2.0 * i, h + i * 1.6, r + i, BLACK, a * alpha);
            }
        }
        if open == 0.0 && glass.is_none() {
            // (the upper corners are then above the window)
            let (y, h) = if flush { (y - r, h + r) } else { (y, h) };
            let edge = self.theme.pill_edge_alpha;
            if edge > 0.0 {
                // a light pill would be lost on a white window
                if self.cur[1] <= 40.0 {
                    for (i, a) in [(4.0, 0.04), (2.0, 0.07)] {
                        p.round_rect(x - i, y, w + 2.0 * i, h + i * 1.5, r + i, BLACK, a * alpha);
                    }
                }
                p.round_rect(x - 0.75, y - 0.75, w + 1.5, h + 1.5, r + 0.75, self.theme.edge, edge * alpha);
            }
            p.round_rect(x, y, w, h, r, self.theme.pill, alpha);
        }
        self.draw_agent_edge(p);
        let Some(content) = self.content else { return };
        // while it grows: a picture of the page, made before anything has moved far
        let grows = content == Mode::Open && self.mode == self.content && ((tw - w).abs() > 0.5 || (th - h).abs() > 0.5) && !whole && !self.flows;
        if grows {
            self.keep_still(p);
        } else {
            self.still = None;
        }
        if a <= 0.02 {
            return;
        }
        match content {
            Mode::Idle => {
                let w = self.draw_signs(p, x, y, w, h, a);
                self.draw_idle(p, x, y, w, h, a);
            }
            Mode::Glance => self.draw_glance(p, x, y, w, h, a),
            Mode::Live => {
                let w = self.draw_signs(p, x, y, w, h, a);
                self.draw_live(p, x, y, w, h, a);
            }
            Mode::Hud => self.draw_hud(p, x, y, w, h, a),
            Mode::Event => {
                self.draw_event(p, x, y, w, h, a);
                self.find_spot();
                self.draw_spot(p, 1.0, a);
            }
            Mode::Open => {
                // the page has its final size at once: cut it off where the notch still grows
                match &self.still {
                    Some(s) => {
                        self.hits.clone_from(&s.hits);
                        self.fields.clone_from(&s.fields);
                        // (it comes down into its place)
                        let lift = if self.opening { 8.0 * (1.0 - a) } else { 0.0 };
                        let down = ((self.cur[3] - self.target[3] - lift) * p.scale).round() as i32;
                        let soft = |to: f32, at: f32| 28.0 * ((to - at) / to.max(1.0) * 6.0).clamp(0.0, 1.0);
                        p.lay(&s.what, (x, w, y + h), down, a, (soft(tw, w), soft(th, h)));
                    }
                    None => self.draw_open(p, a),
                }
                if let Some(o) = self.old.as_ref().filter(|o| o.way != 0.0 && !whole) {
                    let (now, old) = (inner((x, y, w, h, r)), o.part);
                    // (the row of pages stays as it is, and so does the line below)
                    let (x0, x1) = (now.x.max(old.x), (now.x + now.w).min(old.x + old.w));
                    let (y0, y1) = (y + HEADER, (now.y + now.h).min(old.y + old.h).min(y + h - FOOTER));
                    p.fade(&o.what, (x0, y0, (x1 - x0).max(0.0), (y1 - y0).max(0.0)), -16.0 * o.way * (1.0 - o.a), (2.0 * o.a - 1.0).max(0.0));
                }
                if cut && open > 0.0 {
                    p.notch_shape(x, y, w, h, top_r, r, self.look(open, tint, glass.as_ref()), NotchPart::Rim);
                }
            }
        }
    }

    /// The page that was open, as it goes: inside what is left of the notch.
    fn draw_old(&self, p: &mut Painter) {
        let Some(o) = self.old.as_ref().filter(|o| o.way == 0.0) else { return };
        let (now, old) = (inner(self.pill_rect()), o.part);
        let (x0, x1) = (now.x.max(old.x), (now.x + now.w).min(old.x + old.w));
        p.fade(&o.what, (x0, now.y, (x1 - x0).max(0.0), now.h.min(old.h)), 0.0, o.a * o.a);
    }

    /// The notch's colours, from the closed pill (0) to fully open (1).
    fn look<'a>(&self, open: f32, tint: Option<Rgb>, seen: Option<&'a Seen>) -> NotchLook<'a> {
        let t = &self.theme;
        let glass = t.style.is_clear();
        // glass goes from dark at the screen's edge to a smoky grey. (Where nobody knows what is
        // behind it, it is solid.)
        let (top, bottom) = if t.style == Style::Glass { if t.is_dark() { (t.bg_top, blend(t.bg_bottom, WHITE, 0.08)) } else { (blend(t.bg_top, BLACK, 0.03), blend(t.bg_bottom, BLACK, 0.05)) } } else { (t.bg_top, t.bg_bottom) };
        // weak enough for every text on it; and only glass takes on a colour. (Not on top of a cover's, nor in
        // one step while that goes)
        let has_cover = self.glass.is_some() && self.cx.media.as_ref().is_some_and(|m| m.art.is_some());
        let tint = tint.filter(|_| glass && self.dye.to.is_none() && !has_cover);
        let dyed = |c: Rgb, much: f32| tint.map_or(c, |t| (c.0 + (t.0 - c.0) * much, c.1 + (t.1 - c.1) * much, c.2 + (t.2 - c.2) * much));
        let part = |from: f32, to: f32| from + (to - from) * open;
        let mix = |c: Rgb| (part(t.pill.0, c.0), part(t.pill.1, c.1), part(t.pill.2, c.2));
        // (the closed pill is darker: its signs have strong colours)
        // (its own colour is only to be seen when it takes on that of a record's cover)
        let much = if tint.is_some() { (part(0.55, 0.86), part(0.55, 0.94)) } else { (part(0.55, 1.0), part(0.55, 1.0)) };
        let through = seen.map(|s| {
            let (sheet, at) = &s.glass;
            Through { sheet, at: (at.0 - self.corner.0, at.1 - self.corner.1), much, next: s.next.as_ref().map(|(n, k)| (n.as_ref(), *k)) }
        });
        let edge_a = if through.is_some() && t.style == Style::Gradient { 0.16 } else if through.is_some() { if t.is_dark() { part(0.40, 0.66) } else { 0.95 } } else { part(t.pill_edge_alpha, t.edge_alpha) };
        NotchLook {
            glass: through,
            top: mix(dyed(top, 0.08)), bottom: mix(dyed(bottom, 0.16)), edge: if seen.is_some() { WHITE } else { t.edge }, edge_a, shadow: self.shade, a: self.alpha,
        }
    }

    /// What is behind an open page, for the edges of the tiles on it.
    fn back(&mut self) -> Option<Back> {
        let mut g = self.glass.clone().filter(|_| self.theme.style.is_clear())?;
        if let Some((_, _, s)) = self.dye.to.as_ref().and_then(|c| c.made.as_ref()).filter(|m| std::sync::Arc::ptr_eq(&m.0, &g.0)) {
            g.0 = s.clone();
        }
        let page = self.page;
        let tint = self.pages.iter_mut().find(|p| p.id() == page).and_then(|p| p.tint(&self.cx));
        let seen = Seen { glass: g, next: None };
        let l = self.look(1.0, tint, Some(&seen));
        let t = l.glass?;
        Some(Back { at: t.at, much: (t.much.0 + t.much.1) / 2.0, own: blend(l.top, l.bottom, 0.5), sheet: seen.glass.0.clone() })
    }

    /// Four little bars bouncing to the music.
    fn bars(&self, p: &mut Painter, x: f32, y: f32, h: f32, a: f32, rgb: Rgb) {
        let high = if self.cx.playing() { self.beat.high() } else { [0.3; 4] };
        for (i, v) in high.into_iter().enumerate() {
            let bh = (h * v).max(3.0);
            p.round_rect(x + i as f32 * 4.5, y + (h - bh) / 2.0, 2.6, bh, 1.3, rgb, a);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn art(&self, p: &mut Painter, x: f32, y: f32, size: f32, radius: f32, a: f32) {
        match self.cx.media.as_ref().and_then(|m| m.art.clone()) {
            Some(img) => p.image(&img, x, y, size, radius, a),
            None => {
                p.round_rect(x, y, size, size, radius, (0.22, 0.22, 0.24), a);
                let s = size * 0.6;
                p.icon(Icon::Note, x + (size - s) / 2.0, y + (size - s) / 2.0, s, WHITE, a);
            }
        }
    }

    /// Who uses the camera or the microphone has a sign at the pill's end; a dot on the slim one. Returns how much
    /// of the pill is left for the rest.
    fn draw_signs(&self, p: &mut Painter, x: f32, y: f32, w: f32, h: f32, a: f32) -> f32 {
        let (all, wide) = self.signs();
        if all.is_empty() {
            return w;
        }
        if h < 14.0 {
            for (i, (_, rgb)) in all.iter().enumerate() {
                p.circle(x + w - 9.0 - 8.0 * i as f32, y + h / 2.0, 2.4, *rgb, a);
            }
            return w;
        }
        // (without a clock there is nothing beside them)
        let from = if self.clock || self.content == Some(Mode::Live) { x + w - wide - 4.0 } else { x + (w - all.len() as f32 * SIGN) / 2.0 };
        for (i, (icon, rgb)) in all.iter().enumerate() {
            p.icon(*icon, from + SIGN * i as f32 + 1.5, y + h / 2.0 - 7.0, 14.0, *rgb, a);
        }
        w - wide
    }

    /// At rest: the clock, the eyes, or one fading into the other. Nothing on the slim pill.
    fn draw_idle(&self, p: &mut Painter, x: f32, y: f32, w: f32, h: f32, a: f32) {
        if self.idle.face() == Face::Slim || !self.clock {
            return;
        }
        let (cx, cy, rgb) = (x + w / 2.0, y + h / 2.0, self.theme.text);
        let eyes = self.idle.eyes(self.cx.now);
        if eyes < 1.0 {
            p.text(&clock_time(self.cx.time), cx, cy - 8.75, 10.5, true, rgb, a * (1.0 - eyes), None, Align::Center);
        }
        if eyes > 0.0 {
            self.idle.draw_eyes(p, cx, cy, self.cx.now, rgb, a * eyes);
        }
    }

    /// Over a full-screen program: one thing, for a moment.
    fn draw_glance(&self, p: &mut Painter, x: f32, y: f32, w: f32, h: f32, a: f32) {
        let (cx, cy, th) = (x + w / 2.0, y + h / 2.0, &self.theme);
        let with_icon = |p: &mut Painter, icon: Icon, text: &str, rgb: Rgb| {
            let left = cx - (22.0 + p.text_width(text, 10.5, true)) / 2.0;
            p.icon(icon, left, cy - 8.0, 16.0, rgb, a);
            p.text(text, left + 22.0, cy - 8.0, 10.5, true, rgb, a, None, Align::Left);
        };
        // (it may have ended while the pill fades away)
        match (self.idle.glance(), self.cx.battery, self.cx.timer.left(self.cx.now)) {
            (Some(Glance::Battery), Some((level, charging)), _) => {
                with_icon(p, Icon::Battery(charging), &tf("percent", &[("n", &(level * 100.0).round().to_string())]), th.text)
            }
            (Some(Glance::Focus), _, Some(left)) => {
                let (icon, rgb) = self.timer_look();
                with_icon(p, icon, &mmss(left + 0.99), rgb)
            }
            (Some(Glance::Tasks), _, _) => {
                let (done, all) = self.cx.tasks.count(self.cx.time);
                with_icon(p, Icon::Check, &format!("{done}/{all}"), th.good)
            }
            (Some(Glance::Water), _, _) => {
                with_icon(p, Icon::Drop, &self.cx.water.litres(self.cx.water.today(self.cx.time)), th.text)
            }
            (Some(Glance::Time), _, _) => {
                p.text(&clock_time(self.cx.time), cx, cy - 8.75, 10.5, true, th.text, a, None, Align::Center);
            }
            _ => {}
        }
    }

    /// Orange while the timer runs, green for a break, grey while paused.
    fn timer_look(&self) -> (Icon, Rgb) {
        let (timer, th) = (&self.cx.timer, &self.theme);
        if timer.paused() {
            (Icon::Pause, th.pill_dim)
        } else if timer.pomodoro().is_some_and(|p| p.phase != Phase::Focus) {
            (Icon::Alarm, th.good)
        } else {
            (Icon::Alarm, th.alarm)
        }
    }

    fn draw_live(&self, p: &mut Painter, x: f32, y: f32, w: f32, h: f32, a: f32) {
        let (now, th) = (self.cx.time, &self.theme);
        let (l, r, cy) = (x + 9.0, x + w - 11.0, y + h / 2.0);
        if self.cx.timer.done.is_some() {
            p.icon(Icon::Alarm, l, cy - 8.0, 16.0, th.alarm, a);
            p.text(t("timer.done"), r, cy - 8.0, 10.0, true, th.alarm, a, None, Align::Right);
        } else if let Some(e) = self.meeting() {
            p.icon(Icon::Calendar, l, cy - 8.0, 16.0, th.info, a);
            let begun = now >= e.start;
            let soon = |mins: i64| tf("meeting.in_min", &[("m", &mins.to_string())]);
            let (label, rgb) = match () {
                _ if !begun => (soon(((e.start - now) / 60.0).ceil() as i64), th.text),
                _ if e.link.is_empty() => (t("meeting.now").to_string(), th.good),
                _ => (t("meeting.join").to_string(), th.good),
            };
            let lw = p.text(&label, r, cy - 8.0, 10.0, true, rgb, a, None, Align::Right);
            // the way to its start; as long at 9 minutes as at 10
            let bx = l + 25.0;
            let bw = r - lw.max(p.text_width(&soon(10), 10.0, true)) - 10.0 - bx;
            let done = (1.0 - (e.start - now) / MEETING_SOON).clamp(0.0, 1.0) as f32;
            p.round_rect(bx, cy - 2.5, bw, 5.0, 2.5, th.text, 0.22 * a);
            p.round_rect(bx, cy - 2.5, (bw * done).max(5.0), 5.0, 2.5, if begun { th.good } else { th.info }, a);
        } else if let Some(left) = self.cx.timer.left(self.cx.now) {
            let (icon, rgb) = self.timer_look();
            p.icon(icon, l, cy - 8.0, 16.0, rgb, a);
            let time = p.text(&mmss(left + 0.99), r, cy - 8.0, 10.5, true, rgb, a, None, Align::Right);
            if let Some(step) = self.cx.timer.pomodoro() {
                // (a little smaller where the system's font is a wide one)
                let (word, room) = (phase_word(step.phase), r - l - 31.0 - time);
                let size = (10.0 * (room - 1.0) / p.text_width(word, 10.0, true).max(1.0)).clamp(8.0, 10.0);
                p.text(word, l + 23.0, cy - 5.0 - 0.3 * size, size, true, rgb, a, Some(room), Align::Left);
            }
        } else if self.cx.timer.stopwatch.running() {
            p.icon(Icon::Alarm, l, cy - 8.0, 16.0, th.alarm, a);
            let time = mmss(self.cx.timer.stopwatch.read(self.cx.now));
            p.text(&time, r, cy - 8.0, 10.5, true, th.alarm, a, None, Align::Right);
        } else if let Some(s) = self.agent_in_pill() {
            p.icon(Icon::Prompt, l, cy - 8.0, 16.0, th.alarm, a);
            let time = p.text(&mmss(s.time(self.cx.now).as_secs_f64()), r, cy - 8.0, 10.5, true, th.alarm, a, None, Align::Right);
            p.text(s.tool.name(), l + 24.0, cy - 8.0, 10.0, true, th.text, a, Some(r - l - 34.0 - time), Align::Left);
        } else if let Some(task) = self.task_in_pill() {
            pages::addon::pill(p, th, task, self.cx.addon.since(self.cx.time), (l, r, cy), self.pings(), a);
        } else if let Some(s) = &self.sung {
            self.art(p, x + 8.0, cy - 12.0, 24.0, 6.0, a);
            self.bars(p, x + w - BARS_END, cy - 7.0, 14.0, a, th.good);
            let place = Rect::new(x + 42.0, y, w - 42.0 - BARS_END - 10.0, h);
            let k = if s.before.is_some() { self.cx.now.saturating_duration_since(s.since).as_secs_f32() / TURNS.as_secs_f32() } else { 1.0 };
            let left = (1.0 - k.clamp(0.0, 1.0)).powi(3);
            let Some(before) = s.before.as_ref().filter(|_| left > 0.0) else {
                song_line(p, &s.text, place, 0.0, th.text, a);
                return;
            };
            // the old ones go up and the new ones come from below, inside the pill
            p.below(place.x, y, place.w, h, y, |p| {
                song_line(p, before, place, (left - 1.0) * h * 0.7, th.text, a * (2.0 * left - 1.0).max(0.0));
                song_line(p, &s.text, place, left * h * 0.7, th.text, a * (1.0 - left));
            });
        } else {
            self.art(p, l - 2.0, cy - 9.0, 18.0, 5.0, a);
            self.bars(p, x + w - BARS_END, cy - 7.0, 14.0, a, th.good);
        }
    }

    fn draw_hud(&self, p: &mut Painter, x: f32, y: f32, w: f32, h: f32, a: f32) {
        let Some(hud) = &self.hud else { return };
        let th = &self.theme;
        let cy = y + h / 2.0;
        let rgb = match hud.tone {
            Tone::Plain => th.text,
            Tone::Good => th.good,
            Tone::Bad => th.accents.calendar,
        };
        let Some(level) = hud.level else {
            // (sign and words in the middle together)
            let room = w - 60.0;
            let size = (10.0 * room / p.text_width(&hud.label, 10.0, true).max(1.0)).clamp(7.0, 10.0);
            let words = p.text_width(&hud.label, size, true).min(room);
            let left = x + (w - words - 26.0) / 2.0;
            p.icon(hud.icon, left, cy - 8.0, 16.0, rgb, a);
            p.text(&hud.label, left + 26.0, cy - crate::ui::widgets::line_height(size) / 2.0, size, true, th.text, a, Some(room), Align::Left);
            return;
        };
        p.icon(hud.icon, x + 14.0, cy - 8.0, 16.0, rgb, a);
        let mut bx = x + 42.0;
        if !hud.label.is_empty() {
            bx += p.text(&hud.label, bx, cy - 8.0, 10.0, true, rgb, a, Some(w - 134.0), Align::Left) + 10.0;
        }
        let bw = x + w - 52.0 - bx;
        p.round_rect(bx, cy - 3.0, bw, 6.0, 3.0, th.text, 0.22 * a);
        let lvl = (level.clamp(0.0, 100.0) / 100.0) as f32;
        if lvl > 0.0 {
            p.round_rect(bx, cy - 3.0, (bw * lvl).max(6.0), 6.0, 3.0, rgb, a);
        }
        p.text(&format!("{}", level.round() as i64), x + w - 16.0, cy - 8.0, 10.0, true, th.pill_dim, a, None, Align::Right);
    }

    fn draw_event(&mut self, p: &mut Painter, x: f32, y: f32, w: f32, h: f32, a: f32) {
        let Some(ev) = &self.event else { return };
        let th = &self.theme;
        let cy = y + h / 2.0;
        if let Some(look) = &ev.agent {
            let mut ui = Ui::new(p, th, a, self.pointer);
            draw_agent(&mut ui, ev, look, Rect::new(x, y, w, h));
            self.hits = std::mem::take(&mut ui.hits);
            return;
        }
        let mut ui = Ui::new(p, th, a, self.pointer);
        let mut right = x + w - 8.0;
        let (back, on) = message_colours(th, ev.colour);
        for (i, (label, bw, act)) in ev.buttons.iter().enumerate().rev() {
            let r = Rect::new(right - bw, cy - 14.0, *bw, 28.0);
            if i + 1 == ev.buttons.len() {
                let plate = if ui.hovered(r) { away(back, on, 0.16) } else { back };
                ui.p.round_rect(r.x, r.y, r.w, r.h, 14.0, plate, a);
                ui.label(label, r.x + r.w / 2.0, cy, 9.5, true, on, None, Align::Center);
                ui.click(r, label, act.clone());
            } else {
                ui.button(r, label, act.clone());
            }
            right -= bw + 8.0;
        }
        self.hits = std::mem::take(&mut ui.hits);
        let room = right - x - 48.0 - if ev.buttons.is_empty() { 10.0 } else { 6.0 };
        if let Some(n) = &ev.note {
            match &n.art {
                Some(img) => p.image(img, x + 11.0, cy - 14.0, 28.0, 7.0, a),
                None => {
                    p.circle(x + 25.0, cy, 14.0, back, a);
                    p.icon(ev.icon, x + 17.0, cy - 8.0, 16.0, on, a);
                }
            }
            let mut y = cy - 15.0 - NOTE_LINE / 2.0 * (n.lines.len() as f32 - 1.0);
            // the program's name behind the title, as far as there is room
            let app = if n.app.is_empty() { 0.0 } else { p.text_width(&n.app, 8.5, false).min(room * 0.4) };
            let own = if app > 0.0 { room - app - 8.0 } else { room };
            let used = p.text(&ev.title, x + 48.0, y, 10.0, true, th.text, a, Some(own), Align::Left);
            if app > 0.0 {
                p.text(&n.app, x + 48.0 + used + 8.0, y + 1.5, 8.5, false, th.pill_dim, a, Some(app + 1.0), Align::Left);
            }
            y += 1.0;
            for line in &n.lines {
                y += NOTE_LINE;
                p.text(line, x + 48.0, y, 9.0, false, th.pill_dim, a, Some(room), Align::Left);
            }
            return;
        }
        p.circle(x + 25.0, cy, 14.0, back, a);
        p.icon(ev.icon, x + 17.0, cy - 8.0, 16.0, on, a);
        // a long title is a little smaller
        let size = (10.0 * (room - 1.0) / p.text_width(&ev.title, 10.0, true).max(1.0)).clamp(8.5, 10.0);
        if ev.body.is_empty() {
            Ui::<Action>::new(p, th, a, None).label(&ev.title, x + 48.0, cy, size, true, th.text, Some(room), Align::Left);
            return;
        }
        p.text(&ev.title, x + 48.0, cy - 15.0, size, true, th.text, a, Some(room), Align::Left);
        p.text(&ev.body, x + 48.0, cy + 1.0, 9.0, false, th.pill_dim, a, Some(room), Align::Left);
    }

    /// The opened notch: header, arrows, dots and the page between them.
    fn draw_open(&mut self, p: &mut Painter, a: f32) {
        let (x, y, w, _, _) = self.pill_rect();
        let (_, _, f) = self.fitted(self.current());
        // on a small screen everything is drawn smaller, in the page's own measures
        p.scale *= f;
        let (pw, ph) = self.framed(self.current(), self.current().size(&self.cx));
        // (while it still grows, the page is already where it will be)
        let (x, y) = ((x + w / 2.0) / f - pw / 2.0, y / f);
        let theme = self.theme;
        p.behind = self.back();
        let mut ui = Ui::new(p, &theme, a, self.pointer.map(|(x, y)| (x / f, y / f)));
        (ui.spot, ui.push) = self.light_and_push();

        let (bare, rim) = (self.current().bare(), self.rim(self.current()));
        let cy = y + 24.0;
        let mid = x + pw / 2.0;
        let tabs = self.has_tabs();
        let mut buttons = x + pw - 14.0; // where they begin
        let mut names = x + 14.0; // where the row of pages may begin
        if !bare {
        let own = self.current().header_left(&mut ui, &self.cx, x + rim.side.min(30.0), cy);
        if own > 0.0 {
            names = x + rim.side.min(30.0) + own + 10.0;
        }
        if !tabs {
        let date = day(self.cx.time);
        // the date's left end
        let left = match self.current().header_from(&self.cx) {
            Some(from) => x + from - SIDE + rim.side + if self.cx.battery.is_some() { 28.0 } else { 0.0 },
            None => {
                if own == 0.0 {
                    ui.label(self.page.title(), x + 30.0, cy, 10.5, true, theme.text, None, Align::Left);
                }
                mid - 20.0 - ui.p.text_width(&date, 10.5, false) / 2.0
            }
        };
        let dw = ui.label(&date, left, cy, 10.5, false, theme.text, None, Align::Left);
        ui.label(&clock_time(self.cx.time), left + dw + 28.0, cy, 11.0, true, theme.text, None, Align::Left);
        if let Some((level, charging)) = self.cx.battery {
            let rgb = if level > 0.2 || charging { theme.accents.tasks } else { theme.accents.calendar };
            ui.ring(left - 20.0, cy, 8.0, 2.5, level, rgb);
        }
        }

        if self.pinned {
            ui.icon_button(Icon::Pin, x + pw - 34.0, cy, 24.0, None, t("shell.unpin"), Some(Action::Unpin));
        }
        // (from the right end)
        let mut at = x + pw - if self.pinned { 64.0 } else { 34.0 };
        ui.icon_button(Icon::Gear, at, cy, 24.0, None, t("tray.settings"), Some(Action::Settings(self.page.section())));
        at -= 30.0;
        if self.pages.iter().any(|p| p.id() == PageId::Ask) {
            ui.icon_button(Icon::Search, at, cy, 24.0, None, t("ask"), Some(Action::GoTo(PageId::Ask)));
            at -= 30.0;
        }
        for (icon, name, next, act) in self.current().header_buttons(&self.cx) {
            ui.icon_button(icon, at, cy, 24.0, next.then_some(theme.accents.control), name, Some(act));
            at -= 30.0;
        }
        buttons = at + 30.0 - 12.0;
        }

        self.head = ui.hits.len();
        let page = page_area(self.current(), rim, x, y, pw, ph);
        // (one after the other: two pages on top of each other can't be read)
        let gone = self.old.as_ref().filter(|o| o.way != 0.0).map_or(1.0, |o| (1.0 - 2.0 * o.a).max(0.0));
        ui.a = a * (1.0 - self.slide.abs()) * gone;
        let area = Rect { x: page.x + 24.0 * self.slide, ..page };
        let i = self.pages.iter().position(|p| p.id() == self.page).unwrap_or(0);
        self.pages[i].draw(&mut ui, &self.cx, area);

        ui.a = a;
        if self.in_row(self.current()) {
            let at = self.shown.iter().position(|p| *p == self.page).unwrap_or(0);
            let low = y + ph - rim.dots;
            let wide = if tabs {
                let signs: Vec<_> = self.shown.iter().map(|p| (p.icon(), p.title())).collect();
                let open: Vec<f32> = self.tabs.iter().map(|t| t.1).collect();
                ui.tabs(mid, cy, (names, buttons - 8.0), &signs, &open, at, |i| Action::GoTo(self.shown[i]));
                status(&mut ui, &self.cx, mid, low)
            } else {
                0.0
            };
            let places = match self.arrows {
                // (not behind what moves: they are drawn above it)
                Arrows::Sides if self.cx.only_still => None,
                Arrows::Sides => Some(side_arrows(x, pw, page)),
                Arrows::Bottom => Some((mid - wide / 2.0 - 20.0, mid + wide / 2.0 + 20.0, low, 20.0)),
                Arrows::Hidden => None,
            };
            if let Some(places) = places {
                arrows(&mut ui, places);
            }
        }

        (self.hits, self.fields) = (std::mem::take(&mut ui.hits), std::mem::take(&mut ui.fields));
        for r in self.hits.iter_mut().map(|h| &mut h.rect).chain(self.fields.iter_mut().map(|t| &mut t.rect)) {
            *r = Rect::new(r.x * f, r.y * f, r.w * f, r.h * f);
        }
        if !self.in_part {
            self.find_spot();
        }
        self.draw_spot(p, f, a);
        p.scale /= f;
        if !self.in_part {
            self.begin_turning(p, f, a * (1.0 - self.slide.abs()) * gone);
        }
        // it has grown or shrunk while it drew itself
        self.dirty |= self.framed(self.current(), self.current().size(&self.cx)) != (pw, ph);
    }
}

/// The day, the time and how full the battery is: a quiet line below the page. Returns how wide it is.
fn status(ui: &mut Ui<Action>, cx: &Cx, mid: f32, cy: f32) -> f32 {
    const SIZE: f32 = 8.5;
    const GAP: f32 = 10.0;
    let th = *ui.theme;
    let (date, time) = (day(cx.time), clock_time(cx.time));
    let (dw, tw) = (ui.p.text_width(&date, SIZE, false), ui.p.text_width(&time, SIZE, true));
    let ring = if cx.battery.is_some() { 20.0 } else { 0.0 };
    let signs: Vec<_> = [(cx.camera, Icon::Camera, th.good), (cx.microphone, Icon::Mic, th.alarm)].into_iter().filter(|s| s.0).collect();
    let all = ring + dw + GAP + tw + if signs.is_empty() { 0.0 } else { GAP + 16.0 * signs.len() as f32 };
    let x = mid - all / 2.0;
    for (i, (_, icon, rgb)) in signs.iter().enumerate() {
        ui.p.icon(*icon, x + ring + dw + GAP + tw + GAP + 16.0 * i as f32, cy - 6.5, 13.0, *rgb, ui.a);
    }
    if let Some((level, charging)) = cx.battery {
        let rgb = if level > 0.2 || charging { th.accents.tasks } else { th.accents.calendar };
        ui.ring(x + 6.0, cy, 5.5, 2.5, level, rgb);
    }
    ui.label(&date, x + ring, cy, SIZE, false, th.dim, None, Align::Left);
    ui.label(&time, x + ring + dw + GAP, cy, SIZE, true, th.text, None, Align::Left);
    all
}

/// The plate of a message's sign and button, and what is written on it.
/// What an agent asks leave for, or that it is done.
fn draw_agent(ui: &mut Ui<Action>, ev: &Announcement, look: &AgentLook, r: Rect) {
    let th = *ui.theme;
    let (back, on) = message_colours(&th, ev.colour);
    match look {
        AgentLook::Asks { id, place, lines, runs, readable, always } => {
            ui.p.circle(r.x + 32.0, r.y + 29.0, 14.0, back, ui.a);
            ui.p.icon(ev.icon, r.x + 24.0, r.y + 21.0, 16.0, on, ui.a);
            let room = r.w - 58.0 - 18.0;
            let size = ui.fitting(&ev.title, 11.0, true, room);
            ui.label(&ev.title, r.x + 58.0, r.y + 21.0, size, true, th.text, Some(room), Align::Left);
            ui.label(place, r.x + 58.0, r.y + 38.0, 9.0, false, th.pill_dim, Some(room), Align::Left);
            let b = Rect::new(r.x + 16.0, r.y + ASK_HEAD, r.w - 32.0, lines.len() as f32 * ASK_LINE + 14.0);
            ui.face(b, 12.0, false, 1.0);
            pages::agents::lines(ui, lines, *runs, true, b.x + 14.0, b.y + 7.0);
            pages::agents::answers(ui, *id, *always, *readable, false, (r.x + 24.0, r.x + r.w - 16.0), r.y + r.h - 14.0 - pages::agents::BUTTON / 2.0);
        }
        AgentLook::Tells { place, first, then, time } => {
            let (cy, x) = (r.y + r.h / 2.0, r.x + 48.0);
            ui.p.circle(r.x + 25.0, cy, 14.0, back, ui.a);
            ui.p.icon(ev.icon, r.x + 17.0, cy - 8.0, 16.0, on, ui.a);
            let right = r.x + r.w - 18.0;
            let tw = ui.label(time, right, cy - 7.5, 9.5, true, ev.colour, None, Align::Right);
            ui.label(place, x, cy - 7.5, 10.5, true, th.text, Some(right - x - tw - 8.0), Align::Left);
            let fw = ui.label(first, x, cy + 8.5, 9.0, true, th.text, Some(right - x), Align::Left);
            if !then.is_empty() {
                ui.label(&format!(" · {then}"), x + fw, cy + 8.5, 9.0, false, th.pill_dim, Some(right - x - fw), Align::Left);
            }
            ui.click(r, &ev.title, Action::GoTo(PageId::Agents));
        }
    }
}

fn message_colours(th: &Theme, c: Rgb) -> (Rgb, Rgb) {
    match th.blocks {
        _ if th.style.is_clear() => (th.level, th.on_level),
        Some(b) if c == BLUE => (b.control.fill, b.control.text),
        // (white letters want a deeper blue)
        _ if c == BLUE => (Theme::light().accents.control, WHITE),
        _ => (c, if 0.30 * c.0 + 0.59 * c.1 + 0.11 * c.2 > 0.5 { BLACK } else { WHITE }),
    }
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod player_tests;
#[cfg(test)]
mod connected;
#[cfg(test)]
mod agent_tests;
#[cfg(test)]
mod by_keyboard;
#[cfg(all(test, windows, target_arch = "x86_64"))]
mod smooth;
