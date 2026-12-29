//! The genie effect: a window that is put away pours into its icon in the Dock.
//!
//! The Dock pulls at its lower edge: that is drawn out to the icon and gets as narrow, while the
//! sides bend into two smooth curves that end there. Between those the picture slides into the
//! icon, faster and faster. How wide a line of it is depends only on where it is just now, so it
//! gets narrower on its way, as in a funnel. On the way back it is the same, from the end to the
//! beginning: quickly out of the icon, and softly into its place.

use std::ops::Range;
use std::time::{Duration, Instant};

use tiny_skia::{Pixmap, PixmapMut, PixmapRef};

pub use crate::dock::layout::Edge;
use crate::shell::Area;
use crate::ui::Rect;

/// How long it takes there, and back.
const IN: Duration = Duration::from_millis(500);
const OUT: Duration = Duration::from_millis(440);
/// So long it takes to turn around on the way.
const TURNS: Duration = Duration::from_millis(120);
/// When so much of the way is behind it, the lower edge is at the icon and the sides have bent ...
const BENT: f32 = 0.5;
/// ... and the picture begins to slide here.
const SLIDES: f32 = 0.12;
/// How wide its end is, of the icon's width: behind the icon, nothing of it is to be seen beside it.
const NECK: f32 = 0.84;
/// A window has so long to go away, or to come back.
const PATIENCE: Duration = Duration::from_millis(300);
/// ... and so long to paint itself, under the picture, when it is back; then that fades.
const PAINTS: Duration = Duration::from_millis(120);
const FADES: Duration = Duration::from_millis(100);
/// So many seconds a card that has landed stays, until the Dock has its icon again.
pub const HANDS: f32 = 0.07;
/// After so many seconds one that opens is far away, and the Dock may have an icon again.
#[cfg_attr(not(windows), allow(dead_code))]
pub const LEAVES: f32 = 0.26;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Way {
    /// Into the icon.
    In,
    Out,
}

/// How it looks.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Look {
    #[default]
    Genie,
    /// See `crate::card`.
    Card,
}

/// A window on its way, as the Dock is told of it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Flies {
    pub id: u64,
    pub way: Way,
    /// The icon it flies into, or out of.
    pub icon: Area,
    /// It has the icon with it: there is none in the Dock meanwhile.
    pub brings: bool,
}

/// Is told all that fly now whenever that changes, the last to set out at the end.
pub type Tell = Box<dyn Fn(Vec<Flies>) + Send>;

/// Where a window is on its way, from 0 (its place) to 1 (in the icon), and how fast it goes (ways
/// in a second). It can be told to turn around at any time.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Moving {
    pub at: f32,
    speed: f32,
    /// A card moves by itself: only how long it has done so (seconds), since it was told where to go.
    card: Option<f32>,
}

impl Moving {
    pub fn begin(way: Way) -> Moving {
        Moving { at: if way == Way::In { 0.0 } else { 1.0 }, speed: Moving::usual(way), card: None }
    }

    /// It sets out anew.
    fn anew(&self, way: Way) -> Moving {
        Moving { card: self.card.map(|_| 0.0), ..Moving::begin(way) }
    }

    /// It goes the other way from now on.
    fn turned(&mut self) {
        self.card = self.card.map(|_| 0.0);
    }

    /// (the slow beginning and end are in the shape: `bend` and `slide`)
    fn usual(way: Way) -> f32 {
        if way == Way::In { 1.0 / IN.as_secs_f32() } else { -1.0 / OUT.as_secs_f32() }
    }

    /// Go on for so long. True: it is there.
    pub fn step(&mut self, way: Way, time: Duration) -> bool {
        if let Some(t) = &mut self.card {
            *t += time.as_secs_f32();
            // (the Dock's icon takes its place, and only then it goes)
            return *t >= crate::card::LASTS.as_secs_f32() + if way == Way::In { HANDS } else { 0.0 };
        }
        let (to, time) = (Moving::usual(way), time.as_secs_f32());
        let most = (Moving::usual(Way::In) - Moving::usual(Way::Out)) / TURNS.as_secs_f32() * time;
        let speed = self.speed + (to - self.speed).clamp(-most, most);
        let at = self.at + (self.speed + speed) / 2.0 * time;
        self.at = at.clamp(0.0, 1.0);
        // (one that is told to turn around in the last moment waits there)
        self.speed = if at == self.at { speed } else { 0.0 };
        if way == Way::In { at >= 1.0 } else { at <= 0.0 }
    }
}

/// The screen's beat. Pictures are made for the moments at which it shows one, not for those at
/// which we happen to wake up: the steps would be uneven otherwise.
pub struct Beat {
    every: Duration,
    last: Option<Instant>,
}

impl Beat {
    pub fn new(every: Duration) -> Beat {
        Beat { every: every.clamp(Duration::from_millis(2), Duration::from_millis(50)), last: None }
    }

    /// How much time goes by with the next picture. None: it is too early for one.
    pub fn next(&mut self, now: Instant) -> Option<Duration> {
        let n = match self.last {
            Some(last) => (now.saturating_duration_since(last).as_secs_f64() / self.every.as_secs_f64()).round() as u32,
            None => 1,
        };
        if n == 0 {
            return None;
        }
        self.last = Some(self.last.map_or(now, |l| l + self.every * n));
        // (when something held us up for long, better late than a jump)
        Some(self.every * n.min(3))
    }
}

/// How a window's flight stands. It only knows what it is told, and says what is to be done.
#[derive(Clone, Copy, Debug)]
pub struct Trip {
    pub way: Way,
    moving: Moving,
    stage: Stage,
    since: Instant,
    /// When it was last told where to go.
    told: Instant,
    /// The window is there already, brought back by someone else: it only has to stay unseen until the
    /// picture is there; and nobody has to tell it to come.
    back: bool,
    veiled: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Stage {
    /// The window was told to go: its picture waits in its place until it has.
    Leaves,
    Flies,
    /// The picture is there, and the window was told to come back.
    Comes,
    /// It is back, under its picture, and paints itself.
    Paints,
}

/// What a step of a trip asks for.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Next {
    /// Paint the picture at this moment of its way; and with its shadow, which a window that is
    /// back throws itself.
    pub paint: Option<(f32, bool)>,
    /// How much of it is to be seen.
    pub seen: Option<f32>,
    /// Put the window away, or bring it back.
    pub tell: Option<Way>,
    pub over: bool,
}

#[cfg_attr(not(windows), allow(dead_code))]
impl Trip {
    /// `gone`: the window has been put away already. Its first picture is one of `time` later:
    /// something moves at once.
    pub fn begin(way: Way, gone: bool, time: Duration, now: Instant) -> Trip {
        let mut moving = Moving::begin(way);
        moving.step(way, time);
        Trip { way, moving, stage: if way == Way::In && !gone { Stage::Leaves } else { Stage::Flies }, since: now, told: now, back: false, veiled: false }
    }

    /// The window has come back by itself, and flies out of its icon all the same.
    pub fn come(time: Duration, now: Instant) -> Trip {
        Trip { back: true, veiled: true, ..Trip::begin(Way::Out, false, time, now) }
    }

    /// The same for a card.
    pub fn as_card(mut self) -> Trip {
        self.moving.card = Some(0.0);
        self
    }

    /// Whether its picture moves, or has moved.
    pub fn is_off(&self) -> bool {
        self.stage != Stage::Leaves
    }

    /// Whether a card has the icon: until it has landed, or is far away from it.
    pub fn brings(&self) -> bool {
        let until = if self.way == Way::In { crate::card::LASTS.as_secs_f32() } else { LEAVES };
        self.is_off() && self.moving.card.is_some_and(|t| t < until)
    }

    /// Whether nobody is to see the window itself now.
    pub fn veiled(&self) -> bool {
        self.veiled
    }

    /// Its picture is in its place, and the window under it.
    pub fn is_there(&self) -> bool {
        self.stage == Stage::Paints
    }

    /// ... and stays a moment longer.
    pub fn rest(&mut self, now: Instant) {
        self.since = now;
    }

    /// Someone else has brought the window back while its picture is on the way.
    pub fn came(&mut self, now: Instant) {
        if self.stage == Stage::Flies && !self.back {
            if self.way != Way::Out {
                self.moving.turned();
            }
            (self.way, self.told, self.back, self.veiled) = (Way::Out, now, true, true);
        }
    }

    /// Where it is, from 0 (its place) to 1 (in the icon).
    pub fn at(&self) -> f32 {
        self.moving.at
    }

    /// Someone wants it to go the other way. Not so soon after the last time (`twice`): that is
    /// the second click of a double click, which means the same as one. Returns what to tell the
    /// window.
    pub fn turn(&mut self, way: Way, twice: Duration, now: Instant) -> Option<Way> {
        if way == self.way || now < self.told + twice {
            return None;
        }
        (self.way, self.told) = (way, now);
        self.moving.turned();
        // (it is there, and only waits behind: now it has to go, and the picture until it has)
        if std::mem::take(&mut self.back) {
            (self.stage, self.since) = (Stage::Leaves, now);
            return Some(way);
        }
        let back = matches!(self.stage, Stage::Comes | Stage::Paints);
        if back {
            (self.stage, self.since, self.moving) = (Stage::Leaves, now, self.moving.anew(way));
        }
        back.then_some(way)
    }

    /// Whether the window has yet to be told to come back, if the trip ends here.
    pub fn owes(&self) -> bool {
        self.way == Way::Out && !self.back && matches!(self.stage, Stage::Leaves | Stage::Flies)
    }

    /// Whether the window has done so when it was told to go.
    pub fn gone(&self) -> bool {
        self.stage != Stage::Leaves
    }

    /// The window was put away, by whomever.
    pub fn went(&mut self) {
        if std::mem::take(&mut self.back) {
            (self.way, self.veiled) = (Way::In, false);
            self.moving.turned();
        }
        if matches!(self.stage, Stage::Comes | Stage::Paints) {
            (self.way, self.stage, self.moving) = (Way::In, Stage::Flies, self.moving.anew(Way::In));
        }
    }

    /// `away`: the window is minimised.
    pub fn step(&mut self, time: Duration, away: bool, now: Instant) -> Next {
        let waited = now.saturating_duration_since(self.since);
        let over = Next { over: true, ..Next::default() };
        if self.stage == Stage::Leaves && away {
            (self.stage, self.veiled) = (Stage::Flies, false);
        }
        // (someone else has brought it back: then it flies back from where it is)
        if !away {
            self.came(now);
        } else if self.back {
            self.went();
        }
        match self.stage {
            // (one that hangs stays where it is)
            Stage::Leaves if waited > PATIENCE => Next { tell: Some(Way::Out).filter(|_| self.way == Way::Out), ..over },
            Stage::Leaves => Next::default(),
            Stage::Flies => {
                let there = self.moving.step(self.way, time);
                let paint = Some((self.moving.at, true));
                match self.way {
                    Way::In => Next { paint, over: there, ..Next::default() },
                    Way::Out if there && self.back => {
                        (self.stage, self.since, self.back, self.veiled) = (Stage::Paints, now, false, false);
                        Next { paint: Some((0.0, false)), ..Next::default() }
                    }
                    Way::Out if there => {
                        (self.stage, self.since) = (Stage::Comes, now);
                        Next { paint, tell: Some(Way::Out), ..Next::default() }
                    }
                    Way::Out => Next { paint, ..Next::default() },
                }
            }
            Stage::Comes if !away => {
                (self.stage, self.since) = (Stage::Paints, now);
                Next { paint: Some((0.0, false)), ..Next::default() }
            }
            Stage::Comes => if waited > PATIENCE { over } else { Next::default() },
            Stage::Paints => {
                let gone = waited.saturating_sub(PAINTS).as_secs_f32() / FADES.as_secs_f32();
                if gone >= 1.0 { over } else { Next { seen: Some(1.0 - gone).filter(|s| *s < 1.0), ..Next::default() } }
            }
        }
    }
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
    /// Somebody wants no animation for its program.
    pub alone: bool,
}

/// What the effect has to know beforehand: a window that is put away with its own button gives no
/// time to ask.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Layout {
    pub spots: Vec<Spot>,
    pub edge: Edge,
    /// Windows of ours that a picture goes behind: the Dock and the pill.
    pub over: Vec<u64>,
    pub look: Look,
    /// What the icons of these windows look like, for a card.
    pub faces: Vec<(u64, Face)>,
}

/// An icon.
#[derive(Clone)]
pub struct Face(pub std::sync::Arc<crate::shell::Art>);

impl PartialEq for Face {
    fn eq(&self, o: &Face) -> bool {
        std::sync::Arc::ptr_eq(&self.0, &o.0)
    }
}

impl std::fmt::Debug for Face {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Face")
    }
}

fn smooth(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// The same, but steeper in the middle: a side of the funnel.
fn side(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * x * (x * (x * 6.0 - 15.0) + 10.0)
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
    /// How long it is at rest, and how much longer now.
    long: f32,
    more: f32,
}

impl Funnel {
    fn new(from: Rect, to: Rect, edge: Edge, t: f32) -> Funnel {
        let t = if t.is_finite() { t.clamp(0.0, 1.0) } else { 1.0 };
        let (window, mut icon, bend) = (Turned::new(from, edge), Turned::new(to, edge), bend(t));
        let beside = (icon.u1 - icon.u0) * (1.0 - NECK) / 2.0;
        (icon.u0, icon.u1) = (icon.u0 + beside, icon.u1 - beside);
        let long = window.v1 - window.v0;
        let more = (icon.v1 - window.v1).max(0.0) * bend;
        let begins = window.v0 + (icon.v1 - window.v0).max(0.0) * slide(t);
        // (as long as it is not drawn out, its lines stay on whole pixels, and what is written sharp)
        let begins = if more < 0.5 { begins.round() } else { begins };
        // (a window may reach further than the icon: that is not cut off at once)
        let last = between(window.v1.max(icon.v1), icon.v1, bend);
        let ends = if t >= 1.0 { begins } else { (begins + long + more).min(last) };
        Funnel { window, icon, bend, begins, ends, long, more }
    }

    /// From where to where a line reaches that is at `v`.
    fn sides(&self, v: f32) -> (f32, f32) {
        let k = side((v - self.window.v0) / (self.icon.v0 - self.window.v0).max(1.0)) * self.bend;
        (between(self.window.u0, self.icon.u0, k), between(self.window.u1, self.icon.u1, k))
    }

    /// Which line of the picture, `n` lines long, is in the middle of the line of pixels from `v`
    /// on: with 8 bits after the point. It is drawn out the more, the nearer to the Dock.
    fn source(&self, v: f32, n: u32) -> i32 {
        let y = (v + 0.5 - self.begins).max(0.0);
        let part = if self.more < 0.5 { y / self.long } else { ((self.long * self.long + 4.0 * self.more * y).sqrt() - self.long) / (2.0 * self.more) };
        (((part * n as f32 - 0.5) * 256.0).round() as i32).clamp(0, (n as i32 - 1) * 256)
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
struct Scale {
    first: i64,
    step: i64,
    /// So many pixels of the picture make one: more than one where it is much smaller.
    many: u32,
    a: f32,
    b: f32,
    /// The pixels that are wholly in it.
    whole: (i32, i32),
}

impl Scale {
    fn new(n: u32, a: f32, b: f32) -> Scale {
        let step = n as f32 / (b - a).max(0.01);
        let many = if step > 1.25 { (step.ceil() as u32).min(64) } else { 1 };
        Scale { first: ((-a * step) as f64 * 65536.0) as i64, step: (step as f64 * 65536.0) as i64, many, a, b, whole: (a.ceil() as i32, b.floor() as i32) }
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
}

/// The shadow of the picture along one line. Without it a window can't be told from another one of
/// the same colour behind it.
struct Shade {
    /// Where the two sides are, and how far they come in with each line.
    a: (f32, f32),
    b: (f32, f32),
    /// How far the line is before the picture or behind it, and how far from its beginning.
    beyond: f32,
    into: f32,
    reach: f32,
    /// How dark it is at the edge.
    dark: f32,
    /// The pixels beside the picture, and those between them where there is no picture.
    before: Range<i32>,
    middle: Range<i32>,
    after: Range<i32>,
}

impl Shade {
    /// How dark it is so far from it, 0 to 255: as a soft light throws it.
    #[inline(always)]
    fn dark(&self, d: f32) -> u32 {
        let k = (1.0 - d / self.reach).max(0.0);
        (k * k * self.dark * 255.0) as u32
    }

    /// The same, so far beside one of the sides.
    #[inline(always)]
    fn beside(&self, x: f32, slant: f32) -> u32 {
        let (x, near) = (x.max(0.0), 1.0 / (1.0 + slant * slant));
        self.dark(match () {
            _ if self.beyond > 0.0 => x.hypot(self.beyond),
            // (the nearest place on a slanted side is further up, but not above its corner)
            _ if x * slant * near > self.into => (x - slant * self.into).hypot(self.into),
            _ => x * near.sqrt(),
        })
    }
}

/// Darker by so much (0 to 255) where nothing covers it.
#[inline(always)]
fn under(p: &mut [u8; 4], dark: u32) {
    p[3] += ((255 - p[3] as u32) * dark / 255) as u8;
}

/// A line of the picture on the screen.
struct Line {
    /// Made of these two of the picture's, and 256ths of the second; and how much of it there is.
    i: usize,
    next: usize,
    part: u32,
    cover: u32,
    scale: Scale,
    /// The pixels it is on.
    us: Range<i32>,
    shade: Option<Shade>,
}

/// The pixels of a line: side by side, or below each other.
struct Out<'a> {
    all: &'a mut [[u8; 4]],
    first: i32,
    step: usize,
}

impl Out<'_> {
    #[inline(always)]
    fn each(&mut self, us: &Range<i32>, mut f: impl FnMut(i32, &mut [u8; 4])) {
        let n = self.all.len().div_ceil(self.step) as i32;
        let us = us.start.max(self.first)..us.end.min(self.first + n);
        if us.is_empty() {
            return;
        }
        let from = (us.start - self.first) as usize * self.step;
        // (twice, so that the compiler can do many at once where they are side by side)
        if self.step == 1 {
            self.all[from..].iter_mut().zip(us).for_each(|(p, u)| f(u, p));
        } else {
            self.all[from..].iter_mut().step_by(self.step).zip(us).for_each(|(p, u)| f(u, p));
        }
    }
}

impl Line {
    fn paint(&self, picture: &[[u8; 4]], n: usize, out: &mut Out) {
        if self.cover > 0 {
            let (here, next) = (&picture[self.i * n..][..n], &picture[self.next * n..][..n]);
            let (l, cover) = (&self.scale, self.cover);
            if self.part == 0 {
                out.each(&self.us, |u, p| *p = joined(l.pixel(u, n - 1, |i| spread(here[i])), l.cover(u) * cover >> 8));
            } else {
                out.each(&self.us, |u, p| *p = joined(l.pixel(u, n - 1, |i| mix(spread(here[i]), spread(next[i]), self.part)), l.cover(u) * cover >> 8));
            }
        }
        if let Some(s) = &self.shade {
            out.each(&s.before, |u, p| under(p, s.beside(s.a.0 - u as f32 - 0.5, s.a.1)));
            let all = s.dark(s.beyond);
            out.each(&s.middle, |_, p| under(p, all));
            out.each(&s.after, |u, p| under(p, s.beside(u as f32 + 0.5 - s.b.0, s.b.1)));
        }
    }
}

/// The part of a picture that was painted, in its pixels: x, y, width, height.
pub type Painted = (u32, u32, u32, u32);

/// A picture as `frame` wants it: for a Dock at the side its columns are the lines, and the first
/// is the one that is the farthest from the Dock. (Side by side in memory they are quicker.)
pub fn turned(picture: PixmapRef, edge: Edge) -> Option<Pixmap> {
    let (w, h) = (picture.width() as usize, picture.height() as usize);
    let mut new = Pixmap::new(h as u32, w as u32)?;
    let (from, to) = (picture.data().as_chunks::<4>().0, new.data_mut().as_chunks_mut::<4>().0);
    // (a few at a time: what is read once stays at hand)
    for rows in (0..h).step_by(FEW) {
        for (i, line) in to.chunks_exact_mut(h).enumerate() {
            let x = if edge == Edge::Left { w - 1 - i } else { i };
            for y in rows..(rows + FEW).min(h) {
                line[y] = from[y * w + x];
            }
        }
    }
    Some(new)
}

/// Paint the moment `t` (0 the window, 1 gone) of a window at `from` with this picture (of any
/// size) that goes into the icon at `to`. `onto` is empty there, and its corner is at `origin`;
/// all places are in pixels of the desktop, `point` of them in a point. The order of the colours
/// does not matter, only that both have the same, premultiplied. Returns where something was painted.
pub fn frame(picture: PixmapRef, from: Rect, to: Rect, edge: Edge, t: f32, point: f32, onto: &mut PixmapMut, origin: (i32, i32)) -> Painted {
    let f = Funnel::new(from, to, edge, t);
    if f.ends <= f.begins {
        return (0, 0, 0, 0);
    }
    let (n, high, w, h) = (picture.width(), picture.height(), onto.width(), onto.height());
    let reach = REACH * point;
    // (the light comes from above, wherever the Dock is)
    let low = if edge.stands() { (LOW * point, 0.0) } else { (0.0, LOW * point) };
    // along: the pixels one after the other towards the Dock; across: those of a line
    let ((ov, nv), (ou, nu)) = if edge.stands() { ((origin.0, w), (origin.1, h)) } else { ((origin.1, h), (origin.0, w)) };
    let place = |p: i32| if edge == Edge::Left { -(p + ov + 1) as f32 } else { (p + ov) as f32 };
    let line = |p: i32| {
        let v = place(p);
        let (a, b) = f.sides(v + 0.5);
        let s = f.source(v, high);
        let i = (s >> 8) as usize;
        let (oa, ob) = (a - ou as f32, b - ou as f32);
        let cover = covered(v, f.begins, f.ends);
        Line {
            i, next: (i + 1).min(high as usize - 1), part: (s & 255) as u32, cover,
            scale: Scale::new(n, oa, ob), us: pixels(oa, ob, nu),
            shade: shade(&f, v + 0.5 - low.1, (low.0 - ou as f32, reach, INNER * point), cover == 256, nu),
        }
    };
    let (a, b) = (f.begins - reach, f.ends + reach + low.1);
    let (a, b) = if edge == Edge::Left { (-b, -a) } else { (a, b) };
    let vs = pixels(a - ov as f32, b - ov as f32, nv);
    let lines: Vec<Line> = vs.clone().map(line).collect();
    // where anything is, across
    let ends = lines.iter().flat_map(|l| {
        let s = l.shade.iter().flat_map(|s| [&s.before, &s.middle, &s.after]);
        s.chain(std::iter::once(&l.us)).filter(|r| !r.is_empty())
    });
    let us = ends.clone().map(|r| r.start).min().unwrap_or(0)..ends.map(|r| r.end).max().unwrap_or(0);
    let picture = picture.data().as_chunks::<4>().0;
    let ys = if edge.stands() { us.clone() } else { vs.clone() };
    at_once(onto, ys, |few, first| {
        if edge.stands() {
            for (x, l) in vs.clone().zip(&lines) {
                l.paint(picture, n as usize, &mut Out { all: &mut few[x as usize..], first, step: w as usize });
            }
        } else {
            for (row, l) in few.chunks_exact_mut(w as usize).zip(&lines[(first - vs.start) as usize..]) {
                l.paint(picture, n as usize, &mut Out { all: row, first: 0, step: 1 });
            }
        }
    });
    let (xs, ys) = if edge.stands() { (vs, us) } else { (us, vs) };
    if xs.is_empty() || ys.is_empty() { (0, 0, 0, 0) } else { (xs.start as u32, ys.start as u32, xs.len() as u32, ys.len() as u32) }
}

/// The shadow along the line whose middle is at `v`. `covered`: there the picture hides it.
fn shade(f: &Funnel, v: f32, (more, reach, inner): (f32, f32, f32), covered: bool, n: u32) -> Option<Shade> {
    let beyond = (f.begins - v).max(v - f.ends).max(0.0);
    if beyond >= reach {
        return None;
    }
    let (at, into) = (v.clamp(f.begins, f.ends), (v - f.begins).max(0.0));
    let ((a, b), (a1, b1)) = (f.sides(at), f.sides(at + 1.0));
    let (a, b) = ((a + more, a1 - a), (b + more, b - b1));
    let far = |slant: f32| if beyond > 0.0 { reach } else { (reach * (1.0 + slant * slant).sqrt()).min(reach + slant.abs() * into) };
    // (also a little way into the picture: its corners are round)
    let mid = (a.0 + b.0) / 2.0;
    let (before, after) = (pixels(a.0 - far(a.1), (a.0 + inner).min(mid), n), pixels((b.0 - inner).max(mid), b.0 + far(b.1), n));
    let middle = if covered { 0..0 } else { before.end..after.start.max(before.end) };
    let dark = between(DARK_AT_REST, DARK, f.bend);
    Some(Shade { a, b, beyond, into, reach, dark, after: after.start.max(middle.end).max(before.end)..after.end.max(before.end), before, middle })
}

/// The pixels from `a` to `b` that exist.
fn pixels(a: f32, b: f32, n: u32) -> Range<i32> {
    let (a, b) = ((a.floor() as i64).clamp(0, n as i64) as i32, (b.ceil() as i64).clamp(0, n as i64) as i32);
    a..b.max(a)
}

/// Paint the lines `ys` with `some`, which gets a few lines and the number of the first: on some
/// threads at once, or it would take too long for a large window.
fn at_once(onto: &mut PixmapMut, ys: Range<i32>, some: impl Fn(&mut [[u8; 4]], i32) + Sync) {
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
            s.spawn(move || {
                crate::platform::urgent();
                part(p, first);
            });
        }
        if let Some((p, first)) = mine {
            part(p, first);
        }
    });
}

/// How far the shadow of a picture reaches beyond it (pixels, `point` of them in a point).
pub fn reach(point: f32) -> f32 {
    (REACH + LOW) * point
}

/// So few pixels are painted sooner than a thread begins.
const SMALL: usize = 100_000;
/// So many lines at a time: what they need of the picture is still at hand for the next column.
const FEW: usize = 16;
/// The shadow (points): how far it reaches, how much lower it is than the picture, and how dark it
/// is at the edge, while the window flies and in its place: there it is much like the one that
/// Windows gives it, which goes and comes with the window. So far from its sides a picture may
/// have round corners.
const REACH: f32 = 26.0;
const LOW: f32 = 5.0;
const DARK: f32 = 0.30;
const DARK_AT_REST: f32 = 0.18;
const INNER: f32 = 10.0;

#[cfg(test)]
mod tests {
    use super::*;

    const WINDOW: Rect = Rect::new(300.0, 100.0, 1400.0, 900.0);
    const EDGES: [(Edge, Rect); 3] = [
        (Edge::Bottom, Rect::new(700.0, 1120.0, 72.0, 72.0)),
        (Edge::Left, Rect::new(8.0, 700.0, 72.0, 72.0)),
        (Edge::Right, Rect::new(1840.0, 200.0, 72.0, 72.0)),
    ];
    const FRAME: Duration = Duration::from_micros(16_667);
    /// So long after one click the next may be the second of a double click; in pictures, a little more.
    const TWICE: Duration = Duration::from_millis(250);
    const LATER: usize = 16;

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

    /// `point` 0: without a shadow.
    fn painted(pic: &Pixmap, from: Rect, to: Rect, edge: Edge, t: f32, point: f32, (w, h): (u32, u32), origin: (i32, i32)) -> (Pixmap, Painted) {
        let mut pm = Pixmap::new(w, h).unwrap();
        let turned = edge.stands().then(|| turned(pic.as_ref(), edge).unwrap());
        let p = frame(turned.as_ref().unwrap_or(pic).as_ref(), from, to, edge, t, point, &mut pm.as_mut(), origin);
        (pm, p)
    }

    fn drawn(pic: &Pixmap, from: Rect, to: Rect, edge: Edge, t: f32, size: (u32, u32), origin: (i32, i32)) -> (Pixmap, Painted) {
        painted(pic, from, to, edge, t, 0.0, size, origin)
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
                        for point in [0.0, 1.5] {
                            painted(&pic, from, to, edge, t, point, (320, 200), (-7, 1000));
                        }
                    }
                }
            }
        }
        // one that reaches beyond the icon is still whole at first
        let (pm, _) = drawn(&picture(40, 40), Rect::new(0.0, 100.0, 40.0, 40.0), Rect::new(50.0, 100.0, 10.0, 10.0), Edge::Bottom, 0.0, (80, 200), (0, 0));
        assert_eq!(extent(&pm), Some([0, 100, 40, 140]));
    }

    /// The Dock pulls at the lower edge: the title stays where it is until that is nearly there.
    #[test]
    fn the_lower_edge_goes_first() {
        // (a small window, far from the Dock)
        let from = Rect::new(1100.0, 80.0, 500.0, 300.0);
        let f = |t: f32| Funnel::new(from, EDGES[0].1, Edge::Bottom, t);
        let part = |v: f32, from: f32| (v - from) / (1192.0 - from);
        assert!(part(f(0.3).ends, 380.0) > 0.7 && part(f(0.3).begins, 80.0) < 0.08, "{} {}", f(0.3).begins, f(0.3).ends);
        assert_eq!(f(BENT).ends, 1192.0);
        for i in 0..100 {
            let f = f(i as f32 / 100.0);
            // it is stretched, not torn or folded: the lines come one after the other, from the first to the last there is
            let lines: Vec<i32> = (f.begins as i32..f.ends as i32).map(|y| f.source(y as f32, 300)).collect();
            assert!(lines.windows(2).all(|p| p[1] >= p[0] && p[1] - p[0] <= 257), "{i}");
            assert!(lines[0] <= 256 && (f.begins + f.long + f.more > f.ends + 1.0 || lines[lines.len() - 1] >= 297 * 256), "{i}");
        }
    }

    /// As long as nothing is stretched, each line is one of the picture's: what is written stays sharp.
    #[test]
    fn lines_are_not_blurred() {
        for i in 0..50 {
            let f = Funnel::new(Rect::new(0.0, 0.0, 1920.0, 1200.0), Rect::new(900.0, 1104.0, 69.0, 69.0), Edge::Bottom, i as f32 / 50.0);
            assert!((f.begins as i32..1100).all(|y| f.source(y as f32, 1200) & 255 == 0), "{i}");
        }
    }

    /// No part of the movement begins or ends with a jerk, but for the end in the icon.
    #[test]
    fn moves_softly() {
        const N: usize = 1000;
        for (name, of) in [("bend", bend as fn(f32) -> f32), ("slide", slide), ("side", side)] {
            let v: Vec<f32> = (0..=N).map(|i| of(i as f32 / N as f32)).collect();
            assert_eq!((v[0], v[N]), (0.0, 1.0), "{name}");
            let speeds: Vec<f32> = v.windows(2).map(|p| (p[1] - p[0]) * N as f32).collect();
            assert!(speeds.iter().all(|s| *s > -0.001), "{name} goes one way");
            assert!(speeds[0] < 0.05 && speeds.windows(2).all(|p| (p[1] - p[0]).abs() < 0.03), "{name}");
        }
        // it falls into the icon, faster than ever
        assert!(slide(1.0) - slide(0.99) > slide(0.51) - slide(0.5));
    }

    /// A soft edge of black round it, and nothing of that in the picture.
    #[test]
    fn throws_a_shadow() {
        let pic = picture(280, 180);
        for (edge, to) in EDGES {
            for t in [0.0, 0.3, 0.6] {
                let (bare, _) = drawn(&pic, WINDOW, to, edge, t, (1920, 1200), (0, 0));
                let (pm, p) = painted(&pic, WINDOW, to, edge, t, 1.5, (1920, 1200), (0, 0));
                let (mut dark, reach) = (0, reach(1.5) as i32 + 2);
                let near = extent(&bare).unwrap().map(|v| v as i32);
                for (i, (a, b)) in pm.data().as_chunks::<4>().0.iter().zip(bare.data().as_chunks::<4>().0).enumerate() {
                    let (x, y) = (i as i32 % 1920, i as i32 / 1920);
                    if b[3] == 255 {
                        assert_eq!(a, b, "{edge:?} {t} {x} {y}");
                    } else {
                        assert!(a[..3] == b[..3] && a[3] >= b[3] && (b[3] > 0 || a[3] as f32 <= DARK * 255.0 + 1.0), "{edge:?} {t} {x} {y}: {a:?} {b:?}");
                    }
                    if a[3] > 0 && b[3] == 0 {
                        dark += 1;
                        assert!(x >= near[0] - reach && y >= near[1] - reach && x < near[2] + reach && y < near[3] + reach, "{edge:?} {t} {x} {y}: beside {near:?}");
                    }
                }
                assert!(dark > 20_000, "{edge:?} {t}: {dark}");
                let e = extent(&pm).unwrap();
                assert!(e[0] >= p.0 && e[1] >= p.1 && e[2] <= p.0 + p.2 && e[3] <= p.1 + p.3, "{e:?} {p:?}");
            }
        }
    }

    #[test]
    fn turned_for_the_sides() {
        let pic = picture(33, 57);
        let at = |p: &Pixmap, x: u32, y: u32| p.pixel(x, y).unwrap();
        for edge in [Edge::Left, Edge::Right] {
            let t = turned(pic.as_ref(), edge).unwrap();
            assert_eq!((t.width(), t.height()), (57, 33));
            for (x, y) in (0..33).flat_map(|x| (0..57).map(move |y| (x, y))) {
                assert_eq!(at(&t, y, if edge == Edge::Left { 32 - x } else { x }), at(&pic, x, y));
            }
        }
    }

    // ---- on the way ----

    /// The whole way there, or back, with so much time between two pictures.
    fn way(way: Way, every: Duration) -> Vec<f32> {
        let mut m = Moving::begin(way);
        let mut all = vec![m.at];
        while !m.step(way, every) {
            all.push(m.at);
            assert!(all.len() < 1000);
        }
        all.push(m.at);
        all
    }

    #[test]
    fn there_and_back() {
        for hz in [30.0, 60.0, 144.0] {
            let every = Duration::from_secs_f32(1.0 / hz);
            let (there, back) = (way(Way::In, every), way(Way::Out, every));
            assert_eq!((there[0], there[there.len() - 1], back[0], back[back.len() - 1]), (0.0, 1.0, 1.0, 0.0), "ends exactly");
            assert!(there.windows(2).all(|p| p[1] > p[0]) && back.windows(2).all(|p| p[1] < p[0]));
            for (all, lasts) in [(there, IN), (back, OUT)] {
                let took = every * (all.len() as u32 - 1);
                assert!(took + Duration::from_millis(1) > lasts && took < lasts + every * 2, "{took:?}");
            }
        }
    }

    /// Told to turn around, it goes on from where it is, and never jumps.
    #[test]
    fn turns_around_softly() {
        let every = Duration::from_millis(5);
        let most = 1.05 / OUT.as_secs_f32() * every.as_secs_f32();
        for (first, then) in [(Way::In, Way::Out), (Way::Out, Way::In)] {
            for after in [0, 1, 7, 40, 80, 85] {
                let mut m = Moving::begin(first);
                (0..after).for_each(|_| _ = m.step(first, every));
                let (mut was, mut speed) = (m.at, m.speed);
                let mut n = 0;
                loop {
                    let there = m.step(then, every);
                    assert!((m.at - was).abs() <= most, "{after}: {was} {}", m.at);
                    // (it may only stop at once where it can't go any further)
                    let wall = m.at == 0.0 || m.at == 1.0;
                    assert!(wall || (m.speed - speed).abs() < 0.2, "{after}: {speed} {}", m.speed);
                    (was, speed, n) = (m.at, m.speed, n + 1);
                    if there {
                        break;
                    }
                }
                assert_eq!(m.at, if then == Way::In { 1.0 } else { 0.0 });
                assert!(every * n < Duration::from_millis(700), "{after}: {n}");
            }
        }
        // twice, in the middle of it
        let mut m = Moving::begin(Way::In);
        (0..40).for_each(|_| _ = m.step(Way::In, every));
        (0..8).for_each(|_| _ = m.step(Way::Out, every));
        assert!(m.at > 0.3 && m.at < 0.5 && !m.step(Way::In, every));
    }

    #[test]
    fn keeps_the_beat() {
        let t = Instant::now();
        let ms = |v: f64| t + Duration::from_secs_f64(v / 1000.0);
        let mut b = Beat::new(FRAME);
        // it wakes up a little earlier or later each time: the steps are the same
        for (i, late) in [0.3, 2.1, 0.0, 3.0, -1.5, 0.4, -3.9, 4.0].into_iter().enumerate() {
            assert_eq!(b.next(ms(i as f64 * 16.667 + late)), Some(FRAME), "{i}");
        }
        // nothing to be seen yet
        assert_eq!(b.next(ms(7.0 * 16.667 + 4.5)), None);
        // one was left out
        assert_eq!(b.next(ms(9.0 * 16.667)), Some(FRAME * 2));
        assert_eq!(b.next(ms(10.0 * 16.667)), Some(FRAME));
        // held up for long: it goes on from there, and does not jump to the end
        assert_eq!(b.next(ms(700.0)), Some(FRAME * 3));
        assert_eq!(b.next(ms(716.6)), Some(FRAME));
        // (nonsense from the system)
        assert_eq!(Beat::new(Duration::ZERO).next(t), Some(Duration::from_millis(2)));
    }

    /// A window that does as it is told, after so long; None: it hangs.
    struct Fake {
        trip: Trip,
        t: Instant,
        away: bool,
        obeys: Option<Duration>,
        told: Option<(Way, Instant)>,
        /// What it was told, and where the picture was, in the order they came.
        log: Vec<Way>,
        at: Vec<f32>,
        last: Next,
    }

    impl Fake {
        fn new(way: Way, gone: bool, obeys: Option<Duration>) -> Fake {
            let t = Instant::now();
            let trip = Trip::begin(way, gone, FRAME, t);
            let mut f = Fake { trip, t, away: gone || way == Way::Out, obeys, told: None, log: Vec::new(), at: vec![trip.at()], last: Next::default() };
            if way == Way::In && !gone {
                f.tell(Way::In);
            }
            f
        }

        fn tell(&mut self, way: Way) {
            self.log.push(way);
            self.told = Some((way, self.t));
        }

        /// The next picture. False: it is over.
        fn step(&mut self) -> bool {
            self.t += FRAME;
            if let Some((way, _)) = self.told.filter(|(_, since)| self.obeys.is_some_and(|o| self.t >= *since + o)) {
                (self.away, self.told) = (way == Way::In, None);
            }
            self.last = self.trip.step(FRAME, self.away, self.t);
            if let Some((at, _)) = self.last.paint {
                self.at.push(at);
            }
            if let Some(way) = self.last.tell {
                self.tell(way);
            }
            !self.last.over
        }

        fn turn(&mut self, way: Way) {
            if let Some(w) = self.trip.turn(way, TWICE, self.t) {
                self.tell(w);
            }
        }

        fn steps(&mut self, n: usize) {
            (0..n).for_each(|_| assert!(self.step()));
        }

        /// How many pictures until it is over.
        fn end(&mut self) -> usize {
            let n = (1..200).find(|_| !self.step()).unwrap();
            assert!(self.at.windows(2).all(|p| (p[1] - p[0]).abs() < 0.05), "it jumps: {:?}", self.at);
            n
        }
    }

    const SOON: Option<Duration> = Some(Duration::from_millis(5));

    #[test]
    fn a_window_goes_and_comes_back() {
        // it is told to go at once, and only then its picture moves on
        let mut f = Fake::new(Way::In, false, Some(Duration::from_millis(60)));
        assert!(f.at[0] > 0.0, "something is to be seen at once");
        f.steps(3);
        assert_eq!(f.at.len(), 1, "it waits for the window");
        f.end();
        assert_eq!((f.log.clone(), f.away, f.trip.at()), (vec![Way::In], true, 1.0));
        // one that was put away with its own button is not told anything
        let mut f = Fake::new(Way::In, true, SOON);
        let n = f.end();
        assert_eq!((f.log.len(), f.trip.at()), (0, 1.0));
        assert!((28..=31).contains(&n), "{n}");
        // on the way back it comes when its picture is there; that stays a moment, then fades
        let mut f = Fake::new(Way::Out, false, SOON);
        while f.log.is_empty() {
            assert!(f.step() && f.away);
        }
        assert_eq!((f.trip.at(), f.last.paint), (0.0, Some((0.0, true))));
        assert!(f.step());
        assert_eq!(f.last.paint, Some((0.0, false)), "it throws a shadow itself");
        let mut seen = Vec::new();
        while f.step() {
            seen.extend(f.last.seen);
        }
        assert!(seen.len() >= 4 && seen.windows(2).all(|p| p[1] < p[0]) && seen[0] > 0.7, "{seen:?}");
        assert_eq!(f.log, [Way::Out]);
    }

    #[test]
    fn a_second_click_is_no_second_order() {
        for way in [Way::In, Way::Out] {
            let mut f = Fake::new(way, false, SOON);
            for _ in 0..200 {
                f.turn(way);
                if !f.step() {
                    break;
                }
            }
            assert!(f.last.over && f.log.len() == 1, "{way:?} {:?}", f.log);
        }
    }

    /// The Dock asks for the other way when a window on its way is clicked. The second click of a
    /// double click must not send back what the first one brought, nor the other way round.
    #[test]
    fn a_double_click_is_one_click() {
        let other = |way| if way == Way::In { Way::Out } else { Way::In };
        for way in [Way::In, Way::Out] {
            for ms in [1, 80, 150, 249] {
                let mut f = Fake::new(way, false, SOON);
                f.steps(ms / 17);
                assert_eq!(f.trip.turn(other(way), TWICE, f.trip.told + Duration::from_millis(ms as u64)), None);
                f.end();
                assert_eq!((f.trip.way, f.log.clone()), (way, vec![way]), "{way:?}, {ms} ms later");
            }
            // turned around with a double click: once, not twice
            let mut f = Fake::new(way, false, SOON);
            f.steps(LATER);
            f.turn(other(way));
            assert_eq!(f.trip.way, other(way));
            f.steps(8);
            f.turn(way);
            assert_eq!(f.trip.way, other(way), "the second click of it");
            f.steps(LATER - 8);
            f.turn(way);
            assert_eq!(f.trip.way, way, "and one more, later");
        }
    }

    /// The effect ends in the middle of it: who has to be told to come back.
    #[test]
    fn no_window_is_left_behind() {
        // it was told to go, is wanted back, and has not even gone yet
        let mut f = Fake::new(Way::In, false, None);
        assert!(!f.trip.owes() && !f.trip.gone());
        f.steps(LATER);
        f.turn(Way::Out);
        assert!(f.trip.owes() && !f.trip.gone() && !f.away);
        // the same when that takes too long: it is called back, which it does after it has gone
        f.end();
        assert_eq!((f.last.over, f.log.clone()), (true, vec![Way::In, Way::Out]));
        // on its way out it is minimised; once it was told, there is nothing left to do
        let mut f = Fake::new(Way::Out, false, SOON);
        while f.log.is_empty() {
            assert!(f.trip.owes() && f.trip.gone());
            f.step();
        }
        assert!(!f.trip.owes());
        // one that goes stays away
        let mut f = Fake::new(Way::In, false, SOON);
        f.steps(20);
        assert!(!f.trip.owes());
    }

    #[test]
    fn a_click_on_the_way_turns_it_around() {
        // back out of the icon: it was away already
        let mut f = Fake::new(Way::In, false, SOON);
        f.steps(LATER);
        f.turn(Way::Out);
        f.end();
        assert_eq!((f.log.clone(), f.away), (vec![Way::In, Way::Out], false));
        // and back in, before it had come: it is not told anything
        let mut f = Fake::new(Way::Out, false, SOON);
        f.steps(LATER);
        f.turn(Way::In);
        f.end();
        assert_eq!((f.log.len(), f.away), (0, true));
        // it has just been told to come, or is back already: it has to go again
        for obeys in [Some(Duration::from_millis(100)), SOON] {
            let mut f = Fake::new(Way::Out, false, obeys);
            while f.log.is_empty() {
                f.step();
            }
            f.steps(3);
            f.turn(Way::In);
            f.end();
            assert_eq!((f.log.clone(), f.away), (vec![Way::Out, Way::In], true), "{obeys:?}");
        }
        // many clicks
        let mut f = Fake::new(Way::In, false, SOON);
        for i in 0..12 {
            f.steps(LATER);
            f.turn(if i % 2 == 0 { Way::Out } else { Way::In });
        }
        f.end();
        assert!(f.away);
    }

    /// A swipe on the touchpad: the window is there before it could fly.
    #[test]
    fn one_that_is_back_already() {
        let come = || {
            let mut f = Fake::new(Way::Out, false, SOON);
            f.trip = Trip::come(FRAME, f.t);
            f.away = false;
            f
        };
        let mut f = come();
        f.steps(LATER);
        assert!(f.trip.veiled() && f.trip.at() < 1.0 && !f.trip.owes());
        f.end();
        assert!(f.log.is_empty() && !f.away && !f.trip.veiled());
        // it is clicked on the way: now it has to go, and is not to be seen until it has
        let mut f = come();
        f.steps(LATER);
        let at = f.trip.at();
        f.turn(Way::In);
        assert!(f.trip.veiled() && f.trip.at() == at);
        f.end();
        assert_eq!((f.log.clone(), f.away, f.trip.veiled(), f.trip.at()), (vec![Way::In], true, false, 1.0));
        // someone else puts it away again: the same picture turns around, and it is told nothing
        for heard in [true, false] {
            let mut f = come();
            f.steps(LATER);
            f.away = true;
            if heard {
                f.trip.went();
            }
            f.end();
            assert_eq!((f.log.len(), f.trip.veiled(), f.trip.way, f.trip.at()), (0, false, Way::In, 1.0));
        }
    }

    #[test]
    fn windows_do_what_they_like() {
        // one that hangs stays, and its picture goes
        let mut f = Fake::new(Way::In, false, None);
        assert!(FRAME * f.end() as u32 <= PATIENCE + FRAME * 2 && f.at.len() == 1);
        let mut f = Fake::new(Way::Out, false, None);
        f.end();
        assert_eq!(f.log, [Way::Out]);
        // someone else brings it back meanwhile: it flies on to its place, or back there, and is not
        // to be seen until then
        for way in [Way::In, Way::Out] {
            let mut f = Fake::new(way, way == Way::In, SOON);
            f.steps(9);
            assert!(!f.trip.veiled());
            f.away = false;
            f.steps(1);
            assert!(f.trip.veiled() && f.trip.way == Way::Out && !f.trip.owes());
            while f.last.paint != Some((0.0, false)) {
                assert!(f.trip.veiled() && f.step());
            }
            assert!(!f.trip.veiled(), "its picture is before it");
            f.end();
            assert!(f.log.is_empty() && !f.away, "nobody tells it anything");
        }
        // put away with its own button while its picture still fades: off it goes again
        let mut f = Fake::new(Way::Out, false, SOON);
        while f.log.is_empty() {
            f.step();
        }
        f.steps(4);
        f.away = true;
        f.trip.went();
        let from = f.at.len();
        f.end();
        assert!(f.at[from] < 0.05 && f.trip.at() == 1.0 && f.log == [Way::Out]);
        // that we have put it away ourselves is no news
        let mut f = Fake::new(Way::In, false, SOON);
        f.steps(5);
        let at = f.trip.at();
        f.trip.went();
        f.steps(1);
        assert!(f.trip.at() > at);
    }

    /// How long one picture takes; meant for an optimised build.
    #[test]
    #[ignore]
    fn genie_speed() {
        for (name, from) in [("the whole screen", Rect::new(0.0, 0.0, 1920.0, 1200.0)), ("1400 x 900", WINDOW)] {
            for (edge, to) in EDGES {
                let pic = picture(from.w as u32, from.h as u32);
                let pic = if edge.stands() { turned(pic.as_ref(), edge).unwrap() } else { pic };
                let mut pm = Pixmap::new(1920, 1200).unwrap();
                let took: Vec<f64> = (0..=20).map(|i| {
                    let best = (0..5).map(|_| {
                        let t = Instant::now();
                        frame(pic.as_ref(), from, to, edge, i as f32 / 20.0, 1.5, &mut pm.as_mut(), (0, 0));
                        t.elapsed().as_secs_f64() * 1000.0
                    });
                    best.fold(f64::MAX, f64::min)
                }).collect();
                println!("{name} {edge:?}: at most {:.2} ms, {:.2} on average", took.iter().fold(0.0, |a: f64, b| a.max(*b)), took.iter().sum::<f64>() / 21.0);
            }
        }
    }
}
