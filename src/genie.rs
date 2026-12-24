//! The genie effect: a window that is put away pours into its icon in the Dock.
//!
//! Its sides bend into two smooth curves that end at the icon, and between those the picture
//! slides into it. How wide a line of the picture is depends only on where it is just now, so it
//! gets narrower on its way, as in a funnel. On the way back it is the same, from the end to the
//! beginning.

use std::time::Duration;

use tiny_skia::{Pixmap, PixmapMut};

use crate::shell::Area;
use crate::ui::Rect;

/// How long one takes, there or back.
pub const LASTS: Duration = Duration::from_millis(440);
/// The sides have bent when so much of the time is over ...
const BENT: f32 = 0.5;
/// ... and the picture begins to slide here.
const SLIDES: f32 = 0.12;

/// The edge of the screen where the Dock is.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Edge {
    #[default]
    Bottom,
    Left,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Way {
    /// Into the icon.
    In,
    Out,
}

/// A window, and the icon it belongs to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot {
    pub id: u64,
    pub minimised: bool,
    /// Where it is (of no use while it is minimised).
    pub area: Area,
    /// In pixels of the desktop, as the other.
    pub icon: Area,
}

/// What the effect has to know beforehand: a window that is put away with its own button gives no
/// time to ask.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Layout {
    pub spots: Vec<Spot>,
    pub edge: Edge,
    /// The Dock's window, so that the picture goes behind it; 0: before everything.
    pub dock: u64,
}

/// Which moment (0 the window, 1 gone) to show after so long; None: it is over.
pub fn moment(since: Duration, way: Way) -> Option<f32> {
    let x = since.as_secs_f32() / LASTS.as_secs_f32();
    (x < 1.0).then_some(if way == Way::In { x } else { 1.0 - x })
}

fn smooth(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

fn bend(t: f32) -> f32 {
    smooth(t / BENT)
}

/// Slowly at first, as if something pulled.
fn slide(t: f32) -> f32 {
    let x = ((t - SLIDES) / (1.0 - SLIDES)).clamp(0.0, 1.0);
    x * x * (3.0 - x) / 2.0
}

fn between(a: f32, b: f32, k: f32) -> f32 {
    a + (b - a) * k
}

/// A place as the funnel sees it: from `v0` to `v1` towards the Dock, from `u0` to `u1` across.
#[derive(Clone, Copy)]
struct Turned {
    v0: f32,
    v1: f32,
    u0: f32,
    u1: f32,
}

impl Turned {
    fn new(r: Rect, edge: Edge) -> Turned {
        let (w, h) = (r.w.max(1.0), r.h.max(1.0));
        match edge {
            Edge::Bottom => Turned { v0: r.y, v1: r.y + h, u0: r.x, u1: r.x + w },
            Edge::Right => Turned { v0: r.x, v1: r.x + w, u0: r.y, u1: r.y + h },
            Edge::Left => Turned { v0: -(r.x + w), v1: -r.x, u0: r.y, u1: r.y + h },
        }
    }
}

/// The funnel at one moment.
struct Funnel {
    window: Turned,
    icon: Turned,
    bend: f32,
    /// Where the picture begins and ends towards the Dock. What is beyond the end is in the icon.
    begins: f32,
    ends: f32,
}

impl Funnel {
    fn new(from: Rect, to: Rect, edge: Edge, t: f32) -> Funnel {
        let t = if t.is_finite() { t.clamp(0.0, 1.0) } else { 1.0 };
        let (window, icon, bend) = (Turned::new(from, edge), Turned::new(to, edge), bend(t));
        let begins = window.v0 + (icon.v1 - window.v0).max(0.0) * slide(t);
        // (a window may reach further than the icon: that is not cut off at once)
        let last = between(window.v1.max(icon.v1), icon.v1, bend);
        let ends = if t >= 1.0 { begins } else { (begins + window.v1 - window.v0).min(last) };
        Funnel { window, icon, bend, begins, ends }
    }

    /// From where to where a line reaches that is at `v`.
    fn sides(&self, v: f32) -> (f32, f32) {
        let k = smooth((v - self.window.v0) / (self.icon.v0 - self.window.v0).max(1.0)) * self.bend;
        (between(self.window.u0, self.icon.u0, k), between(self.window.u1, self.icon.u1, k))
    }

    /// How much of the line of pixels from `v` on is covered: 0 to 256.
    fn cover(&self, v: f32) -> u32 {
        covered(v, self.begins, self.ends)
    }

    /// Which line of the picture, `n` lines long, is in the middle of that line: with 8 bits after
    /// the point.
    fn source(&self, v: f32, n: u32) -> i32 {
        let s = (v + 0.5 - self.begins) * n as f32 / (self.window.v1 - self.window.v0) - 0.5;
        ((s * 256.0).round() as i32).clamp(0, (n as i32 - 1) * 256)
    }
}

/// How much of the pixel from `p` to `p + 1` is between `a` and `b`: 0 to 256.
fn covered(p: f32, a: f32, b: f32) -> u32 {
    (((p + 1.0).min(b) - p.max(a)).clamp(0.0, 1.0) * 256.0).round() as u32
}

/// The four parts of a pixel with room between them, to work on all at once.
fn spread(p: [u8; 4]) -> u64 {
    let p = u32::from_le_bytes(p) as u64;
    p & 0x00FF_00FF | (p & 0xFF00_FF00) << 24
}

const PARTS: u64 = 0x00FF_00FF_00FF_00FF;

/// `f`: 0 to 256.
fn mix(a: u64, b: u64, f: u32) -> u64 {
    (a * (256 - f) as u64 + b * f as u64) >> 8 & PARTS
}

/// Only `cover` (0 to 256) of it.
fn joined(p: u64, cover: u32) -> [u8; 4] {
    let p = if cover >= 256 { p } else { p * cover as u64 >> 8 & PARTS };
    ((p | p >> 24) as u32 & 0x00FF_00FF | (p >> 24) as u32 & 0xFF00_FF00).to_le_bytes()
}

/// How a line of the picture, `n` pixels long, is made as long as from `a` to `b`: places with
/// 16 bits after the point.
#[derive(Clone, Copy, Default)]
struct Line {
    first: i64,
    step: i64,
    /// So many pixels of the picture make one: more than one where it is much smaller.
    many: u32,
    a: f32,
    b: f32,
    /// The pixels that are wholly in it.
    whole: (i32, i32),
}

impl Line {
    fn new(n: u32, a: f32, b: f32) -> Line {
        let step = n as f32 / (b - a).max(0.01);
        let many = if step > 1.25 { (step.ceil() as u32).min(64) } else { 1 };
        Line { first: ((-a * step) as f64 * 65536.0) as i64, step: (step as f64 * 65536.0) as i64, many, a, b, whole: (a.ceil() as i32, b.floor() as i32) }
    }

    /// The pixel at `p`; `get` gives those of the picture, up to `last`.
    #[inline(always)]
    fn pixel(&self, p: i32, last: usize, get: impl Fn(usize) -> u64) -> u64 {
        let begins = self.first + self.step * p as i64;
        if self.many == 1 {
            let s = (begins + self.step / 2 - 0x8000).max(0);
            let (i, f) = ((s >> 16) as usize, (s >> 8 & 255) as u32);
            let i = i.min(last);
            return if f == 0 { get(i) } else { mix(get(i), get((i + 1).min(last)), f) };
        }
        let part = self.step / self.many as i64;
        let each = (256 / self.many) as u64;
        let at = |k: u32| get(((begins + part * k as i64 + part / 2).max(0) >> 16).min(last as i64) as usize);
        // (the shares make 256 together: the middle one gets what is left)
        let sum: u64 = (0..self.many).map(|k| at(k) * each).sum();
        (sum + at(self.many / 2) * (256 - each * self.many as u64)) >> 8 & PARTS
    }

    /// How much of the pixel at `p` is in it: 0 to 256.
    #[inline(always)]
    fn cover(&self, p: i32) -> u32 {
        if p >= self.whole.0 && p < self.whole.1 { 256 } else { covered(p as f32, self.a, self.b) }
    }

    /// The pixels from `first` on, `high` (0 to 256) of each.
    #[inline(always)]
    fn paint<'a>(&self, out: impl Iterator<Item = &'a mut [u8; 4]>, first: i32, high: u32, last: usize, get: impl Fn(usize) -> u64) {
        for (o, p) in out.zip(first..) {
            *o = joined(self.pixel(p, last, &get), self.cover(p) * high >> 8);
        }
    }
}

/// The picture at half its size, which is quicker to paint and looks the same while it moves.
pub fn half(picture: &Pixmap) -> Option<Pixmap> {
    let mut small = Pixmap::new((picture.width() / 2).max(1), (picture.height() / 2).max(1))?;
    let (w, sw) = (picture.width() as usize, small.width() as usize);
    let (from, _) = picture.data().as_chunks::<4>();
    let right = 1.min(w - 1);
    let below = if picture.height() > 1 { w } else { 0 };
    for (i, to) in small.data_mut().as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let at = i / sw * 2 * w + i % sw * 2;
        let sum = [0, right, below, below + right].iter().map(|k| spread(from[at + k])).sum::<u64>();
        *to = joined(sum >> 2 & PARTS, 256);
    }
    Some(small)
}

/// The part of a picture that was painted, in its pixels: x, y, width, height.
pub type Painted = (u32, u32, u32, u32);

/// Paint the moment `t` (0 the window, 1 gone) of a window at `from` with this picture (of any
/// size) that goes into the icon at `to`. `onto` is empty there, and its corner is at `origin`;
/// all places are in pixels of the desktop. The order of the colours does not matter, only that
/// both have the same, premultiplied. Returns where something was painted.
pub fn frame(picture: &Pixmap, from: Rect, to: Rect, edge: Edge, t: f32, onto: &mut PixmapMut, origin: (i32, i32)) -> Painted {
    let f = Funnel::new(from, to, edge, t);
    if f.ends <= f.begins {
        return (0, 0, 0, 0);
    }
    if edge == Edge::Bottom { rows(picture, &f, onto, origin) } else { columns(picture, &f, edge, onto, origin) }
}

/// The pixels from `a` to `b` that exist, from `origin` on.
fn pixels(a: f32, b: f32, origin: i32, n: u32) -> std::ops::Range<i32> {
    let clamp = |v: f32| (v as i64 - origin as i64).clamp(0, n as i64) as i32;
    let (a, b) = (clamp(a.floor()), clamp(b.ceil()));
    a..b.max(a)
}

/// Paint the lines `ys` with `some`, which gets a few lines and the number of the first: on some
/// threads at once, or it would take too long for a large window.
fn at_once(onto: &mut PixmapMut, ys: std::ops::Range<i32>, some: impl Fn(&mut [[u8; 4]], i32) + Sync) {
    let w = onto.width() as usize;
    let (all, _) = onto.data_mut().as_chunks_mut::<4>();
    let all = &mut all[ys.start as usize * w..ys.end as usize * w];
    let threads = if all.len() < SMALL { 1 } else { std::thread::available_parallelism().map_or(1, |n| n.get().min(6)) };
    let lines = ys.len().div_ceil(threads).max(1);
    let part = |lines: &mut [[u8; 4]], first: i32| lines.chunks_mut(w * FEW).zip((first..).step_by(FEW)).for_each(|(few, y)| some(few, y));
    std::thread::scope(|s| {
        let mut parts = all.chunks_mut(lines * w).zip((ys.start..).step_by(lines));
        let mine = parts.next();
        for (p, first) in parts {
            s.spawn(move || part(p, first));
        }
        if let Some((p, first)) = mine {
            part(p, first);
        }
    });
}

/// So few pixels are painted sooner than a thread begins.
const SMALL: usize = 100_000;
/// So many lines at a time: what they need of the picture is still at hand for the next column.
const FEW: usize = 16;

fn rows(picture: &Pixmap, f: &Funnel, onto: &mut PixmapMut, (ox, oy): (i32, i32)) -> Painted {
    let (pw, ph, w, h) = (picture.width(), picture.height(), onto.width(), onto.height());
    let (source, _) = picture.data().as_chunks::<4>();
    let line = |i: usize| &source[i * pw as usize..][..pw as usize];
    let last = pw as usize - 1;
    let ys = pixels(f.begins, f.ends, oy, h);
    let place = |y: i32| {
        let (a, b) = f.sides((y + oy) as f32 + 0.5);
        (Line::new(pw, a - ox as f32, b - ox as f32), pixels(a, b, ox, w))
    };
    at_once(onto, ys.clone(), |few, first| {
        for (out, y) in few.chunks_exact_mut(w as usize).zip(first..) {
            let (l, xs) = place(y);
            let v = (y + oy) as f32;
            let (s, high) = (f.source(v, ph), f.cover(v));
            let (i, part) = ((s >> 8) as usize, (s & 255) as u32);
            let (here, next) = (line(i), line((i + 1).min(ph as usize - 1)));
            let out = out[xs.start as usize..xs.end as usize].iter_mut();
            if part == 0 {
                l.paint(out, xs.start, high, last, |i| spread(here[i]));
            } else {
                l.paint(out, xs.start, high, last, |i| mix(spread(here[i]), spread(next[i]), part));
            }
        }
    });
    let all = || ys.clone().map(|y| place(y).1).filter(|xs| !xs.is_empty());
    painted(all().map(|xs| xs.start).min().unwrap_or(0)..all().map(|xs| xs.end).max().unwrap_or(0), ys.clone())
}

/// The same for a Dock at the side. The picture's columns are its lines then.
fn columns(picture: &Pixmap, f: &Funnel, edge: Edge, onto: &mut PixmapMut, (ox, oy): (i32, i32)) -> Painted {
    struct Column {
        line: Line,
        ys: std::ops::Range<i32>,
        /// Which two of the picture, and how much of the second.
        i: usize,
        next: usize,
        part: u32,
        cover: u32,
    }
    let (pw, ph, w, h) = (picture.width(), picture.height(), onto.width(), onto.height());
    let (a, b) = if edge == Edge::Left { (-f.ends, -f.begins) } else { (f.begins, f.ends) };
    let xs = pixels(a, b, ox, w);
    let all: Vec<Column> = xs.clone().map(|x| {
        let v = if edge == Edge::Left { -(x + ox + 1) as f32 } else { (x + ox) as f32 };
        let (a, b) = f.sides(v + 0.5);
        let s = f.source(v, pw);
        let (i, part) = ((s >> 8) as usize, (s & 255) as u32);
        let next = (i + 1).min(pw as usize - 1);
        // (from the left, the picture's last column is the first)
        let turned = |i: usize| if edge == Edge::Left { pw as usize - 1 - i } else { i };
        Column { line: Line::new(ph, a - oy as f32, b - oy as f32), ys: pixels(a, b, oy, h), i: turned(i), next: turned(next), part, cover: f.cover(v) }
    }).collect();
    let used = || all.iter().filter(|c| !c.ys.is_empty());
    let ys = used().map(|c| c.ys.start).min().unwrap_or(0)..used().map(|c| c.ys.end).max().unwrap_or(0);
    let (source, _) = picture.data().as_chunks::<4>();
    at_once(onto, ys.clone(), |few, first| {
        let lines = (few.len() / w as usize) as i32;
        for (x, c) in xs.clone().zip(&all) {
            let (from, to) = (c.ys.start.max(first), c.ys.end.min(first + lines));
            if from >= to {
                continue;
            }
            let out = few[(from - first) as usize * w as usize + x as usize..].iter_mut().step_by(w as usize).take((to - from) as usize);
            let at = |row: usize, i: usize| spread(source[row * pw as usize + i]);
            if c.part == 0 {
                c.line.paint(out, from, c.cover, ph as usize - 1, |row| at(row, c.i));
            } else {
                c.line.paint(out, from, c.cover, ph as usize - 1, |row| mix(at(row, c.i), at(row, c.next), c.part));
            }
        }
    });
    painted(xs, ys)
}

fn painted(xs: std::ops::Range<i32>, ys: std::ops::Range<i32>) -> Painted {
    if xs.is_empty() || ys.is_empty() {
        return (0, 0, 0, 0);
    }
    (xs.start as u32, ys.start as u32, xs.len() as u32, ys.len() as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    const WINDOW: Rect = Rect::new(300.0, 100.0, 1400.0, 900.0);
    const EDGES: [(Edge, Rect); 3] = [
        (Edge::Bottom, Rect::new(700.0, 1120.0, 72.0, 72.0)),
        (Edge::Left, Rect::new(8.0, 700.0, 72.0, 72.0)),
        (Edge::Right, Rect::new(1840.0, 200.0, 72.0, 72.0)),
    ];

    /// Something with a title, lines and colours, solid.
    fn picture(w: u32, h: u32) -> Pixmap {
        let mut pm = Pixmap::new(w, h).unwrap();
        for (i, p) in pm.data_mut().as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let (x, y) = (i as u32 % w, i as u32 / w);
            *p = match () {
                _ if y < h / 20 => [40, 44, 52, 255],
                _ if x < w / 5 => [60, 90, 150, 255],
                _ if y % 24 < 9 && x % 160 < 130 => [90, 90, 90, 255],
                _ => [245, 245, (240 - 100 * y / h) as u8, 255],
            };
        }
        pm
    }

    fn drawn(pic: &Pixmap, from: Rect, to: Rect, edge: Edge, t: f32, (w, h): (u32, u32), origin: (i32, i32)) -> (Pixmap, Painted) {
        let mut pm = Pixmap::new(w, h).unwrap();
        let p = frame(pic, from, to, edge, t, &mut pm.as_mut(), origin);
        (pm, p)
    }

    /// Where there is something: left, top, right, bottom.
    fn extent(pm: &Pixmap) -> Option<[u32; 4]> {
        let mut e: Option<[u32; 4]> = None;
        for (i, _) in pm.data().as_chunks::<4>().0.iter().enumerate().filter(|(_, p)| p[3] > 0) {
            let (x, y) = (i as u32 % pm.width(), i as u32 / pm.width());
            let was = e.unwrap_or([x, y, x + 1, y + 1]);
            e = Some([was[0].min(x), was[1].min(y), was[2].max(x + 1), was[3].max(y + 1)]);
        }
        e
    }

    #[test]
    fn begins_as_the_window() {
        let pic = picture(140, 90);
        for (edge, to) in EDGES {
            let (pm, p) = drawn(&pic, Rect::new(30.0, 20.0, 140.0, 90.0), to, edge, 0.0, (400, 300), (10, 5));
            assert_eq!(p, (20, 15, 140, 90));
            for (y, row) in pic.data().chunks_exact(140 * 4).enumerate() {
                assert_eq!(&pm.data()[((y + 15) * 400 + 20) * 4..][..140 * 4], row, "{edge:?} {y}");
            }
            assert_eq!(extent(&pm), Some([20, 15, 160, 105]));
        }
    }

    #[test]
    fn ends_in_the_icon() {
        let pic = picture(280, 180);
        for (edge, to) in EDGES {
            assert_eq!(extent(&drawn(&pic, WINDOW, to, edge, 1.0, (1920, 1200), (0, 0)).0), None);
            // just before, there is only a rest: as wide as the icon, or nearly
            let e = extent(&drawn(&pic, WINDOW, to, edge, 0.98, (1920, 1200), (0, 0)).0).unwrap();
            let (x, y, r, b) = (to.x as u32, to.y as u32, (to.x + to.w) as u32, (to.y + to.h) as u32);
            assert!(e[0] >= x - 2 && e[1] >= y - 2 && e[2] <= r + 2 && e[3] <= b + 2, "{edge:?} {e:?}");
        }
    }

    #[test]
    fn stays_in_the_funnel_and_goes_one_way() {
        let pic = picture(280, 180);
        for (edge, to) in EDGES {
            let (mut before, mut size) = (f32::MIN, usize::MAX);
            for i in 0..=25 {
                let t = i as f32 / 25.0;
                let (pm, p) = drawn(&pic, WINDOW, to, edge, t, (1920, 1200), (0, 0));
                let f = Funnel::new(WINDOW, to, edge, t);
                assert!(f.begins >= before, "never back");
                before = f.begins;
                let mut n = 0;
                for (i, _) in pm.data().as_chunks::<4>().0.iter().enumerate().filter(|(_, p)| p[3] > 0) {
                    let (x, y) = ((i % 1920) as f32 + 0.5, (i / 1920) as f32 + 0.5);
                    let (v, u) = match edge { Edge::Bottom => (y, x), Edge::Left => (-x, y), Edge::Right => (x, y) };
                    let (a, b) = f.sides(v);
                    assert!(u > a - 1.0 && u < b + 1.0 && v > f.begins - 1.0 && v < f.ends + 1.0, "{edge:?} {t}: {x} {y}");
                    n += 1;
                }
                assert!(n <= size, "always less: {n} after {size}");
                size = n;
                // what it says it has painted is where there is something
                if let Some(e) = extent(&pm) {
                    assert!(e[0] >= p.0 && e[1] >= p.1 && e[2] <= p.0 + p.2 && e[3] <= p.1 + p.3);
                }
            }
        }
    }

    #[test]
    fn is_solid_with_soft_sides() {
        let pic = picture(700, 450);
        let (pm, _) = drawn(&pic, WINDOW, EDGES[0].1, Edge::Bottom, 0.4, (1920, 1200), (0, 0));
        let mut soft = 0;
        for row in pm.data().chunks_exact(1920 * 4) {
            let a: Vec<u8> = row.as_chunks::<4>().0.iter().map(|p| p[3]).filter(|a| *a > 0).collect();
            if a.len() > 4 {
                assert!(a[1..a.len() - 1].windows(2).all(|p| p[0] == p[1]), "nothing shines through");
                soft += (a[0] < 255) as u32 + (a[a.len() - 1] < 255) as u32;
            }
            assert!(row.as_chunks::<4>().0.iter().all(|p| p[..3].iter().all(|c| *c <= p[3])), "premultiplied");
        }
        assert!(soft > 500, "{soft}");
    }

    #[test]
    fn anything_goes() {
        let sizes = [(1, 1), (1, 300), (300, 1), (33, 57)];
        let at = [
            Rect::new(-500.0, -300.0, 900.0, 700.0),          // partly off the screen
            Rect::new(1700.0, 900.0, 1400.0, 900.0),          // reaches beyond the Dock
            Rect::new(900.0, 1150.0, 400.0, 40.0),            // beside the icon
            Rect::new(100.0, 1500.0, 400.0, 400.0),           // behind it
            Rect::new(0.0, 0.0, 0.0, 0.0),
            Rect::new(5000.0, 5000.0, 9000.0, 1.0),
        ];
        for (w, h) in sizes {
            let pic = picture(w, h);
            for from in at {
                for (edge, to) in EDGES {
                    for t in [-1.0, 0.0, 0.3, 0.7, 0.99, 1.0, 2.0, f32::NAN] {
                        drawn(&pic, from, to, edge, t, (320, 200), (-7, 1000));
                    }
                }
            }
        }
        // one that reaches beyond the icon is still whole at first
        let (pm, _) = drawn(&picture(40, 40), Rect::new(0.0, 100.0, 40.0, 40.0), Rect::new(50.0, 100.0, 10.0, 10.0), Edge::Bottom, 0.0, (80, 200), (0, 0));
        assert_eq!(extent(&pm), Some([0, 100, 40, 140]));
    }

    #[test]
    fn halves() {
        for (w, h) in [(1, 1), (1, 5), (5, 1), (7, 4)] {
            let mut pic = Pixmap::new(w, h).unwrap();
            pic.data_mut().fill(200);
            let small = half(&pic).unwrap();
            assert_eq!((small.width(), small.height()), ((w / 2).max(1), (h / 2).max(1)));
            assert!(small.data().iter().all(|c| *c == 200));
        }
    }

    #[test]
    fn there_and_back() {
        let ms = Duration::from_millis;
        assert_eq!((moment(ms(0), Way::In), moment(ms(0), Way::Out)), (Some(0.0), Some(1.0)));
        assert_eq!((moment(LASTS, Way::In), moment(LASTS, Way::Out)), (None, None));
        let (a, b) = (moment(LASTS / 4, Way::In).unwrap(), moment(LASTS * 3 / 4, Way::Out).unwrap());
        assert!((a - b).abs() < 0.001);
    }

    /// How long one takes; meant for an optimised build.
    #[test]
    #[ignore]
    fn genie_speed() {
        for (name, pic) in [("whole", picture(1400, 900)), ("half", picture(700, 450))] {
            for (edge, to) in EDGES {
                let mut pm = Pixmap::new(1920, 1200).unwrap();
                let took: Vec<f64> = (0..=20).map(|i| {
                    let best = (0..5).map(|_| {
                        let t = std::time::Instant::now();
                        frame(&pic, WINDOW, to, edge, i as f32 / 20.0, &mut pm.as_mut(), (0, 0));
                        t.elapsed().as_secs_f64() * 1000.0
                    });
                    best.fold(f64::MAX, f64::min)
                }).collect();
                println!("{name} {edge:?}: at most {:.2} ms, {:.2} on average", took.iter().fold(0.0, |a: f64, b| a.max(*b)), took.iter().sum::<f64>() / 21.0);
            }
        }
    }

    /// Six steps for each edge: UI_GALLERY=/some/folder cargo test genie_gallery -- --ignored
    #[test]
    #[ignore]
    fn genie_gallery() {
        let Some(dir) = std::env::var_os("UI_GALLERY").map(std::path::PathBuf::from) else { return };
        for (edge, to) in EDGES {
            for i in 0..6 {
                let (pm, _) = drawn(&picture(1400, 900), WINDOW, to, edge, i as f32 * 0.17, (1920, 1200), (0, 0));
                let mut back = Pixmap::new(960, 600).unwrap();
                back.fill(tiny_skia::Color::from_rgba8(90, 130, 170, 255));
                let half = tiny_skia::Transform::from_scale(0.5, 0.5);
                let soft = tiny_skia::PixmapPaint { quality: tiny_skia::FilterQuality::Bilinear, ..Default::default() };
                back.draw_pixmap(0, 0, pm.as_ref(), &soft, half, None);
                back.save_png(dir.join(format!("genie-{edge:?}-{i}.png"))).unwrap();
            }
        }
    }
}
