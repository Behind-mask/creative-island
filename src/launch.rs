//! A program that is started grows out of its icon as a card, and becomes its window.
//!
//! Windows does not say where a new window will be, nor when, nor whether there will be one at all. So the card
//! goes to where the program's window was the last time, or waits in its icon until there is one. Whatever
//! happens then, or does not, has a limit: nothing stays on the screen.
//!
//! This only knows what it is told, and says what is to be done.

use std::time::{Duration, Instant};

use crate::card::LASTS;
use crate::genie::{Face, Way, HANDS, LEAVES};
use crate::shell::Area;

/// A card with no window waits so long; and so long when the program has made one it does not show yet.
const ALONE: Duration = Duration::from_millis(1500);
const ALIVE: Duration = Duration::from_secs(3);
/// So long after the click its window is still expected.
const LONGEST: Duration = Duration::from_secs(10);
/// A window has so long to paint itself. Then it is shown as it is.
pub const PAINTS: Duration = Duration::from_millis(800);
/// So long the plain card takes to look like the window; and Windows to open one, when that can't be turned off.
pub const SWAPS: Duration = Duration::from_millis(160);
const OPENS: Duration = Duration::from_millis(280);
/// A card stays so much longer once it is there: until the screen has shown that.
const RESTS: Duration = Duration::from_millis(35);
/// The window waits no longer than this, whatever it does.
const MEETS: Duration = Duration::from_secs(2);
/// Some hide themselves for a moment while they open.
const HIDES: Duration = Duration::from_millis(300);
/// So long the card fades.
pub const FADES: Duration = Duration::from_millis(100);

/// The numbers of launches are none that a window has.
const FIRST: u64 = 1 << 63;

/// Which of the flights the Dock is told of are launches.
pub fn is_launch(id: u64) -> bool {
    id >= FIRST
}

/// The number of the next launch.
pub fn number() -> u64 {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(FIRST);
    NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed) | FIRST
}

/// A program that someone starts from the Dock.
#[derive(Clone, Debug, PartialEq)]
pub struct Launch {
    pub id: u64,
    /// As `shell::Program::key`.
    pub key: String,
    /// Where its icon is seen now, and where it is at rest.
    pub icon: Area,
    pub rests: Area,
    pub face: Option<Face>,
    /// Where its window was the last time.
    pub place: Option<Area>,
    /// The other programs in the Dock: their windows are none of this one.
    pub others: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Stage {
    /// There is no card: the icon hops.
    Hops,
    /// The card is out, or on its way, and there is no window yet.
    Out,
    /// It goes back into its icon.
    Back,
    /// The window is there, and the card before it.
    Meets(Meeting),
    Over,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Meeting {
    /// When the window was shown, and when the card was last sent to it.
    shown: Instant,
    sent: Instant,
    /// The card covered all of it then: nothing else has to.
    covers: bool,
    /// Windows does not animate it.
    calm: bool,
    /// The card has its picture since then.
    picture: Option<Instant>,
    /// It has been out of sight since then.
    hidden: Option<Instant>,
}

/// What is to be done with the card.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Now {
    /// Send it back into its icon.
    Back,
    /// It is there: put it away.
    Away,
    /// Let it fade.
    Fade,
}

/// How a launch stands.
#[derive(Clone, Copy, Debug)]
pub struct Start {
    begun: Instant,
    stage: Stage,
    since: Instant,
    /// When the card left its icon the last time.
    left: Instant,
    /// The program has shown a sign of life.
    alive: bool,
    /// Its window needs no card any more: someone called that back.
    plain: bool,
}

impl Start {
    /// `card`: it is known where to, so a card sets out.
    pub fn new(card: bool, now: Instant) -> Start {
        Start { begun: now, stage: if card { Stage::Out } else { Stage::Hops }, since: now, left: now, alive: false, plain: false }
    }

    /// The program has made something, although there is nothing to see yet.
    pub fn lives(&mut self) {
        self.alive = true;
    }

    pub fn is_over(&self) -> bool {
        self.stage == Stage::Over
    }

    fn has_card(&self) -> bool {
        !matches!(self.stage, Stage::Hops | Stage::Over)
    }

    /// Its window is there. `covers`: behind the card, all of it. False: it is just shown.
    pub fn meets(&mut self, covers: bool, calm: bool, now: Instant) -> bool {
        if self.plain || matches!(self.stage, Stage::Meets(_) | Stage::Over) {
            return false;
        }
        if self.stage != Stage::Out {
            self.left = now;
        }
        self.stage = Stage::Meets(Meeting { shown: now, sent: now, covers, calm, picture: None, hidden: None });
        self.since = now;
        true
    }

    /// The window is somewhere else now, and so the card was sent there.
    pub fn sent(&mut self, covers: bool, now: Instant) {
        if let Stage::Meets(m) = &mut self.stage {
            (m.sent, m.covers) = (now, covers);
        }
    }

    /// The window is there, and the card has no picture of it yet.
    pub fn wants_picture(&self) -> bool {
        matches!(self.stage, Stage::Meets(m) if m.picture.is_none())
    }

    /// The card has the picture of the window.
    pub fn pictured(&mut self, now: Instant) {
        if let Stage::Meets(m) = &mut self.stage {
            m.picture.get_or_insert(now);
        }
    }

    /// Nobody is to see the window itself now.
    pub fn is_veiled(&self, now: Instant) -> bool {
        matches!(self.stage, Stage::Meets(m) if !m.covers && now < m.sent + LASTS)
    }

    /// Someone does something else: it is over.
    pub fn gives_way(&mut self) -> Option<Now> {
        let card = self.has_card();
        self.stage = Stage::Over;
        card.then_some(Now::Fade)
    }

    /// The program shows something else first, or asks something: that is to be seen. Its window may come later.
    pub fn steps_aside(&mut self, now: Instant) -> Option<Now> {
        if !matches!(self.stage, Stage::Out | Stage::Back) {
            return None;
        }
        (self.stage, self.since) = (Stage::Hops, now);
        Some(Now::Fade)
    }

    /// Nothing is there to fly to: the program is, but its window is put away.
    pub fn goes_home(&mut self, now: Instant) -> Option<Now> {
        self.plain = true;
        if self.stage != Stage::Out {
            return None;
        }
        (self.stage, self.since) = (Stage::Back, now);
        Some(Now::Back)
    }

    /// Someone clicks its icon again. Not so soon (`twice`): that is a double click.
    pub fn recall(&mut self, twice: Duration, now: Instant) -> Option<Now> {
        if now < self.begun + twice { None } else { self.goes_home(now) }
    }

    /// Time goes by. `hidden`: the window is not to be seen just now, or is gone.
    pub fn step(&mut self, hidden: bool, now: Instant) -> Option<Now> {
        match &mut self.stage {
            Stage::Hops if self.plain || now >= self.begun + LONGEST => {
                self.stage = Stage::Over;
                None
            }
            Stage::Out if now >= self.begun + if self.alive { ALIVE } else { ALONE } => {
                (self.stage, self.since) = (Stage::Back, now);
                Some(Now::Back)
            }
            // (the Dock's icon takes its place, and only then it goes)
            Stage::Back if now >= self.since + LASTS + Duration::from_secs_f32(HANDS) => {
                (self.stage, self.since) = (Stage::Hops, now);
                Some(Now::Away)
            }
            Stage::Meets(m) => {
                m.hidden = if hidden { m.hidden.or(Some(now)) } else { None };
                let gone = m.hidden.is_some_and(|t| now >= t + HIDES);
                let there = now >= m.sent + LASTS + RESTS && (m.calm || now >= m.shown + OPENS);
                let painted = m.picture.map_or(now >= m.shown + PAINTS, |t| now >= t + SWAPS);
                if gone || now >= m.shown + MEETS || there && painted && !hidden {
                    self.stage = Stage::Over;
                    return Some(Now::Fade);
                }
                None
            }
            _ => None,
        }
    }

    /// Which way the card goes, as the Dock is told, and whether it has the icon. None: there is no card.
    pub fn flies(&self, now: Instant) -> Option<(Way, bool)> {
        match self.stage {
            Stage::Hops | Stage::Over => None,
            Stage::Back => Some((Way::In, now < self.since + LASTS)),
            Stage::Out | Stage::Meets(_) => Some((Way::Out, now < self.left + Duration::from_secs_f32(LEAVES))),
        }
    }

    /// So long until it is to be looked at again: often while there is a card.
    pub fn due(&self) -> Duration {
        Duration::from_millis(if self.has_card() { 15 } else { 50 })
    }
}

// ---- which windows ----

/// What Windows says about a window.
#[derive(Clone, Copy, Debug, Default)]
pub struct Traits {
    pub style: u32,
    pub ex: u32,
    /// It belongs to another window.
    pub owned: bool,
    pub maximised: bool,
    pub area: Area,
    pub screen: Area,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    /// The window one starts a program for.
    Main,
    /// Something else to be seen: a start picture, a question, a full-screen game.
    Other,
    /// Nothing anybody would miss.
    Nothing,
}

const CAPTION: u32 = 0x00C0_0000;
const SIZES: u32 = 0x0004_0000;
const BUTTONS: u32 = 0x0003_0000;
const TOOL: u32 = 0x80;
const APP: u32 = 0x4_0000;
const NEVER: u32 = 0x0800_0000;
/// Smaller ones are tips and the like, or windows that programs have for themselves.
const SMALL: (i32, i32) = (120, 60);

/// Whether it is made like the window of a program: it can be sized, or has a button to put it away.
pub fn is_framed(style: u32, ex: u32, owned: bool) -> bool {
    style & (SIZES | BUTTONS) != 0 && (ex & APP != 0 || !owned && ex & (TOOL | NEVER) == 0)
}

pub fn kind(t: &Traits) -> Kind {
    let (a, s) = (t.area, t.screen);
    if a.w < SMALL.0 || a.h < SMALL.1 {
        return Kind::Nothing;
    }
    let fills = a.x <= s.x && a.y <= s.y && a.x + a.w >= s.x + s.w && a.y + a.h >= s.y + s.h;
    if is_framed(t.style, t.ex, t.owned) && !(fills && !t.maximised && t.style & CAPTION != CAPTION) { Kind::Main } else { Kind::Other }
}

/// Whether all of `inner` is behind `outer`, or as good as.
pub fn covers(outer: (f64, f64, f64, f64), inner: Area) -> bool {
    const NEAR: f64 = 2.0;
    let (x, y, w, h) = outer;
    let (l, t) = (inner.x as f64, inner.y as f64);
    x <= l + NEAR && y <= t + NEAR && x + w >= l + inner.w as f64 - NEAR && y + h >= t + inner.h as f64 - NEAR
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    /// Steps every 10 ms until something is to be done, or for so long. Returns what, and when.
    fn run(s: &mut Start, from: Instant, at: &mut u64, until: u64, hidden: bool) -> Option<(Now, u64)> {
        while *at < until {
            *at += 10;
            if let Some(n) = s.step(hidden, from + ms(*at)) {
                return Some((n, *at));
            }
        }
        None
    }

    #[test]
    fn a_window_where_it_was() {
        let (t, mut at) = (Instant::now(), 0);
        let mut s = Start::new(true, t);
        assert_eq!(s.flies(t), Some((Way::Out, true)), "the card has the icon");
        assert_eq!(run(&mut s, t, &mut at, 700, false), None);
        assert_eq!(s.flies(t + ms(700)), Some((Way::Out, false)));
        // it is behind the card at once, and painted soon after
        assert!(s.meets(true, true, t + ms(700)) && !s.is_veiled(t + ms(701)));
        assert_eq!(run(&mut s, t, &mut at, 760, false), None);
        s.pictured(t + ms(760));
        let (n, when) = run(&mut s, t, &mut at, 9000, false).unwrap();
        assert_eq!(n, Now::Fade);
        assert!((920..1170).contains(&when), "{when}");
        assert!(s.is_over() && s.flies(t + ms(when)).is_none());
    }

    #[test]
    fn a_window_that_comes_before_the_card_or_elsewhere() {
        let t = Instant::now();
        let mut s = Start::new(true, t);
        assert!(s.meets(false, true, t + ms(120)));
        assert!(s.is_veiled(t + ms(121)) && s.is_veiled(t + ms(500)) && !s.is_veiled(t + ms(120) + LASTS));
        // it goes on to another place
        s.sent(false, t + ms(600));
        assert!(s.is_veiled(t + ms(601)));
        s.pictured(t + ms(200));
        let mut at = 600;
        let (n, when) = run(&mut s, t, &mut at, 9000, false).unwrap();
        assert!(n == Now::Fade && when >= 1050 && when < 1080, "{when}");
    }

    #[test]
    fn a_slow_program() {
        let (t, mut at) = (Instant::now(), 0);
        let mut s = Start::new(true, t);
        assert_eq!(run(&mut s, t, &mut at, 9000, false), Some((Now::Back, 1500)));
        assert_eq!(s.flies(t + ms(1510)), Some((Way::In, true)));
        let (n, when) = run(&mut s, t, &mut at, 9000, false).unwrap();
        assert!(n == Now::Away && when <= 2000, "{when}");
        assert_eq!((s.flies(t + ms(when)), s.is_over()), (None, false), "the icon hops, and the window may still come");
        assert!(s.meets(false, true, t + ms(4000)));
        assert_eq!(s.flies(t + ms(4000)), Some((Way::Out, true)));
        // one that has made a window already has more time
        let (mut s, mut at) = (Start::new(true, t), 0);
        s.lives();
        assert_eq!(run(&mut s, t, &mut at, 9000, false), Some((Now::Back, 3000)));
        // the window comes while the card goes back: it turns around
        assert!(s.meets(false, true, t + ms(3100)));
        assert_eq!(s.flies(t + ms(3100)), Some((Way::Out, true)));
    }

    #[test]
    fn one_that_paints_nothing_is_shown_all_the_same() {
        let (t, mut at) = (Instant::now(), 0);
        let mut s = Start::new(false, t);
        assert!(s.meets(false, true, t));
        assert_eq!(run(&mut s, t, &mut at, 9000, false), Some((Now::Fade, 800)));
        // Windows' own animation has to be over when the card goes
        let (mut s, mut at) = (Start::new(true, t), 500);
        s.meets(true, false, t + ms(500));
        s.pictured(t + ms(500));
        s.sent(true, t);
        assert_eq!(run(&mut s, t, &mut at, 9000, false), Some((Now::Fade, 780)));
    }

    #[test]
    fn a_window_that_hides() {
        let t = Instant::now();
        let mut s = Start::new(false, t);
        s.meets(false, true, t);
        s.pictured(t);
        // for a moment: it is waited for
        let mut at = 300;
        assert_eq!(run(&mut s, t, &mut at, 550, true), None);
        assert_eq!(run(&mut s, t, &mut at, 9000, false), Some((Now::Fade, 560)));
        // for good; and it is not met a second time
        let (mut s, mut at) = (Start::new(false, t), 0);
        s.meets(false, true, t);
        assert_eq!(run(&mut s, t, &mut at, 9000, true), Some((Now::Fade, 310)));
        assert!(s.is_over() && !s.meets(false, true, t + ms(400)));
    }

    #[test]
    fn someone_does_something_else_or_clicks_again() {
        let t = Instant::now();
        let mut s = Start::new(true, t);
        assert_eq!(s.gives_way(), Some(Now::Fade));
        assert!(!s.meets(true, true, t) && s.gives_way().is_none(), "its window is just shown");
        assert_eq!(Start::new(false, t).gives_way(), None, "there is no card to fade");
        let mut s = Start::new(true, t);
        assert_eq!(s.recall(ms(250), t + ms(150)), None, "a double click");
        assert_eq!(s.recall(ms(250), t + ms(700)), Some(Now::Back));
        assert_eq!(s.recall(ms(250), t + ms(900)), None);
        assert!(!s.meets(false, true, t + ms(1000)), "nobody wants the card any more");
        let mut at = 700;
        assert_eq!(run(&mut s, t, &mut at, 9000, false).unwrap().0, Now::Away);
        assert_eq!(run(&mut s, t, &mut at, 9000, false), None);
        assert!(s.is_over());
    }

    #[test]
    fn a_start_picture_comes_first() {
        let t = Instant::now();
        let mut s = Start::new(true, t);
        assert_eq!(s.steps_aside(t + ms(200)), Some(Now::Fade));
        assert_eq!((s.steps_aside(t + ms(210)), s.flies(t + ms(210)), s.is_over()), (None, None, false));
        assert!(s.meets(false, true, t + ms(2500)));
        assert_eq!(s.steps_aside(t + ms(2600)), None, "the window counts");
    }

    /// Whatever happens in whatever order: soon after the last limit nothing is left, and each card is put away.
    #[test]
    fn nothing_stays() {
        let t = Instant::now();
        let mut seed = 7u64;
        let mut dice = |n: u64| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 33) % n
        };
        for round in 0..4000 {
            let mut card = dice(2) == 0;
            let mut s = Start::new(card, t);
            let mut told = |s: &Start, n: Option<Now>, at: u64| {
                match n {
                    Some(Now::Fade | Now::Away) => { assert!(card, "{round}, {at}"); card = false; }
                    Some(Now::Back) => assert!(card),
                    None => card |= matches!(s.stage, Stage::Meets(_)),
                }
                assert_eq!(card, s.has_card(), "{round}, {at}");
            };
            for at in (0..13_000).step_by(15) {
                let now = t + ms(at);
                let n = match dice(600) {
                    0 => { s.meets(dice(2) == 0, dice(2) == 0, now); None }
                    1 => s.steps_aside(now),
                    2 => s.recall(ms(250), now),
                    3 => s.goes_home(now),
                    4 => { s.pictured(now); None }
                    5 => { s.sent(dice(2) == 0, now); None }
                    6 if dice(5) == 0 => s.gives_way(),
                    _ => None,
                };
                told(&s, n, at);
                let n = s.step(dice(3) == 0, now);
                told(&s, n, at);
            }
            assert!(s.is_over() && s.flies(t + ms(13_000)).is_none() && !s.is_veiled(t + ms(13_000)), "{round}: {s:?}");
        }
    }

    #[test]
    fn which_window_is_the_one() {
        let screen = Area { x: 0, y: 0, w: 1920, h: 1200 };
        let area = Area { x: 100, y: 100, w: 900, h: 600 };
        let of = |style, ex| kind(&Traits { style, ex, owned: false, maximised: false, area, screen });
        const POPUP: u32 = 0x8000_0000;
        assert_eq!(of(0x00CF_0000, 0), Kind::Main, "an ordinary one");
        assert_eq!(of(POPUP | SIZES, 0), Kind::Main, "one that draws its own title");
        assert_eq!(of(CAPTION | 0x000A_0000, 0), Kind::Main, "it can't be sized, but put away");
        assert_eq!(of(POPUP, TOOL | 8), Kind::Other, "a start picture");
        assert_eq!(of(POPUP | CAPTION | 0x0008_0000, 0), Kind::Other, "a question");
        assert_eq!(of(0x00CF_0000, TOOL), Kind::Other);
        assert_eq!(kind(&Traits { style: 0x00CF_0000, owned: true, area, screen, ..Default::default() }), Kind::Other);
        assert_eq!(kind(&Traits { style: 0x00CF_0000, area: Area { w: 60, ..area }, screen, ..Default::default() }), Kind::Nothing);
        let full = |style, maximised| kind(&Traits { style, maximised, area: screen, screen, ..Default::default() });
        assert_eq!([full(POPUP | BUTTONS, false), full(0x00CF_0000, false), full(POPUP | SIZES, true)], [Kind::Other, Kind::Main, Kind::Main], "a game, and two that are large");
    }

    #[test]
    fn what_is_behind_the_card() {
        let a = Area { x: 10, y: 10, w: 100, h: 50 };
        assert!(covers((10.0, 10.0, 100.0, 50.0), a) && covers((11.5, 9.0, 98.0, 60.0), a));
        assert!(!covers((20.0, 10.0, 100.0, 50.0), a) && !covers((10.0, 10.0, 100.0, 40.0), a));
    }

    #[test]
    fn launches_are_no_windows() {
        let (a, b) = (number(), number());
        assert!(a != b && is_launch(a) && is_launch(b) && !is_launch(0xFFFF_FFFF));
    }
}
