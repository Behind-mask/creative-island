//! What the Focus page counts: the timer or Pomodoro cycle, the stopwatch and the focus
//! rounds of today. It is kept in focus.json, so that all of it goes on after a restart.

use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::days;
use crate::i18n::{t, tf};
use crate::store::Store;
use crate::timer::{Phase, Plan, Pomodoro, Timer};

const JUST_NOW: f64 = 600.0; // a timer that ran out while the app was closed still rings

#[derive(Clone, Copy, Default, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Tab {
    #[default]
    Timer,
    Pomodoro,
    Stopwatch,
}

impl Tab {
    pub const ALL: [Tab; 3] = [Tab::Timer, Tab::Pomodoro, Tab::Stopwatch];
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
struct SavedTimer {
    len: f64,
    /// Seconds left while paused, else when it rings (Unix time).
    left: Option<f64>,
    end: f64,
    phase: Option<Phase>,
    #[serde(default)]
    round: u32,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Saved {
    tab: Tab,
    /// The timer's length chosen on the page.
    minutes: u32,
    timer: Option<SavedTimer>,
    name: String,
    /// The stopwatch: seconds counted, and since when it runs (Unix time).
    counted: f64,
    since: Option<f64>,
    day: String,
    rounds: u32,
}

impl Default for Saved {
    fn default() -> Saved {
        Saved { tab: Tab::Timer, minutes: 25, timer: None, name: String::new(), counted: 0.0, since: None, day: String::new(), rounds: 0 }
    }
}

#[derive(Default)]
pub struct Stopwatch {
    counted: f64,
    since: Option<Instant>,
}

impl Stopwatch {
    pub fn read(&self, now: Instant) -> f64 {
        self.counted + self.since.map_or(0.0, |s| now.saturating_duration_since(s).as_secs_f64())
    }

    pub fn running(&self) -> bool {
        self.since.is_some()
    }

    /// Stop it, or let it go on.
    pub fn toggle(&mut self, now: Instant) {
        self.counted = self.read(now);
        self.since = if self.running() { None } else { Some(now) };
    }

    pub fn clear(&mut self) {
        *self = Stopwatch::default();
    }
}

/// The timer or Pomodoro cycle started from the notch, the tray or the command line, and
/// what can be started.
pub struct Countdown {
    /// Running or paused.
    pub timer: Option<Timer>,
    /// How long the last one was, in seconds.
    pub length: f64,
    /// When it rang, until that is dismissed.
    pub done: Option<Instant>,
    pub plan: Plan,
    pub tab: Tab,
    /// The length of the timer to start, in minutes.
    pub minutes: u32,
    /// The task this is for; may be empty.
    pub name: String,
    pub stopwatch: Stopwatch,
    file: Store<Saved>,
}

impl Default for Countdown {
    fn default() -> Countdown {
        Countdown {
            timer: None, length: 0.0, done: None, plan: Plan::default(), tab: Tab::Timer, minutes: 25, name: String::new(),
            stopwatch: Stopwatch::default(), file: Store::default(),
        }
    }
}

impl Countdown {
    /// Go on where the file says. `now` is the moment `time`.
    pub fn load(&mut self, file: Store<Saved>, now: Instant, time: f64) {
        let s = file.get().clone();
        self.file = file;
        (self.tab, self.minutes, self.name) = (s.tab, s.minutes.clamp(1, 180), s.name);
        self.stopwatch = Stopwatch { counted: s.counted.max(0.0), since: None };
        if let Some(t) = s.since {
            self.stopwatch.counted += (time - t).max(0.0);
            self.stopwatch.since = Some(now);
        }
        let Some(t) = s.timer else { return };
        let step = t.phase.map(|phase| Pomodoro { phase, round: t.round.max(1) });
        let left = t.left.unwrap_or(t.end - time);
        let timer = Timer::again(t.len, left, t.left.is_some(), step, now);
        if left > 0.0 {
            self.set(Some(timer));
        } else if step.is_some() {
            // the next step waits until someone is there
            self.set(Some(timer));
            self.skip(now);
            self.pause(now);
        } else if left > -JUST_NOW {
            self.set(Some(timer)); // rings at once
        }
    }

    /// Note how things stand, when that differs from the file. Call it now and then, and
    /// before the app ends.
    pub fn remember(&mut self, now: Instant, time: f64) {
        let mut s = self.file.get().clone();
        (s.tab, s.minutes, s.name) = (self.tab, self.minutes, self.name.clone());
        s.timer = self.timer.map(|t| SavedTimer {
            len: t.len,
            left: t.paused().then(|| t.left(now)),
            end: if t.paused() { 0.0 } else { (time + t.left(now)).round() },
            phase: t.pomodoro.map(|p| p.phase),
            round: t.pomodoro.map_or(0, |p| p.round),
        });
        s.counted = self.stopwatch.read(now);
        s.since = self.stopwatch.running().then_some(time);
        let old = self.file.get();
        // the same moment, give or take the rounding
        if let (Some(a), Some(b)) = (&mut s.timer, &old.timer) {
            if a.left.is_none() && b.left.is_none() && (a.end - b.end).abs() < 2.5 {
                a.end = b.end;
            }
        }
        if let (Some(a), Some(b)) = (s.since, old.since) {
            if ((a - s.counted) - (b - old.counted)).abs() < 2.5 {
                (s.since, s.counted) = (old.since, old.counted);
            }
        }
        if s != *old {
            self.file.change(now, |f| *f = s);
        }
    }

    pub fn file(&mut self) -> &mut Store<Saved> {
        &mut self.file
    }

    pub fn set(&mut self, t: Option<Timer>) {
        self.length = t.map_or(self.length, |t| t.len);
        self.timer = t;
        self.done = None;
    }

    pub fn start(&mut self, now: Instant, seconds: f64) {
        self.tab = Tab::Timer;
        self.name.clear();
        self.set(Some(Timer::new(seconds, now)));
    }

    /// `name`: the task it is for, or "".
    pub fn start_pomodoro(&mut self, now: Instant, name: &str) {
        self.tab = Tab::Pomodoro;
        self.name = name.into();
        self.set(Some(Timer::pomodoro(&self.plan, now)));
    }

    pub fn cancel(&mut self) {
        self.name.clear();
        self.set(None);
    }

    /// Pause it, or let it go on.
    pub fn pause(&mut self, now: Instant) {
        if let Some(t) = &mut self.timer {
            t.toggle_pause(now);
        }
    }

    /// The next step of the Pomodoro cycle, now.
    pub fn skip(&mut self, now: Instant) {
        if let Some(t) = self.next(now) {
            self.set(Some(t));
        }
    }

    pub fn next(&self, now: Instant) -> Option<Timer> {
        self.timer.and_then(|t| t.next(&self.plan, now))
    }

    /// Seconds left, also while paused.
    pub fn left(&self, now: Instant) -> Option<f64> {
        self.timer.map(|t| t.left(now))
    }

    /// When it rings; None while paused.
    pub fn end(&self) -> Option<Instant> {
        self.timer.and_then(|t| t.end())
    }

    pub fn paused(&self) -> bool {
        self.timer.is_some_and(|t| t.paused())
    }

    pub fn pomodoro(&self) -> Option<Pomodoro> {
        self.timer.and_then(|t| t.pomodoro)
    }

    /// Something runs, waits or has just rung.
    pub fn busy(&self) -> bool {
        self.timer.is_some() || self.done.is_some() || self.stopwatch.running()
    }

    /// A focus round ran to its end.
    pub fn round_done(&mut self, now: Instant, time: f64) {
        let today = days::key(days::date(time));
        self.file.change(now, |s| {
            if s.day != today {
                (s.day, s.rounds) = (today, 0);
            }
            s.rounds += 1;
        });
    }

    /// The focus rounds of today.
    pub fn done_today(&self, time: f64) -> u32 {
        let s = self.file.get();
        if s.day == days::key(days::date(time)) { s.rounds } else { 0 }
    }

    /// "Focus 2 of 4", "Break", "Long break"
    pub fn phase_name(&self, p: Pomodoro) -> String {
        match p.phase {
            Phase::Focus => {
                let all = self.plan.rounds.max(p.round);
                tf("pomodoro.round", &[("n", &p.round.to_string()), ("all", &all.to_string())])
            }
            _ => phase_word(p.phase).into(),
        }
    }
}

pub fn phase_word(p: Phase) -> &'static str {
    t(match p {
        Phase::Focus => "phase.focus",
        Phase::Break => "phase.break",
        Phase::LongBreak => "phase.long_break",
    })
}

/// The stopwatch in the pill moves this often.
pub const TICK: Duration = Duration::from_millis(500);

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::TestDir;

    const T: f64 = 1_790_000_000.0;

    fn secs(s: u64) -> Duration {
        Duration::from_secs(s)
    }

    /// What is there after the app was closed at `now` and started again `later` seconds on.
    fn restart(dir: &TestDir, mut c: Countdown, now: Instant, later: f64) -> Countdown {
        c.remember(now, T);
        drop(c);
        let mut c = Countdown::default();
        c.load(Store::load_in(&dir.0, "focus", 1, |_, v| v).0, now, T + later);
        c
    }

    fn new(dir: &TestDir) -> Countdown {
        let mut c = Countdown::default();
        c.load(Store::load_in(&dir.0, "focus", 1, |_, v| v).0, Instant::now(), T);
        c
    }

    #[test]
    fn a_restart_goes_on() {
        let dir = TestDir::new("focus-restart");
        let now = Instant::now();
        let mut c = new(&dir);
        c.start(now, 600.0);
        c.stopwatch.toggle(now - secs(30));
        let mut c = restart(&dir, c, now, 100.0);
        assert_eq!(c.left(now).map(f64::round), Some(500.0));
        assert_eq!((c.stopwatch.read(now).round(), c.stopwatch.running()), (130.0, true));
        c.pause(now);
        c.stopwatch.toggle(now);
        let c = restart(&dir, c, now, 9e5);
        assert_eq!((c.left(now).map(f64::round), c.paused()), (Some(500.0), true), "paused is paused");
        assert_eq!((c.stopwatch.read(now).round(), c.stopwatch.running()), (130.0, false));
    }

    #[test]
    fn what_ran_out_meanwhile() {
        let dir = TestDir::new("focus-ran-out");
        let now = Instant::now();
        let mut c = new(&dir);
        c.start(now, 60.0);
        let mut c = restart(&dir, c, now, 200.0);
        assert!(c.end().is_some_and(|e| e <= now), "rings at once");
        c.start(now, 60.0);
        let mut c = restart(&dir, c, now, 9000.0);
        assert!(c.timer.is_none(), "long ago");
        c.start_pomodoro(now, "Report");
        let c = restart(&dir, c, now, 9000.0);
        assert_eq!((c.pomodoro().map(|p| p.phase), c.paused(), c.name.as_str()), (Some(Phase::Break), true, "Report"));
        assert_eq!(c.done_today(T), 0, "nobody was there");
    }

    #[test]
    fn four_rounds_then_a_long_break() {
        let (mut c, now) = (Countdown::default(), Instant::now());
        c.start_pomodoro(now, "");
        let mut seen = String::new();
        for _ in 0..9 {
            seen += match c.pomodoro().unwrap().phase { Phase::Focus => "F", Phase::Break => "b", Phase::LongBreak => "L" };
            c.skip(now);
        }
        assert_eq!(seen, "FbFbFbFLF");
    }

    #[test]
    fn rounds_count_until_midnight() {
        let (mut c, now) = (Countdown::default(), Instant::now());
        let late = days::at(days::date(T), 23 * 60 + 50);
        c.round_done(now, late);
        c.round_done(now, late + 60.0);
        assert_eq!((c.done_today(late + 120.0), c.done_today(late + 900.0)), (2, 0));
        c.round_done(now, late + 900.0);
        assert_eq!(c.done_today(late + 900.0), 1);
    }

    #[test]
    fn the_file_rests_while_nothing_changes() {
        let dir = TestDir::new("focus-rests");
        let now = Instant::now();
        let mut c = new(&dir);
        c.start(now, 600.0);
        c.stopwatch.toggle(now);
        c.remember(now, T);
        assert_eq!(c.file.flush(now), Ok(None));
        for s in 1..50 {
            c.remember(now + secs(s), T + s as f64 + 0.3);
            assert_eq!(c.file.flush(now + secs(s)), Ok(None), "{s}");
        }
        c.pause(now + secs(50));
        c.remember(now + secs(50), T + 50.0);
        assert!(c.file.get().timer.as_ref().unwrap().left.is_some());
    }
}
