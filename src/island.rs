//! The pill itself: what it shows, how it grows and shrinks, and what a click on it does.
//! It knows nothing about windows or operating systems: the app feeds it what is going on
//! and where the pointer is, calls `step` for each frame and `draw` to paint it.
//!
//! It only shows when something is going on:
//!   - music or a video playing: the cover on the left, moving bars on the right
//!   - a timer you started (counts down; chimes when it is done), or the Pomodoro cycle
//!   - a meeting from your calendar starting within 10 minutes (Join when it has a link)
//!   - the volume or the brightness changing (a level bar in the pill)
//!   - the charger going in or out, and the battery running low
//! Rest the pointer on the pill (or tap it) and it opens: what is playing with its controls
//! and progress, your next meeting with a Join button, and a timer (set lengths,
//! any other length, or Pomodoro).

use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::draw::{hex_rgb, mmss, Align, Icon, Painter, Rgb, TextEngine, BLACK, BLUE, DIM, GREEN, GREY, ORANGE, RED, WHITE};
use crate::battery::{Alert, Reading};
use crate::model::{MediaCmd, MediaInfo, Meeting};
use crate::timer::{step_minutes, Phase, Plan, Pomodoro, Timer};

/// The window, in points: room for the opened island and its shadow.
pub const WIN_W: f32 = 480.0;
pub const WIN_H: f32 = 280.0;
const IDLE: (f32, f32) = (126.0, 24.0); // the empty pill ("always show")
const COMPACT: (f32, f32) = (232.0, 26.0); // something live
const OPEN_W: f32 = 440.0;
const HUD: Duration = Duration::from_millis(1600);
const BATTERY: Duration = Duration::from_millis(3000);
const BATTERY_LOW: Duration = Duration::from_secs(8);
const EVENT: Duration = Duration::from_millis(3400);
const HOVER_OPEN: Duration = Duration::from_millis(220);
const LEAVE_CLOSE: Duration = Duration::from_millis(450);
const DONE_SHOWN: Duration = Duration::from_secs(60);
const MEETING_SOON: f64 = 10.0 * 60.0;
const MEETING_JOIN: f64 = 15.0 * 60.0; // Join shows this long before the start
const MEETING_AHEAD: f64 = 12.0 * 3600.0; // the open view shows meetings this far ahead

pub fn unix_now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0)
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Mode {
    Idle,
    Live,
    Hud,
    Event,
    Open,
}

#[derive(Clone, Debug)]
enum Hit {
    Media(MediaCmd),
    Join(String),
    StartTimer(f64),
    PauseTimer,
    CancelTimer,
    CustomStep(bool), // longer
    StartPomodoro,
    SkipPhase,
    DismissDone,
}

/// What a click asks of the app.
pub enum Outcome {
    Media(MediaCmd),
    OpenUrl(String),
}

struct Hud {
    icon: Icon,
    rgb: Rgb,
    label: &'static str, // before the bar; may be empty
    level: f64,
    until: Instant,
}

struct Announcement {
    icon: Icon,
    colour: Rgb,
    title: String,
    body: String,
    width: f32,
    until: Instant,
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
    /// The pill has just opened: a good moment to ask the player where it is.
    pub opened: bool,
    /// Still growing, shrinking or fading.
    pub moving: bool,
}

pub struct Island {
    cur: [f32; 3], // drawn width, height, corner radius
    target: [f32; 3],
    alpha: f32,
    target_alpha: f32,
    mode: Option<Mode>,
    content: Option<Mode>, // what the pill shows (kept while it shrinks away)
    last: Instant,
    next_frame: Instant,
    dirty: bool,
    hud: Option<Hud>,
    event: Option<Announcement>,
    expanded: bool,
    inside: bool,
    hover_since: Option<Instant>,
    leave_since: Option<Instant>,
    timer: Option<Timer>,
    timer_done: Option<Instant>,
    custom: u32, // minutes on the - / + buttons
    hits: Vec<((f32, f32, f32, f32), Hit)>,
    bars_phase: f32,
    pub media: Option<MediaInfo>,
    pub meetings: Vec<Meeting>,
    pub timer_minutes: Vec<f64>,
    pub plan: Plan,
    pub always_show: bool,
    pub fullscreen: bool,
    pub top: f32, // gap between the screen's top edge and the pill
    drawn: Option<(f32, f32, f32, f32)>, // the area painted last time
}

fn union(a: (f32, f32, f32, f32), b: (f32, f32, f32, f32)) -> (f32, f32, f32, f32) {
    let (x0, y0) = (a.0.min(b.0), a.1.min(b.1));
    let (x1, y1) = ((a.0 + a.2).max(b.0 + b.2), (a.1 + a.3).max(b.1 + b.3));
    (x0, y0, x1 - x0, y1 - y0)
}

impl Island {
    pub fn new() -> Island {
        let now = Instant::now();
        Island {
            cur: [IDLE.0, IDLE.1, IDLE.1 / 2.0],
            target: [IDLE.0, IDLE.1, IDLE.1 / 2.0],
            alpha: 0.0,
            target_alpha: 0.0,
            mode: None,
            content: None,
            last: now,
            next_frame: now,
            dirty: true,
            hud: None,
            event: None,
            expanded: false,
            inside: false,
            hover_since: None,
            leave_since: None,
            timer: None,
            timer_done: None,
            custom: 15,
            hits: Vec::new(),
            bars_phase: 0.0,
            media: None,
            meetings: Vec::new(),
            timer_minutes: Vec::new(),
            plan: Plan::default(),
            always_show: false,
            fullscreen: false,
            top: 3.0,
            drawn: None,
        }
    }

    /// Something changed from outside: look again at the next step.
    pub fn touch(&mut self) {
        self.dirty = true;
    }

    pub fn set_media(&mut self, m: Option<MediaInfo>) {
        self.media = m;
        self.dirty = true;
    }

    fn playing(&self) -> bool {
        self.media.as_ref().is_some_and(|m| m.playing)
    }

    fn next_meeting(&self, t: f64) -> Option<&Meeting> {
        self.meetings.iter().find(|e| e.end > t && e.start - t < MEETING_AHEAD)
    }

    /// (the next meeting, whether it is starting about now)
    fn meeting(&self, t: f64) -> (Option<&Meeting>, bool) {
        match self.next_meeting(t) {
            None => (None, false),
            Some(e) => {
                let live = e.start - MEETING_SOON <= t && t < e.end.min(e.start + 600.0);
                (Some(e), live)
            }
        }
    }

    // -- what other parts of the app hand over ---------------------------

    /// The volume (or brightness) changed: a level bar in the pill for a moment.
    pub fn level(&mut self, kind: &str, value: f64, muted: bool) {
        let icon = if kind == "brightness" {
            Icon::Sun
        } else if muted || value <= 0.0 {
            Icon::Speaker(0)
        } else if value > 66.0 {
            Icon::Speaker(3)
        } else if value > 33.0 {
            Icon::Speaker(2)
        } else {
            Icon::Speaker(1)
        };
        let level = if muted { 0.0 } else { value };
        self.hud = Some(Hud { icon, rgb: WHITE, label: "", level, until: Instant::now() + HUD });
        self.dirty = true;
    }

    /// The charger went in or out, or the battery is running low.
    pub fn battery(&mut self, alert: Alert, r: Reading) {
        let (rgb, label, shown) = match alert {
            Alert::Low => (RED, "Battery low", BATTERY_LOW),
            Alert::Unplugged => (WHITE, "On battery", BATTERY),
            Alert::Plugged if r.charging => (GREEN, "Charging", BATTERY),
            Alert::Plugged => (GREEN, "Plugged in", BATTERY),
        };
        let icon = Icon::Battery(alert == Alert::Plugged);
        self.hud = Some(Hud { icon, rgb, label, level: r.percent as f64, until: Instant::now() + shown });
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
            width: width.max(COMPACT.0 + 40.0).min(OPEN_W),
            until: Instant::now() + EVENT,
        });
        self.dirty = true;
    }

    pub fn start_timer(&mut self, seconds: f64) {
        self.set_timer(Some(Timer::new(seconds, Instant::now())));
    }

    pub fn start_pomodoro(&mut self) {
        self.set_timer(Some(Timer::pomodoro(&self.plan, Instant::now())));
    }

    /// Pause the timer, or let it go on.
    pub fn pause_timer(&mut self) {
        if let Some(t) = &mut self.timer {
            t.toggle_pause(Instant::now());
            self.dirty = true;
        }
    }

    /// The next step of the Pomodoro cycle, now.
    pub fn skip_phase(&mut self) {
        if let Some(t) = self.timer.and_then(|t| t.next(&self.plan, Instant::now())) {
            self.set_timer(Some(t));
        }
    }

    fn set_timer(&mut self, t: Option<Timer>) {
        self.timer = t;
        self.timer_done = None;
        self.dirty = true;
    }

    pub fn cancel_timer(&mut self) {
        self.set_timer(None);
    }

    // -- what to show -----------------------------------------------------

    fn decide(&self, now: Instant) -> (Option<Mode>, (f32, f32)) {
        if self.hud.as_ref().is_some_and(|h| h.until > now) {
            return (Some(Mode::Hud), ((COMPACT.0 + 60.0).max(290.0), 30.0));
        }
        if let Some(ev) = self.event.as_ref().filter(|e| e.until > now) {
            return (Some(Mode::Event), (ev.width, 44.0));
        }
        if self.expanded {
            return (Some(Mode::Open), (OPEN_W, self.open_height()));
        }
        let t = unix_now();
        let live = self.timer.is_some() || self.timer_done.is_some() || self.meeting(t).1 || self.playing();
        if live && !self.fullscreen {
            return (Some(Mode::Live), COMPACT);
        }
        if self.always_show && !self.fullscreen {
            return (Some(Mode::Idle), IDLE);
        }
        (None, IDLE)
    }

    fn open_height(&self) -> f32 {
        let mut h = 14.0;
        if self.media.is_some() {
            h += 92.0;
        }
        if self.next_meeting(unix_now()).is_some() {
            h += 46.0;
        }
        h += 40.0; // timer row
        h += match self.timer {
            None if self.timer_done.is_none() => 34.0, // any length, Pomodoro
            Some(t) if t.pomodoro.is_some() => 20.0,   // where the cycle is
            _ => 0.0,
        };
        h + 10.0
    }

    /// Something moves on its own: the bars while music plays, a running timer, the open view.
    fn frame_every(&self) -> Option<Duration> {
        if self.mode.is_none() {
            return None;
        }
        match self.content {
            Some(Mode::Open) | Some(Mode::Hud) => Some(Duration::from_millis(250)),
            _ if self.timer.is_some_and(|t| !t.paused()) => Some(Duration::from_millis(500)),
            Some(Mode::Live) if self.playing() => Some(Duration::from_millis(100)),
            _ => None,
        }
    }

    pub fn step(&mut self, now: Instant) -> Step {
        let mut chime = false;
        let mut opened = false;
        let mut notice = None;
        if let Some(t) = self.timer.filter(|t| t.end().is_some_and(|e| now >= e)) {
            let next = t.next(&self.plan, now);
            self.set_timer(next);
            match next.and_then(|n| n.pomodoro.map(|p| (p, n.len))) {
                Some((p, len)) => {
                    let title = match p.phase {
                        Phase::Focus => "Time to focus",
                        Phase::Break => "Time for a break",
                        Phase::LongBreak => "Time for a long break",
                    };
                    let colour = if p.phase == Phase::Focus { "#ff9e0a" } else { "#30d158" };
                    let text = format!("{} · {}", self.phase_name(p), minutes(len / 60.0));
                    notice = Some((title.to_string(), text, colour));
                }
                None => self.timer_done = Some(now),
            }
            chime = true;
        }
        if self.timer_done.is_some_and(|d| now >= d + DONE_SHOWN) {
            self.timer_done = None;
            self.dirty = true;
        }
        if self.hud.as_ref().is_some_and(|h| h.until <= now) {
            self.hud = None;
            self.dirty = true;
        }
        if self.event.as_ref().is_some_and(|e| e.until <= now) {
            self.event = None;
            self.dirty = true;
        }
        // hover: open after a short rest on the pill, close a little after leaving it
        if let Some(since) = self.hover_since {
            if now >= since + HOVER_OPEN {
                self.hover_since = None;
                if matches!(self.mode, Some(Mode::Idle) | Some(Mode::Live)) && !self.expanded {
                    self.expanded = true;
                    opened = true;
                    self.dirty = true;
                }
            }
        }
        if self.expanded && !self.inside {
            let since = *self.leave_since.get_or_insert(now);
            if now >= since + LEAVE_CLOSE {
                self.leave_since = None;
                self.expanded = false;
                self.dirty = true;
            }
        }

        let (mode, size) = self.decide(now);
        if mode.is_some() {
            self.content = mode;
        }
        if mode != self.mode {
            self.dirty = true;
        }
        self.mode = mode;
        let radius = if mode == Some(Mode::Open) { 22.0 } else { size.1 / 2.0 };
        self.target = [size.0, size.1, radius];
        let was_hidden = self.target_alpha == 0.0 && self.alpha == 0.0;
        self.target_alpha = if mode.is_some() { 1.0 } else { 0.0 };
        if mode.is_some() && was_hidden {
            // appearing: start small
            self.cur = [IDLE.0 * 0.6, IDLE.1 * 0.7, IDLE.1 * 0.35];
        }

        let dt = now.saturating_duration_since(self.last).as_secs_f32().min(0.05);
        self.last = now;
        let k = 1.0 - (-dt * 16.0).exp(); // quick spring-like ease
        let mut moving = false;
        for i in 0..3 {
            let d = self.target[i] - self.cur[i];
            if d.abs() > 0.3 {
                self.cur[i] += d * k;
                moving = true;
            } else {
                self.cur[i] = self.target[i];
            }
        }
        let da = self.target_alpha - self.alpha;
        if da.abs() > 0.02 {
            self.alpha += da * (k * 1.4).min(1.0);
            moving = true;
        } else {
            self.alpha = self.target_alpha;
        }
        self.bars_phase += dt;
        let visible = !(self.alpha == 0.0 && self.mode.is_none());
        if !visible {
            self.content = None;
            self.expanded = false;
        }

        // frames: 60 a second while moving, slower when only the bars or a countdown move,
        // and right away when something changed (whatever else wakes the app)
        let every = if moving { Some(Duration::from_millis(16)) } else { self.frame_every() };
        let redraw = self.dirty || (every.is_some() && now >= self.next_frame);
        if redraw {
            self.dirty = false;
            self.next_frame = now + every.unwrap_or(Duration::from_secs(3600));
        } else if every.is_none() {
            self.next_frame = now + Duration::from_secs(3600); // nothing moves: no frames due
        }
        let mut wake = self.next_frame;
        let mut soonest = |t: Instant| {
            if t < wake {
                wake = t.max(now + Duration::from_millis(5));
            }
        };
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
        if let Some(e) = self.timer.and_then(|t| t.end()) {
            soonest(e);
        }
        if let Some(d) = self.timer_done {
            soonest(d + DONE_SHOWN);
        }
        if !self.meetings.is_empty() {
            soonest(now + Duration::from_secs(20)); // meetings come and go
        }
        Step { visible, redraw, wake, chime, notice, opened, moving }
    }

    /// For CREATIVE_ISLAND_DEBUG: the animation's state.
    pub fn debug_state(&self) -> String {
        format!("mode {:?} size {:?} -> {:?} alpha {:.3} -> {:.1}", self.mode, self.cur, self.target, self.alpha, self.target_alpha)
    }

    // -- where things are -------------------------------------------------

    /// The pill's rectangle in window points: x, y, width, height, corner radius.
    pub fn pill_rect(&self) -> (f32, f32, f32, f32, f32) {
        let [w, h, r] = self.cur;
        ((WIN_W - w) / 2.0, self.top, w, h, r)
    }

    /// Whether the pointer at (x, y) (window points) is on the pill as it is drawn.
    pub fn hit_pill(&self, x: f32, y: f32) -> bool {
        if self.alpha < 0.05 {
            return false;
        }
        let (px, py, w, h, _) = self.pill_rect();
        px <= x && x <= px + w && py <= y && y <= py + h
    }

    /// Where the pointer is now (window points), None when it is elsewhere.
    pub fn set_pointer(&mut self, at: Option<(f32, f32)>, now: Instant) {
        let inside = at.is_some_and(|(x, y)| self.hit_pill(x, y));
        if inside != self.inside {
            self.inside = inside;
            if inside {
                self.leave_since = None;
                if matches!(self.mode, Some(Mode::Idle) | Some(Mode::Live)) {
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

    /// A click or tap at (x, y), window points.
    pub fn click(&mut self, x: f32, y: f32, touch: bool) -> Option<Outcome> {
        self.dirty = true;
        match self.content {
            Some(Mode::Open) => {
                let hit = self.hits.iter()
                    .find(|((hx, hy, hw, hh), _)| *hx <= x && x <= hx + hw && *hy <= y && y <= hy + hh)
                    .map(|(_, h)| h.clone());
                if let Some(h) = hit {
                    return self.act(h);
                }
                if !self.hit_pill(x, y) || touch {
                    self.expanded = false; // a tap on an empty spot closes it again
                }
                None
            }
            Some(Mode::Event) => {
                self.event = None;
                None
            }
            _ if self.timer_done.is_some() => {
                self.timer_done = None;
                None
            }
            _ => {
                self.hover_since = None;
                self.expanded = true;
                None
            }
        }
    }

    fn act(&mut self, h: Hit) -> Option<Outcome> {
        match h {
            Hit::Media(c) => return Some(Outcome::Media(c)),
            Hit::Join(url) => {
                self.expanded = false;
                return Some(Outcome::OpenUrl(url));
            }
            Hit::StartTimer(s) => self.start_timer(s),
            Hit::PauseTimer => self.pause_timer(),
            Hit::CancelTimer => self.cancel_timer(),
            Hit::CustomStep(up) => self.custom = step_minutes(self.custom, up),
            Hit::StartPomodoro => self.start_pomodoro(),
            Hit::SkipPhase => self.skip_phase(),
            Hit::DismissDone => self.timer_done = None,
        }
        None
    }

    // -- drawing ----------------------------------------------------------

    /// Paint the pill. Only the area around it (now and last time) is cleared and painted;
    /// that area is returned (points: x, y, width, height) so only it needs to go to screen.
    pub fn draw(&mut self, p: &mut Painter) -> (f32, f32, f32, f32) {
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
        self.paint(p);
        damage
    }

    fn paint(&mut self, p: &mut Painter) {
        self.hits.clear();
        if self.alpha <= 0.01 {
            return;
        }
        let alpha = self.alpha;
        let (x, y, w, h, r) = self.pill_rect();
        // soft shadow under the opened island
        if h > 40.0 {
            for (i, a) in [(6.0, 0.05), (3.0, 0.08)] {
                p.round_rect(x - i, y, w + 2.0 * i, h + i * 1.6, r + i, BLACK, a * alpha);
            }
        }
        p.round_rect(x, y, w, h, r, BLACK, alpha);
        // the content fades in once the pill has (nearly) its new size
        let (tw, th) = (self.target[0], self.target[1]);
        let off = ((tw - w).abs() / tw.max(1.0)).max((th - h).abs() / th.max(1.0));
        let a = alpha * (1.0 - off * 4.0).max(0.0);
        let Some(content) = self.content else { return };
        if a <= 0.02 {
            return;
        }
        match content {
            Mode::Idle => {}
            Mode::Live => self.draw_live(p, x, y, w, h, a),
            Mode::Hud => self.draw_hud(p, x, y, w, h, a),
            Mode::Event => self.draw_event(p, x, y, w, h, a),
            Mode::Open => self.draw_open(p, x, y, w, a),
        }
    }

    /// Four little bars bouncing to the music.
    fn bars(&self, p: &mut Painter, x: f32, y: f32, h: f32, a: f32, rgb: Rgb) {
        let playing = self.playing();
        for i in 0..4 {
            let fi = i as f32;
            let v = if playing {
                0.35 + 0.65 * (self.bars_phase * (5.2 + fi * 1.7) + fi * 1.3).sin().abs()
            } else {
                0.3
            };
            let bh = (h * v).max(3.0);
            p.round_rect(x + fi * 4.5, y + (h - bh) / 2.0, 2.6, bh, 1.3, rgb, a);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn art(&self, p: &mut Painter, x: f32, y: f32, size: f32, radius: f32, a: f32) {
        match self.media.as_ref().and_then(|m| m.art.clone()) {
            Some(img) => p.image(&img, x, y, size, radius, a),
            None => {
                p.round_rect(x, y, size, size, radius, (0.22, 0.22, 0.24), a);
                let s = size * 0.6;
                p.icon(Icon::Note, x + (size - s) / 2.0, y + (size - s) / 2.0, s, WHITE, a);
            }
        }
    }

    fn draw_live(&self, p: &mut Painter, x: f32, y: f32, w: f32, h: f32, a: f32) {
        let t = unix_now();
        let (e, meeting_live) = self.meeting(t);
        let (l, r, cy) = (x + 9.0, x + w - 11.0, y + h / 2.0);
        if self.timer_done.is_some() {
            p.icon(Icon::Alarm, l, cy - 8.0, 16.0, ORANGE, a);
            p.text("Timer done", r, cy - 8.0, 10.0, true, ORANGE, a, None, Align::Right);
        } else if let (true, Some(e)) = (meeting_live, e) {
            p.icon(Icon::Calendar, l, cy - 8.0, 16.0, BLUE, a);
            if t >= e.start {
                let label = if e.link.is_empty() { "Now" } else { "Join" };
                p.text(label, r, cy - 8.0, 10.0, true, GREEN, a, None, Align::Right);
            } else {
                let mins = ((e.start - t) / 60.0).ceil() as i64;
                p.text(&format!("in {mins} min"), r, cy - 8.0, 10.0, true, WHITE, a, None, Align::Right);
            }
        } else if let Some(timer) = self.timer {
            let rgb = timer_rgb(&timer);
            let icon = if timer.paused() { Icon::Pause } else { Icon::Alarm };
            p.icon(icon, l, cy - 8.0, 16.0, rgb, a);
            if let Some(pom) = timer.pomodoro {
                p.text(phase_word(pom.phase), l + 23.0, cy - 8.0, 10.0, true, rgb, a, None, Align::Left);
            }
            p.text(&mmss(timer.left(Instant::now()) + 0.99), r, cy - 8.0, 10.5, true, rgb, a, None, Align::Right);
        } else {
            self.art(p, l - 2.0, cy - 9.0, 18.0, 5.0, a);
            self.bars(p, r - 15.0, cy - 7.0, 14.0, a, GREEN);
        }
    }

    fn draw_hud(&self, p: &mut Painter, x: f32, y: f32, w: f32, h: f32, a: f32) {
        let Some(hud) = &self.hud else { return };
        let cy = y + h / 2.0;
        p.icon(hud.icon, x + 14.0, cy - 8.0, 16.0, hud.rgb, a);
        let text = p.text(hud.label, x + 38.0, cy - 8.0, 10.0, true, hud.rgb, a, None, Align::Left);
        let bx = x + if text > 0.0 { 38.0 + text + 12.0 } else { 42.0 };
        let bw = x + w - 52.0 - bx;
        p.round_rect(bx, cy - 3.0, bw, 6.0, 3.0, WHITE, 0.22 * a);
        let lvl = (hud.level.clamp(0.0, 100.0) / 100.0) as f32;
        if lvl > 0.0 {
            p.round_rect(bx, cy - 3.0, (bw * lvl).max(6.0), 6.0, 3.0, hud.rgb, a);
        }
        p.text(&format!("{}", hud.level.round() as i64), x + w - 16.0, cy - 8.0, 10.0, true, DIM, a, None, Align::Right);
    }

    fn draw_event(&self, p: &mut Painter, x: f32, y: f32, w: f32, h: f32, a: f32) {
        let Some(ev) = &self.event else { return };
        let cy = y + h / 2.0;
        p.circle(x + 25.0, cy, 14.0, ev.colour, a);
        p.icon(ev.icon, x + 17.0, cy - 8.0, 16.0, WHITE, a);
        p.text(&ev.title, x + 48.0, cy - 15.0, 10.0, true, WHITE, a, Some(w - 48.0 - 18.0), Align::Left);
        p.text(&ev.body, x + 48.0, cy + 1.0, 9.0, false, DIM, a, Some(w - 48.0 - 18.0), Align::Left);
    }

    #[allow(clippy::too_many_arguments)]
    fn button(&mut self, p: &mut Painter, label: &str, x: f32, y: f32, w: f32, h: f32, bg: Rgb, fg: Rgb, a: f32, hit: Hit) {
        p.round_rect(x, y, w, h, h / 2.0, bg, a);
        p.text(label, x + w / 2.0, y + (h - 16.0) / 2.0, 9.5, true, fg, a, None, Align::Center);
        self.hits.push(((x, y, w, h), hit));
    }

    #[allow(clippy::too_many_arguments)]
    fn icon_button(&mut self, p: &mut Painter, icon: Icon, cx: f32, cy: f32, size: f32, a: f32, hit: Hit, enabled: bool) {
        p.icon(icon, cx - size / 2.0, cy - size / 2.0, size, WHITE, a * if enabled { 1.0 } else { 0.35 });
        if enabled {
            self.hits.push(((cx - size / 2.0 - 6.0, cy - size / 2.0 - 6.0, size + 12.0, size + 12.0), hit));
        }
    }

    fn draw_open(&mut self, p: &mut Painter, x: f32, y: f32, w: f32, a: f32) {
        let mut cy = y + 14.0;
        let (l, r) = (x + 18.0, x + w - 18.0);
        let t = unix_now();
        if let Some(info) = self.media.clone() {
            self.art(p, l, cy, 58.0, 12.0, a);
            let tx = l + 70.0;
            p.text(&info.title, tx, cy + 4.0, 11.0, true, WHITE, a, Some(r - tx - 130.0), Align::Left);
            let sub = if info.artist.is_empty() { capitalize(&info.app) } else { info.artist.clone() };
            p.text(&sub, tx, cy + 24.0, 9.5, false, DIM, a, Some(r - tx - 130.0), Align::Left);
            self.bars(p, tx + 1.0, cy + 44.0, 10.0, a * 0.9, GREEN);
            let bcy = cy + 22.0;
            self.icon_button(p, Icon::Previous, r - 104.0, bcy, 18.0, a, Hit::Media(MediaCmd::Previous), info.can_prev);
            let pp = if info.playing { Icon::Pause } else { Icon::Play };
            self.icon_button(p, pp, r - 60.0, bcy, 24.0, a, Hit::Media(MediaCmd::PlayPause), true);
            self.icon_button(p, Icon::Next, r - 16.0, bcy, 18.0, a, Hit::Media(MediaCmd::Next), info.can_next);
            let py = cy + 68.0;
            if info.length > 0.0 {
                let pos = info.position_now(Instant::now());
                p.text(&mmss(pos), l, py - 6.0, 8.5, false, DIM, a, None, Align::Left);
                p.text(&format!("-{}", mmss(info.length - pos)), r, py - 6.0, 8.5, false, DIM, a, None, Align::Right);
                let (bx, bw) = (l + 40.0, r - l - 84.0);
                p.round_rect(bx, py + 1.0, bw, 4.0, 2.0, WHITE, 0.2 * a);
                let frac = (pos / info.length).clamp(0.0, 1.0) as f32;
                p.round_rect(bx, py + 1.0, (bw * frac).max(4.0), 4.0, 2.0, WHITE, 0.85 * a);
            }
            cy += 92.0;
        }
        if let Some(e) = self.next_meeting(t).cloned() {
            p.round_rect(l, cy + 2.0, 4.0, 32.0, 2.0, hex_rgb("#0A84FF"), a);
            p.text(&e.title, l + 14.0, cy + 1.0, 10.5, true, WHITE, a, Some(r - l - 110.0), Align::Left);
            let when = if e.start <= t {
                format!("Now · until {}", local_time(e.end, "%-I:%M %p"))
            } else {
                let mins = ((e.start - t) / 60.0).ceil() as i64;
                let rel = if mins < 60 {
                    format!("in {mins} min")
                } else if mins % 60 != 0 {
                    format!("in {} h {} min", mins / 60, mins % 60)
                } else {
                    format!("in {} h", mins / 60)
                };
                format!("{} – {} · {}", local_time(e.start, "%-I:%M"), local_time(e.end, "%-I:%M %p"), rel)
            };
            p.text(&when, l + 14.0, cy + 19.0, 9.0, false, DIM, a, Some(r - l - 110.0), Align::Left);
            if !e.link.is_empty() && e.start - MEETING_JOIN <= t && t < e.end {
                self.button(p, "Join", r - 64.0, cy + 5.0, 64.0, 26.0, GREEN, WHITE, a, Hit::Join(e.link.clone()));
            }
            cy += 46.0;
        }
        self.draw_timer(p, l, r, cy, a);
    }

    fn draw_timer(&mut self, p: &mut Painter, l: f32, r: f32, cy: f32, a: f32) {
        if let Some(timer) = self.timer {
            let left = timer.left(Instant::now());
            let rgb = timer_rgb(&timer);
            p.icon(Icon::Alarm, l, cy + 8.0, 16.0, rgb, a);
            let tw = p.text(&mmss(left + 0.99), l + 26.0, cy + 4.0, 13.0, true, rgb, a, None, Align::Left);
            // from the right: Cancel, skip (Pomodoro), pause; the bar takes the rest
            self.button(p, "Cancel", r - 74.0, cy + 3.0, 74.0, 26.0, GREY, WHITE, a, Hit::CancelTimer);
            let mut ix = r - 74.0 - 20.0;
            if timer.pomodoro.is_some() {
                self.icon_button(p, Icon::Next, ix, cy + 16.0, 14.0, a, Hit::SkipPhase, true);
                ix -= 30.0;
            }
            let icon = if timer.paused() { Icon::Play } else { Icon::Pause };
            self.icon_button(p, icon, ix, cy + 16.0, 16.0, a, Hit::PauseTimer, true);
            let bx = l + 26.0 + tw.max(56.0) + 14.0;
            let bw = ix - 20.0 - bx;
            p.round_rect(bx, cy + 14.0, bw, 4.0, 2.0, WHITE, 0.18 * a);
            let frac = (left / timer.len).clamp(0.0, 1.0) as f32;
            p.round_rect(bx, cy + 14.0, (bw * frac).max(4.0), 4.0, 2.0, rgb, a);
            if let Some(pom) = timer.pomodoro {
                let mut text = self.phase_name(pom);
                if timer.paused() {
                    text += " · paused";
                } else if let Some(n) = timer.next(&self.plan, Instant::now()) {
                    let then = n.pomodoro.map_or("", |q| phase_word(q.phase)).to_lowercase();
                    text += &format!(" · then {} {then}", minutes(n.len / 60.0));
                }
                p.text(&text, l + 26.0, cy + 31.0, 9.0, false, DIM, a, Some(r - l - 26.0), Align::Left);
            }
            return;
        }
        p.icon(Icon::Alarm, l, cy + 8.0, 16.0, ORANGE, a);
        if self.timer_done.is_some() {
            p.text("Timer done", l + 26.0, cy + 6.0, 11.0, true, ORANGE, a, None, Align::Left);
            self.button(p, "OK", r - 60.0, cy + 3.0, 60.0, 26.0, ORANGE, BLACK, a, Hit::DismissDone);
            return;
        }
        // the set lengths, as many as there is room for
        let tx = l + 26.0 + p.text("Timer", l + 26.0, cy + 6.0, 11.0, true, WHITE, a, None, Align::Left) + 14.0;
        let mut row = Vec::new();
        let mut room = r - tx;
        for m in self.timer_minutes.clone() {
            let lab = minutes(m);
            let bw = p.text_width(&lab, 9.5, true) + 22.0;
            if bw > room {
                break;
            }
            room -= bw + 8.0;
            row.push((lab, bw, m));
        }
        let mut bx = r;
        for (lab, bw, m) in row.into_iter().rev() {
            bx -= bw;
            self.button(p, &lab, bx, cy + 3.0, bw, 26.0, GREY, WHITE, a, Hit::StartTimer(m * 60.0));
            bx -= 8.0;
        }
        // any other length: - 15 min + Start; and Pomodoro
        let y = cy + 36.0;
        let mut bx = l + 26.0;
        self.button(p, "−", bx, y, 26.0, 26.0, GREY, WHITE, a, Hit::CustomStep(false));
        bx += 26.0;
        p.text(&minutes(self.custom as f64), bx + 34.0, y + 5.0, 10.0, true, WHITE, a, None, Align::Center);
        bx += 68.0;
        self.button(p, "+", bx, y, 26.0, 26.0, GREY, WHITE, a, Hit::CustomStep(true));
        bx += 26.0 + 10.0;
        self.button(p, "Start", bx, y, 60.0, 26.0, ORANGE, BLACK, a, Hit::StartTimer(self.custom as f64 * 60.0));
        let bw = p.text_width("Pomodoro", 9.5, true) + 26.0;
        self.button(p, "Pomodoro", r - bw, y, bw, 26.0, GREY, WHITE, a, Hit::StartPomodoro);
    }

    /// "Focus 2 of 4", "Break", "Long break"
    fn phase_name(&self, p: Pomodoro) -> String {
        match p.phase {
            Phase::Focus => format!("Focus {} of {}", p.round, self.plan.rounds.max(p.round)),
            _ => phase_word(p.phase).to_string(),
        }
    }
}

fn phase_word(p: Phase) -> &'static str {
    match p {
        Phase::Focus => "Focus",
        Phase::Break => "Break",
        Phase::LongBreak => "Long break",
    }
}

/// Orange while it runs, green for a break, grey while paused.
fn timer_rgb(t: &Timer) -> Rgb {
    if t.paused() {
        DIM
    } else if t.pomodoro.is_some_and(|p| p.phase != Phase::Focus) {
        GREEN
    } else {
        ORANGE
    }
}

/// "25 min", "1.5 min"; shorter than a minute: "10 s"
fn minutes(m: f64) -> String {
    if m < 1.0 { format!("{} s", (m * 60.0).round()) } else { format!("{} min", (m * 100.0).round() / 100.0) }
}

/// Local time of a Unix time, in a strftime-style format.
pub fn local_time(t: f64, fmt: &str) -> String {
    use chrono::TimeZone;
    match chrono::Local.timestamp_opt(t.floor() as i64, 0) {
        chrono::LocalResult::Single(d) | chrono::LocalResult::Ambiguous(d, _) => d.format(fmt).to_string(),
        chrono::LocalResult::None => String::new(),
    }
}

fn capitalize(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + &c.as_str().to_lowercase(),
        None => String::new(),
    }
}
