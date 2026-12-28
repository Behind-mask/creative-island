//! What is behind a part of the screen, blurred: for a Dock that looks like glass.
//!   Windows: the wallpaper, as Windows' own windows have it behind them
//!   Linux:   the wallpaper, if whoever painted it left word where it is (X11)

#[cfg_attr(windows, path = "windows.rs")]
#[cfg_attr(unix, path = "linux.rs")]
mod imp;

use std::sync::Arc;
#[cfg(windows)]
use std::time::Duration;

use tiny_skia::Pixmap;

use crate::model::{AppEvent, Tx};
use crate::shell::Area;

/// The picture is this much smaller than the part, each way: nobody sees it in a blur.
pub const SMALLER: u32 = 4;
/// How far the blur goes, in pixels of the small picture; three times over.
const SOFT: usize = 5;
/// The least time between two looks.
#[cfg(windows)]
const EVERY: Duration = Duration::from_millis(500);

/// Blurred, and without anything see-through.
#[derive(Clone, Debug)]
pub struct Behind {
    /// What was asked for; the Dock may have moved on since.
    pub part: Area,
    /// `SMALLER` times smaller, rounded up: to be drawn `SMALLER` times larger from the part's corner.
    pub picture: Arc<Pixmap>,
}

/// Ends when it is dropped. It sleeps until it is asked for something.
pub struct Watch(imp::Stop);

impl Watch {
    /// Sends `AppEvent::Behind` with a new picture when there is something else to see; None:
    /// nobody knows what is there.
    pub fn start(tx: Tx) -> Watch {
        let stop = imp::Stop::default();
        let handle = stop.clone();
        let _ = std::thread::Builder::new().name("glass".into()).spawn(move || {
            crate::control::prepare_thread();
            let mut news = News::default();
            imp::watch(&handle, &mut |part, small, again| news.tell(part, small, again, &mut |b| tx.send_event(AppEvent::Behind(part, b)).is_ok()));
        });
        Watch(stop)
    }

    /// Which part of the screen; an empty one: none, and it sleeps. Asking for the same costs nothing.
    pub fn ask(&self, part: Area) {
        self.0.ask(part);
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        self.0.now();
    }
}

/// Whether to do without: the battery is to last, or someone wants nothing see-through. Asks the
/// system each time, which takes some microseconds.
pub fn saving_power() -> bool {
    imp::saving_power()
}

/// What came of a look.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Told {
    New,
    Same,
    /// Nobody listens any more.
    Over,
}

/// What was sent last.
#[derive(Default)]
struct News(Option<Option<Behind>>);

impl News {
    /// `small`: sharp, as `shrink` makes it. `again`: something else was asked for in between, so
    /// what was sent may have been thrown away.
    fn tell(&mut self, part: Area, small: Option<Pixmap>, again: bool, send: &mut dyn FnMut(Option<Behind>) -> bool) -> Told {
        let new = small.map(|mut p| {
            blur(&mut p, SOFT);
            p
        });
        let same = match (&self.0, &new) {
            (Some(None), None) => true,
            (Some(Some(old)), Some(new)) => old.part == part && alike(&old.picture, new),
            _ => false,
        };
        if same && !again {
            return Told::Same;
        }
        let new = new.map(|p| Behind { part, picture: Arc::new(p) });
        self.0 = Some(new.clone());
        if send(new) { Told::New } else { Told::Over }
    }
}

/// The same can be seen on both: whoever looked first has it already.
pub fn same(a: &Option<Behind>, b: &Option<Behind>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) => a.part == b.part && (Arc::ptr_eq(&a.picture, &b.picture) || alike(&a.picture, &b.picture)),
        _ => false,
    }
}

impl Behind {
    /// Only what is behind `a`, and a little around it: the small picture has no corner just there.
    pub fn cut(&self, a: Area) -> Option<Behind> {
        const S: i32 = SMALLER as i32;
        let (w, h) = (self.picture.width() as i32, self.picture.height() as i32);
        let line = |from: i32, len: i32, all: i32| {
            let first = (from.div_euclid(S) - 1).clamp(0, all - 1);
            (first, ((from + len).div_euclid(S) + 2).clamp(first + 1, all) - first)
        };
        let ((x, cols), (y, rows)) = (line(a.x - self.part.x, a.w, w), line(a.y - self.part.y, a.h, h));
        let mut to = Pixmap::new(cols as u32, rows as u32)?;
        for (i, row) in to.data_mut().chunks_exact_mut(cols as usize * 4).enumerate() {
            let at = ((y as usize + i) * w as usize + x as usize) * 4;
            row.copy_from_slice(&self.picture.data()[at..at + row.len()]);
        }
        Some(Behind { part: Area { x: self.part.x + x * S, y: self.part.y + y * S, w: cols * S, h: rows * S }, picture: Arc::new(to) })
    }
}

/// Clear glass, of the notch and the widgets, has at least so much of the theme's own colour.
const CLEAR: f32 = 0.34;

/// The colour that a theme lays over what is behind, and its share.
pub fn tint(t: &crate::ui::theme::Theme) -> ((f32, f32, f32), f32) {
    let (a, b) = (t.bg_top, t.bg_bottom);
    (((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0, (a.2 + b.2) / 2.0), t.share)
}

/// The same as `pane`, as clear as everything on it can still be read: over what is calm or dark there
/// is little of the theme's own colour, over what is bright up to the theme's share. Each height has
/// its own, so a bright cloud does not darken all of it.
pub fn clear(b: &Behind, t: &crate::ui::theme::Theme) -> Option<Pixmap> {
    let (over, most) = tint(t);
    let shares = shares(b, t);
    let last = shares.len() - 1;
    pane_by(b, over, |y| {
        let at = ((y as f32 + 0.5) / SMALLER as f32 - 0.5).clamp(0.0, last as f32);
        let (a, c) = (shares[at as usize], shares[(at as usize + 1).min(last)]);
        (a + (c - a) * at.fract()).min(most)
    })
}

/// How much of the theme's colour each line of the small picture needs, without steps between them.
fn shares(b: &Behind, t: &crate::ui::theme::Theme) -> Vec<f32> {
    /// So many lines away it is already as strong as it has to be; then it is smoothed over fewer.
    const NEAR: usize = 9;
    const SMOOTH: usize = 7;
    let lum = |c: [f32; 3]| {
        let f = |v: f32| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
        0.2126 * f(c[0]) + 0.7152 * f(c[1]) + 0.0722 * f(c[2])
    };
    let (over, most) = tint(t);
    let (dark, a) = (t.is_dark(), t.accents);
    let written = [t.text, t.dim, a.music, a.focus, a.water, a.prayer, a.tasks, a.calendar, a.shelf, a.income, a.expense, a.control].map(|c| lum([c.0, c.1, c.2]));
    // (what is hardest to read there: the darkest writing on the brightest place, or the other way round)
    let hardest = if dark { written.into_iter().fold(1.0, f32::min) } else { written.into_iter().fold(0.0, f32::max) };
    let need: Vec<f32> = b.picture.data().chunks_exact(b.picture.width() as usize * 4).map(|line| {
        let worst = line.chunks_exact(4).fold([if dark { 0 } else { 255 << 8 }; 3], |w, c| {
            let v = stronger([c[0], c[1], c[2]].map(|v| (v as i32) << 8));
            [0, 1, 2].map(|i| if dark { w[i].max(v[i]) } else { w[i].min(v[i]) })
        }).map(|v| v as f32 / 65280.0);
        let mut share = CLEAR;
        while share < most {
            let seen = lum([0, 1, 2].map(|i| [over.0, over.1, over.2][i] * share + worst[i] * (1.0 - share)));
            // (a little more than the 4.5 it takes: tiles make it lighter)
            if (hardest.max(seen) + 0.05) / (hardest.min(seen) + 0.05) >= 4.8 {
                break;
            }
            share += 0.02;
        }
        share.min(most)
    }).collect();
    let around = |v: &[f32], i: usize, d: usize| i.saturating_sub(d)..(i + d + 1).min(v.len());
    let wide: Vec<f32> = (0..need.len()).map(|i| need[around(&need, i, NEAR)].iter().copied().fold(0.0, f32::max)).collect();
    (0..wide.len()).map(|i| { let part = &wide[around(&wide, i, SMOOTH)]; part.iter().sum::<f32>() / part.len() as f32 }).collect()
}

/// What is behind, in 256ths, with a little more colour: or it would only look dirty.
fn stronger(v: [i32; 3]) -> [i32; 3] {
    let grey = (v[0] * 3 + v[1] * 6 + v[2]) / 10;
    v.map(|v| (v + (v - grey) * 2 / 5).clamp(0, 255 << 8))
}

/// The picture in its full size with a colour over it, `share` of it (0 to 1), ready to be laid
/// under the Dock. What is behind shines a little stronger, or it would only look dirty.
pub fn pane(b: &Behind, over: (f32, f32, f32), share: f32) -> Option<Pixmap> {
    pane_by(b, over, |_| share)
}

/// `share`: for each line, from above.
fn pane_by(b: &Behind, over: (f32, f32, f32), share: impl Fn(usize) -> f32) -> Option<Pixmap> {
    let (w, h) = (b.part.w.max(1) as usize, b.part.h.max(1) as usize);
    let mut to = Pixmap::new(w as u32, h as u32)?;
    let (sw, sh) = (b.picture.width() as usize, b.picture.height() as usize);
    // where a pixel lies between two of the small picture, in 256ths
    let between = |i: usize, most: usize| {
        let at = ((i as f32 + 0.5) / SMALLER as f32 - 0.5).clamp(0.0, (most - 1) as f32);
        (at as usize, (at as usize + 1).min(most - 1), (at.fract() * 256.0) as i32)
    };
    let columns: Vec<_> = (0..w).map(|x| between(x, sw)).collect();
    // (lines first, so that each pixel needs only two of them)
    let mut line = vec![[0i32; 3]; sw];
    let small = b.picture.data();
    for (y, row) in to.data_mut().chunks_exact_mut(w * 4).enumerate() {
        let (a, c, k) = between(y, sh);
        let share = share(y);
        let (over, rest) = ([over.0, over.1, over.2].map(|v| (v * 255.0 * share * 256.0) as i32), ((1.0 - share) * 256.0) as i32);
        for (x, l) in line.iter_mut().enumerate() {
            let (p, q) = (&small[(a * sw + x) * 4..], &small[(c * sw + x) * 4..]);
            let v = [0, 1, 2].map(|i| p[i] as i32 * (256 - k) + q[i] as i32 * k);
            *l = stronger(v);
        }
        for (to, (a, c, k)) in row.chunks_exact_mut(4).zip(&columns) {
            for i in 0..3 {
                let v = (line[*a][i] * (256 - k) + line[*c][i] * k) >> 8;
                to[i] = ((over[i] + (v >> 8) * rest) >> 8).clamp(0, 255) as u8;
            }
            to[3] = 255;
        }
    }
    Some(to)
}

fn is_empty(a: &Area) -> bool {
    a.w <= 0 || a.h <= 0
}

/// Nobody would see the difference.
fn alike(a: &Pixmap, b: &Pixmap) -> bool {
    (a.width(), a.height()) == (b.width(), b.height()) && a.data().iter().zip(b.data()).all(|(a, b)| a.abs_diff(*b) <= 2)
}

/// `SMALLER` times smaller, each pixel the middle of those it stands for. `data`: four bytes a
/// pixel, a line every `stride` bytes; `blue_first`: as Windows has it. None: less than it says.
#[cfg(any(unix, test))]
fn shrink(data: &[u8], (w, h): (u32, u32), stride: usize, blue_first: bool) -> Option<Pixmap> {
    let (wide, step) = (w as usize * 4, SMALLER as usize);
    if w == 0 || h == 0 || stride < wide || data.len() < stride.checked_mul(h as usize - 1)?.checked_add(wide)? {
        return None;
    }
    let mut to = Pixmap::new(w.div_ceil(SMALLER), h.div_ceil(SMALLER))?;
    let mut sums = vec![[0u32; 3]; to.width() as usize];
    for (i, out) in to.data_mut().chunks_exact_mut(sums.len() * 4).enumerate() {
        sums.fill([0; 3]);
        let lines = i * step..(i * step + step).min(h as usize);
        for y in lines.clone() {
            for (sum, some) in sums.iter_mut().zip(data[y * stride..][..wide].chunks(step * 4)) {
                for c in some.chunks_exact(4) {
                    *sum = [sum[0] + c[0] as u32, sum[1] + c[1] as u32, sum[2] + c[2] as u32];
                }
            }
        }
        for (x, (c, sum)) in out.chunks_exact_mut(4).zip(&sums).enumerate() {
            let n = (lines.len() * step.min(w as usize - x * step)) as u32;
            let [a, b, d] = sum.map(|s| ((s + n / 2) / n) as u8);
            c.copy_from_slice(&if blue_first { [d, b, a, 255] } else { [a, b, d, 255] });
        }
    }
    Some(to)
}

/// Three box blurs each way, close to a real one. At the edges the picture goes on as in a
/// mirror: so they get no darker, and no light is lost.
pub fn blur(pm: &mut Pixmap, radius: usize) {
    let (w, h) = (pm.width() as usize, pm.height() as usize);
    // (in 256ths: rounding six times would show as steps)
    let mut all: Vec<[u32; 3]> = pm.data().chunks_exact(4).map(|c| [c[0], c[1], c[2]].map(|v| (v as u32) << 8)).collect();
    let mut room = Vec::with_capacity(w.max(h) + 2 * radius);
    let mut line = vec![[0; 3]; w.max(h)];
    for y in 0..h {
        soften(&mut all[y * w..(y + 1) * w], radius, &mut room);
    }
    for x in 0..w {
        for (l, row) in line.iter_mut().zip(all.chunks_exact(w)) {
            *l = row[x];
        }
        soften(&mut line[..h], radius, &mut room);
        for (l, row) in line.iter().zip(all.chunks_exact_mut(w)) {
            row[x] = *l;
        }
    }
    for (c, v) in pm.data_mut().chunks_exact_mut(4).zip(&all) {
        c[..3].copy_from_slice(&v.map(|v| ((v + 128) >> 8) as u8));
    }
}

/// `room`: only so that it is not made anew for each line.
fn soften(line: &mut [[u32; 3]], radius: usize, room: &mut Vec<[u32; 3]>) {
    let (n, many) = (line.len(), 2 * radius + 1);
    let mirrored = |i: isize| {
        let i = i.rem_euclid(2 * n as isize) as usize;
        if i < n { i } else { 2 * n - 1 - i }
    };
    for _ in 0..3 {
        room.clear();
        room.extend((0..radius).map(|i| line[mirrored(i as isize - radius as isize)]));
        room.extend_from_slice(line);
        room.extend((n..n + radius).map(|i| line[mirrored(i as isize)]));
        let mut sum = [0u32; 3];
        for v in &room[..many - 1] {
            (0..3).for_each(|i| sum[i] += v[i]);
        }
        for (to, x) in line.iter_mut().zip(0..) {
            (0..3).for_each(|i| sum[i] += room[x + many - 1][i]);
            *to = sum.map(|s| (s + radius as u32) / many as u32);
            (0..3).for_each(|i| sum[i] -= room[x][i]);
        }
    }
}

/// A picture as if it had been behind this part.
#[cfg(test)]
pub fn blurred(of: &Pixmap, part: Area) -> Option<Behind> {
    let mut small = shrink(of.data(), (of.width(), of.height()), of.width() as usize * 4, false)?;
    blur(&mut small, SOFT);
    Some(Behind { part, picture: Arc::new(small) })
}

#[cfg(test)]
mod tests {
    use super::*;

    const PART: Area = Area { x: 0, y: 0, w: 1100, h: 110 };

    /// Any picture, blue first; the same each time.
    fn noise(w: u32, h: u32) -> Vec<u8> {
        let mut n = 7u32;
        (0..w * h * 4).map(|_| { n = n.wrapping_mul(1_664_525).wrapping_add(1_013_904_223); (n >> 24) as u8 }).collect()
    }

    fn plain(w: u32, h: u32, c: (u8, u8, u8)) -> Pixmap {
        let mut p = Pixmap::new(w, h).unwrap();
        p.fill(tiny_skia::Color::from_rgba8(c.0, c.1, c.2, 255));
        p
    }

    fn sum(p: &Pixmap) -> f64 {
        p.data().chunks_exact(4).map(|c| c[0] as f64 + c[1] as f64 + c[2] as f64).sum()
    }

    /// Clear where it can be, and everything on it can be read where the wallpaper is bright.
    #[test]
    fn clear_glass_can_be_read() {
        use crate::ui::theme::{Style, Theme};
        let mut small = Pixmap::new(60, 80).unwrap();
        for (i, c) in small.data_mut().chunks_exact_mut(4).enumerate() {
            // (dark above, white below; and a bright spot)
            let v = if i / 60 > 50 || (i / 60 == 20 && i % 60 == 7) { 255 } else { 20 };
            c.copy_from_slice(&[v, v, v, 255]);
        }
        let b = Behind { part: Area { x: 0, y: 0, w: 240, h: 320 }, picture: Arc::new(small) };
        for dark in [true, false] {
            let th = Theme::of(Style::Glass, dark);
            let (shares, most) = (shares(&b, &th), tint(&th).1);
            let (easy, hard) = if dark { (0, 79) } else { (79, 0) };
            assert!(shares[easy] < most - 0.1 && shares[easy] < shares[hard], "{dark}: {} {}", shares[easy], shares[hard]);
            assert!(shares.iter().all(|s| (CLEAR - 1e-4..=most + 1e-4).contains(s)));
            assert!(shares.windows(2).all(|w| (w[0] - w[1]).abs() < 0.06), "no steps");
            if dark {
                assert!(shares[20] > shares[0] + 0.05, "the bright spot counts");
            }
            let p = clear(&b, &th).unwrap();
            assert_eq!((p.width(), p.height()), (240, 320));
        }
    }

    #[test]
    fn one_colour_stays_that_colour() {
        for (w, h) in [(275, 28), (3, 2), (1, 1)] {
            let mut p = plain(w, h, (201, 7, 255));
            blur(&mut p, SOFT);
            assert!(p.data() == plain(w, h, (201, 7, 255)).data(), "also at the edges, {w} x {h}");
        }
    }

    #[test]
    fn no_light_is_lost() {
        // a light in the middle, one in the corner, and anything
        let mut p = plain(120, 40, (0, 0, 0));
        for at in [0, (20 * 120 + 60) * 4] {
            for y in 0..6 {
                p.data_mut()[at + y * 480..at + y * 480 + 24].fill(255);
            }
        }
        let any = shrink(&noise(480, 160), (480, 160), 1920, true).unwrap();
        for mut p in [p, any] {
            let before = sum(&p);
            blur(&mut p, SOFT);
            assert!((sum(&p) / before - 1.0).abs() < 0.02, "{} of {before}", sum(&p));
            assert!(p.data().chunks_exact(4).all(|c| c[3] == 255));
        }
    }

    #[test]
    fn it_gets_soft() {
        let mut p = plain(100, 30, (0, 0, 0));
        for line in p.data_mut().chunks_exact_mut(400) {
            line[200..].fill(255);
        }
        blur(&mut p, SOFT);
        let row: Vec<u8> = (0..100).map(|x| p.pixel(x, 15).unwrap().red()).collect();
        assert!(row.windows(2).all(|w| w[0] <= w[1] && w[1] - w[0] < 24), "{row:?}");
        assert!(row[0] == 0 && row[99] == 255 && (110..146).contains(&row[50]), "{row:?}");
    }

    #[test]
    fn smaller() {
        // two pixels at the end stand alone; the bytes after each line do not count
        let mut d = vec![99; 6 * 28];
        for line in d.chunks_exact_mut(28) {
            line[..16].copy_from_slice(&[10, 20, 30, 0].repeat(4));
            line[16..24].copy_from_slice(&[0, 0, 100, 0, 0, 0, 200, 0]);
        }
        let p = shrink(&d, (6, 6), 28, true).unwrap();
        let at = |x, y| { let c = p.pixel(x, y).unwrap(); (c.red(), c.green(), c.blue(), c.alpha()) };
        assert_eq!((p.width(), p.height()), (2, 2));
        assert_eq!([at(0, 0), at(0, 1), at(1, 1)], [(30, 20, 10, 255), (30, 20, 10, 255), (150, 0, 0, 255)]);
        assert_eq!(shrink(&d, (6, 6), 28, false).unwrap().pixel(0, 0).unwrap().red(), 10);
        assert!(shrink(&d, (6, 7), 28, true).is_none() && shrink(&d, (8, 6), 28, true).is_none() && shrink(&d, (0, 6), 28, true).is_none());
    }

    #[test]
    fn told_only_what_is_new() {
        let (mut news, mut sent) = (News::default(), Vec::new());
        let mut tell = |part, p| news.tell(part, p, false, &mut |b| { sent.push(b.map(|b| b.part)); sent.len() < 6 });
        let grey = |v| Some(plain(20, 10, (v, v, v)));
        assert_eq!([tell(PART, None), tell(PART, None)], [Told::New, Told::Same]);
        assert_eq!([tell(PART, grey(9)), tell(PART, grey(10)), tell(PART, grey(40))], [Told::New, Told::Same, Told::New]);
        let moved = Area { x: 4, ..PART };
        assert_eq!([tell(moved, grey(40)), tell(moved, None), tell(PART, grey(1))], [Told::New, Told::New, Told::Over]);
        assert_eq!(sent, [None, Some(PART), Some(PART), Some(moved), None, Some(PART)]);
        let mut n = 0;
        for again in [false, false, true] {
            news.tell(PART, grey(1), again, &mut |_| { n += 1; true });
        }
        assert_eq!(n, 1, "only when it was asked for anew");
    }

    #[test]
    fn a_pane_of_glass() {
        let part = Area { x: 5, y: 9, w: 39, h: 18 };
        let grey = |v| Behind { part, picture: Arc::new(plain(10, 5, (v, v, v))) };
        let at = |p: &Pixmap, x, y| { let c = p.pixel(x, y).unwrap(); [c.red(), c.green(), c.blue(), c.alpha()] };
        let p = pane(&grey(200), (0.0, 0.0, 0.0), 0.5).unwrap();
        assert_eq!((p.width(), p.height()), (39, 18));
        assert!(p.pixels().iter().all(|c| c.red().abs_diff(100) <= 1 && c.red() == c.blue() && c.alpha() == 255));
        assert_eq!(at(&pane(&grey(200), (1.0, 0.0, 0.0), 1.0).unwrap(), 38, 17), [255, 0, 0, 255]);
        // from one colour to the other without steps
        let mut two = plain(10, 5, (0, 0, 0));
        two.data_mut().chunks_exact_mut(40).for_each(|l| l[20..].fill(255));
        let p = pane(&Behind { part, picture: Arc::new(two) }, (0.0, 0.0, 0.0), 0.0).unwrap();
        let row: Vec<u8> = (0..39).map(|x| at(&p, x, 9)[0]).collect();
        assert!(row[0] == 0 && row[38] >= 253 && row.windows(2).all(|w| w[0] <= w[1] && w[1] - w[0] <= 65), "{row:?}");
    }

    /// Prints how long it takes for a Dock on a large screen.
    #[test]
    #[ignore]
    fn blur_time() {
        let d = noise(1100, 110);
        let mut all: Vec<_> = (0..200).map(|_| {
            let t = std::time::Instant::now();
            let mut p = shrink(&d, (1100, 110), 4400, true).unwrap();
            let small = t.elapsed();
            blur(&mut p, SOFT);
            (t.elapsed(), small)
        }).collect();
        all.sort();
        println!("1100 x 110: {:?}, {:?} of it to make it smaller; worst {:?}", all[100].0, all[100].1, all[199].0);
    }
}
