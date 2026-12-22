//! The countdown behind the pill's timer: plain timers that can be paused, and the Pomodoro
//! cycle (focus, short break, focus ... long break) built on the same countdown. No drawing
//! and no system code here; the time is always handed in.

use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

/// The longest timer: a day.
pub const MAX: f64 = 24.0 * 3600.0;

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub enum Phase {
    Focus,
    Break,
    LongBreak,
}

/// How long each part of the Pomodoro cycle takes (seconds), and how many focus rounds
/// come before the long break.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Plan {
    pub focus: f64,
    pub short: f64,
    pub long: f64,
    pub rounds: u32,
}

impl Default for Plan {
    fn default() -> Plan {
        Plan { focus: 25.0 * 60.0, short: 5.0 * 60.0, long: 15.0 * 60.0, rounds: 4 }
    }
}

impl Plan {
    fn len(&self, phase: Phase) -> f64 {
        match phase {
            Phase::Focus => self.focus,
            Phase::Break => self.short,
            Phase::LongBreak => self.long,
        }
    }

    /// The step after this one. The cycle goes round until it is stopped.
    fn after(&self, p: Pomodoro) -> Pomodoro {
        match p.phase {
            Phase::Focus if p.round >= self.rounds => Pomodoro { phase: Phase::LongBreak, ..p },
            Phase::Focus => Pomodoro { phase: Phase::Break, ..p },
            Phase::Break => Pomodoro { phase: Phase::Focus, round: p.round + 1 },
            Phase::LongBreak => Pomodoro { phase: Phase::Focus, round: 1 },
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Pomodoro {
    pub phase: Phase,
    /// 1, 2, 3...: the focus round this is, or the one this break follows.
    pub round: u32,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Run {
    Until(Instant),
    Paused(f64), // seconds left
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Timer {
    pub len: f64,
    run: Run,
    pub pomodoro: Option<Pomodoro>,
}

impl Timer {
    pub fn new(seconds: f64, now: Instant) -> Timer {
        let len = if seconds.is_finite() { seconds.clamp(1.0, MAX) } else { 1.0 };
        Timer { len, run: Run::Until(now + Duration::from_secs_f64(len)), pomodoro: None }
    }

    /// One from before a restart, with `left` seconds to go.
    pub fn again(seconds: f64, left: f64, paused: bool, pomodoro: Option<Pomodoro>, now: Instant) -> Timer {
        let t = Timer::new(seconds, now);
        let left = if left.is_finite() { left.clamp(0.0, t.len) } else { 0.0 };
        Timer { run: if paused { Run::Paused(left) } else { Run::Until(now + Duration::from_secs_f64(left)) }, pomodoro, ..t }
    }

    /// The first focus round.
    pub fn pomodoro(plan: &Plan, now: Instant) -> Timer {
        Timer::at(plan, Pomodoro { phase: Phase::Focus, round: 1 }, now)
    }

    fn at(plan: &Plan, p: Pomodoro, now: Instant) -> Timer {
        Timer { pomodoro: Some(p), ..Timer::new(plan.len(p.phase), now) }
    }

    /// The next step of the Pomodoro cycle, counting from now (None for a plain timer).
    pub fn next(&self, plan: &Plan, now: Instant) -> Option<Timer> {
        self.pomodoro.map(|p| Timer::at(plan, plan.after(p), now))
    }

    pub fn left(&self, now: Instant) -> f64 {
        match self.run {
            Run::Until(end) => end.saturating_duration_since(now).as_secs_f64(),
            Run::Paused(left) => left,
        }
    }

    /// When it rings; None while paused.
    pub fn end(&self) -> Option<Instant> {
        match self.run {
            Run::Until(end) => Some(end),
            Run::Paused(_) => None,
        }
    }

    pub fn paused(&self) -> bool {
        matches!(self.run, Run::Paused(_))
    }

    pub fn toggle_pause(&mut self, now: Instant) {
        self.run = match self.run {
            Run::Until(_) => Run::Paused(self.left(now)),
            Run::Paused(left) => Run::Until(now + Duration::from_secs_f64(left)),
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn secs(s: u64) -> Duration {
        Duration::from_secs(s)
    }

    #[test]
    fn pause_keeps_the_time_left() {
        let t0 = Instant::now();
        let mut t = Timer::new(300.0, t0);
        t.toggle_pause(t0 + secs(100));
        assert!(t.paused() && t.end().is_none());
        assert_eq!(t.left(t0 + secs(5000)), 200.0); // however long the pause
        t.toggle_pause(t0 + secs(5000));
        assert_eq!(t.end(), Some(t0 + secs(5200)));
    }

    #[test]
    fn odd_lengths_are_brought_in_range() {
        let now = Instant::now();
        assert_eq!(Timer::new(1e300, now).len, MAX);
        assert_eq!(Timer::new(-5.0, now).len, 1.0);
        assert_eq!(Timer::new(f64::NAN, now).len, 1.0);
    }

    #[test]
    fn pomodoro_goes_round() {
        let plan = Plan { focus: 100.0, short: 10.0, long: 30.0, rounds: 2 };
        let now = Instant::now();
        let mut t = Timer::pomodoro(&plan, now);
        let mut seen = Vec::new();
        for _ in 0..5 {
            let p = t.pomodoro.unwrap();
            seen.push((p.phase, p.round, t.len));
            t = t.next(&plan, now).unwrap();
        }
        assert_eq!(seen, [
            (Phase::Focus, 1, 100.0),
            (Phase::Break, 1, 10.0),
            (Phase::Focus, 2, 100.0),
            (Phase::LongBreak, 2, 30.0),
            (Phase::Focus, 1, 100.0),
        ]);
        assert!(Timer::new(60.0, now).next(&plan, now).is_none());
    }
}
