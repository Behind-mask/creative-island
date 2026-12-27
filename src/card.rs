//! An app opens as a card that grows out of its icon, and shrinks back into it when it is put away.
//!
//! Its size is on a spring, and its middle on another one that sets out a little later: so it
//! grows around the icon first, and then moves to its place. On the way back it goes down into its place
//! last. Each spring keeps its speed when it is told to go elsewhere, so the card can turn around at any
//! time without a jump.
//!
//! There is only ever one icon: the card begins as the icon itself, with its colour, its corners and its
//! size, and ends as that, a little smaller. The Dock's icon is away meanwhile, and swells from there.

use std::time::Duration;

use tiny_skia::Pixmap;

use crate::ui::Rect;

/// So long it takes. (The last hundredth of the way is so slow that nobody waits for it.)
pub const LASTS: Duration = Duration::from_millis(420);
/// The middle sets out so much later (seconds).
const LATER: f64 = 0.03;
/// How stiff the springs are: width, height and middle; on the way back the height, and the middle, which
/// swings a little.
const WIDE: f64 = 22.0;
const HIGH: f64 = 20.0;
const LOW: f64 = 24.0;
const DOWN: (f64, f64) = (16.5, 0.92);
/// So large the icon is when it lands; the Dock lets it swell from there.
pub const LANDS: f64 = 0.92;
/// Round corners are no larger than this on the way, of the app's width.
const SOFT: f64 = 0.045;
/// The icon of a program that starts is at most so much larger in the middle of its card.
const WAITING: f64 = 0.5;
/// So long (seconds) until a card that was sent on is as round as it has to be there.
const ROUNDS: f64 = 0.15;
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
    /// How round the icon is.
    corner: f64,
    /// Where it goes: open, or into its icon.
    pub open: bool,
    /// Its program only starts: the icon stays in its middle.
    pub waits: bool,
    /// How round it was when it was sent on.
    was: Option<f64>,
}

impl Card {
    /// At rest in its icon, or open.
    pub fn rest(icon: Rect, app: Rect, corner: f64, open: bool) -> Card {
        let r = if open { app } else { icon };
        let s = |v: f32| Spring::rest(v as f64);
        Card { w: s(r.w), h: s(r.h), x: s(r.x + r.w / 2.0), y: s(r.y + r.h / 2.0), icon, app, corner, open, waits: false, was: None }
    }

    /// The same at rest with its icon elsewhere, perhaps in another size.
    pub fn aimed(&self, icon: Rect, app: Rect, open: bool) -> Card {
        Card { waits: self.waits, ..Card::rest(icon, app, self.corner * (icon.w / self.icon.w.max(1.0)) as f64, open) }
    }

    /// After `t` seconds it is known that the window is here: it goes on to there, without a jump. `end`: the
    /// round corners of the window.
    pub fn sent(&self, t: f64, app: Rect, end: f64) -> Card {
        Card { was: Some(self.round(t, end)), ..Card { app, ..*self }.go(t, true) }
    }

    /// The same, back to its icon, which may be elsewhere by now.
    pub fn called_back(&self, t: f64, icon: Rect, end: f64) -> Card {
        Card { was: Some(self.round(t, end)), ..Card { icon, ..*self }.go(t, false) }
    }

    /// `t` seconds after it was told the last time it is told again.
    pub fn go(&self, t: f64, open: bool) -> Card {
        let r = if open { self.app } else { smaller(self.icon) };
        let (x, y) = ((r.x + r.w / 2.0) as f64, (r.y + r.h / 2.0) as f64);
        Card {
            w: self.w.turn(t, r.w as f64, (WIDE, 1.0), 0.0),
            h: self.h.turn(t, r.h as f64, (if open { HIGH } else { LOW }, 1.0), 0.0),
            x: self.x.turn(t, x, if open { (WIDE, 1.0) } else { DOWN }, if open { LATER } else { 0.0 }),
            y: self.y.turn(t, y, if open { (WIDE, 1.0) } else { DOWN }, if open { LATER } else { 0.0 }),
            open,
            was: None,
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
        if self.waits {
            return 1.0;
        }
        let (from, over) = if self.open { (0.2, 0.32) } else { (0.27, 0.27) };
        1.0 - ((self.part(t) - from) / over).clamp(0.0, 1.0)
    }

    /// How large the icon is on it: as large as fits, in its middle.
    pub fn icon_size(&self, t: f64) -> f64 {
        let (.., w, h) = self.at(t);
        let (now, own) = (w.min(h), self.icon.w.min(self.icon.h).max(1.0) as f64);
        if self.waits && now > own { own * (1.0 + WAITING * (1.0 - (1.0 - now / own).exp())) } else { now }
    }

    /// How much of its finely drawn picture is seen, which is good for the size it has in the Dock only.
    pub fn fine_seen(&self, t: f64) -> f64 {
        let grown = self.icon_size(t) / (self.icon.w.min(self.icon.h) as f64).max(1.0);
        self.icon_seen(t) * (1.0 - ((grown - 1.2) / 0.8).clamp(0.0, 1.0))
    }

    /// How much of the card itself is seen when the icon has another shape: none in the end.
    pub fn card_seen(&self, t: f64) -> f64 {
        (self.part(t) / 0.12).clamp(0.0, 1.0)
    }

    /// Its round corners: they grow with it; `end`: those of the app.
    pub fn round(&self, t: f64, end: f64) -> f64 {
        let p = self.part(t);
        let (.., w, h) = self.at(t);
        let grown = self.corner * w.min(h) / (self.icon.w.min(self.icon.h) as f64).max(1.0);
        let way = grown.min((self.app.w as f64 * SOFT).max(self.corner));
        let round = way + (end - way) * p * p;
        self.was.map_or(round, |was| was + (round - was) * (t / ROUNDS).clamp(0.0, 1.0))
    }

    /// Whether it is so near to its icon that it is before the Dock.
    pub fn is_front(&self, t: f64) -> bool {
        self.part(t) < FRONT
    }
}

/// The icon as it lands.
fn smaller(r: Rect) -> Rect {
    let (w, h) = (r.w * LANDS as f32, r.h * LANDS as f32);
    Rect::new(r.x + (r.w - w) / 2.0, r.y + (r.h - h) / 2.0, w, h)
}

/// What an icon is made of, as far as a card can go on with that.
#[derive(Clone, Debug, PartialEq)]
pub struct Plate {
    /// The part of the picture that has something on it: from where, and how much of it (pixels).
    pub part: (u32, u32, u32, u32),
    /// How round it is there, of its width.
    pub corner: f32,
    /// The colours of its sides from the top down, when it is a plate with something on it. None: it has a
    /// shape of its own.
    pub sides: Option<Vec<[u8; 3]>>,
}

/// So many colours from the top down.
const ROWS: u32 = 32;

pub fn plate(p: &Pixmap) -> Plate {
    let (w, h) = (p.width(), p.height());
    let solid = |x: u32, y: u32| p.pixel(x.min(w - 1), y.min(h - 1)).is_some_and(|c| c.alpha() > 200);
    let (mut l, mut t, mut r, mut b) = (w, h, 0, 0);
    for (i, c) in p.data().as_chunks::<4>().0.iter().enumerate().filter(|(_, c)| c[3] > 128) {
        let _ = c;
        let (x, y) = (i as u32 % w, i as u32 / w);
        (l, t, r, b) = (l.min(x), t.min(y), r.max(x + 1), b.max(y + 1));
    }
    if r <= l || b <= t {
        return Plate { part: (0, 0, w, h), corner: 0.24, sides: None };
    }
    let (pw, ph) = (r - l, b - t);
    let part = (l, t, pw, ph);
    // (a corner that is a quarter of a circle leaves so much of the diagonal free)
    let free = (0..pw.min(ph) / 2).find(|k| solid(l + k, t + k)).unwrap_or(0);
    let corner = (free as f32 * 3.414 / pw as f32).clamp(0.0, 0.5);
    let near = |a: u32, b: u32| a.abs_diff(b) * 8 <= a.max(b);
    let inset = |v: u32| (v / 20).max(1);
    // (the middle of each side has to be there)
    let whole = near(pw, ph) && (30..=70).step_by(4).all(|k| {
        let (x, y) = (l + pw * k / 100, t + ph * k / 100);
        solid(x, t + inset(ph)) && solid(x, b - 1 - inset(ph)) && solid(l + inset(pw), y) && solid(r - 1 - inset(pw), y)
    });
    let row = |i: u32| {
        // (not where the corners are)
        let y = (t + ph * (2 * i + 1) / (2 * ROWS)).clamp(t + (corner * ph as f32) as u32, (b - 1).saturating_sub((corner * ph as f32) as u32).max(t + (corner * ph as f32) as u32));
        let at = |x: u32| p.pixel(x.min(w - 1), y.min(h - 1)).map_or([0; 3], |c| { let c = c.demultiply(); [c.red() as u32, c.green() as u32, c.blue() as u32] });
        let (a, z) = (at(l + inset(pw)), at(r - 1 - inset(pw)));
        [0, 1, 2].map(|k| ((a[k] + z[k]) / 2) as u8)
    };
    Plate { part, corner: if whole { corner } else { 0.24 }, sides: whole.then(|| (0..ROWS).map(row).collect()) }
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
        let c = Card::rest(ICON, APP, 40.0, false).go(0.0, true);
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
        let open = Card::rest(ICON, APP, 40.0, false).go(0.0, true);
        assert!(there(&open, 0.0, ICON) && there(&open, all, APP) && there(&open, 9.0, APP));
        let back = open.go(5.0, false);
        assert!(there(&back, 0.0, APP) && there(&back, all, smaller(ICON)));
        assert_eq!((open.icon_seen(0.0), open.card_seen(0.0), open.icon_seen(all), open.card_seen(all)), (1.0, 0.0, 0.0, 1.0));
        assert_eq!((back.icon_seen(all), back.card_seen(all)), (1.0, 0.0));
        // (it begins with the icon's own corners)
        assert_eq!(open.round(0.0, 8.0), 40.0);
        assert!((open.round(all, 8.0) - 8.0).abs() < 0.01);
    }

    /// Wherever it is, it goes on from there with the speed it has.
    #[test]
    fn it_turns_around_without_a_jump() {
        let step = 0.001;
        for first in [false, true] {
            for ms in (0..500).step_by(7) {
                let (a, t) = (Card::rest(ICON, APP, 40.0, !first).go(0.0, first), ms as f64 / 1000.0);
                let b = a.go(t, !first);
                let ((x0, y0, w0, h0), (x1, y1, w1, h1)) = (a.at(t), b.at(0.0));
                assert!((x0 - x1).abs() + (y0 - y1).abs() + (w0 - w1).abs() + (h0 - h1).abs() < 0.01, "{ms}");
                // (what it does in the next moment is what it did in the last one, or nearly)
                if ms > 40 {
                    let (was, is) = (a.at(t).3 - a.at(t - step).3, b.at(step).3 - b.at(0.0).3);
                    assert!((was - is).abs() < 1.5, "{ms}: {was} {is}");
                }
                assert!((b.at(1.0).2 - if first { smaller(ICON).w } else { APP.w } as f64).abs() < 0.01);
            }
        }
    }

    /// The window is somewhere else than it was the last time, or there is none after all: nothing jumps.
    #[test]
    fn it_is_sent_on_without_a_jump() {
        let there = Rect::new(900.0, 200.0, 1000.0, 500.0);
        for ms in (0..900).step_by(13) {
            let (a, t) = (Card { waits: true, ..Card::rest(ICON, APP, 40.0, false) }.go(0.0, true), ms as f64 / 1000.0);
            for b in [a.sent(t, there, 8.0), a.called_back(t, ICON, 8.0)] {
                let ((x0, y0, w0, h0), (x1, y1, w1, h1)) = (a.at(t), b.at(0.0));
                assert!((x0 - x1).abs() + (y0 - y1).abs() + (w0 - w1).abs() + (h0 - h1).abs() < 0.01, "{ms}");
                assert!((a.round(t, 8.0) - b.round(0.0, 8.0)).abs() < 0.01 && (a.icon_size(t) - b.icon_size(0.0)).abs() < 0.01, "{ms}");
            }
            let all = LASTS.as_secs_f64();
            let (x, y, w, h) = a.sent(t, there, 8.0).at(all);
            assert!((x - 900.0).abs() + (y - 200.0).abs() + (w - 1000.0).abs() + (h - 500.0).abs() < 0.01);
            assert!((a.sent(t, there, 8.0).round(all, 8.0) - 8.0).abs() < 0.01);
            let home = smaller(ICON);
            assert!((a.called_back(t, ICON, 8.0).at(all).2 - home.w as f64).abs() < 0.01);
        }
    }

    /// While a program starts, its icon stays in the middle: it grows a little, and never more than the card.
    #[test]
    fn the_icon_waits_in_the_middle() {
        let c = Card { waits: true, ..Card::rest(ICON, APP, 40.0, false) }.go(0.0, true);
        let mut last = 0.0;
        for ms in 0..500 {
            let t = ms as f64 / 1000.0;
            let (size, (.., w, h)) = (c.icon_size(t), c.at(t));
            assert!(size >= last - 0.001 && size <= w.min(h) + 0.001 && c.icon_seen(t) == 1.0, "{ms}: {size}");
            last = size;
        }
        assert!(last > 162.0 * 1.3 && last < 162.0 * 1.5, "{last}");
    }

    #[test]
    fn it_is_before_the_dock_only_near_it() {
        let open = Card::rest(ICON, APP, 40.0, false).go(0.0, true);
        assert!(open.is_front(0.0) && open.is_front(0.05) && !open.is_front(0.12) && !open.is_front(1.0));
        let back = open.go(1.0, false);
        assert!(!back.is_front(0.0) && back.is_front(0.15) && back.is_front(1.0));
    }

    /// A window that is smaller than its icon, or as large, is nothing to fall over.
    #[test]
    fn tiny_windows() {
        for w in [1.0, 172.0, 173.0] {
            let c = Card::rest(ICON, Rect::new(5.0, 5.0, w, 3.0), 40.0, false).go(0.0, true);
            for ms in 0..500 {
                let t = ms as f64 / 1000.0;
                let (x, y, w, h) = c.at(t);
                assert!([x, y, w, h, c.icon_seen(t), c.card_seen(t), c.round(t, 8.0)].iter().all(|v| v.is_finite()) && w >= 1.0 && h >= 1.0);
            }
        }
    }

    /// The way back, measured on the phone: milliseconds, then width, and the middle across and down.
    #[test]
    fn it_lands_as_on_the_phone() {
        let icon = Rect::new(443.0, 1383.0, 108.0, 108.0);
        let back = Card::rest(icon, APP, 30.0, true).go(0.0, false);
        for [ms, w, x, y] in [[118.0, 250.0, 431.0, 1155.0], [135.0, 214.0, 443.0, 1195.0], [152.0, 187.0, 452.0, 1241.0], [168.0, 164.0, 462.0, 1283.0], [185.0, 145.0, 470.0, 1319.0], [243.0, 110.0, 487.0, 1397.0], [292.0, 102.0, 494.0, 1426.0]] {
            let (l, t, wide, high) = back.at(ms / 1000.0);
            let off = [wide - w, l + wide / 2.0 - x, t + high / 2.0 - y];
            assert!(off[0].abs() < 25.0 && off[1].abs() < 20.0 && off[2].abs() < 40.0, "{ms} ms: {off:.0?}");
        }
    }

    fn icon(of: impl Fn(f32, f32) -> Option<[u8; 3]>) -> Pixmap {
        let mut p = Pixmap::new(100, 100).unwrap();
        for (i, c) in p.pixels_mut().iter_mut().enumerate() {
            if let Some([r, g, b]) = of((i % 100) as f32 + 0.5, (i / 100) as f32 + 0.5) {
                *c = tiny_skia::PremultipliedColorU8::from_rgba(r, g, b, 255).unwrap();
            }
        }
        p
    }

    #[test]
    fn what_an_icon_is_made_of() {
        // a round square with some room around it, red above and blue below, and something white on it
        let round = |x: f32, y: f32| { let d = |v: f32| ((10.0 + 20.0 - v).max(v - 70.0)).max(0.0); d(x).hypot(d(y)) <= 20.0 };
        let p = plate(&icon(|x, y| round(x, y).then(|| if (40.0..60.0).contains(&x) && (40.0..60.0).contains(&y) { [255; 3] } else if y < 50.0 { [200, 0, 0] } else { [0, 0, 200] })));
        assert_eq!(p.part, (10, 10, 80, 80));
        assert!((p.corner - 0.25).abs() < 0.05, "{}", p.corner);
        let sides = p.sides.unwrap();
        assert_eq!((sides[0], sides[12], sides[20], sides[31]), ([200, 0, 0], [200, 0, 0], [0, 0, 200], [0, 0, 200]));
        // a triangle has a shape of its own; and nothing at all
        assert_eq!(plate(&icon(|x, y| ((x - 50.0).abs() < y / 2.0).then_some([9; 3]))).sides, None);
        assert_eq!(plate(&icon(|_, _| None)).part, (0, 0, 100, 100));
        // one that fills all of it, up to the edge
        let p = plate(&icon(|_, _| Some([1, 2, 3])));
        assert_eq!((p.part, p.corner, p.sides.unwrap()[5]), ((0, 0, 100, 100), 0.0, [1, 2, 3]));
    }
}
