//! What is behind a part of the screen, blurred: for a Dock that looks like glass.
//!   Windows: the wallpaper, as Windows' own windows have it behind them, and the windows on it
//!   Linux:   the wallpaper, if whoever painted it left word where it is (X11)

#[cfg_attr(windows, path = "windows.rs")]
#[cfg_attr(unix, path = "linux.rs")]
mod imp;
pub mod cover;

use std::sync::Arc;
use std::time::Duration;

use tiny_skia::Pixmap;

use crate::model::{AppEvent, Tx};
use crate::shell::Area;
use crate::ui::theme::Style;

/// The picture is this much smaller than the part, each way: nobody sees it in a blur.
pub const SMALLER: u32 = 4;
/// How far the blur goes, in pixels of the small picture; three times over.
/// (little: shapes and colours can be made out through clear glass, words can't)
pub const SOFT: usize = 1;
/// How much further it goes on light panels of glass.
const SPREAD: usize = 4;
/// How much further it goes in the gradient theme: there nothing is to be made out.
const FAR: usize = 12;
/// The least contrast of the small and coloured writing on glass: where there is much of it, and on what is
/// clear. (White writing always has 4.5.)
const READ: f32 = 4.55;
const SEEN: f32 = 3.0;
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
    /// The same, not blurred any more: what the edge of liquid glass bends.
    pub sharp: Arc<Pixmap>,
}

/// Glass, ready to be painted: both as large as the part.
#[derive(Clone, Debug)]
pub struct Sheet {
    pub soft: Arc<Pixmap>,
    /// What its edge bends. None: the edge is as flat as the rest.
    pub sharp: Option<Arc<Pixmap>>,
    /// Glass of the light look: clear, thick, and with much light on its edge.
    pub light: bool,
}

impl From<Pixmap> for Sheet {
    fn from(soft: Pixmap) -> Sheet {
        Sheet { soft: soft.into(), sharp: None, light: false }
    }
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
            imp::watch(&handle, &mut |part, small, again, live| news.tell(part, small, again, &mut |b| tx.send_event(AppEvent::Behind(part, live, b)).is_ok()));
        });
        Watch(stop)
    }

    /// Not only the wallpaper, but the windows on it too, looked at this often at most when something changes
    /// there. None: only the wallpaper.
    pub fn live(&self, every: Option<Duration>) {
        self.0.live(every);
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

/// Whether someone wants nothing see-through (a setting of the system). Asks it each time, which takes some
/// microseconds. (To save the battery is no reason: the theme stays as it was chosen, and what is behind is looked at
/// less often.)
pub fn unwanted() -> bool {
    imp::unwanted()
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
        let new = small.map(|sharp| {
            let mut p = sharp.clone();
            blur(&mut p, SOFT);
            (p, sharp)
        });
        let same = match (&self.0, &new) {
            (Some(None), None) => true,
            (Some(Some(old)), Some((new, _))) => old.part == part && alike(&old.picture, new),
            _ => false,
        };
        if same && !again {
            return Told::Same;
        }
        let new = new.map(|(p, sharp)| Behind { part, picture: Arc::new(p), sharp: Arc::new(sharp) });
        self.0 = Some(new.clone());
        if send(new) { Told::New } else { Told::Over }
    }
}

/// The one part lies in the other.
pub fn holds(all: Area, a: Area) -> bool {
    a.x >= all.x && a.y >= all.y && a.x + a.w <= all.x + all.w && a.y + a.h <= all.y + all.h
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
    /// With nothing sharp to see in it.
    pub fn new(part: Area, picture: Arc<Pixmap>) -> Behind {
        Behind { part, sharp: picture.clone(), picture }
    }

    /// Only what is behind `a`, and a little around it: the small picture has no corner just there.
    pub fn cut(&self, a: Area) -> Option<Behind> {
        const S: i32 = SMALLER as i32;
        let (w, h) = (self.picture.width() as i32, self.picture.height() as i32);
        let line = |from: i32, len: i32, all: i32| {
            let first = (from.div_euclid(S) - 1).clamp(0, all - 1);
            (first, ((from + len).div_euclid(S) + 2).clamp(first + 1, all) - first)
        };
        let ((x, cols), (y, rows)) = (line(a.x - self.part.x, a.w, w), line(a.y - self.part.y, a.h, h));
        let cut = |of: &Pixmap| {
            let mut to = Pixmap::new(cols as u32, rows as u32)?;
            for (i, row) in to.data_mut().chunks_exact_mut(cols as usize * 4).enumerate() {
                let at = ((y as usize + i) * w as usize + x as usize) * 4;
                row.copy_from_slice(&of.data()[at..at + row.len()]);
            }
            Some(Arc::new(to))
        };
        Some(Behind { part: Area { x: self.part.x + x * S, y: self.part.y + y * S, w: cols * S, h: rows * S }, picture: cut(&self.picture)?, sharp: cut(&self.sharp)? })
    }
}

/// The colour that a theme lays over what is behind, and its share.
pub fn tint(t: &crate::ui::theme::Theme) -> ((f32, f32, f32), f32) {
    let (a, b) = (t.bg_top, t.bg_bottom);
    (((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0, (a.2 + b.2) / 2.0), t.share)
}

/// Liquid glass for what has much to read on it, as Search: all of that is easily read on it.
pub fn calm(b: &Behind, t: &crate::ui::theme::Theme) -> Option<Sheet> {
    if t.style == Style::Gradient {
        return flat(b, t);
    }
    both(b, t, READ)
}

/// Liquid glass: brighter than what is behind it and with more colour, as if light were in it. Only where
/// something on it could not be read is there more of the theme's own colour, and just as much as it takes.
pub fn clear(b: &Behind, t: &crate::ui::theme::Theme) -> Option<Sheet> {
    if t.style == Style::Gradient {
        return flat(b, t);
    }
    both(b, t, SEEN)
}

/// What is seen through its middle, and what its edge bends: each made beside the other.
fn both(b: &Behind, t: &crate::ui::theme::Theme, least: f32) -> Option<Sheet> {
    // (on light panels lines of text would be read together with ours: there they are spread until only their
    // grey is left. Widgets lie on the wallpaper, and stay clear)
    let spread = (!t.is_dark()).then(|| {
        let far = |by| {
            let mut p = b.picture.as_ref().clone();
            blur(&mut p, by);
            Arc::new(p)
        };
        Behind { picture: far(SPREAD), sharp: far(SPREAD / 2), part: b.part }
    });
    plain(spread.as_ref().unwrap_or(b), t, least)
}

fn plain(b: &Behind, t: &crate::ui::theme::Theme, least: f32) -> Option<Sheet> {
    let (soft, sharp) = std::thread::scope(|s| {
        let sharp = s.spawn(|| coloured(b.part, &b.sharp, t, least));
        (coloured(b.part, &b.picture, t, least), sharp.join().ok().flatten())
    });
    Some(Sheet { soft: soft?.into(), sharp: Some(sharp?.into()), light: !t.is_dark() })
}

/// Do this with all lines of a picture (`wide` bytes each), on several threads where that is much. `f` gets the
/// line's number.
pub fn lines(data: &mut [u8], wide: usize, f: impl Fn(usize, &mut [u8]) + Sync) {
    let much = data.len();
    lines_of(data, wide, much, f);
}

/// The same where only `much` of them (bytes) is worked on; where each takes long, more than that.
pub fn lines_of(data: &mut [u8], wide: usize, much: usize, f: impl Fn(usize, &mut [u8]) + Sync) {
    /// Less than this (bytes) is quicker on one.
    const FEW: usize = 200_000;
    /// (some threads are slower than others: so nobody waits long for the last)
    const PARTS: usize = 24;
    let wide = wide.max(1);
    let n = data.len() / wide;
    if much < FEW || n < 2 {
        return data.chunks_exact_mut(wide).enumerate().for_each(|(i, l)| f(i, l));
    }
    let each = n.div_ceil(PARTS.min(much / (FEW / 8)));
    let parts: Vec<_> = data.chunks_mut(each * wide).map(std::sync::Mutex::new).collect();
    crate::crew::share(parts.len(), &|k| {
        // (each is taken once)
        let mut part = parts[k].lock().unwrap();
        part.chunks_exact_mut(wide).enumerate().for_each(|(i, l)| f(k * each + i, l));
    });
}

/// `clear` for a part of what is behind, and the pixel where that begins. It is the same whether the part is cut
/// out of a small or a large one: what is far away flows into it, too.
pub fn clear_part(all: &Behind, at: Area, t: &crate::ui::theme::Theme) -> Option<(Sheet, (i32, i32))> {
    let b = match t.style {
        Style::Gradient => {
            let by = 3 * (FAR * SMALLER as usize) as i32;
            far(&all.cut(Area { x: at.x - by, y: at.y - by, w: at.w + 2 * by, h: at.h + 2 * by })?).cut(at)?
        }
        _ => all.cut(at)?,
    };
    let sheet = if t.style == Style::Gradient { smoke(&b, t)?.into() } else { plain(&b, t, SEEN)? };
    Some((sheet, (b.part.x, b.part.y)))
}

/// The same for something that fills the screen: it has no edge that would bend anything.
pub fn flat(b: &Behind, t: &crate::ui::theme::Theme) -> Option<Sheet> {
    if t.style == Style::Gradient {
        return Some(smoke(&far(b), t)?.into());
    }
    Some(coloured(b.part, &b.picture, t, READ)?.into())
}

/// So blurred that no shape is left.
fn far(b: &Behind) -> Behind {
    let mut small = b.picture.as_ref().clone();
    blur(&mut small, FAR);
    Behind::new(b.part, Arc::new(small))
}

/// The gradient theme's glass, of what is `far` already: it is dimmed to a grey between two that are not
/// far from each other, but its colours stay. So white can be read on all of it, and on a tile there.
fn smoke(b: &Behind, t: &crate::ui::theme::Theme) -> Option<Pixmap> {
    // (what black and white become, and how much of a colour stays)
    let (black, white, colour) = if t.night { (0.08, 0.22, 0.42) } else { (0.16, 0.36, 0.62) };
    let f = |v: f32| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
    let lum = |c: [f32; 3]| 0.2126 * f(c[0]) + 0.7152 * f(c[1]) + 0.0722 * f(c[2]);
    let most = lum([white; 3]);
    let mut small = b.picture.as_ref().clone();
    for c in small.data_mut().chunks_exact_mut(4) {
        let v = [c[0], c[1], c[2]].map(|v| v as f32 / 255.0);
        let grey = 0.3 * v[0] + 0.6 * v[1] + 0.1 * v[2];
        let mut v = v.map(|v| (black + (white - black) * grey.powf(0.65) + (v - grey) * colour).clamp(0.0, 1.0));
        while lum(v) > most {
            v = v.map(|v| v * 0.98);
        }
        (0..3).for_each(|i| c[i] = (v[i] * 255.0 + 0.5) as u8);
    }
    enlarge(b.part, &small, (0.0, 0.0, 0.0), 0.0, false)
}

fn coloured(part: Area, of: &Pixmap, t: &crate::ui::theme::Theme, least: f32) -> Option<Pixmap> {
    let over = tint(t).0;
    let mut to = of.clone();
    for (c, k) in to.data_mut().chunks_exact_mut(4).zip(shares(of, t, least)) {
        let v = lit([c[0], c[1], c[2]]);
        let v = dimmed(v, [over.0, over.1, over.2], k, t.is_dark());
        (0..3).for_each(|i| c[i] = (v[i] * 255.0 + 0.5) as u8);
    }
    enlarge(part, &to, (0.0, 0.0, 0.0), 0.0, false)
}

/// The colour liquid glass has over a wallpaper of one colour.
#[cfg(test)]
pub fn over_plain(c: [u8; 3], t: &crate::ui::theme::Theme) -> (f32, f32, f32) {
    let mut small = Pixmap::new(20, 20).unwrap();
    small.data_mut().chunks_exact_mut(4).for_each(|p| p.copy_from_slice(&[c[0], c[1], c[2], 255]));
    let g = flat(&Behind::new(Area { x: 0, y: 0, w: 80, h: 80 }, Arc::new(small)), t).unwrap();
    let p = &g.soft.data()[(40 * 80 + 40) * 4..];
    (p[0] as f32 / 255.0, p[1] as f32 / 255.0, p[2] as f32 / 255.0)
}

/// Wallpapers that are hard to read on, one way or the other.
#[cfg(test)]
pub const PLAIN: [[u8; 3]; 8] = [[255; 3], [0; 3], [128; 3], [255, 220, 60], [230, 60, 40], [40, 200, 90], [60, 120, 255], [255, 120, 220]];

/// What is behind as it is seen in liquid glass, 0 to 1.
fn lit(c: [u8; 3]) -> [f32; 3] {
    let v = c.map(|v| v as f32 / 255.0);
    let grey = 0.3 * v[0] + 0.6 * v[1] + 0.1 * v[2];
    v.map(|v| (grey + (v - grey) * 1.3).clamp(0.0, 1.0))
}

/// With `k` of the theme's own colour. What colour there is becomes stronger with it: in the dark look a bright
/// wallpaper would turn grey, in the light one a dark wallpaper would look as if there were mist before it.
fn dimmed(v: [f32; 3], over: [f32; 3], k: f32, dark: bool) -> [f32; 3] {
    if !dark {
        let v = [0, 1, 2].map(|i| over[i] * k + v[i] * (1.0 - k));
        let grey = 0.3 * v[0] + 0.6 * v[1] + 0.1 * v[2];
        // (white is a little less than white: so what lies on the glass is lighter than the glass itself)
        let less = 1.0 - 0.085 * grey.clamp(0.0, 1.0).powi(4);
        return v.map(|v| (grey + (v - grey) * (1.0 + 1.9 * k)).clamp(0.0, 1.0) * less);
    }
    let v = v.map(|v| v * (1.0 - k));
    let grey = 0.3 * v[0] + 0.6 * v[1] + 0.1 * v[2];
    v.map(|v| (grey + (v - grey) * (1.0 + 0.8 * k)).clamp(0.0, 1.0))
}

/// What `shares` was worked out for, and for some colours what came of it.
type Known = ([u32; 7], Vec<(u32, f32)>);
thread_local!(static KNOWN: std::cell::RefCell<Known> = std::cell::RefCell::default());

/// How much of the theme's colour each pixel of the small picture needs. Only what it needs itself: were it
/// more round a bright place, that would get a dark ring. (There are no steps: it is blurred already.)
fn shares(of: &Pixmap, t: &crate::ui::theme::Theme, least: f32) -> Vec<f32> {
    /// Something of what is behind is always seen.
    const MOST: f32 = 0.90;
    /// A tile on the glass makes it lighter by this much.
    const TILE: f32 = 0.05;
    /// What is this bright is dimmed a little already, so what is brighter still differs from it.
    const KNEE: f32 = 0.30;
    /// The light look's glass has at least so much white in it.
    const CLEAR: f32 = 0.06;
    let f = |v: f32| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
    let line: Vec<f32> = (0..256).map(|v| f(v as f32 / 255.0)).collect();
    let lum = |c: [f32; 3]| {
        let c = c.map(|v| line[(v * 255.0).ceil().clamp(0.0, 255.0) as usize]);
        0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
    };
    let (dark, a, (over, _)) = (t.is_dark(), t.accents, tint(t));
    let over = [over.0, over.1, over.2];
    let written = [t.text, t.dim, a.music, a.focus, a.water, a.prayer, a.tasks, a.calendar, a.shelf, a.income, a.expense, a.control].map(|c| lum([c.0, c.1, c.2]));
    // (what is hardest to read there: the darkest writing on the brightest place, or the other way round)
    let main = lum([t.text.0, t.text.1, t.text.2]);
    let hardest = if dark { written.into_iter().fold(1.0, f32::min) } else { written.into_iter().fold(0.0, f32::max) };
    let tile = if dark { TILE } else { 0.0 };
    let read = |v: [f32; 3], share: f32| {
        let seen = lum(dimmed(v, over, share, dark).map(|v| v * (1.0 - tile) + tile));
        let far = |c: f32| (c.max(seen) + 0.05) / (c.min(seen) + 0.05);
        far(hardest) >= least && far(main) >= 4.55
    };
    let one = |c: &[u8]| {
        let v = lit([c[0], c[1], c[2]]);
        let grey = 0.3 * v[0] + 0.6 * v[1] + 0.1 * v[2];
        let some = match dark {
            true if grey > KNEE => 1.0 - (KNEE + (grey - KNEE) * 0.22) / grey,
            // (clear glass: only a breath of white, and more where dark letters need it)
            false => CLEAR,
            _ => 0.0,
        };
        if read(v, some) {
            return some;
        }
        // (the more there is of it, the better it can be read)
        let (mut less, mut enough) = (some, MOST);
        for _ in 0..8 {
            let k = (less + enough) / 2.0;
            if read(v, k) { enough = k } else { less = k }
        }
        // (what is a little lighter gets a little more: so shapes are still seen in it)
        if dark { enough } else { enough + (1.0 - enough) * 0.25 * grey }
    };
    let mut all = vec![0u8; of.data().len()];
    // (its bits: so that each thread can write its own lines)
    // (one picture after the other has nearly the same colours: each is worked out once)
    let for_these = [least, over[0], over[1], over[2], hardest, main, dark as u8 as f32].map(f32::to_bits);
    lines(&mut all, of.width() as usize * 4, |y, to| {
        let from = &of.data()[y * to.len()..][..to.len()];
        KNOWN.with_borrow_mut(|known| {
            if known.0 != for_these || known.1.is_empty() {
                *known = (for_these, vec![(u32::MAX, 0.0); 1 << 13]);
            }
            for (k, c) in to.chunks_exact_mut(4).zip(from.chunks_exact(4)) {
                let colour = u32::from_le_bytes([c[0], c[1], c[2], 0]);
                let at = &mut known.1[(colour.wrapping_mul(0x9E37_79B1) >> 19) as usize];
                if at.0 != colour {
                    *at = (colour, one(c));
                }
                k.copy_from_slice(&at.1.to_le_bytes());
            }
        });
    });
    let all: Vec<f32> = all.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
    if dark { all } else { evened(all, of.width() as usize) }
}

/// Where dark letters need more white, what is round it gets some, too: else shades of a dark place would all
/// become one.
fn evened(all: Vec<f32>, w: usize) -> Vec<f32> {
    const FAR: usize = 6;
    let h = all.len() / w.max(1);
    let line = |get: &dyn Fn(usize) -> f32, n: usize| -> Vec<f32> {
        let mut sum: f32 = (0..FAR).map(|i| get(i.min(n - 1))).sum::<f32>() + get(0) * FAR as f32;
        (0..n).map(|i| {
            sum += get((i + FAR).min(n - 1));
            let v = sum / (2 * FAR + 1) as f32;
            sum -= get(i.saturating_sub(FAR));
            v
        }).collect()
    };
    if h == 0 {
        return all;
    }
    let across: Vec<f32> = (0..h).flat_map(|y| line(&|x| all[y * w + x], w)).collect();
    let mut to = all.clone();
    for x in 0..w {
        for (y, v) in line(&|y| across[y * w + x], h).into_iter().enumerate() {
            to[y * w + x] = all[y * w + x].max(v);
        }
    }
    to
}

/// What is behind, in 256ths, with a little more colour: or it would only look dirty.
fn stronger(v: [i32; 3]) -> [i32; 3] {
    let grey = (v[0] * 3 + v[1] * 6 + v[2]) / 10;
    v.map(|v| (v + (v - grey) * 2 / 5).clamp(0, 255 << 8))
}

/// The picture in its full size with a colour over it, `share` of it (0 to 1), ready to be laid
/// under the Dock. What is behind shines a little stronger, or it would only look dirty.
pub fn pane(b: &Behind, over: (f32, f32, f32), share: f32) -> Option<Pixmap> {
    enlarge(b.part, &b.picture, over, share, true)
}

/// `SMALLER` times larger. `vivid`: with a little more colour.
fn enlarge(part: Area, small: &Pixmap, over: (f32, f32, f32), share: f32, vivid: bool) -> Option<Pixmap> {
    let (w, h) = (part.w.max(1) as usize, part.h.max(1) as usize);
    let mut to = Pixmap::new(w as u32, h as u32)?;
    let (sw, sh) = (small.width() as usize, small.height() as usize);
    // where a pixel lies between two of the small picture, in 256ths
    let between = |i: usize, most: usize| {
        let at = ((i as f32 + 0.5) / SMALLER as f32 - 0.5).clamp(0.0, (most - 1) as f32);
        (at as usize, (at as usize + 1).min(most - 1), (at.fract() * 256.0) as i32)
    };
    let columns: Vec<_> = (0..w).map(|x| between(x, sw)).collect();
    let small = small.data();
    let (over, rest) = ([over.0, over.1, over.2].map(|v| (v * 255.0 * share * 256.0) as i32), ((1.0 - share) * 256.0) as i32);
    lines(to.data_mut(), w * 4, |y, row| {
        let (a, c, k) = between(y, sh);
        // (lines first, so that each pixel needs only two of them)
        let mut line = vec![[0i32; 3]; sw];
        for (x, l) in line.iter_mut().enumerate() {
            let (p, q) = (&small[(a * sw + x) * 4..], &small[(c * sw + x) * 4..]);
            let v = [0, 1, 2].map(|i| p[i] as i32 * (256 - k) + q[i] as i32 * k);
            *l = if vivid { stronger(v) } else { v };
        }
        for (to, (a, c, k)) in row.chunks_exact_mut(4).zip(&columns) {
            for i in 0..3 {
                let v = (line[*a][i] * (256 - k) + line[*c][i] * k) >> 8;
                to[i] = ((over[i] + (v >> 8) * rest) >> 8).clamp(0, 255) as u8;
            }
            to[3] = 255;
        }
    });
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
    let mut sharp = shrink(of.data(), (of.width(), of.height()), of.width() as usize * 4, false)?;
    let mut small = sharp.clone();
    blur(&mut small, SOFT);
    blur(&mut sharp, 1);
    Some(Behind { part, picture: Arc::new(small), sharp: Arc::new(sharp) })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The gradient theme: white can be read on it and on its tiles whatever is behind, a colour stays that colour, and
    /// a part of it looks the same however much is cut out around it.
    #[test]
    fn smoke_keeps_the_colours() {
        for night in [true, false] {
            let th = crate::ui::theme::Theme::of(Style::Gradient, night);
            for c in PLAIN {
                let v = over_plain(c, &th);
                let grey = 0.3 * v.0 + 0.6 * v.1 + 0.1 * v.2;
                assert!((0.05..0.38).contains(&grey), "{night} {c:?}: {v:?}");
                let (most, least) = (c.iter().max().unwrap(), c.iter().min().unwrap());
                if most != least {
                    let strongest = |v: [f32; 3]| (0..3).max_by(|a, b| v[*a].total_cmp(&v[*b])).unwrap();
                    assert_eq!(strongest([v.0, v.1, v.2]), strongest(c.map(|v| v as f32)), "{night} {c:?}: {v:?}");
                }
            }
            let mut p = Pixmap::new(300, 200).unwrap();
            for (i, c) in p.data_mut().chunks_exact_mut(4).enumerate() {
                c.copy_from_slice(&if (i % 300 / 37 + i / 300 / 29) % 2 == 0 { [240, 120, 40, 255] } else { [60, 50, 160, 255] });
            }
            let all = Behind::new(Area { x: 0, y: 0, w: 1200, h: 800 }, Arc::new(p));
            let (small, large) = (Area { x: 500, y: 300, w: 160, h: 160 }, Area { x: 390, y: 190, w: 380, h: 380 });
            let ((a, at), (b, bt)) = (clear_part(&all, small, &th).unwrap(), clear_part(&all, large, &th).unwrap());
            for (x, y) in [(505, 305), (580, 380), (655, 455)] {
                let px = |s: &Sheet, at: (i32, i32)| s.soft.pixel((x - at.0) as u32, (y - at.1) as u32).unwrap();
                let (p, q) = (px(&a, at), px(&b, bt));
                assert!(p.red().abs_diff(q.red()) <= 2 && p.green().abs_diff(q.green()) <= 2 && p.blue().abs_diff(q.blue()) <= 2, "{p:?} {q:?}");
            }
        }
    }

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

    /// A bright place stays the brightest, and has no dark ring.
    #[test]
    fn a_bright_place_has_no_ring() {
        let t = crate::ui::theme::Theme::of(crate::ui::theme::Style::Glass, true);
        let mut small = Pixmap::new(80, 80).unwrap();
        for (i, c) in small.data_mut().chunks_exact_mut(4).enumerate() {
            let (x, y) = (i as i32 % 80 - 40, i as i32 / 80 - 40);
            c.copy_from_slice(&if x * x + y * y < 300 { [255, 220, 170, 255] } else { [90, 80, 110, 255] });
        }
        blur(&mut small, SOFT);
        let g = flat(&Behind::new(Area { x: 0, y: 0, w: 320, h: 320 }, Arc::new(small)), &t).unwrap().soft;
        let light = |x: usize| { let c = &g.data()[(160 * 320 + x) * 4..]; c[0] as i32 * 3 + c[1] as i32 * 6 + c[2] as i32 };
        let far = light(4);
        assert!((4..160).all(|x| light(x) >= far - 60), "{:?}", (4..160).step_by(8).map(light).collect::<Vec<_>>());
        assert!(light(160) >= far - 60, "{} {far}", light(160));
    }

    /// Clear where it can be, and everything on it can be read where the wallpaper is bright.
    #[test]
    fn clear_glass_can_be_read() {
        use crate::ui::theme::{Style, Theme};
        let mut small = Pixmap::new(80, 80).unwrap();
        for (i, c) in small.data_mut().chunks_exact_mut(4).enumerate() {
            // (dark at the left, white at the right)
            let v = if i % 80 > 45 { 255 } else { 20 };
            c.copy_from_slice(&[v, v, v, 255]);
        }
        let b = Behind::new(Area { x: 0, y: 0, w: 320, h: 320 }, Arc::new(small));
        for dark in [true, false] {
            let th = Theme::of(Style::Glass, dark);
            let all = shares(&b.picture, &th, SEEN);
            let row = &all[40 * 80..41 * 80];
            let (easy, hard) = if dark { (row[5], row[75]) } else { (row[75], row[5]) };
            assert!(easy < if dark { 0.01 } else { 0.07 } && hard > 0.4, "{dark}: {easy} {hard}");
            let p = clear(&b, &th).unwrap();
            assert_eq!((p.soft.width(), p.sharp.unwrap().height()), (320, 320));
            // there is no mist in it: what can be read on stays as it is (dark letters need light over what is dark)
            let c = |x: usize| p.soft.data()[(160 * 320 + x) * 4];
            assert!(if dark { c(20).abs_diff(20) < 3 } else { (225..245).contains(&c(300)) && c(20) > 90 }, "{dark}: {} {}", c(20), c(300));
        }
    }

    /// Over what is black there is only as much light in it as dark letters need; and shapes are still seen in it.
    #[test]
    fn light_glass_has_no_more_white_than_it_needs() {
        use crate::ui::theme::{Style, Theme};
        let th = Theme::of(Style::Glass, false);
        let made = |v: [u8; 2]| {
            let mut one = Pixmap::new(80, 40).unwrap();
            one.data_mut().chunks_exact_mut(4).enumerate().for_each(|(i, c)| c.copy_from_slice(&[v[i % 80 / 40]; 3].into_iter().chain([255]).collect::<Vec<_>>()));
            let p = clear(&Behind::new(Area { x: 0, y: 0, w: 320, h: 160 }, Arc::new(one)), &th).unwrap().soft;
            [40, 280].map(|x| p.data()[(80 * 320 + x) * 4])
        };
        let black = made([0, 0]);
        assert!((105..150).contains(&black[0]), "{black:?}");
        let two = made([5, 90]);
        assert!(two[0] > 105 && two[1] > two[0] + 4, "{two:?}");
        // what is bright stays clear
        let bright = made([170, 200]);
        assert!(bright[0] < 185, "{bright:?}");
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
        blur(&mut p, 5);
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
        let grey = |v| Behind::new(part, Arc::new(plain(10, 5, (v, v, v))));
        let at = |p: &Pixmap, x, y| { let c = p.pixel(x, y).unwrap(); [c.red(), c.green(), c.blue(), c.alpha()] };
        let p = pane(&grey(200), (0.0, 0.0, 0.0), 0.5).unwrap();
        assert_eq!((p.width(), p.height()), (39, 18));
        assert!(p.pixels().iter().all(|c| c.red().abs_diff(100) <= 1 && c.red() == c.blue() && c.alpha() == 255));
        assert_eq!(at(&pane(&grey(200), (1.0, 0.0, 0.0), 1.0).unwrap(), 38, 17), [255, 0, 0, 255]);
        // from one colour to the other without steps
        let mut two = plain(10, 5, (0, 0, 0));
        two.data_mut().chunks_exact_mut(40).for_each(|l| l[20..].fill(255));
        let p = pane(&Behind::new(part, Arc::new(two)), (0.0, 0.0, 0.0), 0.0).unwrap();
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
