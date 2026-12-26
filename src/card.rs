//! An app opens as a card that grows out of its icon, and shrinks back into it when it is put away.
//!
//! Its size is on a spring, and its middle on another one that sets out a little later: so it
//! grows around the icon first, and then moves to its place. On the way back it goes down into its place
//! last. Each spring keeps its speed when it is told to go elsewhere, so the card can turn around at any
//! time without a jump.

use std::time::Duration;

use crate::ui::Rect;

/// So long it takes. (The last hundredth of the way is so slow that nobody waits for it.)
pub const LASTS: Duration = Duration::from_millis(420);
/// The middle sets out so much later (seconds).
const LATER: f64 = 0.03;
/// How stiff the springs are: width, height and middle; and the middle's height on the way back, with a
/// little swing.
const WIDE: f64 = 22.0;
const HIGH: f64 = 20.0;
const DOWN: (f64, f64) = (17.0, 0.9);
/// An icon's round corners, of its width; and those of a card on the way, of the app's width.
const ROUND: f64 = 0.24;
const SOFT: f64 = 0.03;
/// Nearer to its icon than this, the card is before the Dock, and else behind it, as windows are.
const FRONT: f64 = 0.4;

/// A number on its way.
#[derive(Clone, Copy, Debug)]
struct Spring {
    at: f64,
    speed: f64,
    to: f64,
    stiff: f64,
    /// 1: it does not swing at all.
    damp: f64,
    /// So long it goes on as before (to there, in that way), and then sets out.
    wait: f64,
    before: (f64, f64, f64),
}

impl Spring {
    fn rest(at: f64) -> Spring {
        Spring { at, speed: 0.0, to: at, stiff: WIDE, damp: 1.0, wait: 0.0, before: (at, WIDE, 1.0) }
    }

    /// Where it is after `t` seconds, and how fast.
    fn after(&self, t: f64) -> (f64, f64) {
        if self.wait > 0.0 {
            let (to, stiff, damp) = self.before;
            let first = Spring { to, stiff, damp, wait: 0.0, ..*self };
            if t < self.wait {
                return first.after(t);
            }
            let (at, speed) = first.after(self.wait);
            return Spring { at, speed, wait: 0.0, ..*self }.after(t - self.wait);
        }
        let (a, w, z) = (self.at - self.to, self.stiff, self.damp);
        if z >= 1.0 {
            let (c, e) = (self.speed + w * a, (-w * t).exp());
            (self.to + (a + c * t) * e, (c - w * (a + c * t)) * e)
        } else {
            let d = w * (1.0 - z * z).sqrt();
            let (c, e, (sin, cos)) = ((self.speed + z * w * a) / d, (-z * w * t).exp(), (d * t).sin_cos());
            (self.to + e * (a * cos + c * sin), e * ((c * d - z * w * a) * cos - (a * d + z * w * c) * sin))
        }
    }

    /// The same, but it is exactly there in time.
    fn place(&self, t: f64) -> f64 {
        let all = LASTS.as_secs_f64();
        if t >= all { self.to } else { self.after(t).0 + (self.to - self.after(all).0) * (t.max(0.0) / all).powi(4) }
    }

    /// After `t` seconds it is told to go there instead.
    fn turn(&self, t: f64, to: f64, (stiff, damp): (f64, f64), wait: f64) -> Spring {
        let before = if t < self.wait { self.before } else { (self.to, self.stiff, self.damp) };
        let speed = if t >= LASTS.as_secs_f64() { 0.0 } else { self.after(t).1 };
        Spring { at: self.place(t), speed, to, stiff, damp, wait, before }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Card {
    w: Spring,
    h: Spring,
    x: Spring,
    y: Spring,
    icon: Rect,
    app: Rect,
    /// Where it goes: open, or into its icon.
    pub open: bool,
}

impl Card {
    /// At rest in its icon, or open.
    pub fn rest(icon: Rect, app: Rect, open: bool) -> Card {
        let r = if open { app } else { icon };
        let s = |v: f32| Spring::rest(v as f64);
        Card { w: s(r.w), h: s(r.h), x: s(r.x + r.w / 2.0), y: s(r.y + r.h / 2.0), icon, app, open }
    }

    /// `t` seconds after it was told the last time it is told again.
    pub fn go(&self, t: f64, open: bool) -> Card {
        let r = if open { self.app } else { self.icon };
        let (x, y) = ((r.x + r.w / 2.0) as f64, (r.y + r.h / 2.0) as f64);
        Card {
            w: self.w.turn(t, r.w as f64, (WIDE, 1.0), 0.0),
            h: self.h.turn(t, r.h as f64, (HIGH, 1.0), 0.0),
            x: self.x.turn(t, x, (WIDE, 1.0), LATER),
            y: self.y.turn(t, y, if open { (WIDE, 1.0) } else { DOWN }, LATER),
            open,
            ..*self
        }
    }

    /// Where it is then: left, upper edge, width, height.
    pub fn at(&self, t: f64) -> (f64, f64, f64, f64) {
        let (w, h) = (self.w.place(t).max(1.0), self.h.place(t).max(1.0));
        (self.x.place(t) - w / 2.0, self.y.place(t) - h / 2.0, w, h)
    }

    /// How far it is open, 0 to 1.
    fn part(&self, t: f64) -> f64 {
        let (icon, app) = (self.icon.w as f64, self.app.w as f64);
        if app <= icon { self.open as u8 as f64 } else { ((self.at(t).2 - icon) / (app - icon)).clamp(0.0, 1.0) }
    }

    /// How much of the icon is seen on it: that goes early, and comes late.
    pub fn icon_seen(&self, t: f64) -> f64 {
        let (from, over) = if self.open { (0.02, 0.42) } else { (0.28, 0.4) };
        1.0 - ((self.part(t) - from) / over).clamp(0.0, 1.0)
    }

    /// How much of the card itself: an icon may have another shape than a card, so there is none in the end.
    pub fn card_seen(&self, t: f64) -> f64 {
        (self.part(t) / 0.06).clamp(0.0, 1.0)
    }

    /// Its round corners; `end`: those of the app.
    pub fn round(&self, t: f64, end: f64) -> f64 {
        let (p, icon) = (self.part(t), self.icon.w as f64 * ROUND);
        let soft = icon.max(self.app.w as f64 * SOFT);
        let way = icon + (soft - icon) * (p * 6.0).min(1.0);
        way + (end - way) * p * p
    }

    /// Whether it is so near to its icon that it is before the Dock.
    pub fn is_front(&self, t: f64) -> bool {
        self.part(t) < FRONT
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ICON: Rect = Rect { x: 214.0, y: 1070.0, w: 172.0, h: 162.0 };
    const APP: Rect = Rect { x: 0.0, y: 0.0, w: 720.0, h: 1564.0 };

    /// Measured on a phone: milliseconds after the first change, then left, right, upper and lower edge.
    const PHONE: [[f64; 5]; 9] = [
        [25.0, 96.0, 470.0, 862.0, 1428.0], [50.0, 70.0, 537.0, 654.0, 1442.0], [75.0, 50.0, 589.0, 482.0, 1464.0],
        [100.0, 36.0, 626.0, 346.0, 1487.0], [150.0, 18.0, 674.0, 172.0, 1522.0], [200.0, 9.0, 697.0, 86.0, 1545.0],
        [250.0, 4.0, 709.0, 43.0, 1554.0], [300.0, 2.0, 715.0, 19.0, 1559.0], [400.0, 2.0, 719.0, 4.0, 1562.0],
    ];

    #[test]
    fn it_opens_as_on_the_phone() {
        let c = Card::rest(ICON, APP, false).go(0.0, true);
        let ways = [214.0, 334.0, 1070.0, 332.0];
        let mut all = Vec::new();
        for [ms, edges @ ..] in PHONE {
            let (x, y, w, h) = c.at((ms + 30.0) / 1000.0);
            let off: Vec<f64> = [x, x + w, y, y + h].iter().zip(edges).zip(ways).map(|((a, b), way)| (a - b).abs() / way).collect();
            assert!(off.iter().all(|o| *o < if ms < 60.0 { 0.15 } else { 0.07 }), "{ms} ms: {off:.3?}");
            all.extend(off);
        }
        assert!(all.iter().sum::<f64>() / (all.len() as f64) < 0.03);
    }

    #[test]
    fn it_is_there_in_time() {
        let all = LASTS.as_secs_f64();
        let there = |c: &Card, t, r: Rect| {
            let (x, y, w, h) = c.at(t);
            [(x, r.x), (y, r.y), (w, r.w), (h, r.h)].iter().all(|(a, b)| (a - *b as f64).abs() < 0.01)
        };
        let open = Card::rest(ICON, APP, false).go(0.0, true);
        assert!(there(&open, 0.0, ICON) && there(&open, all, APP) && there(&open, 9.0, APP));
        let back = open.go(5.0, false);
        assert!(there(&back, 0.0, APP) && there(&back, all, ICON));
        assert_eq!((open.icon_seen(0.0), open.card_seen(0.0), open.icon_seen(all), open.card_seen(all)), (1.0, 0.0, 0.0, 1.0));
        assert_eq!((back.icon_seen(all), back.card_seen(all)), (1.0, 0.0));
        assert!((open.round(all, 8.0) - 8.0).abs() < 0.01);
    }

    /// Wherever it is, it goes on from there with the speed it has.
    #[test]
    fn it_turns_around_without_a_jump() {
        let step = 0.001;
        for first in [false, true] {
            for ms in (0..500).step_by(7) {
                let (a, t) = (Card::rest(ICON, APP, !first).go(0.0, first), ms as f64 / 1000.0);
                let b = a.go(t, !first);
                let ((x0, y0, w0, h0), (x1, y1, w1, h1)) = (a.at(t), b.at(0.0));
                assert!((x0 - x1).abs() + (y0 - y1).abs() + (w0 - w1).abs() + (h0 - h1).abs() < 0.01, "{ms}");
                // (what it does in the next moment is what it did in the last one, or nearly)
                if ms > 40 {
                    let (was, is) = (a.at(t).3 - a.at(t - step).3, b.at(step).3 - b.at(0.0).3);
                    assert!((was - is).abs() < 1.5, "{ms}: {was} {is}");
                }
                assert!((b.at(1.0).2 - if first { ICON.w } else { APP.w } as f64).abs() < 0.01);
            }
        }
    }

    #[test]
    fn it_is_before_the_dock_only_near_it() {
        let open = Card::rest(ICON, APP, false).go(0.0, true);
        assert!(open.is_front(0.0) && open.is_front(0.05) && !open.is_front(0.12) && !open.is_front(1.0));
        let back = open.go(1.0, false);
        assert!(!back.is_front(0.0) && back.is_front(0.15) && back.is_front(1.0));
    }

    /// A window that is smaller than its icon, or as large, is nothing to fall over.
    #[test]
    fn tiny_windows() {
        for w in [1.0, 172.0, 173.0] {
            let c = Card::rest(ICON, Rect::new(5.0, 5.0, w, 3.0), false).go(0.0, true);
            for ms in 0..500 {
                let t = ms as f64 / 1000.0;
                let (x, y, w, h) = c.at(t);
                assert!([x, y, w, h, c.icon_seen(t), c.card_seen(t), c.round(t, 8.0)].iter().all(|v| v.is_finite()) && w >= 1.0 && h >= 1.0);
            }
        }
    }
}
