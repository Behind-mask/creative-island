//! How widgets move: springs for their places and sizes, and what is drawn on the way. While one
//! moves, what is on it is a picture: that is laid on the plate again and again, so that a frame
//! takes a small part of the time of drawing it. No system code.

use tiny_skia::{Pixmap, PixmapMut};

/// Something on its way. Whatever its goal does, it goes on from where it is, as fast as it is.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Spring {
    pub at: f32,
    speed: f32,
}

/// How a spring goes: how quickly, and how much of a swing it has (1: none).
#[derive(Clone, Copy)]
pub struct Way(f32, f32);

/// To another place; to another size; up from the desktop and down again; in and out of sight.
const GLIDE: Way = Way(17.0, 0.80);
const STRETCH: Way = Way(20.0, 0.72);
const LIFT: Way = Way(24.0, 0.85);
const SEEN: Way = Way(19.0, 1.0);
/// Seconds from the old size's content to the new one's.
const MIX: f32 = 0.2;
/// Nobody throws a widget faster than this (pixels a second).
const FASTEST: f32 = 4000.0;

impl Spring {
    pub fn on(at: f32) -> Spring {
        Spring { at, speed: 0.0 }
    }

    /// True: it is still on its way. `near`: so near it is there.
    pub fn go(&mut self, to: f32, Way(quick, swing): Way, near: f32, dt: f32) -> bool {
        if (self.at, self.speed) == (to, 0.0) {
            return false;
        }
        // (solved, not added up: it goes the same way whatever a frame takes)
        let (d, v, e) = (self.at - to, self.speed, (-swing * quick * dt).exp());
        (self.at, self.speed) = if swing >= 1.0 {
            let more = (v + quick * d) * dt;
            (to + (d + more) * e, (v - quick * more) * e)
        } else {
            let turns = quick * (1.0 - swing * swing).sqrt();
            let (s, c) = (turns * dt).sin_cos();
            (to + e * (d * c + (v + swing * quick * d) / turns * s), e * (v * c - (swing * quick * v + quick * quick * d) / turns * s))
        };
        if (self.at - to).abs() < near && self.speed.abs() < near * quick {
            *self = Spring::on(to);
        }
        true
    }

    /// Held by someone: it is there, and as fast as the hand.
    fn held(&mut self, at: f32, dt: f32) -> bool {
        let moved = at != self.at;
        self.speed = (self.speed + ((at - self.at) / dt.max(0.004) - self.speed) * 0.35).clamp(-FASTEST, FASTEST);
        self.at = at;
        moved
    }
}

/// Where it is to be, and how.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Goal {
    /// x, y, width, height (pixels of the whole desktop).
    pub at: [f32; 4],
    /// It is held. Then it is above the others.
    pub lifted: bool,
    pub seen: bool,
}

/// One widget on its way.
#[derive(Clone, Copy, Debug)]
pub struct Motion {
    at: [Spring; 4],
    lift: Spring,
    seen: Spring,
    /// From the old content to the new one, 0 to 1.
    mix: f32,
}

impl Motion {
    /// At rest. `seen`: or else it is about to come.
    pub fn new(at: [f32; 4], seen: bool) -> Motion {
        Motion { at: at.map(Spring::on), lift: Spring::default(), seen: Spring::on(seen as u8 as f32), mix: 1.0 }
    }

    /// There at once, for those who want no animations.
    pub fn jump(&mut self, g: &Goal) {
        *self = Motion { lift: Spring::on(g.lifted as u8 as f32), ..Motion::new(g.at, g.seen) };
    }

    /// `place`, `size`: a hand holds that. Returns whether there is something new to see.
    pub fn step(&mut self, g: &Goal, place: bool, size: bool, dt: f32) -> bool {
        let mut news = false;
        for (i, s) in self.at.iter_mut().enumerate() {
            news |= match i < 2 {
                true if place => s.held(g.at[i], dt),
                false if size => s.held(g.at[i], dt),
                still => s.go(g.at[i], if still { GLIDE } else { STRETCH }, 0.4, dt),
            };
        }
        news |= self.lift.go(g.lifted as u8 as f32, LIFT, 0.01, dt);
        news |= self.seen.go(g.seen as u8 as f32, SEEN, 0.01, dt);
        news |= self.mix < 1.0;
        self.mix = (self.mix + dt / MIX).min(1.0);
        news
    }

    pub fn is_at(&self, g: &Goal) -> bool {
        self.at == g.at.map(Spring::on) && self.lift == Spring::on(g.lifted as u8 as f32) && self.seen == Spring::on(g.seen as u8 as f32) && self.mix >= 1.0
    }

    pub fn gone(&self) -> bool {
        self.seen == Spring::on(0.0)
    }

    /// Only its place changes: then its window is as large as at rest.
    pub fn only_glides(&self, g: &Goal) -> bool {
        self.at[2..] == [g.at[2], g.at[3]].map(Spring::on) && !g.lifted && self.lift == Spring::default() && self.seen == Spring::on(1.0)
    }

    /// Its content is another one from now on.
    pub fn mix_anew(&mut self) {
        self.mix = 0.0;
    }

    /// x, y, width, height.
    pub fn at(&self) -> [f32; 4] {
        self.at.map(|s| s.at)
    }

    /// How much of the new content there is: it begins and ends gently.
    pub fn mix(&self) -> f32 {
        self.mix * self.mix * (3.0 - 2.0 * self.mix)
    }

    pub fn lift(&self) -> f32 {
        self.lift.at.clamp(0.0, 1.2)
    }

    pub fn seen(&self) -> f32 {
        self.seen.at.clamp(0.0, 1.0)
    }

    /// So much larger it looks: a little when it is lifted, and it grows a little when it comes.
    pub fn zoom(&self) -> f32 {
        (1.0 + 0.03 * self.lift.at) * (0.82 + 0.18 * self.seen.at)
    }
}

/// A length that is dragged beyond its ends: it gives way less and less, up to `most` more.
pub fn rubber(v: f32, least: f32, largest: f32, most: f32) -> f32 {
    let soft = |over: f32| most * (1.0 - (-over * 0.5 / most).exp());
    if v < least { least - soft(least - v) } else if v > largest { largest + soft(v - largest) } else { v }
}

// -- pictures ---------------------------------------------------------------

fn pixel(img: &[u8], i: usize) -> u32 {
    u32::from_ne_bytes([img[i * 4], img[i * 4 + 1], img[i * 4 + 2], img[i * 4 + 3]])
}

/// Two of the four colours at a time: `a` and `b`, with `k` (0 to 256) of `b`.
fn between(a: u32, b: u32, k: u32) -> u32 {
    const M: u32 = 0x00FF_00FF;
    let low = ((a & M) * (256 - k) + (b & M) * k) >> 8 & M;
    let high = ((a >> 8 & M) * (256 - k) + (b >> 8 & M) * k) & !M;
    low | high
}

/// From one picture to the other, `k` of the way; both begin at the same corner, and what is on both
/// stays as it is meanwhile.
pub fn blend(a: &Pixmap, b: &Pixmap, k: f32) -> Option<Pixmap> {
    let (w, h) = (a.width().max(b.width()), a.height().max(b.height()));
    let mut to = Pixmap::new(w, h)?;
    let k = (k.clamp(0.0, 1.0) * 256.0) as u32;
    let row = |p: &Pixmap, y: usize| -> std::ops::Range<usize> {
        let long = p.width() as usize * 4;
        if y < p.height() as usize { y * long..(y + 1) * long } else { 0..0 }
    };
    for (y, line) in to.data_mut().chunks_exact_mut(w as usize * 4).enumerate() {
        let (p, q) = (&a.data()[row(a, y)], &b.data()[row(b, y)]);
        let both = p.len().min(q.len());
        for ((t, p), q) in line.chunks_exact_mut(4).zip(p[..both].chunks_exact(4)).zip(q[..both].chunks_exact(4)) {
            let (p, q) = (u32::from_ne_bytes([p[0], p[1], p[2], p[3]]), u32::from_ne_bytes([q[0], q[1], q[2], q[3]]));
            if p | q != 0 {
                t.copy_from_slice(&between(p, q, k).to_ne_bytes());
            }
        }
        let (rest, share) = if p.len() > q.len() { (p, 256 - k) } else { (q, k) };
        for (t, c) in line[both..].chunks_exact_mut(4).zip(rest[both..].chunks_exact(4)) {
            let c = u32::from_ne_bytes([c[0], c[1], c[2], c[3]]);
            if c != 0 {
                t.copy_from_slice(&between(0, c, share).to_ne_bytes());
            }
        }
    }
    Some(to)
}

/// A rounded rectangle, in pixels of the window.
#[derive(Clone, Copy, Debug)]
pub struct Shape {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub r: f32,
}

impl Shape {
    /// How far a point is outside of it (inside: less than 0).
    fn outside(&self, x: f32, y: f32) -> f32 {
        let r = self.r.min(self.w / 2.0).min(self.h / 2.0);
        let dx = (x - self.x - self.w / 2.0).abs() - self.w / 2.0 + r;
        let dy = (y - self.y - self.h / 2.0).abs() - self.h / 2.0 + r;
        if dx > 0.0 && dy > 0.0 { dx.hypot(dy) - r } else { dx.max(dy) - r }
    }
}

/// Lay a picture on what is there: its corner at `at`, `zoom` times as large, `share` of it, and only
/// inside of the shape.
pub fn lay(to: &mut PixmapMut, img: &Pixmap, at: (f32, f32), zoom: f32, share: f32, shape: Shape) {
    let (w, h, iw, ih) = (to.width() as i32, to.height() as i32, img.width() as i32, img.height() as i32);
    let end = |from: f32, long: i32, shape: f32, most: i32| ((from + long as f32 * zoom).min(shape).ceil() as i32).clamp(0, most);
    let (x0, x1) = ((at.0.max(shape.x).floor() as i32).max(0), end(at.0, iw, shape.x + shape.w, w));
    let (y0, y1) = ((at.1.max(shape.y).floor() as i32).max(0), end(at.1, ih, shape.y + shape.h, h));
    let whole = (zoom - 1.0).abs() < 1e-4 && at.0.fract() == 0.0 && at.1.fract() == 0.0;
    // (in 65536ths of a pixel of the picture)
    const ONE: f32 = 65536.0;
    let from = |v: i32, at: f32| ((v as f32 + 0.5 - at) / zoom - 0.5) * ONE;
    let step = (ONE / zoom) as i32;
    let (data, share) = (img.data(), (share.clamp(0.0, 1.0) * 256.0) as u32);
    let out = to.data_mut();
    let edge = |d: f32| (0.5 - d).clamp(0.0, 1.0);
    for y in y0..y1 {
        let v = from(y, at.1).round() as i32;
        let corner = (y as f32) < shape.y + shape.r || (y as f32) > shape.y + shape.h - shape.r - 1.0;
        let mut u = from(x0, at.0).round() as i32;
        for x in x0..x1 {
            let (sx, sy) = (u >> 16, v >> 16);
            let c = if whole {
                pixel(data, (sy.clamp(0, ih - 1) * iw + sx.clamp(0, iw - 1)) as usize)
            } else {
                let get = |x: i32, y: i32| pixel(data, (y.clamp(0, ih - 1) * iw + x.clamp(0, iw - 1)) as usize);
                let (a, b, c, d) = (get(sx, sy), get(sx + 1, sy), get(sx, sy + 1), get(sx + 1, sy + 1));
                if a | b | c | d == 0 { 0 } else {
                    let (kx, ky) = ((u >> 8 & 0xFF) as u32, (v >> 8 & 0xFF) as u32);
                    between(between(a, b, kx), between(c, d, kx), ky)
                }
            };
            u += step;
            if c == 0 {
                continue;
            }
            let near = corner || (x as f32) < shape.x + 1.0 || (x as f32) > shape.x + shape.w - 2.0;
            let part = if near { (share as f32 * edge(shape.outside(x as f32 + 0.5, y as f32 + 0.5))) as u32 } else { share };
            let c = if part < 256 { between(0, c, part) } else { c };
            let i = (y * w + x) as usize;
            let a = c.to_ne_bytes()[3] as u32;
            let sum = if a == 255 { c } else {
                // (what is below shows through by 255 - a; one more, so that nothing gets darker)
                let below = between(0, pixel(out, i), 256 - a - (a >> 7));
                let mut s = below.to_ne_bytes();
                s.iter_mut().zip(c.to_ne_bytes()).for_each(|(s, c)| *s = s.saturating_add(c));
                u32::from_ne_bytes(s)
            };
            out[i * 4..i * 4 + 4].copy_from_slice(&sum.to_ne_bytes());
        }
    }
}

/// A soft shadow below what is there already.
pub fn shade(to: &mut PixmapMut, shape: Shape, soft: f32, dark: f32) {
    let w = to.width() as usize;
    for (y, line) in to.data_mut().chunks_exact_mut(w * 4).enumerate() {
        for (x, c) in line.chunks_exact_mut(4).enumerate().filter(|(_, c)| c[3] < 255) {
            let d = shape.outside(x as f32 + 0.5, y as f32 + 0.5);
            if d < soft {
                let near = 1.0 - (d / soft).max(0.0);
                c[3] += ((255 - c[3]) as f32 * dark * near * near) as u8;
            }
        }
    }
}

/// So much of all that is there.
pub fn dim(to: &mut PixmapMut, share: f32) {
    let k = (share.clamp(0.0, 1.0) * 256.0) as u32;
    if k < 256 {
        for c in to.data_mut().chunks_exact_mut(4) {
            let v = u32::from_ne_bytes([c[0], c[1], c[2], c[3]]);
            c.copy_from_slice(&between(0, v, k).to_ne_bytes());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HERE: Goal = Goal { at: [100.0, 50.0, 240.0, 240.0], lifted: false, seen: true };

    /// The way of one of its four numbers, picture by picture.
    fn way(m: &mut Motion, g: Goal, which: usize, dt: f32) -> Vec<f32> {
        let mut all = Vec::new();
        while m.step(&g, false, false, dt) {
            all.push(m.at()[which]);
            assert!(all.len() < 400, "it never ends");
        }
        assert!(m.is_at(&g));
        all
    }

    #[test]
    fn it_goes_there_with_a_small_swing() {
        for dt in [1.0 / 144.0, 1.0 / 60.0, 1.0 / 20.0] {
            let mut m = Motion::new(HERE.at, true);
            assert!(!m.step(&HERE, false, false, dt), "at rest there is nothing to do");
            let all = way(&mut m, Goal { at: [364.0, 50.0, 240.0, 240.0], ..HERE }, 0, dt);
            let most = all.iter().copied().fold(0.0, f32::max);
            assert!((364.5..380.0).contains(&most), "{most}");
            let long = all.len() as f32 * dt;
            assert!((0.25..0.9).contains(&long), "{long} s");
            // gently at first
            assert!(all[0] - 100.0 < 264.0 * 0.45);
        }
    }

    #[test]
    fn the_same_way_whatever_a_frame_takes() {
        let to = Goal { at: [364.0, 50.0, 504.0, 240.0], ..HERE };
        let at = |n: i32| {
            let mut m = Motion::new(HERE.at, true);
            (0..n).for_each(|_| _ = m.step(&to, false, false, 0.12 / n as f32));
            m.at()
        };
        for (a, b) in at(2).into_iter().zip(at(24)) {
            assert!((a - b).abs() < 0.1, "{a} {b}");
        }
    }

    #[test]
    fn let_go_it_goes_on_as_fast_as_the_hand() {
        let mut m = Motion::new(HERE.at, true);
        let hold = |x: f32| Goal { at: [x, 50.0, 240.0, 240.0], lifted: true, seen: true };
        for i in 1..12 {
            m.step(&hold(100.0 + 10.0 * i as f32), true, false, 0.016);
            assert_eq!(m.at()[0], 100.0 + 10.0 * i as f32, "it is where the hand is");
        }
        assert!(m.zoom() > 1.0 && m.lift() > 0.5);
        let before = m.at()[0];
        m.step(&Goal { at: [before, 50.0, 240.0, 240.0], ..HERE }, false, false, 0.016);
        assert!(m.at()[0] > before + 3.0, "{}", m.at()[0] - before);
        // held still for a while it is not thrown
        for _ in 0..30 {
            m.step(&hold(300.0), true, false, 0.016);
        }
        m.step(&Goal { at: [300.0, 50.0, 240.0, 240.0], ..HERE }, false, false, 0.016);
        assert!((m.at()[0] - 300.0).abs() < 0.1);
    }

    #[test]
    fn comes_and_goes() {
        let mut m = Motion::new(HERE.at, false);
        assert!(m.gone() && m.zoom() < 0.9);
        way(&mut m, HERE, 0, 0.016);
        assert_eq!((m.seen(), m.zoom()), (1.0, 1.0));
        assert!(m.only_glides(&Goal { at: [0.0, 0.0, 240.0, 240.0], ..HERE }) && !m.only_glides(&Goal { at: [100.0, 50.0, 504.0, 240.0], ..HERE }));
        way(&mut m, Goal { seen: false, ..HERE }, 0, 0.016);
        assert!(m.gone());
        m.jump(&HERE);
        assert!(m.is_at(&HERE));
    }

    #[test]
    fn beyond_its_ends_it_gives_way_less_and_less() {
        let r = |v| rubber(v, 160.0, 336.0, 24.0);
        assert_eq!([r(160.0), r(250.0), r(336.0)], [160.0, 250.0, 336.0]);
        assert!(r(346.0) > 339.0 && r(346.0) < 346.0 && r(2000.0) <= 360.0 && r(-500.0) >= 136.0);
        assert!(r(400.0) > r(380.0));
    }

    fn filled(w: u32, h: u32, c: [u8; 4]) -> Pixmap {
        let mut p = Pixmap::new(w, h).unwrap();
        p.data_mut().chunks_exact_mut(4).for_each(|t| t.copy_from_slice(&c));
        p
    }

    fn at(p: &Pixmap, x: u32, y: u32) -> [u8; 4] {
        let c = p.pixel(x, y).unwrap();
        [c.red(), c.green(), c.blue(), c.alpha()]
    }

    #[test]
    fn what_is_on_both_stays_as_it_is() {
        let (a, b) = (filled(10, 10, [80, 90, 100, 200]), filled(20, 10, [80, 90, 100, 200]));
        for k in [0.0, 0.3, 0.5, 1.0] {
            let m = blend(&a, &b, k).unwrap();
            assert_eq!((m.width(), m.height()), (20, 10));
            assert!(at(&m, 5, 5).iter().zip([80, 90, 100, 200]).all(|(a, b)| a.abs_diff(b) <= 1), "{k}: {:?}", at(&m, 5, 5));
            assert!(at(&m, 15, 5)[3].abs_diff((200.0 * k) as u8) <= 1, "the new part comes in");
        }
        assert_eq!(blend(&b, &a, 1.0).unwrap().data()[15 * 4 + 3], 0, "the old part is gone");
    }

    #[test]
    fn laid_on_the_plate() {
        let shape = Shape { x: 10.0, y: 10.0, w: 80.0, h: 80.0, r: 20.0 };
        for zoom in [1.0, 1.03, 0.9] {
            let mut p = filled(100, 100, [0, 0, 60, 255]);
            lay(&mut p.as_mut(), &filled(60, 200, [200, 0, 0, 255]), (10.0, 10.0), zoom, 1.0, shape);
            assert_eq!(at(&p, 40, 50), [200, 0, 0, 255], "{zoom}");
            assert_eq!([at(&p, 85, 50), at(&p, 40, 95), at(&p, 11, 11), at(&p, 5, 50)], [[0, 0, 60, 255]; 4], "only on the plate, and only where it is");
            // half of it
            let mut p = filled(100, 100, [0, 0, 60, 255]);
            lay(&mut p.as_mut(), &filled(60, 60, [200, 0, 0, 255]), (10.0, 10.0), zoom, 0.5, shape);
            let c = at(&p, 40, 40);
            assert!(c[0].abs_diff(100) < 3 && c[2].abs_diff(30) < 3 && c[3] >= 253, "{c:?}");
        }
        // half see-through
        let mut p = filled(100, 100, [100, 100, 100, 255]);
        lay(&mut p.as_mut(), &filled(60, 60, [128, 128, 128, 128]), (10.0, 10.0), 1.0, 1.0, shape);
        assert!(at(&p, 40, 40)[0].abs_diff(178) < 3 && at(&p, 40, 40)[3] >= 253, "{:?}", at(&p, 40, 40));
        // partly out of the window
        lay(&mut p.as_mut(), &filled(60, 60, [128, 128, 128, 128]), (-30.0, 80.0), 1.2, 1.0, Shape { x: -30.0, y: 80.0, ..shape });
    }

    #[test]
    fn a_shadow_only_outside() {
        let mut p = Pixmap::new(100, 100).unwrap();
        let shape = Shape { x: 30.0, y: 30.0, w: 40.0, h: 40.0, r: 10.0 };
        lay(&mut p.as_mut(), &filled(40, 40, [9, 9, 9, 255]), (30.0, 30.0), 1.0, 1.0, shape);
        shade(&mut p.as_mut(), shape, 20.0, 0.4);
        assert_eq!(at(&p, 50, 50), [9, 9, 9, 255]);
        let all = [at(&p, 50, 72)[3], at(&p, 50, 80)[3], at(&p, 50, 95)[3]];
        assert!(all[0] > 60 && all[0] > all[1] && all[1] > 0 && all[2] == 0, "{all:?}");
        dim(&mut p.as_mut(), 0.5);
        assert!(at(&p, 50, 50)[3].abs_diff(127) <= 1);
    }
}
