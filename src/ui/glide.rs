//! A list that glides: it follows the wheel, the touchpad or a finger, a little behind them, and never jumps.

use std::time::Instant;

/// How quickly it follows (see `super::spring`).
const STIFF: f32 = 20.0;

#[derive(Clone, Copy, Debug, Default)]
pub struct Glide {
    /// How far down it is, how fast it goes, and where it is going (points).
    at: f32,
    speed: f32,
    to: f32,
    /// The furthest it can be.
    most: f32,
    last: Option<Instant>,
}

impl Glide {
    /// Further by so much. None: all of it is in sight. Else whether it moves: at its ends it does not.
    pub fn by(&mut self, much: f32) -> Option<bool> {
        if self.most <= 0.0 {
            return None;
        }
        let to = (self.to + much).clamp(0.0, self.most);
        Some(std::mem::replace(&mut self.to, to) != to)
    }

    /// Where it is now. `all` is as high as what is in it, `sight` as what is seen of that; `calm`: nothing moves.
    pub fn step(&mut self, now: Instant, all: f32, sight: f32, calm: bool) -> f32 {
        let dt = self.last.replace(now).map_or(0.0, |t| now.saturating_duration_since(t).as_secs_f32()).min(0.05);
        self.most = (all - sight).max(0.0);
        self.to = self.to.clamp(0.0, self.most);
        (self.at, self.speed) = super::spring(self.at, self.speed, self.to, STIFF, dt);
        if calm || (self.at - self.to).abs() < 0.3 && self.speed.abs() < 4.0 {
            (self.at, self.speed) = (self.to, 0.0);
        }
        self.at
    }

    pub fn moves(&self) -> bool {
        self.at != self.to
    }

    /// Back at the top, at once.
    pub fn reset(&mut self) {
        *self = Glide::default();
    }

    /// Where a thin bar for it is, in one so high: from where, and how high. None: all is in sight.
    pub fn bar(&self, high: f32) -> Option<(f32, f32)> {
        (self.most > 1.0).then(|| {
            let h = (high * high / (high + self.most)).max(24.0).min(high);
            ((high - h) * (self.at / self.most).clamp(0.0, 1.0), h)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn it_follows_and_stops_at_its_ends() {
        let (mut g, t) = (Glide::default(), Instant::now());
        g.step(t, 90.0, 100.0, false);
        assert_eq!((g.by(20.0), g.bar(100.0)), (None, None), "all is in sight");
        g.step(t, 300.0, 100.0, false);
        assert_eq!(g.by(50.0), Some(true));
        let mut was = 0.0;
        for i in 1..60 {
            let at = g.step(t + Duration::from_millis(16 * i), 300.0, 100.0, false);
            assert!(at >= was && at <= 50.0 && at - was < 12.0, "{was} {at}");
            was = at;
        }
        assert!(was == 50.0 && !g.moves());
        assert_eq!((g.by(1000.0), g.by(1.0)), (Some(true), Some(false)));
        assert_eq!(g.step(t, 300.0, 100.0, true), 200.0, "without motion it is there at once");
        let (from, high) = g.bar(100.0).unwrap();
        assert!((from + high - 100.0).abs() < 0.01);
        // (what is in it becomes less)
        assert_eq!(g.step(t, 150.0, 100.0, true), 50.0);
    }
}
