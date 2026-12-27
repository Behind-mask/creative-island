//! The screen's rhythm: when it shows its next picture. What moves is painted just after one was
//! shown, so that each of its pictures is to be seen for the same time. A timer of our own would drift
//! against the screen, and some pictures would be seen twice and others not at all.

use std::time::{Duration, Instant};

/// So long after the screen's picture ours is begun: the system is done with the one before by then.
const AFTER: Duration = Duration::from_micros(500);
/// What comes more rarely than this keeps its own time: nobody sees whether it is even.
pub const RARE: Duration = Duration::from_millis(150);

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rhythm {
    /// When the screen has shown, or is going to show, one of its pictures.
    pub at: Instant,
    /// From one to the next.
    pub every: Duration,
}

impl Rhythm {
    /// The last good moment to begin a picture that is not after `t`.
    fn before(&self, t: Instant) -> Instant {
        let (at, every) = (self.at + AFTER, self.every.as_nanos().max(1));
        let many = |n: u128| Duration::from_nanos((n * every).min(u64::MAX as u128) as u64);
        match t.checked_duration_since(at) {
            Some(late) => at + many(late.as_nanos() / every),
            None => at.checked_sub(many((at - t).as_nanos().div_ceil(every))).unwrap_or(at),
        }
    }
}

/// When the picture after the one that was `due` is begun (it is `now` that that is painted), if they
/// are to be `every` apart: in the screen's rhythm, where that is known.
pub fn next(r: Option<Rhythm>, due: Instant, now: Instant, every: Duration) -> Instant {
    match r.filter(|r| every < RARE && !r.every.is_zero()) {
        Some(r) => {
            // (as many of the screen's pictures as come nearest to that; what it tells is not always
            // quite the same, so `due` may seem to be a little before one of them)
            let n = (every.as_secs_f64() / r.every.as_secs_f64()).round().max(1.0) as u32;
            let at = r.before(due.min(now) + r.every / 4) + r.every * n;
            if at > now { at } else { r.before(now) + r.every }
        }
        // (in step with the one before, or waking up a little late adds up)
        None if now < due + every / 2 => due + every,
        None => now + every,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const US: fn(u64) -> Duration = Duration::from_micros;

    /// Begin pictures for a second on a screen with `hz`; the timer is late by up to a millisecond, and
    /// painting takes a while. Returns how many of the screen's pictures each was to be seen.
    fn run(hz: u64, every: Duration, paint: Duration) -> Vec<u64> {
        let start = Instant::now() + Duration::from_secs(9);
        let period = US(1_000_000 / hz);
        // (the system may tell of a picture that is long over)
        let r = Rhythm { at: start - period * 7, every: period };
        let (mut due, mut now, mut seen) = (start, start + US(3000), Vec::new());
        while now < start + Duration::from_secs(1) {
            seen.push(((now + paint - start).as_nanos() / period.as_nanos()) as u64);
            due = next(Some(r), due, now, every);
            assert!(due >= now, "never in the past");
            now = due.max(now + paint) + US(seen.len() as u64 * 137 % 1000);
        }
        seen.windows(2).map(|w| w[1] - w[0]).skip(1).collect()
    }

    #[test]
    fn every_picture_is_seen_for_the_same_time() {
        let frame = Duration::from_millis(16);
        for (hz, every, each) in [
            (60, frame, 1), (59, frame, 1), (75, frame, 1), (90, frame, 1), (120, frame, 2), (144, frame, 2), (165, frame, 3), (240, frame, 4),
            (60, Duration::from_millis(33), 2), (60, Duration::from_millis(66), 4), (144, Duration::from_millis(33), 5),
        ] {
            let seen = run(hz, every, US(4000));
            assert!(seen.len() > 10 && seen.iter().all(|n| *n == each), "{hz} Hz, {every:?}: {seen:?}");
        }
    }

    #[test]
    fn without_a_rhythm_it_keeps_its_own() {
        let now = Instant::now();
        let every = Duration::from_millis(40);
        assert_eq!(next(None, now, now + US(900), every), now + every, "being late does not add up");
        assert_eq!(next(None, now, now + US(30_000), every), now + US(70_000));
        // rare ones, too
        let r = Rhythm { at: now, every: US(16_667) };
        assert_eq!(next(Some(r), now, now, Duration::from_secs(1)), now + Duration::from_secs(1));
    }

    #[test]
    fn begins_right_after_the_screen() {
        let at = Instant::now() + Duration::from_secs(1);
        let r = Rhythm { at, every: US(10_000) };
        assert_eq!(r.before(at + AFTER), at + AFTER);
        assert_eq!(r.before(at + US(12_000)), at + AFTER + US(10_000));
        assert_eq!(r.before(at), at + AFTER - US(10_000));
        assert_eq!(r.before(at - US(14_000)), at + AFTER - US(20_000));
        // something else had it painted between two of them: the next one is not left out
        assert_eq!(next(Some(r), at + US(7_000), at + US(7_000), US(10_000)), at + AFTER + US(10_000));
    }
}
