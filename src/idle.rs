//! The pill at rest: a clock, after a while blinking eyes, then a slim pill that peeks out now
//! and then. Over a full-screen program only a short glance. It is driven by the time it is
//! given and says when it needs to be looked at again, so that the app can sleep.

use std::time::{Duration, Instant};

use crate::draw::{Painter, Rgb};

const FADE: Duration = Duration::from_millis(400); // clock to eyes and back
const BLINK: Duration = Duration::from_millis(160);
const HAPPY: Duration = Duration::from_secs(4);
const FRAME: Duration = Duration::from_millis(32); // small movements: half the usual rate will do
const SEES: f32 = 200.0; // the eyes follow the pointer from this near (points)

/// How long each part lasts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Times {
    /// From the last contact with the pointer until the eyes take over from the clock.
    pub eyes_after: Duration,
    /// ... until it shrinks to the slim pill.
    pub slim_after: Duration,
    pub peek_every: Duration,
    pub peek_for: Duration,
    /// Over a full-screen program.
    pub glance_every: Duration,
    pub glance_for: Duration,
}

impl Default for Times {
    fn default() -> Self {
        crate::settings::IdleTimes::default().times()
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Face {
    Clock,
    Eyes,
    Slim,
}

/// What a glance shows. (Tasks and water join when those pages exist.)
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Glance {
    Time,
    Battery,
    Focus,
    /// Drunk today.
    Water,
    /// How many tasks are done.
    Tasks,
}

const GLANCES: [Glance; 5] = [Glance::Time, Glance::Battery, Glance::Focus, Glance::Tasks, Glance::Water];

pub struct Idle {
    pub times: Times,
    face: Face,
    contact: Instant,
    fade: Option<(f32, Instant)>, // from how much of the eyes, since when
    blink: Instant,               // when the next one begins, or the current one began
    blinking: bool,
    seed: u32,
    happy: Option<Instant>, // until then
    gaze: (f32, f32),       // -1 to 1
    glance: Option<(Glance, Instant)>, // until then
    next_glance: Option<Instant>,
    turn: usize,
}

impl Idle {
    pub fn new(now: Instant) -> Idle {
        Idle {
            times: Times::default(),
            face: Face::Clock,
            contact: now,
            fade: None,
            blink: now,
            blinking: false,
            seed: 0x9E37_79B9,
            happy: None,
            gaze: (0.0, 0.0),
            glance: None,
            next_glance: None,
            turn: 0,
        }
    }

    pub fn face(&self) -> Face {
        self.face
    }

    pub fn glance(&self) -> Option<Glance> {
        self.glance.map(|(g, _)| g)
    }

    /// The pointer is on the pill, or it shows something else: rest begins anew after that.
    pub fn touch(&mut self, now: Instant) {
        self.contact = now;
    }

    /// Something was finished: smile for a moment.
    pub fn cheer(&mut self, now: Instant) {
        self.happy = Some(now + HAPPY);
    }

    /// The face for a time, and when that changes.
    fn plan(&self, now: Instant) -> (Face, Instant) {
        if let Some(until) = self.happy {
            return (Face::Eyes, until);
        }
        let t = &self.times;
        let slim = self.contact + t.slim_after.max(t.eyes_after);
        if now < self.contact + t.eyes_after {
            return (Face::Clock, self.contact + t.eyes_after);
        }
        if now < slim {
            return (Face::Eyes, slim);
        }
        let every = t.peek_every.as_secs_f64().max(1.0);
        let n = ((now - slim).as_secs_f64() / every).floor();
        let start = slim + Duration::from_secs_f64(n * every);
        let half = t.peek_for.min(t.peek_every / 2) / 2;
        if n >= 1.0 && now < start + half {
            (Face::Clock, start + half)
        } else if n >= 1.0 && now < start + half * 2 {
            (Face::Eyes, start + half * 2)
        } else {
            (Face::Slim, start + Duration::from_secs_f64(every))
        }
    }

    /// Time goes by. True when it has to be drawn again.
    pub fn step(&mut self, now: Instant) -> bool {
        let mut redraw = false;
        if self.happy.is_some_and(|t| now >= t) {
            self.happy = None;
            redraw = true;
        }
        let face = self.plan(now).0;
        if face != self.face {
            // nothing to fade from or to on the slim pill
            self.fade = (face != Face::Slim && self.face != Face::Slim).then_some((self.eyes(now), now));
            self.face = face;
            self.blinking = false;
            self.blink = now + self.gap();
            redraw = true;
        }
        if self.fade.is_some_and(|(_, t)| now >= t + FADE) {
            self.fade = None;
            redraw = true;
        }
        if face == Face::Eyes && now >= self.blink {
            if now >= self.blink + BLINK {
                self.blinking = false;
                self.blink = now + self.gap();
                redraw = true;
            } else if !self.blinking {
                self.blinking = true;
                redraw = true;
            }
        }
        redraw
    }

    /// How often to draw while something moves.
    pub fn frame_every(&self) -> Option<Duration> {
        (self.fade.is_some() || self.blinking).then_some(FRAME)
    }

    /// Call `step` again by then.
    pub fn wake(&self, now: Instant) -> Instant {
        let mut at = self.plan(now).1;
        if self.face == Face::Eyes && self.happy.is_none() {
            at = at.min(if self.blinking { self.blink + BLINK } else { self.blink });
        }
        if let Some((_, t)) = self.fade {
            at = at.min(t + FADE);
        }
        at
    }

    /// Between two blinks: 4 to 9 seconds.
    fn gap(&mut self) -> Duration {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 17;
        self.seed ^= self.seed << 5;
        Duration::from_millis(4000 + (self.seed % 5000) as u64)
    }

    /// From the clock (0) to the eyes (1).
    pub fn eyes(&self, now: Instant) -> f32 {
        let to = if self.face == Face::Eyes { 1.0 } else { 0.0 };
        match self.fade {
            Some((from, t)) => {
                let k = (now.saturating_duration_since(t).as_secs_f32() / FADE.as_secs_f32()).min(1.0);
                from + (to - from) * k
            }
            None => to,
        }
    }

    /// Where the pointer is, seen from the middle of the pill (points); None: somewhere far.
    /// True when the eyes move for it.
    pub fn look_toward(&mut self, at: Option<(f32, f32)>) -> bool {
        let gaze = match at {
            Some((x, y)) => {
                let d = (x * x + y * y).sqrt();
                // further away they turn back to the middle little by little
                let much = ((SEES - d) / 60.0).clamp(0.0, 1.0) * (d / 24.0).min(1.0) / d.max(1.0);
                let step = |v: f32| (v * 12.0).round() / 12.0; // small enough not to be seen
                (step(x * much), step(y * much))
            }
            None => (0.0, 0.0),
        };
        let moved = gaze != self.gaze;
        self.gaze = gaze;
        moved && self.face == Face::Eyes && self.happy.is_none()
    }

    /// Two eyes around (cx, cy).
    pub fn draw_eyes(&self, p: &mut Painter, cx: f32, cy: f32, now: Instant, rgb: Rgb, a: f32) {
        let (w, h) = (7.0, 11.0);
        if self.happy.is_some() {
            for x in [cx - 9.0, cx + 9.0] {
                p.arc(x, cy + 3.0, 5.0, -65.0, 130.0, 2.4, rgb, a);
            }
            return;
        }
        let closed = if self.blinking {
            let t = now.saturating_duration_since(self.blink).as_secs_f32() / BLINK.as_secs_f32();
            (1.0 - (2.0 * t.min(1.0) - 1.0).abs()) * 1.3
        } else {
            0.0
        };
        let h = (h * (1.0 - closed)).max(1.8);
        let (dx, dy) = (self.gaze.0 * 4.0, self.gaze.1 * 2.5);
        for x in [cx - 9.0, cx + 9.0] {
            p.round_rect(x + dx - w / 2.0, cy + dy - h / 2.0, w, h, (w / 2.0).min(h / 2.0), rgb, a);
        }
    }

    /// Glances, while `full`: a program is full screen. `has`: there is something to say.
    /// True when one begins or ends.
    pub fn step_glance(&mut self, now: Instant, full: bool, has: impl Fn(Glance) -> bool) -> bool {
        let was = self.glance;
        if !full {
            (self.glance, self.next_glance) = (None, None);
            return was.is_some();
        }
        let next = *self.next_glance.get_or_insert(now + self.times.glance_every);
        if self.glance.is_some_and(|(_, until)| now >= until) {
            self.glance = None;
        }
        if now >= next {
            let n = GLANCES.len();
            if let Some(i) = (0..n).map(|k| (self.turn + k) % n).find(|i| has(GLANCES[*i])) {
                self.glance = Some((GLANCES[i], now + self.times.glance_for));
                self.turn = i + 1;
            }
            self.next_glance = Some(now + self.times.glance_every);
        }
        was != self.glance
    }

    pub fn wake_glance(&self) -> Option<Instant> {
        self.glance.map(|(_, until)| until).into_iter().chain(self.next_glance).min()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn secs(s: f64) -> Duration {
        Duration::from_secs_f64(s)
    }

    /// (seconds, face) at each change, stepping only when it asks to.
    fn faces(i: &mut Idle, from: Instant, for_s: f64) -> Vec<(u64, Face)> {
        let (mut t, mut out) = (from, vec![]);
        while t <= from + secs(for_s) {
            i.step(t);
            if out.last().is_none_or(|(_, f)| *f != i.face()) {
                out.push(((t - from).as_secs_f64().round() as u64, i.face()));
            }
            let w = i.wake(t);
            assert!(w > t, "always later");
            t = i.frame_every().map_or(w, |f| w.min(t + f));
        }
        out
    }

    #[test]
    fn clock_eyes_slim_and_peeks() {
        use Face::*;
        let t = Instant::now();
        let mut i = Idle::new(t);
        assert_eq!(
            faces(&mut i, t, 950.0),
            [(0, Clock), (60, Eyes), (300, Slim), (600, Clock), (602, Eyes), (604, Slim), (900, Clock), (902, Eyes), (904, Slim)]
        );
        // contact brings the clock back
        let t = t + secs(950.0);
        i.touch(t);
        assert_eq!(faces(&mut i, t, 100.0), [(0, Clock), (60, Eyes)]);
    }

    #[test]
    fn clock_and_eyes_crossfade() {
        let t = Instant::now();
        let mut i = Idle::new(t);
        i.step(t + secs(60.0));
        assert_eq!((i.eyes(t + secs(60.0)), i.frame_every().is_some()), (0.0, true));
        assert!((i.eyes(t + secs(60.2)) - 0.5).abs() < 0.01);
        // back again halfway: from where it is
        i.touch(t + secs(60.2));
        i.step(t + secs(60.2));
        assert!((i.eyes(t + secs(60.2)) - 0.5).abs() < 0.01);
        assert!(i.step(t + secs(60.6)), "a last frame");
        assert_eq!((i.eyes(t + secs(60.6)), i.frame_every()), (0.0, None));
    }

    #[test]
    fn blinks_at_irregular_times() {
        let t0 = Instant::now();
        let mut i = Idle::new(t0);
        i.times.slim_after = secs(3600.0);
        let (mut t, mut starts, mut was) = (t0 + secs(60.0), vec![], false);
        while t < t0 + secs(600.0) {
            i.step(t);
            if i.blinking && !was {
                starts.push(t);
            }
            if was && !i.blinking {
                let long = t - *starts.last().unwrap();
                assert!(long >= BLINK && long < BLINK + FRAME, "{long:?}");
            }
            was = i.blinking;
            t = i.frame_every().map_or(i.wake(t), |f| i.wake(t).min(t + f));
        }
        let gaps: Vec<f64> = starts.windows(2).map(|w| (w[1] - w[0]).as_secs_f64()).collect();
        assert!(gaps.len() > 50 && gaps.iter().all(|g| (4.0..9.3).contains(g)), "{gaps:?}");
        let (lo, hi) = gaps.iter().fold((9.0f64, 0.0f64), |a, g| (a.0.min(*g), a.1.max(*g)));
        assert!(hi - lo > 3.0, "irregular");
    }

    #[test]
    fn smiles_when_something_is_finished() {
        let t = Instant::now();
        let mut i = Idle::new(t);
        i.cheer(t);
        i.step(t);
        assert_eq!((i.face(), i.happy.is_some()), (Face::Eyes, true));
        i.step(t + secs(4.0));
        assert_eq!((i.face(), i.happy.is_some()), (Face::Clock, false));
    }

    #[test]
    fn looks_at_a_pointer_that_is_near() {
        let t = Instant::now();
        let mut i = Idle::new(t);
        assert!(!i.look_toward(Some((-50.0, 0.0))), "the clock has no eyes");
        i.step(t + secs(60.0));
        assert!(i.look_toward(Some((100.0, 40.0))));
        assert!(i.gaze.0 > 0.8 && i.gaze.1 > 0.2);
        assert!(!i.look_toward(Some((100.0, 40.0))), "it did not move");
        assert!(i.look_toward(Some((250.0, 0.0))));
        assert_eq!(i.gaze, (0.0, 0.0));
        assert!(!i.look_toward(None));
    }

    #[test]
    fn glances_take_turns() {
        let t0 = Instant::now();
        let mut i = Idle::new(t0);
        let run = |i: &mut Idle, t: &mut Instant, for_s: f64, battery: bool| {
            let (end, mut seen) = (*t + secs(for_s), vec![]);
            while *t < end {
                if i.step_glance(*t, true, |g| g == Glance::Time || (g == Glance::Battery && battery)) {
                    seen.push(((*t - t0).as_secs(), i.glance()));
                }
                *t = i.wake_glance().unwrap();
            }
            seen
        };
        let mut t = t0;
        use Glance::*;
        assert_eq!(
            run(&mut i, &mut t, 1900.0, true),
            [(600, Some(Time)), (603, None), (1200, Some(Battery)), (1203, None), (1800, Some(Time)), (1803, None)]
        );
        assert!(run(&mut i, &mut t, 1900.0, false).iter().all(|(_, g)| *g != Some(Battery)));
        i.step_glance(t, false, |_| true);
        assert_eq!((i.glance(), i.wake_glance()), (None, None));
    }
}
