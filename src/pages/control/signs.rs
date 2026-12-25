//! The pictures on the Control Center's tiles. Each one moves in its own way when it is used: the
//! Wi-Fi's waves go out one after the other, the bell rings, the lock snaps shut.
//!
//! A sign is worked out from three numbers, and remembers nothing: `on`, how far it is switched on;
//! `t`, how far its little play has come (1: over, it is at rest); and `v`, a level, for those that
//! show one. All of them may be anywhere between, and at rest nothing of the play is left.

use std::f32::consts::{PI, TAU};

use super::tiles::Tile;
use crate::draw::{Icon, Painter, Pose, Rgb};

/// How long a play lasts (seconds).
pub const PLAYS: f32 = 0.62;

/// What a sign shows just now.
#[derive(Clone, Copy, Debug)]
pub struct Now {
    pub on: f32,
    pub t: f32,
    pub v: f32,
}

fn out(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

fn both(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The part of the play from `from` to `to`, as 0 to 1.
fn part(t: f32, from: f32, to: f32) -> f32 {
    ((t - from) / (to - from)).clamp(0.0, 1.0)
}

/// There and back.
fn bump(t: f32) -> f32 {
    (t.clamp(0.0, 1.0) * PI).sin()
}

/// To and fro `n` times, less and less.
fn swing(t: f32, n: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    (t * TAU * n).sin() * (1.0 - t).powi(2)
}

fn mix(a: f32, b: f32, k: f32) -> f32 {
    a + (b - a) * k
}

/// The beginning of a line, so much of it (0 to 1).
fn begun(pts: &[(f32, f32)], much: f32) -> Vec<(f32, f32)> {
    let long = |a: (f32, f32), b: (f32, f32)| (b.0 - a.0).hypot(b.1 - a.1);
    let mut left = pts.windows(2).map(|p| long(p[0], p[1])).sum::<f32>() * much.clamp(0.0, 1.0);
    let mut some = vec![pts[0]];
    for p in pts.windows(2) {
        let l = long(p[0], p[1]);
        if l >= left {
            let k = if l > 0.0 { left / l } else { 0.0 };
            some.push((mix(p[0].0, p[1].0, k), mix(p[0].1, p[1].1, k)));
            break;
        }
        some.push(p[1]);
        left -= l;
    }
    some
}

/// Draws on a square of 16 by 16.
struct Pen<'a, 'b> {
    p: &'a mut Painter<'b>,
    x: f32,
    y: f32,
    k: f32,
    rgb: Rgb,
    a: f32,
}

impl Pen<'_, '_> {
    fn at(&self, (x, y): (f32, f32)) -> (f32, f32) {
        (self.x + x * self.k, self.y + y * self.k)
    }

    fn line(&mut self, pts: &[(f32, f32)], width: f32, a: f32) {
        let pts: Vec<_> = pts.iter().map(|p| self.at(*p)).collect();
        if a > 0.0 {
            self.p.polyline(&pts, width * self.k, self.rgb, self.a * a);
        }
    }

    fn shape(&mut self, pts: &[(f32, f32)], a: f32) {
        let pts: Vec<_> = pts.iter().map(|p| self.at(*p)).collect();
        self.p.polygon(&pts, self.rgb, self.a * a);
    }

    /// Degrees from 12 o'clock, clockwise.
    fn arc(&mut self, c: (f32, f32), r: f32, from: f32, sweep: f32, width: f32, a: f32) {
        let (cx, cy) = self.at(c);
        if a > 0.0 && r > 0.0 {
            self.p.arc(cx, cy, r * self.k, from, sweep, width * self.k, self.rgb, self.a * a);
        }
    }

    fn dot(&mut self, c: (f32, f32), r: f32, a: f32) {
        let (cx, cy) = self.at(c);
        if a > 0.0 && r > 0.0 {
            self.p.circle(cx, cy, r * self.k, self.rgb, self.a * a);
        }
    }

    /// Only its edge.
    fn frame(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, width: f32) {
        let (px, py) = self.at((x, y));
        let k = self.k;
        self.p.frame(px, py, w * k, h * k, r * k, width * k, self.rgb, self.a);
    }

    fn block(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, a: f32) {
        let (px, py) = self.at((x, y));
        let k = self.k;
        if w > 0.0 && h > 0.0 && a > 0.0 {
            self.p.round_rect(px, py, w * k, h * k, r * k, self.rgb, self.a * a);
        }
    }

    fn icon(&mut self, i: Icon, a: f32) {
        if a > 0.0 {
            self.p.icon(i, self.x, self.y, 16.0 * self.k, self.rgb, self.a * a);
        }
    }

    /// Everything in `f` is turned around `c` (degrees), made larger, and moved.
    fn posed(&mut self, c: (f32, f32), turn: f32, size: f32, by: (f32, f32), f: impl FnOnce(&mut Pen)) {
        let (x, y, k, rgb, a) = (self.x, self.y, self.k, self.rgb, self.a);
        let pose = Pose { at: self.at(c), turn, size, by: (by.0 * k, by.1 * k) };
        self.p.posed(pose, |p| f(&mut Pen { p, x, y, k, rgb, a }));
    }

    /// The line through something that is off, so much of it.
    fn slash(&mut self, much: f32) {
        if much > 0.01 {
            self.line(&begun(&[(2.2, 1.8), (13.8, 14.2)], much), 1.5, 1.0);
        }
    }

    /// Waves around `c` that go out one after the other.
    fn waves(&mut self, c: (f32, f32), all: &[f32], middle: f32, wide: f32, n: Now) {
        for (i, r) in all.iter().enumerate() {
            let k = out(part(n.t, i as f32 * 0.2, i as f32 * 0.2 + 0.5));
            let a = mix(0.4, 1.0, n.on) * k;
            self.arc(c, r * mix(0.7, 1.0, k), middle - wide / 2.0, wide, 1.5, a);
        }
    }
}

/// Draw the sign of a tile in the square of `size` at (x, y).
#[allow(clippy::too_many_arguments)]
pub fn draw(p: &mut Painter, tile: Tile, x: f32, y: f32, size: f32, rgb: Rgb, a: f32, n: Now) {
    let mut q = Pen { p, x, y, k: size / 16.0, rgb, a };
    let q = &mut q;
    let Now { on, t, v } = Now { on: n.on.clamp(0.0, 1.0), t: n.t.clamp(0.0, 1.0), v: n.v.clamp(0.0, 1.0) };
    let n = Now { on, t, v };
    match tile {
        Tile::Wifi => {
            q.dot((8.0, 13.0), 1.4, 1.0);
            q.waves((8.0, 13.0), &[4.4, 7.8, 11.2], 0.0, 90.0, n);
            q.slash(1.0 - on);
        }
        Tile::Bluetooth => {
            // (its rune is written)
            let rune = [(4.4, 4.8), (11.4, 10.8), (8.0, 14.0), (8.0, 2.0), (11.4, 5.2), (4.4, 11.2)];
            if t < 1.0 {
                q.line(&rune, 1.5, 0.25);
            }
            q.line(&begun(&rune, both(part(t, 0.0, 0.8))), 1.5, mix(0.75, 1.0, on));
            let r = out(part(t, 0.5, 1.0));
            q.dot((2.2, 8.0), 1.0 * r, on);
            q.dot((13.8, 8.0), 1.0 * r, on);
        }
        Tile::Airplane => {
            // (off at the top, and in again from below)
            let (away, back) = (both(part(t, 0.0, 0.42)), out(part(t, 0.42, 1.0)));
            let (by, a) = if t < 0.42 { (-11.0 * away, 1.0 - away) } else { (9.0 * (1.0 - back), back) };
            q.posed((8.0, 8.0), 0.0, 1.0, (0.0, by), |q| q.icon(Icon::Airplane, a));
        }
        Tile::Cellular => {
            for i in 0..4 {
                let k = out(part(t, i as f32 * 0.15, i as f32 * 0.15 + 0.5));
                let h = (3.0 + 3.0 * i as f32) * k;
                q.block(1.6 + 3.5 * i as f32, 14.0 - h, 2.3, h, 0.9, mix(0.45, 1.0, on));
            }
        }
        Tile::Hotspot => {
            q.dot((8.0, 8.0), 1.7, 1.0);
            for side in [90.0, 270.0] {
                q.waves((8.0, 8.0), &[4.0, 7.0], side, 96.0, n);
            }
        }
        Tile::Vpn => {
            let edge = [(8.0, 1.4), (13.4, 3.4), (13.4, 8.0), (11.8, 11.6), (8.0, 14.6), (4.2, 11.6), (2.6, 8.0), (2.6, 3.4), (8.0, 1.4)];
            q.line(&edge, 1.5, 1.0);
            q.line(&begun(&[(5.4, 8.0), (7.3, 9.9), (10.8, 6.0)], out(part(t, 0.25, 1.0))), 1.6, 1.0);
        }
        Tile::NearShare => {
            // (it goes from one to the two others)
            let k = both(part(t, 0.1, 0.7));
            for y in [3.4, 12.6] {
                q.line(&[(3.8, 8.0), (mix(3.8, 12.2, k), mix(8.0, y, k))], 1.4, 1.0);
                let r = part(t, 0.55, 1.0);
                q.dot((12.2, y), 2.3 * out(r) + 0.7 * bump(r), 1.0);
            }
            q.dot((3.8, 8.0), 2.3 + 0.7 * bump(part(t, 0.0, 0.4)), 1.0);
        }
        Tile::Cast => {
            q.line(&[(1.6, 5.0), (1.6, 3.8), (2.8, 2.6), (13.2, 2.6), (14.4, 3.8), (14.4, 12.0), (13.2, 13.2), (10.0, 13.2)], 1.5, 1.0);
            q.dot((2.2, 13.0), 1.2, 1.0);
            q.waves((1.8, 13.4), &[3.8, 6.6], 45.0, 88.0, Now { on: 1.0, ..n });
        }
        Tile::Project => {
            // (the second screen comes out from behind the first)
            let k = out(t);
            q.frame(1.4 + 5.0 * k, 2.2 + 3.6 * k, 8.2, 6.6, 1.4, 1.4);
            q.block(1.4, 2.2, 8.2, 6.6, 1.4, 1.0);
            q.line(&[(6.6 + 1.6 * k, 14.4), (10.4 + 1.6 * k, 14.4)], 1.4, k);
        }
        Tile::Night => {
            q.posed((8.0, 8.0), 24.0 * swing(t, 1.5), 1.0, (0.0, 0.0), |q| q.icon(Icon::Moon, 1.0));
            for (i, (x, y, r)) in [(11.6, 3.4, 1.1), (13.6, 7.2, 0.8)].into_iter().enumerate() {
                let k = part(t, 0.3 + 0.2 * i as f32, 0.7 + 0.2 * i as f32);
                q.dot((x, y), r * (out(k) + 0.6 * bump(k)), mix(0.45, 1.0, on));
            }
        }
        Tile::Dark => {
            q.arc((8.0, 8.0), 6.2, 0.0, 360.0, 1.5, 1.0);
            q.posed((8.0, 8.0), 180.0 * (1.0 - both(t)), 1.0, (0.0, 0.0), |q| {
                let half: Vec<(f32, f32)> = (0..=18).map(|i| {
                    let (s, c) = (90.0 + i as f32 * 10.0f32).to_radians().sin_cos();
                    (8.0 + 4.4 * c, 8.0 + 4.4 * s)
                }).collect();
                q.shape(&half, 1.0);
            });
        }
        Tile::Saver => q.posed((4.0, 13.0), 16.0 * swing(t, 1.5), 1.0, (0.0, 0.0), |q| {
            let leaf = [
                (4.6, 11.6), (3.6, 8.6), (4.4, 5.6), (7.0, 3.6), (10.4, 2.8), (13.8, 2.2), (13.8, 5.8), (13.0, 9.2), (10.8, 11.8), (7.6, 12.6), (4.6, 11.6),
            ];
            q.shape(&leaf, mix(0.0, 0.32, on));
            q.line(&leaf, 1.4, 1.0);
            q.line(&begun(&[(2.2, 14.2), (6.2, 9.8), (9.6, 6.8)], out(part(t, 0.0, 0.7))), 1.4, 1.0);
        }),
        Tile::Power => {
            q.arc((8.0, 9.6), 6.2, -110.0, 220.0, 1.5, 1.0);
            // (the needle goes a little too far)
            let turn = mix(-72.0, 72.0, v) + 14.0 * swing(t, 1.5);
            q.posed((8.0, 9.6), turn, 1.0, (0.0, 0.0), |q| q.line(&[(8.0, 9.6), (8.0, 6.0)], 1.7, 1.0));
            q.dot((8.0, 9.6), 1.5, 1.0);
        }
        Tile::Captions => {
            q.frame(1.4, 3.0, 13.2, 10.0, 2.2, 1.5);
            // (it is being written)
            for (i, (from, to, y)) in [(4.2, 9.4, 7.0), (4.2, 11.8, 10.0)].into_iter().enumerate() {
                let k = both(part(t, 0.4 * i as f32, 0.4 * i as f32 + 0.55));
                q.line(&[(from, y), (mix(from, to, k), y)], 1.5, if k > 0.0 { mix(0.6, 1.0, on) } else { 0.0 });
            }
        }
        Tile::Access => {
            q.arc((8.0, 8.0), 6.6, 0.0, 360.0, 1.3, 1.0);
            let up = 2.6 * bump(part(t, 0.0, 0.8));
            q.dot((8.0, 4.8 - 0.3 * bump(t)), 1.2, 1.0);
            q.line(&[(4.8, 7.2 - up), (8.0, 7.6), (11.2, 7.2 - up)], 1.3, 1.0);
            q.line(&[(8.0, 7.6), (8.0, 9.4), (6.4, 12.0)], 1.3, 1.0);
            q.line(&[(8.0, 9.4), (9.6, 12.0)], 1.3, 1.0);
        }
        Tile::Rotation => {
            q.posed((8.0, 8.0), -90.0 * (1.0 - out(t)) - 28.0 + 8.0 * swing(t, 1.0), 0.86, (0.0, 0.0), |q| q.frame(4.6, 2.0, 6.8, 12.0, 1.6, 1.6));
            q.arc((8.0, 8.0), 7.2, 20.0, 50.0 * out(t), 1.3, 1.0);
            q.arc((8.0, 8.0), 7.2, 200.0, 50.0 * out(t), 1.3, 1.0);
        }
        Tile::Colour => {
            // (they part and come together again)
            let r = 2.7 + 1.5 * bump(t);
            for i in 0..3 {
                let (s, c) = (i as f32 * 120.0 - 90.0 + 90.0 * both(t)).to_radians().sin_cos();
                q.arc((8.0 + r * c, 8.4 + r * s), 3.5, 0.0, 360.0, 1.4, 1.0);
            }
        }
        Tile::CameraFx => {
            for (i, (x, y, r)) in [(6.8, 8.8, 5.6), (12.6, 3.8, 2.8)].into_iter().enumerate() {
                let k = 1.0 - 0.55 * bump(part(t, 0.25 * i as f32, 0.25 * i as f32 + 0.6));
                let star: Vec<(f32, f32)> = (0..8).map(|j| {
                    let (s, c) = (j as f32 * 45.0).to_radians().sin_cos();
                    let r = r * k * if j % 2 == 0 { 1.0 } else { 0.3 };
                    (x + r * c, y + r * s)
                }).collect();
                q.shape(&star, 1.0);
            }
        }
        Tile::Phone => q.posed((8.0, 8.0), 15.0 * swing(t, 2.5), 1.0, (0.0, 0.0), |q| q.icon(Icon::Phone, 1.0)),
        Tile::Speed => {
            for (x, up) in [(5.0, 1.0), (11.0, -1.0)] {
                let by = -2.4 * up * bump(t);
                q.line(&[(x, 13.0 + by), (x, 3.0 + by)], 1.7, 1.0);
                let tip = if up > 0.0 { 3.0 } else { 13.0 };
                q.line(&[(x - 2.6, tip + 2.8 * up + by), (x, tip + by), (x + 2.6, tip + 2.8 * up + by)], 1.7, 1.0);
            }
        }
        Tile::Mic => {
            // (`on`: it is muted)
            q.posed((8.0, 14.6), 0.0, 1.0 + 0.1 * bump(t), (0.0, 0.0), |q| q.icon(Icon::Mic, 1.0));
            q.slash(on);
        }
        Tile::Quiet => {
            q.posed((8.0, 1.6), 22.0 * swing(t, 2.0) * (1.0 - 0.5 * on), 1.0, (0.0, 0.0), |q| q.icon(Icon::Bell, 1.0));
            q.slash(on);
        }
        Tile::Capture => {
            let (d, l) = (1.8 + 2.2 * bump(t), 3.4);
            for (sx, sy) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] {
                let at = |x: f32, y: f32| (if sx > 0.0 { 16.0 - x } else { x }, if sy > 0.0 { 16.0 - y } else { y });
                q.line(&[at(d, d + l), at(d, d), at(d + l, d)], 1.6, 1.0);
            }
            q.dot((8.0, 8.0), 1.9 + 1.2 * bump(part(t, 0.3, 0.8)), 1.0);
        }
        Tile::Mirror => {
            q.arc((8.0, 6.3), 5.2, 0.0, 360.0, 1.5, 1.0);
            q.line(&[(8.0, 11.5), (8.0, 14.4)], 1.5, 1.0);
            q.line(&[(4.8, 14.6), (11.2, 14.6)], 1.5, 1.0);
            // (a gleam comes over it)
            let by = -5.0 * (1.0 - out(t));
            q.line(&[(5.9 + by, 6.7), (8.4 + by, 4.2)], 1.1, part(t, 0.25, 0.7));
            q.line(&[(7.7 + by * 0.6, 8.3), (10.1 + by * 0.6, 5.9)], 1.1, part(t, 0.1, 0.5));
        }
        Tile::Lock => {
            // (open at first, then it snaps shut)
            let up = 2.6 * (1.0 - out(part(t, 0.35, 0.7))) * if t < 1.0 { out(part(t, 0.0, 0.2)) } else { 0.0 };
            let mut bow = vec![(5.0, 8.4)];
            bow.extend((0..=18).map(|i| {
                let (s, c) = (180.0 + i as f32 * 10.0f32).to_radians().sin_cos();
                (8.0 + 3.0 * c, 4.8 - up + 3.0 * s)
            }));
            bow.push((11.0, 6.9 - up * 0.4));
            bow[0].1 = 7.4;
            q.line(&bow, 1.6, 1.0);
            let by = 0.7 * bump(part(t, 0.55, 0.9));
            q.posed((8.0, 14.0), 0.0, 1.0, (0.0, by), |q| q.block(3.0, 7.0, 10.0, 7.6, 1.8, 1.0));
        }
        Tile::Sleep => {
            for (i, (x, y, s)) in [(2.0, 8.2, 5.4), (8.4, 4.4, 4.0), (12.2, 1.4, 2.6)].into_iter().enumerate() {
                let k = part(t, 0.22 * i as f32, 0.22 * i as f32 + 0.5);
                let by = 2.0 * (1.0 - out(k));
                q.line(&[(x, y + by), (x + s, y + by), (x, y + s + by), (x + s, y + s + by)], 1.5, out(k));
            }
        }
        Tile::Media => q.posed((8.0, 14.0), 10.0 * swing(t, 1.5), 1.0, (0.0, -1.2 * bump(t)), |q| q.icon(Icon::Note, 1.0)),
        Tile::Screen(_) => {
            // (the brighter, the longer its rays, and the further they have turned)
            q.dot((8.0, 8.0), 2.6 + 0.8 * v, 1.0);
            for i in 0..8 {
                let (s, c) = (i as f32 * 45.0 + 45.0 * v).to_radians().sin_cos();
                let (from, to) = (5.0 + 0.2 * v, 5.4 + 1.9 * v);
                q.line(&[(8.0 + from * c, 8.0 + from * s), (8.0 + to * c, 8.0 + to * s)], 1.4, 1.0);
            }
        }
        Tile::Volume => {
            // `on`: it can be heard
            q.shape(&[(1.5, 5.8), (4.6, 5.8), (8.6, 2.2), (8.6, 13.8), (4.6, 10.2), (1.5, 10.2)], 1.0);
            for i in 0..3 {
                let k = part(v * 3.0, i as f32, i as f32 + 0.6) * on;
                q.arc((8.6, 8.0), (3.0 + i as f32 * 2.4) * mix(0.75, 1.0, k), 40.0, 100.0, 1.4, k);
            }
            let off = 1.0 - on;
            if off > 0.01 {
                q.line(&begun(&[(10.8, 5.6), (15.0, 10.4)], off * 2.0), 1.5, 1.0);
                q.line(&begun(&[(15.0, 5.6), (10.8, 10.4)], off * 2.0 - 1.0), 1.5, if off > 0.5 { 1.0 } else { 0.0 });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use tiny_skia::Pixmap;

    use super::*;
    use crate::draw::TextEngine;

    fn drawn(text: &mut TextEngine, tile: Tile, n: Now) -> Pixmap {
        let mut pm = Pixmap::new(64, 64).unwrap();
        draw(&mut Painter::new(pm.as_mut(), 1.0, text), tile, 16.0, 16.0, 32.0, (1.0, 1.0, 1.0), 1.0, n);
        pm
    }

    fn ink(pm: &Pixmap) -> u32 {
        pm.pixels().iter().map(|p| p.alpha() as u32).sum()
    }

    /// Each has a play of its own; it ends where it is at rest, and stays on its tile.
    #[test]
    fn every_sign_plays_and_comes_to_rest() {
        let mut text = TextEngine::new();
        for tile in Tile::ALL {
            for on in [0.0, 1.0] {
                let at = |t: f32, text: &mut TextEngine| drawn(text, tile, Now { on, t, v: 0.6 });
                let rest = at(1.0, &mut text);
                assert!(ink(&rest) > 9_000, "{tile:?}: {}", ink(&rest));
                let frames: Vec<Pixmap> = (0..20).map(|i| at(i as f32 / 20.0, &mut text)).collect();
                let level = matches!(tile, Tile::Screen(_) | Tile::Volume);
                assert_eq!(frames.iter().any(|f| f.data() != rest.data()), !level, "{tile:?}");
                // (one that flies off is seen through on the way)
                for f in &frames {
                    let far = f.pixels().iter().enumerate().filter(|(i, p)| p.alpha() > 40 && (i % 64 < 6 || i % 64 > 57)).count();
                    assert_eq!(far, 0, "{tile:?} reaches beyond its tile");
                }
                // no jump at the end
                let last = at(0.985, &mut text);
                let off = last.pixels().iter().zip(rest.pixels()).filter(|(a, b)| a.alpha().abs_diff(b.alpha()) > 110).count();
                assert!(off < 25, "{tile:?} jumps at the end: {off}");
            }
        }
    }

    #[test]
    fn anything_goes() {
        let mut text = TextEngine::new();
        for tile in Tile::ALL {
            for v in [-1.0, 0.5, 7.0, f32::NAN] {
                drawn(&mut text, tile, Now { on: v, t: v, v });
            }
        }
        assert_eq!(begun(&[(0.0, 0.0), (0.0, 0.0)], 0.5).len(), 2);
        assert_eq!(begun(&[(0.0, 0.0), (10.0, 0.0), (10.0, 10.0)], 0.75), [(0.0, 0.0), (10.0, 0.0), (10.0, 5.0)]);
    }

    /// All of them, in eight steps: UI_GALLERY=/some/folder cargo test signs_gallery -- --ignored
    #[test]
    #[ignore]
    fn signs_gallery() {
        let Some(dir) = std::env::var_os("UI_GALLERY").map(std::path::PathBuf::from) else { return };
        let mut text = TextEngine::new();
        let (one, across) = (64, 9);
        let mut pm = Pixmap::new(one * across * 2 + 20, one * Tile::ALL.len().div_ceil(2) as u32).unwrap();
        pm.fill(tiny_skia::Color::from_rgba8(40, 42, 50, 255));
        let mut p = Painter::new(pm.as_mut(), 1.0, &mut text);
        for (i, tile) in Tile::ALL.into_iter().enumerate() {
            for j in 0..across {
                let (x, y) = ((i as u32 % 2) * (one * across + 20) + j * one, i as u32 / 2 * one);
                draw(&mut p, tile, x as f32 + 14.0, y as f32 + 14.0, 36.0, (1.0, 1.0, 1.0), 1.0, Now { on: (j as f32 / 3.0).min(1.0), t: j as f32 / 8.0, v: j as f32 / 8.0 });
            }
        }
        image::save_buffer(dir.join("signs.png"), pm.data(), pm.width(), pm.height(), image::ColorType::Rgba8).unwrap();
    }
}
