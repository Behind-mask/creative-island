//! The colours of a song's cover in the glass of the notch.

use tiny_skia::Pixmap;

use super::{blur, Sheet};
use crate::ui::theme::Theme;

/// So much of the glass has the cover's colours; the rest is still what is behind it.
const MUCH: f32 = 0.74;
/// They change so slowly that this many each way will do.
const FEW: usize = 40;

/// The cover's colours where they are on it, soft enough that no shape is left, and as bright as the
/// theme's letters can be read on.
#[derive(Debug, PartialEq)]
pub struct Colours(Vec<[f32; 3]>);

fn lerp(a: f32, b: f32, k: f32) -> f32 {
    a + (b - a) * k
}

fn luminance(c: [f32; 3]) -> f32 {
    let f = |v: f32| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
    0.2126 * f(c[0]) + 0.7152 * f(c[1]) + 0.0722 * f(c[2])
}

/// Which two of `n` lie round a place (0 to 1), and how far it is from the first to the second.
fn between(at: f32, n: usize) -> (usize, usize, f32) {
    let v = (at * n as f32 - 0.5).clamp(0.0, (n - 1) as f32);
    (v as usize, (v as usize + 1).min(n - 1), v.fract())
}

impl Colours {
    pub fn of(cover: &Pixmap, t: &Theme) -> Option<Colours> {
        const SIDE: u32 = 32;
        let mut soft = Pixmap::new(SIDE, SIDE)?;
        let (w, h) = (cover.width(), cover.height());
        // (each is the middle of what it stands for; of a large cover some of that is enough)
        for (i, to) in soft.data_mut().chunks_exact_mut(4).enumerate() {
            let part = |i: u32, all: u32| (i * all / SIDE, ((i + 1) * all / SIDE).clamp(i * all / SIDE + 1, all));
            let ((x0, x1), (y0, y1)) = (part(i as u32 % SIDE, w), part(i as u32 / SIDE, h));
            let (mut sum, mut n) = ([0u32; 3], 0);
            for y in (y0..y1).step_by(((y1 - y0) / 4).max(1) as usize) {
                for x in (x0..x1).step_by(((x1 - x0) / 4).max(1) as usize) {
                    let c = &cover.data()[((y * w + x) * 4) as usize..];
                    (0..3).for_each(|i| sum[i] += c[i] as u32);
                    n += 1;
                }
            }
            let c = sum.map(|v| (v / n) as u8);
            to.copy_from_slice(&[c[0], c[1], c[2], 255]);
        }
        blur(&mut soft, 7);
        // white letters have 4.5 to 1 on it also where a tile makes it lighter, and so has the dim writing; in
        // the light look it is the dark letters
        let dim = luminance([t.dim.0, t.dim.1, t.dim.2]) + 0.05;
        let (most, least) = (dim / 4.6 - 0.05, dim * 4.9 - 0.05);
        let all = (0..FEW * FEW).map(|i| {
            let (x, y) = (((i % FEW) as f32 + 0.5) / FEW as f32, ((i / FEW) as f32 + 0.5) / FEW as f32);
            let ((x0, x1, kx), (y0, y1, ky)) = (between(x, SIDE as usize), between(y, SIDE as usize));
            let px = |x: usize, y: usize, i: usize| soft.data()[(y * SIDE as usize + x) * 4 + i] as f32 / 255.0;
            let c = [0, 1, 2].map(|i| lerp(lerp(px(x0, y0, i), px(x1, y0, i), kx), lerp(px(x0, y1, i), px(x1, y1, i), kx), ky));
            let grey = (c[0] + c[1] + c[2]) / 3.0;
            let c = c.map(|v| (grey + (v - grey) * 1.35).clamp(0.0, 1.0));
            if t.is_dark() {
                // (a little darker below, where the light does not get to)
                let c = c.map(|v| v * lerp(0.74, 0.62, y));
                let l = luminance(c);
                if l <= most {
                    return c;
                }
                // (luminance goes with the colour's 2.2th power, nearly)
                let mut k = (most / l).powf(1.0 / 2.2);
                while luminance(c.map(|v| v * k)) > most {
                    k *= 0.98;
                }
                c.map(|v| v * k)
            } else {
                let mut k = 0.35;
                while k < 1.0 && luminance(c.map(|v| lerp(v, 1.0, k))) < least {
                    k += 0.02;
                }
                c.map(|v| lerp(v, 1.0, k.min(1.0)))
            }
        });
        Some(Colours(all.collect()))
    }

    /// The glass with them in it. `part`: where the notch is on it (pixels: x, y, width, height); beside
    /// that the colours go on as they are at its edge.
    pub fn on(&self, sheet: &Sheet, part: (f32, f32, f32, f32)) -> Sheet {
        let (w, h) = (sheet.soft.width() as usize, sheet.soft.height() as usize);
        let columns: Vec<_> = (0..w).map(|x| between(((x as f32 + 0.5 - part.0) / part.2.max(1.0)).clamp(0.0, 1.0), FEW)).collect();
        let columns: Vec<_> = columns.into_iter().map(|(a, b, k)| (a as u16, b as u16, (k * 256.0) as i32)).collect();
        let mut soft = sheet.soft.as_ref().clone();
        let mut sharp = sheet.sharp.as_ref().map(|s| s.as_ref().clone());
        let keep = ((1.0 - MUCH) * 256.0) as u16;
        // (in 256ths of a step; the row's colours, and where between two steps each pixel changes)
        let (mut few, mut line) = (vec![[0i32; 3]; FEW], vec![0u16; w * 4]);
        for y in 0..h {
            let (a, b, k) = between(((y as f32 + 0.5 - part.1) / part.3.max(1.0)).clamp(0.0, 1.0), FEW);
            for (x, f) in few.iter_mut().enumerate() {
                *f = [0, 1, 2].map(|i| (lerp(self.0[a * FEW + x][i], self.0[b * FEW + x][i], k) * 255.0 * (256 - keep) as f32) as i32);
            }
            for (x, (l, (a, b, k))) in line.chunks_exact_mut(4).zip(&columns).enumerate() {
                let (p, q) = (few[*a as usize], few[*b as usize]);
                // (so evenly would the colours change that their steps were seen as stripes)
                let grain = ((x.wrapping_mul(73) ^ y.wrapping_mul(151)) & 15) as i32 * 16 + 8;
                (0..3).for_each(|i| l[i] = (p[i] + (((q[i] - p[i]) * k) >> 8) + grain) as u16);
                l[3] = 255 * (256 - keep);
            }
            let lay = |of: &mut Pixmap| {
                // (in 16 bits many are done at once: 255 times 256 and the grain just fit)
                for (c, l) in of.data_mut()[y * w * 4..(y + 1) * w * 4].iter_mut().zip(&line) {
                    *c = ((*c as u16 * keep + l) >> 8) as u8;
                }
            };
            lay(&mut soft);
            if let Some(s) = &mut sharp {
                lay(s);
            }
        }
        Sheet { soft: soft.into(), sharp: sharp.map(Into::into) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::theme::Style;

    fn plain(w: u32, h: u32, f: impl Fn(u32, u32) -> [u8; 3]) -> Pixmap {
        let mut p = Pixmap::new(w, h).unwrap();
        p.data_mut().chunks_exact_mut(4).enumerate().for_each(|(i, c)| {
            let v = f(i as u32 % w, i as u32 / w);
            c.copy_from_slice(&[v[0], v[1], v[2], 255]);
        });
        p
    }

    /// Whatever the cover and the wallpaper: what is written on the glass can be read.
    #[test]
    fn every_cover_can_be_read_on() {
        use crate::glass::{clear, Behind, PLAIN};
        for dark in [true, false] {
            let t = Theme::of(Style::Glass, dark);
            for cover in PLAIN {
                let colours = Colours::of(&plain(64, 64, |_, _| cover), &t).unwrap();
                for wall in PLAIN {
                    let b = Behind::new(crate::shell::Area { x: 0, y: 0, w: 80, h: 80 }, plain(20, 20, |_, _| wall).into());
                    let s = colours.on(&clear(&b, &t).unwrap(), (0.0, 0.0, 80.0, 80.0));
                    for of in [&s.soft, s.sharp.as_ref().unwrap()] {
                        for c in of.data().chunks_exact(4).step_by(37) {
                            let seen = luminance([c[0], c[1], c[2]].map(|v| v as f32 / 255.0)) + 0.05;
                            let far = |c: crate::draw::Rgb| { let l = luminance([c.0, c.1, c.2]) + 0.05; l.max(seen) / l.min(seen) };
                            assert!(far(t.text) >= 4.5 && far(t.dim) >= 4.0, "dark {dark}, cover {cover:?}, wall {wall:?}: {} {}", far(t.text), far(t.dim));
                        }
                    }
                }
            }
        }
    }

    /// The colours are where they are on the cover, and what is behind is still seen.
    #[test]
    fn colours_lie_as_on_the_cover() {
        let t = Theme::of(Style::Glass, true);
        let c = Colours::of(&plain(200, 200, |x, _| if x < 100 { [220, 30, 30] } else { [30, 30, 220] }), &t).unwrap();
        let wall = plain(100, 60, |_, y| if y < 30 { [90; 3] } else { [10; 3] });
        let s = c.on(&wall.into(), (0.0, 0.0, 100.0, 60.0));
        let at = |x: usize, y: usize| &s.soft.data()[(y * 100 + x) * 4..][..4];
        assert!(at(5, 10)[0] > at(5, 10)[2] + 40 && at(95, 10)[2] > at(95, 10)[0] + 40, "{:?} {:?}", at(5, 10), at(95, 10));
        assert!(at(5, 25)[1] > at(5, 35)[1] + 10, "the wallpaper");
        assert!(at(5, 10)[3] == 255);
    }
}
