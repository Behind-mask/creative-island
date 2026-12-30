use accesskit::Role;

use super::*;
use crate::focus::Tab;
use crate::pages::home::SIZE as HOME;
use crate::pages::PAGE;

/// The island as the app runs it, on a clock of its own.
pub(super) struct Run {
    pub(super) i: Island,
    pub(super) t: Instant,
    pub(super) text: TextEngine,
    /// What a screen reader has been told last.
    pub(super) told: Vec<String>,
}

impl Run {
    pub(super) fn new(i: Island) -> Run {
        let t = i.last;
        let mut r = Run { i, t, text: TextEngine::new(), told: Vec::new() };
        r.i.epoch = Some((t, 1_790_000_010.0));
        r.ms(500);
        r
    }

    pub(super) fn step(&mut self) -> Step {
        let mut s = self.i.step(self.t);
        for b in s.bells.drain(..) {
            self.i.ring(b, &mut self.text); // as the app does
        }
        self.i.win = self.i.window_size(); // the window follows
        s
    }

    /// Something plays from now on, by the clock of the test: the real one is far ahead of it on a slow computer.
    pub(super) fn play(&mut self) {
        self.i.set_media(Some(MediaInfo { position_at: self.t, ..media(true) }));
    }

    /// Time goes by; one frame each 16 ms. Returns the last step.
    pub(super) fn ms(&mut self, ms: u64) -> Step {
        for _ in 0..ms / 16 {
            self.t += Duration::from_millis(16);
            self.step();
        }
        self.draw();
        self.step()
    }

    /// The same, and each frame is drawn: some things only move then.
    pub(super) fn frames(&mut self, ms: u64) {
        for _ in 0..ms / 16 {
            self.ms(16);
        }
    }

    pub(super) fn draw(&mut self) -> Pixmap {
        // (letters are not quite as wide at each size: NOTCH_SCALE=0.8 cargo test every_language_fits)
        static SCALE: std::sync::OnceLock<f32> = std::sync::OnceLock::new();
        let s = *SCALE.get_or_init(|| std::env::var("NOTCH_SCALE").ok().and_then(|s| s.parse().ok()).unwrap_or(1.0));
        let mut pm = Pixmap::new((self.i.win.0 * s) as u32, (self.i.win.1 * s) as u32).unwrap();
        // (whatever a test shows, a screen reader is to make sense of it, too)
        self.i.listened = true;
        self.i.draw(&mut Painter::new(pm.as_mut(), s, &mut self.text), true);
        if let Some(t) = self.i.tree(s) {
            self.told = access::read(&t);
            for (_, n) in &t.nodes {
                let named = n.label().or(n.value()).is_some_and(|l| !l.trim().is_empty());
                assert!(named || matches!(n.role(), Role::TabList | Role::RadioGroup | Role::TextRun), "{:?} without a name: {:?}", n.role(), self.told);
            }
        }
        pm
    }

    pub(super) fn point(&mut self, dx: f32, y: f32) {
        self.i.set_pointer(Some((self.i.win.0 / 2.0 + dx, y)), self.t);
    }

    /// Rest the pointer on the pill until it is open.
    pub(super) fn open(&mut self) {
        self.point(0.0, 12.0);
        self.ms(1000);
        self.point(0.0, 12.0);
        assert_eq!(self.i.mode, Some(Mode::Open));
    }

    pub(super) fn type_in(&mut self, s: &str) {
        for c in s.split_inclusive(|_| true) {
            self.i.key(&Key::Character(c.into()), Some(c), ModifiersState::empty(), &mut NoClip, &mut self.text);
        }
    }

    pub(super) fn press(&mut self, label: &str) -> Option<Outcome> {
        self.press_nth(label, 0)
    }

    pub(super) fn press_nth(&mut self, label: &str, n: usize) -> Option<Outcome> {
        let r = self.i.hits.iter().filter(|h| h.label == label).nth(n).unwrap_or_else(|| panic!("no {label}")).rect;
        let (x, y) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
        assert!(self.i.press(x, y, false, &mut self.text).is_none());
        assert!(!self.i.release(true).0);
        self.i.click(x, y, false)
    }
}

/// Hold the slider `label` at `v` (0 to 1) and let go.
fn drag(r: &mut Run, label: &str, v: f32) -> Option<Outcome> {
    let h = r.i.hits.iter().find(|h| h.label == label).unwrap_or_else(|| panic!("no {label}")).rect;
    assert!(r.i.press(h.x + h.w * v, h.y + h.h / 2.0, false, &mut r.text).is_none());
    let (held, what) = r.i.release(true);
    assert!(held);
    what
}

/// Two cities, and the weather in the first.
pub(super) fn cities(r: &mut Run) {
    let (now, t) = (r.t, r.i.cx.time);
    let place = |name: &str, lat: f64| crate::place::Place {
        name: name.into(), district: "Kabupaten Gianyar".into(), region: "Bali".into(), country: "Indonesia".into(), code: "ID".into(),
        lat, lon: 115.26, zone: "Asia/Makassar".into(), id: 7,
    };
    let home = place("Ubud", -8.51);
    r.i.cx.places.set_home(now, home.clone());
    r.i.cx.places.star(now, &place("Denpasar Selatan", -8.65));
    r.i.cx.weather.answer(now, t, &home, Ok(crate::weather::tests::sample(home.day(t))));
    crate::prayer::tests::answered(&mut r.i.cx.prayer, now, &home, t, 3);
}

/// The meetings are in the calendar, as an all-day event from the day before on.
pub(super) fn events(r: &mut Run, t: f64) {
    let e = |what: &Meeting, all_day| crate::model::Event { what: what.clone(), all_day };
    let whole = Meeting { title: "Book fair".into(), start: t - 100_000.0, end: t + 50_000.0, link: String::new() };
    r.i.cx.calendar.events = r.i.cx.meetings.iter().map(|m| e(m, false)).chain([e(&whole, true)]).collect();
}

pub(super) fn media(playing: bool) -> MediaInfo {
    MediaInfo {
        title: "Sunset".into(), artist: "Band".into(), app: "x".into(), playing, length: 220.0, position: 70.0,
        position_at: Instant::now(), can_next: true, can_prev: false, can_seek: true, art: None, cover: None,
    }
}

#[test]
fn opens_flush_and_closes_again() {
    let mut r = Run::new(Island::new());
    assert_eq!(r.i.window_size(), (480.0, 63.0), "a small window while closed");
    r.open();
    let (x, y, w, h, _) = r.i.pill_rect();
    assert_eq!((w, h, y), (HOME.0, HOME.1, 0.0));
    assert_eq!(x + w / 2.0, r.i.win.0 / 2.0);
    let pm = r.draw();
    assert_eq!(pm.pixel(x as u32 + 1, 0).unwrap().alpha(), 255, "square corner at the top");
    assert!(pm.pixel(x as u32 + 1, h as u32 - 1).unwrap().alpha() < 60, "round below");
    r.i.set_pointer(None, r.t);
    r.ms(300);
    assert!(r.i.expanded, "not at once");
    r.ms(1500);
    assert_eq!((r.i.mode, r.i.window_size()), (Some(Mode::Idle), (480.0, 63.0)));
}

#[test]
fn nothing_sticks_out_while_it_grows_and_shrinks() {
    let mut r = Run::new(Island::new());
    r.i.set_media(Some(media(true)));
    r.i.click(240.0, 12.0, false);
    let mut seen = 0;
    for n in 0..80 {
        if n == 40 {
            r.i.expanded = false;
        }
        r.t += Duration::from_millis(16);
        r.step();
        let (x, y, w, h, _) = r.i.pill_rect();
        let pm = r.draw();
        seen += (r.i.hits.len() > 3 && w < PAGE.0 - 1.0) as u32;
        let width = pm.width() as usize;
        for (i, p) in pm.pixels().iter().enumerate() {
            let (px, py) = ((i % width) as f32, (i / width) as f32);
            // beside it there is only its black shadow
            if px + 1.0 < x || px > x + w || py > y + h {
                assert!(p.red() < 3, "frame {n}: something at {px}, {py} beside {x} {w} {h}");
            }
        }
    }
    assert!(seen > 0, "a page was on it while it moved");
}

#[test]
fn says_when_it_opens_and_closes() {
    let mut r = Run::new(Island::new());
    r.i.click(240.0, 12.0, false);
    assert!(r.step().opened);
    assert!(!r.step().opened);
    r.i.expanded = false;
    assert!(r.step().closed);
    assert!(!r.step().closed);
}

#[test]
fn waits_for_the_window() {
    let mut r = Run::new(Island::new());
    r.i.click(240.0, 12.0, false);
    for _ in 0..60 {
        r.t += Duration::from_millis(16);
        r.i.step(r.t); // the window stays small
        let (x, y, w, h, _) = r.i.pill_rect();
        assert!(x >= 0.0 && w <= 480.0 && y + h <= 66.0);
    }
    r.i.set_pointer(Some((240.0, 12.0)), r.t);
    r.i.expanded = true;
    r.i.leave_since = None;
    r.ms(800);
    assert_eq!(r.i.pill_rect().2, HOME.0);
}

/// The pointer on the right arrow of the wide Home page, which is then pressed.
fn next_from_home(r: &mut Run) -> (f32, f32) {
    r.open();
    assert_eq!(r.i.page, PageId::Home);
    let a = r.i.hits.iter().filter(|h| matches!(h.action(0.0, 0.0), Action::Turn(1))).last().expect("an arrow").rect;
    let at = (a.x + a.w / 2.0, a.y + a.h / 2.0);
    r.i.set_pointer(Some(at), r.t);
    r.i.click(at.0, at.1, false);
    rest(r, at, 2000);
    at
}

/// The pointer stays where it is, as the app tells again and again.
fn rest(r: &mut Run, at: (f32, f32), ms: u64) {
    for _ in 0..ms / 16 {
        r.i.set_pointer(Some(at), r.t);
        r.ms(16);
    }
}

#[test]
fn stays_open_when_the_next_page_is_smaller() {
    let mut r = Run::new(Island::new());
    let at = next_from_home(&mut r);
    let second = r.i.shown[1];
    assert_eq!((r.i.mode, r.i.page), (Some(Mode::Open), second));
    assert!(!r.i.hit_pill(at.0, at.1), "beside the smaller page");
    // the same arrow again, without moving
    assert!(r.i.takes(at.0, at.1));
    r.i.click(at.0, at.1, false);
    rest(&mut r, at, 2000);
    assert_eq!((r.i.mode, r.i.page), (Some(Mode::Open), r.i.shown[2]));
    // and the wheel
    r.i.wheel(1.0, r.t);
    rest(&mut r, at, 2000);
    assert_eq!((r.i.mode, r.i.page), (Some(Mode::Open), r.i.shown[3]));
    // on the way to the page: still open, but clicks there are for the window below
    let way = (at.0 - 60.0, at.1);
    assert!(!r.i.takes(way.0, way.1));
    rest(&mut r, way, 1000);
    assert_eq!(r.i.mode, Some(Mode::Open));
    // once on the page only the page counts
    r.point(0.0, 100.0);
    r.ms(500);
    rest(&mut r, at, 1000);
    assert_ne!(r.i.mode, Some(Mode::Open));
}

#[test]
fn closes_when_the_pointer_leaves_after_a_page_change() {
    let mut r = Run::new(Island::new());
    next_from_home(&mut r);
    r.i.set_pointer(None, r.t);
    r.ms(1000);
    assert_ne!(r.i.mode, Some(Mode::Open));
}

impl Run {
    /// A finger down at `from`, up at `to` after `ms`. The pointer stays away, as on Windows.
    fn finger(&mut self, from: (f32, f32), to: (f32, f32), ms: u64) -> Option<Outcome> {
        assert!(self.i.finger_down(7, from, &mut self.text).is_none());
        self.ms(ms);
        self.i.finger_moves(7, to, &mut self.text);
        self.i.finger_up(7, to)
    }
}

#[test]
fn a_finger_opens_turns_and_closes() {
    let mut r = Run::new(Island::new());
    r.ms(500);
    let pill = (r.i.win.0 / 2.0, 12.0);
    let (areas, beside) = r.i.click_areas();
    assert!(!beside && areas.iter().any(|a| a.contains(pill.0, pill.1)), "ready before anything is near");
    assert!(!areas.iter().any(|a| a.contains(pill.0 + 100.0, 12.0)), "beside it clicks go through");
    r.finger(pill, pill, 60);
    r.ms(2000);
    assert_eq!((r.i.mode, r.i.page), (Some(Mode::Open), PageId::Home), "a tap opens it, and it stays");
    // swipes
    let mid = (r.i.win.0 / 2.0, 100.0);
    r.finger(mid, (mid.0 - 120.0, 105.0), 100);
    r.ms(1000);
    assert_eq!((r.i.mode, r.i.page), (Some(Mode::Open), r.i.shown[1]));
    r.finger(mid, (mid.0 + 120.0, 95.0), 100);
    r.ms(1000);
    assert_eq!((r.i.mode, r.i.page), (Some(Mode::Open), PageId::Home));
    // a control, and an empty spot
    let work = r.i.hits.iter().find(|h| h.label == "Work").unwrap().rect;
    let at = (work.x + work.w / 2.0, work.y + work.h / 2.0);
    assert!(matches!(r.finger(at, at, 60), Some(Outcome::Work(true))));
    r.finger((mid.0, 30.0), (mid.0, 30.0), 60);
    r.ms(1000);
    assert_eq!(r.i.mode, Some(Mode::Open), "a tap beside a button does no harm");
    // a second finger, and one the system took back
    assert!(r.i.finger_down(1, at, &mut r.text).is_none());
    assert!(r.i.finger_down(2, mid, &mut r.text).is_none() && r.i.finger_up(2, mid).is_none());
    r.i.finger_off(1);
    assert!(r.i.finger_up(1, at).is_none());
    // up: closed
    r.finger(mid, (mid.0, 20.0), 100);
    r.ms(1000);
    assert_ne!(r.i.mode, Some(Mode::Open));
}

#[test]
fn a_finger_may_rest_on_the_pill() {
    let mut r = Run::new(Island::new());
    r.ms(500);
    let pill = (r.i.win.0 / 2.0, 12.0);
    assert!(r.i.finger_down(7, pill, &mut r.text).is_none());
    r.i.set_pointer(Some(pill), r.t); // on Linux the pointer comes along
    r.ms(800);
    assert_eq!(r.i.mode, Some(Mode::Open), "opened under the finger");
    let at = (r.i.win.0 / 2.0, 12.0);
    r.i.finger_up(7, at);
    rest(&mut r, at, 1500);
    assert_eq!(r.i.mode, Some(Mode::Open));
    r.i.set_pointer(None, r.t); // a tap elsewhere
    r.ms(1000);
    assert_ne!(r.i.mode, Some(Mode::Open));
}

#[test]
fn a_click_only_when_asked_so() {
    let mut r = Run::new(Island::new());
    r.i.open_on_hover = false;
    r.point(0.0, 12.0);
    r.ms(2000);
    assert_eq!(r.i.mode, Some(Mode::Idle));
    r.i.click(240.0, 12.0, false);
    r.ms(300);
    assert_eq!(r.i.mode, Some(Mode::Open));
}

#[test]
fn arrows_dots_and_wheel_change_the_page() {
    let mut r = Run::new(Island::new());
    r.i.shown = vec![PageId::Music, PageId::Focus, PageId::Calendar];
    r.i.page = PageId::Music;
    r.open();
    assert_eq!(r.i.page(), PageId::Music);
    r.press("Next page");
    r.ms(400);
    assert_eq!(r.i.page(), PageId::Focus);
    r.press("Previous page");
    r.ms(400);
    r.press("Previous page");
    r.ms(400);
    assert_eq!(r.i.page(), PageId::Calendar, "round at the end");
    r.press("Music");
    r.ms(400);
    assert_eq!(r.i.page(), PageId::Music);
    // one page per turn, however fast it spins
    r.i.wheel(1.0, r.t);
    r.i.wheel(1.0, r.t);
    r.i.wheel(3.0, r.t + Duration::from_millis(100));
    assert_eq!(r.i.page(), PageId::Focus);
    // small touchpad steps add up; a change of direction starts over
    r.ms(400);
    for d in [0.5, 0.4, -0.6, -0.5] {
        r.i.wheel(d, r.t);
    }
    assert_eq!(r.i.page(), PageId::Music);
}

#[test]
fn order_hiding_and_the_last_page() {
    let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
    let mut r = Run::new(Island::new());
    r.i.arrange_pages(&s(&["calendar", "music"]), &s(&["focus"]), "");
    r.open();
    assert_eq!((r.i.page(), &r.i.shown[..2]), (PageId::Calendar, &[PageId::Calendar, PageId::Music][..]));
    assert!(!r.i.shown.contains(&PageId::Focus));
    r.press("Next page");
    r.i.set_pointer(None, r.t);
    r.ms(1500);
    r.i.open_last_page = true;
    r.open();
    assert_eq!(r.i.page(), PageId::Music);

    let mut r = Run::new(Island::new());
    r.i.open_last_page = true;
    r.i.arrange_pages(&[], &[], "calendar"); // from the settings file
    r.open();
    assert_eq!(r.i.page(), PageId::Calendar);
    r.i.arrange_pages(&[], &s(&["calendar"]), "calendar"); // hidden while it is open
    assert_ne!(r.i.page(), PageId::Calendar);
}

#[test]
fn opens_on_the_page_that_fits() {
    let mut r = Run::new(Island::new());
    r.i.set_media(Some(media(true)));
    r.open();
    assert_eq!(r.i.page(), PageId::Music);
    r.i.set_pointer(None, r.t);
    r.ms(1500);
    r.i.cx.timer.start(r.t, 300.0);
    r.open();
    assert_eq!(r.i.page(), PageId::Focus);
}

#[test]
fn control_center_asks_before_cutting_the_connection() {
    use crate::control::Do;
    let mut r = Run::new(Island::new());
    assert!(!r.i.wants_control(), "nothing is looked at while it is closed");
    r.open();
    r.i.go(PageId::Control);
    r.ms(400);
    let labels = |r: &Run| r.i.hits.iter().map(|h| h.label.clone()).collect::<Vec<_>>();
    r.i.control(crate::control::State::default());
    r.ms(50);
    assert!(labels(&r).contains(&"Lock".into()) && !labels(&r).contains(&"Wi-Fi".into()), "what is not there is left out");
    r.i.control(crate::control::tests::state());
    r.ms(50);
    assert_eq!(r.press("Bluetooth"), Some(Outcome::Control(Do::Bluetooth(true))));
    assert_eq!(r.i.cx.control.state.radios.bluetooth, Some(true), "shown at once");
    for (what, d) in [("Wi-Fi", Do::Wifi(false)), ("Airplane mode", Do::Airplane(true))] {
        r.i.control(crate::control::tests::state());
        r.ms(50);
        assert_eq!(r.press(what), None);
        r.ms(50);
        assert_eq!(r.press("Keep on"), None);
        r.ms(50);
        assert!(!labels(&r).contains(&"Turn off".into()));
        r.press(what);
        r.ms(50);
        assert_eq!(r.press("Turn off"), Some(Outcome::Control(d)));
        assert_eq!(r.i.cx.control.state.radios.wifi, Some(false));
    }
    // a question is forgotten with the page
    r.i.control(crate::control::tests::state());
    r.ms(50);
    r.press("Wi-Fi");
    r.i.go(PageId::Music);
    r.ms(400);
    r.i.go(PageId::Control);
    r.ms(400);
    assert!(!labels(&r).contains(&"Turn off".into()));
}

/// The tile with this name on the page (its middle), and what it says.
fn hit(r: &Run, label: &str) -> Rect {
    r.i.hits.iter().find(|h| h.label == label).unwrap_or_else(|| panic!("no {label} in {:?}", labels(r))).rect
}

/// Take something at its middle and carry it by so much; `drop`: and let go.
fn carry(r: &mut Run, label: &str, by: (f32, f32), drop: bool) -> Option<Outcome> {
    let h = hit(r, label);
    let (x, y) = (h.x + h.w / 2.0, h.y + h.h / 2.0);
    r.i.set_pointer(Some((x, y)), r.t);
    assert!(r.i.press(x, y, false, &mut r.text).is_none());
    for i in 1..=8 {
        let at = (x + by.0 * i as f32 / 8.0, y + by.1 * i as f32 / 8.0);
        r.i.set_pointer(Some(at), r.t);
        assert!(r.i.pull(at.0, at.1, &mut r.text).is_none());
        r.frames(32);
    }
    if !drop {
        return None;
    }
    let (held, what) = r.i.release(true);
    assert!(held, "that is no click");
    r.frames(600);
    what
}

/// A click with the mouse, which is there then.
fn click(r: &mut Run, label: &str) -> Option<Outcome> {
    let h = hit(r, label);
    r.i.set_pointer(Some((h.x + h.w / 2.0, h.y + h.h / 2.0)), r.t);
    r.press(label)
}

fn tiles_of(o: Option<Outcome>) -> Vec<String> {
    match o {
        Some(Outcome::Tiles(t)) => t,
        o => panic!("{o:?}"),
    }
}

#[test]
fn tiles_are_moved_resized_taken_out_and_put_in() {
    let mut r = Run::new(Island::new());
    control_open(&mut r);
    sound(&mut r);
    let keys = |r: &Run| crate::pages::control::written(&r.i.cx.tiles);
    let usual = keys(&r);
    let before = hit(&r, "Lock");
    assert_eq!(click(&mut r, "Arrange the tiles"), None);
    r.frames(600);
    // it grew, and nothing on it does what it did
    assert!(r.i.pill_rect().3 > 500.0, "{:?}", r.i.pill_rect());
    assert!(!labels(&r).contains(&"Wi-Fi: show all".into()));
    assert_eq!(hit(&r, "Lock"), before, "nothing has moved");
    // the lock to the very beginning: all others make room
    let first = hit(&r, "Wi-Fi");
    let new = tiles_of(carry(&mut r, "Lock", (first.x + 30.0 - before.x - before.w / 2.0, first.y + 30.0 - before.y - before.h / 2.0), true));
    assert_eq!((new[0].as_str(), new.len()), ("lock 1x1", usual.len()));
    assert_eq!(new, keys(&r));
    assert!((hit(&r, "Lock").x - first.x).abs() < 0.5 && hit(&r, "Wi-Fi").x > first.x + 60.0);
    // called off: as it was
    carry(&mut r, "Sleep", (-200.0, -100.0), false);
    assert_ne!(keys(&r), new);
    r.i.release(false);
    assert_eq!(keys(&r), new);
    r.frames(600);
    // its corner: wider, and as large as it can be
    let w = hit(&r, "Wi-Fi");
    let t = tiles_of(carry(&mut r, "Resize Wi-Fi", (0.0, 70.0), true));
    assert_eq!(t[1], "wifi 2x2");
    assert!((hit(&r, "Wi-Fi").h - 2.0 * w.h - 8.0).abs() < 0.5);
    let t = tiles_of(carry(&mut r, "Resize Wi-Fi", (-90.0, -70.0), true));
    assert_eq!(t[1], "wifi 1x1");
    // out with the button, and out by carrying it away; both can be added again
    assert_eq!(r.i.hits.iter().filter(|h| h.label == "Sleep").count(), 1);
    let t = tiles_of(r.press("Remove Sleep"));
    r.frames(600);
    assert!(!t.contains(&"sleep 1x1".into()));
    let shelf = hit(&r, "Sleep");
    assert!(shelf.y > 380.0, "{shelf:?}");
    let m = hit(&r, "Mirror");
    let t = tiles_of(carry(&mut r, "Mirror", (0.0, 450.0 - m.y), true));
    assert!(!t.contains(&"mirror 1x1".into()) && hit(&r, "Mirror").y > 380.0);
    // in with a click: at the end; or carried to its place
    let t = tiles_of(carry(&mut r, "Sleep", (0.0, 0.0), true));
    assert_eq!(t.last().unwrap(), "sleep 1x1");
    let (m, first) = (hit(&r, "Mirror"), hit(&r, "Lock"));
    let t = tiles_of(carry(&mut r, "Mirror", (first.x + 30.0 - m.x - m.w / 2.0, first.y + 30.0 - m.y - m.h / 2.0), true));
    assert_eq!(t[0], "mirror 1x1");
    // it stays open meanwhile, also without the pointer
    r.i.set_pointer(None, r.t);
    r.ms(3000);
    assert_eq!(r.i.mode, Some(Mode::Open));
    // the usual ones; and done
    assert_eq!(r.press("The usual tiles"), Some(Outcome::Tiles(Vec::new())));
    r.frames(600);
    assert_eq!(keys(&r), usual);
    click(&mut r, "Done");
    r.frames(600);
    assert!(r.i.pill_rect().3 < 420.0 && labels(&r).contains(&"Wi-Fi: show all".into()));
    r.i.set_pointer(None, r.t);
    r.ms(3000);
    assert_ne!(r.i.mode, Some(Mode::Open));
}

/// Whatever is held where: never two on one place, none lost, and all come to rest.
#[test]
fn tiles_never_lie_on_each_other() {
    let mut r = Run::new(Island::new());
    control_open(&mut r);
    sound(&mut r);
    click(&mut r, "Arrange the tiles");
    r.frames(600);
    let before = r.i.hits.iter().filter(|h| h.label.starts_with("Remove ")).count();
    for (i, label) in ["Volume", "Music", "Lock", "Bluetooth"].into_iter().enumerate() {
        carry(&mut r, label, (97.0 * i as f32 - 200.0, 61.0 * i as f32 - 120.0), true);
        let all: Vec<Rect> = r.i.hits.iter().filter(|h| h.label.starts_with("Remove ")).map(|h| h.rect).collect();
        assert_eq!(all.len(), before, "{label}: none is lost");
        let tiles: Vec<Rect> = r.i.hits.iter().filter(|h| h.is_drag() && !h.label.starts_with("Resize") && h.rect.y < 380.0).map(|h| h.rect).collect();
        for (i, a) in tiles.iter().enumerate() {
            for b in &tiles[i + 1..] {
                let apart = a.x + a.w <= b.x || b.x + b.w <= a.x || a.y + a.h <= b.y || b.y + b.h <= a.y;
                assert!(apart, "{a:?} {b:?}");
            }
        }
        // at rest nothing is drawn any more
        click(&mut r, "Done");
        r.point(0.0, 20.0);
        r.frames(900);
        assert_eq!(r.i.current().frame_every(&r.i.cx), None, "{label}");
        r.point(0.0, 100.0);
        click(&mut r, "Arrange the tiles");
        r.frames(600);
    }
}

/// The arrows to the other pages: at the sides, beside the dots, or not at all.
#[test]
fn page_arrows_go_where_one_wants_them() {
    let mut r = Run::new(Island::new());
    control_open(&mut r);
    let (x, _, w, ..) = r.i.pill_rect();
    let tabs = |r: &Run| r.i.hits.iter().filter(|h| matches!(h.is, Is::Tab(_))).map(|h| h.rect).collect::<Vec<_>>();
    assert!(hit(&r, "Next page").x > x + w - 40.0 && hit(&r, "Previous page").x < x + 40.0);
    for arrows in [Arrows::Bottom, Arrows::Hidden] {
        r.i.arrows = arrows;
        r.i.touch();
        r.ms(50);
        let all = tabs(&r);
        assert_eq!(all.len(), r.i.shown.len(), "the signs of the pages stay");
        if arrows == Arrows::Hidden {
            assert!(!labels(&r).iter().any(|l| l == "Next page" || l == "Previous page"));
            continue;
        }
        let (a, b) = (hit(&r, "Previous page"), hit(&r, "Next page"));
        let (_, _, w, h, _) = r.i.pill_rect();
        // (the day and the time are between them)
        assert!(b.x - a.x - a.w > 100.0 && b.x + b.w < w && a.y > h - 30.0 && a.y + a.h <= h, "{a:?} {b:?}");
        let page = r.i.page();
        r.press("Next page");
        r.ms(600);
        assert_ne!(r.i.page(), page);
        r.press("Previous page");
        r.ms(600);
        assert_eq!(r.i.page(), page);
    }
    // the wheel still turns the pages
    let page = r.i.page();
    r.point(0.0, 20.0);
    r.i.roll(1.0, r.t);
    assert_ne!(r.i.page(), page);
}

/// In all three ways each page has the same room for itself, begins below its name, and nothing is
/// closer to anything else than it should be.
#[test]
fn every_page_has_its_room_with_each_kind_of_arrows() {
    let mut r = Run::new(Island::new());
    r.i.set_media(Some(media(true)));
    cities(&mut r);
    control_open(&mut r);
    sound(&mut r);
    for p in r.i.shown.clone() {
        r.i.arrows = Arrows::Sides;
        r.i.go(p);
        r.ms(700);
        let area = |r: &Run| {
            let (x, y, w, h, _) = r.i.pill_rect();
            (page_area(r.i.current(), r.i.rim(r.i.current()), x, y, w, h), (x, y, w, h))
        };
        let usual = area(&r).0;
        for arrows in [Arrows::Sides, Arrows::Bottom, Arrows::Hidden] {
            r.i.arrows = arrows;
            r.i.touch();
            r.ms(700);
            let (a, (x, _, w, h)) = area(&r);
            assert!((a.w - usual.w).abs() < 0.1 && (a.h - usual.h).abs() < 0.1, "{p:?} {arrows:?}: {a:?} {usual:?}");
            let side = if arrows == Arrows::Sides { 44.0 } else { 30.0 };
            assert!((a.x - x - side).abs() < 0.1 && (x + w - a.x - a.w - side).abs() < 0.1, "{p:?} {arrows:?}");
            // the row below: as much air above as below it, or nearly, and never less than 8
            let row: Vec<Rect> = r.i.hits.iter().filter(|h| arrows == Arrows::Bottom && h.label.ends_with(" page")).map(|h| h.rect).collect();
            if row.is_empty() {
                continue;
            }
            let (top, low) = row.iter().fold((f32::MAX, 0.0f32), |(t, l), r| (t.min(r.y), l.max(r.y + r.h)));
            let (above, below) = (top - a.y - a.h, h - low);
            assert!(above >= 8.0 && below >= 8.0 && (above - below).abs() < 3.0, "{p:?} {arrows:?}: {above} above, {below} below");
            assert!(w <= r.i.win.0 && h <= r.i.win.1);
        }
    }
}

/// All pages in all three ways: UI_GALLERY=/some/folder cargo test arrows_gallery -- --ignored
#[test]
#[ignore]
fn arrows_gallery() {
    let Some(dir) = std::env::var_os("UI_GALLERY").map(std::path::PathBuf::from) else { return };
    let mut r = Run::new(Island::new());
    r.i.set_media(Some(media(true)));
    r.i.cx.battery = Some((0.84, false));
    cities(&mut r);
    control_open(&mut r);
    sound(&mut r);
    for pages in [[PageId::Control, PageId::Home], [PageId::Music, PageId::Calendar], [PageId::Focus, PageId::Weather], [PageId::Tasks, PageId::Water]] {
        let mut all = Pixmap::new(1020 * 3, 900).unwrap();
        all.fill(tiny_skia::Color::from_rgba8(110, 130, 160, 255));
        for (i, p) in pages.into_iter().enumerate() {
            r.i.go(p);
            for (j, arrows) in [Arrows::Sides, Arrows::Bottom, Arrows::Hidden].into_iter().enumerate() {
                r.i.arrows = arrows;
                r.i.touch();
                r.frames(900);
                let pm = r.draw();
                let (x, _, w, _, _) = r.i.pill_rect();
                let at = j as i32 * 1020 + ((1020.0 - w) / 2.0 - x) as i32;
                all.draw_pixmap(at, i as i32 * 450, pm.as_ref(), &tiny_skia::PixmapPaint::default(), tiny_skia::Transform::identity(), None);
            }
        }
        image::save_buffer(dir.join(format!("arrows-{}.png", pages[0].key())), all.data(), all.width(), all.height(), image::ColorType::Rgba8).unwrap();
    }
}

/// Edit mode opens like a drawer: the tiles stay in sight, and never fade.
#[test]
fn it_grows_without_fading() {
    let mut r = Run::new(Island::new());
    control_open(&mut r);
    sound(&mut r);
    r.ms(600);
    let t = hit(&r, "Wi-Fi: show all");
    let (x, y) = ((t.x + t.w - 40.0) as u32, (t.y + 6.0) as u32);
    let lit = r.draw().pixel(x, y).unwrap();
    assert!(lit.red() > 200);
    let mut last = r.i.pill_rect().3;
    click(&mut r, "Arrange the tiles");
    let mut steps = 0;
    for _ in 0..40 {
        r.t += Duration::from_millis(16);
        r.step();
        assert_eq!(r.draw().pixel(x, y).unwrap().alpha(), 255);
        assert!(r.draw().pixel(x, y).unwrap().red() > 200, "it is lit all the time");
        let h = r.i.pill_rect().3;
        assert!(h >= last - 0.01);
        steps += (h > last + 0.5) as u32;
        last = h;
    }
    assert!(steps > 8, "{steps}");
}

/// A tile gives way when it is pressed; its sign plays when it is switched, and rests again.
#[test]
fn a_tile_plays_when_it_is_switched() {
    let mut r = Run::new(Island::new());
    control_open(&mut r);
    sound(&mut r);
    r.frames(600);
    assert_eq!(r.i.current().frame_every(&r.i.cx), None);
    let h = hit(&r, "Night light");
    let (x, y) = (h.x + h.w / 2.0, h.y + h.h / 2.0);
    r.i.press(x, y, false, &mut r.text);
    r.ms(100);
    assert!(r.i.current().frame_every(&r.i.cx).is_some(), "it gives way");
    r.i.release(true);
    let what = r.i.click(x, y, false);
    assert_eq!(what, Some(Outcome::Control(crate::control::Do::Switch(crate::control::quick::Switch::Night, true))));
    // only that tile is painted again
    let (w, h) = r.i.win;
    let mut pm = Pixmap::new(w as u32, h as u32).unwrap();
    let (mut parts, mut whole) = (0, 0);
    for _ in 0..70 {
        r.t += Duration::from_millis(16);
        if r.step().redraw {
            let part = r.i.only_moving;
            let d = r.i.draw(&mut Painter::new(pm.as_mut(), 1.0, &mut r.text), false);
            if part && d.2 < 200.0 { parts += 1 } else { whole += 1 }
        }
    }
    assert!(parts > 25 && whole < 6, "{parts} {whole}");
    assert_eq!(r.i.current().frame_every(&r.i.cx), None);
}

/// Caps Lock, Num Lock and the language: a short notice, not over a page someone types in.
#[test]
fn tells_of_the_keyboard() {
    use crate::model::Keyboard;
    for l in crate::i18n::Lang::ALL {
        crate::i18n::choose(l.code());
        let mut r = Run::new(Island::new());
        for k in [Keyboard::Caps(true), Keyboard::Caps(false), Keyboard::Num(true), Keyboard::Num(false), Keyboard::Language("English (United Kingdom)".into())] {
            r.i.keyboard(k.clone());
            r.i.hud.as_mut().unwrap().until = r.t + HUD;
            r.ms(400);
            assert_eq!(r.i.mode, Some(Mode::Hud), "{k:?}");
            assert!(r.text.cut.is_empty(), "{}: {:?}", l.code(), r.text.cut);
        }
        r.i.hud.as_mut().unwrap().until = r.t;
        r.ms(800);
        assert_eq!(r.i.mode, Some(Mode::Idle));
        r.open();
        r.i.keyboard(Keyboard::Caps(true));
        r.ms(200);
        assert_eq!(r.i.mode, Some(Mode::Open));
    }
    crate::i18n::choose("en");
}

/// A mouse that runs low is told once; the Bluetooth tile says how full the one connected is.
#[test]
fn tells_how_full_a_mouse_is() {
    use crate::{accessories::Charge, control::bluetooth::Kind};
    let mut r = Run::new(Island::new());
    let c = |percent| Charge { id: "1".into(), name: "Travel Mouse".into(), kind: Kind::Mouse, percent };
    r.i.runs_low(c(14));
    r.i.hud.as_mut().unwrap().until = r.t + HUD;
    r.ms(400);
    assert_eq!(r.i.mode, Some(Mode::Hud));
    r.i.hud = None;
    r.ms(800);
    control_open(&mut r);
    r.i.cx.control.state.devices = vec!["Travel Mouse".into()];
    let sub = |r: &Run| pages::control::sub_of(&r.i.cx, crate::control::radio::Kind::Bluetooth);
    assert_eq!(sub(&r), "Travel Mouse");
    r.i.charges(vec![c(81)]);
    assert!(sub(&r).contains("Travel Mouse") && sub(&r).starts_with("81"), "a long name must not push the charge out: {}", sub(&r));
    r.i.cx.control.state.devices = vec!["Studio Buds".into(), "Travel Mouse".into(), "Keyboard".into()];
    r.i.charges(vec![c(81), Charge { id: "2".into(), name: "Studio Buds".into(), kind: Kind::Mouse, percent: 34 }]);
    assert!(sub(&r).contains("Studio Buds") && sub(&r).contains("34") && sub(&r).contains("+2"), "the emptiest: {}", sub(&r));
    r.i.charges(vec![Charge { id: "3".into(), name: "Away".into(), kind: Kind::Mouse, percent: 3 }]);
    assert_eq!(sub(&r), "Studio Buds +2", "one that is not connected does not count");
    assert!(!r.i.can_warn(), "not over a page someone opened");
    r.i.pinned = true;
    assert!(r.i.can_warn(), "that one stays open");
}

/// Never two gears: what Windows has besides is a line at the end of the list.
#[test]
fn no_page_has_two_gears() {
    let mut r = Run::new(Island::new());
    control_open(&mut r);
    sound(&mut r);
    for (open, panel) in [("Wi-Fi: show all", crate::sys::Panel::Wifi), ("Bluetooth: show all", crate::sys::Panel::Bluetooth), ("Sound: show all", crate::sys::Panel::Sound)] {
        r.press(open);
        r.ms(500);
        networks(&mut r);
        devices(&mut r);
        assert_eq!(labels(&r).iter().filter(|l| l.starts_with("Settings")).count(), 1, "{open}");
        if cfg!(windows) {
            r.point(0.0, 200.0);
            r.i.roll(50.0, r.t);
            r.ms(50);
            assert_eq!(r.press("More in Windows settings"), Some(Outcome::Panel(panel)));
            r.ms(900);
            r.i.set_pointer(None, r.t);
            r.ms(300);
            r.open();
            r.i.go(PageId::Control);
            r.ms(500);
        } else {
            r.press("Back");
            r.ms(500);
        }
    }
}

/// Without dots there is no empty strip for them, and the arrows still work.
#[test]
fn pages_without_dots() {
    let mut r = Run::new(Island::new());
    control_open(&mut r);
    let high = r.i.pill_rect().3;
    r.i.dots = false;
    for arrows in [Arrows::Sides, Arrows::Hidden, Arrows::Bottom] {
        r.i.arrows = arrows;
        r.i.touch();
        r.ms(700);
        assert!(!r.i.hits.iter().any(|h| matches!(h.is, Is::Tab(_))), "{arrows:?}");
        assert_eq!(labels(&r).contains(&"Next page".into()), arrows != Arrows::Hidden);
        let h = r.i.pill_rect().3;
        assert!(if arrows == Arrows::Bottom { h > high } else { h < high }, "{arrows:?} {h} {high}");
    }
}

/// The gear beside the search, on each page: it leads to what belongs to the page.
#[test]
fn the_gear_opens_the_settings() {
    use crate::settings_window::Section;
    let mut r = Run::new(Island::new());
    control_open(&mut r);
    for pinned in [false, true] {
        r.i.pinned = pinned;
        for p in r.i.shown.clone() {
            r.i.go(p);
            r.ms(600);
            let gear = r.i.hits.iter().find(|h| matches!(h.action(0.0, 0.0), Action::Settings(_)) && h.rect.y < 40.0).unwrap().rect;
            let search = r.i.hits.iter().find(|h| h.action(0.0, 0.0) == Action::GoTo(PageId::Ask) && h.rect.y < 40.0).unwrap().rect;
            assert_eq!((gear.x - search.x, gear.y), (30.0, search.y), "{p:?}");
            // nothing in the header lies on anything else
            let all: Vec<Rect> = r.i.hits.iter().map(|h| h.rect).filter(|h| h.y < 40.0 && h.h < 30.0).collect();
            for (i, a) in all.iter().enumerate() {
                assert!(all[i + 1..].iter().all(|b| a.x + a.w <= b.x + 0.01 || b.x + b.w <= a.x + 0.01 || a.y + a.h <= b.y || b.y + b.h <= a.y), "{p:?}: {all:?}");
            }
        }
    }
    for (p, s) in [(PageId::Focus, Section::Timer), (PageId::Control, Section::General)] {
        r.i.go(p);
        r.ms(600);
        let gear = r.i.hits.iter().find(|h| h.rect.y < 40.0 && h.action(0.0, 0.0) == Action::Settings(s)).unwrap().rect;
        assert_eq!(r.i.click(gear.x + 12.0, gear.y + 12.0, false), Some(Outcome::Settings(s)));
        r.ms(1200);
        assert_ne!(r.i.mode, Some(Mode::Open), "out of the way");
        assert!(!r.i.pinned, "also when it was kept open");
        r.i.set_pointer(None, r.t);
        r.ms(300);
        r.open();
    }
}

/// However long the names are that others give: they never reach the arrow or the buttons.
#[test]
fn long_names_keep_away_from_the_arrow() {
    let mut r = Run::new(Island::new());
    control_open(&mut r);
    r.frames(300);
    let arrow = |r: &mut Run, tile: &str| {
        let t = hit(r, tile);
        let pm = r.draw();
        // (what is dark on the lit tile, at the arrow and just left of it)
        let ink = |x0: f32, x1: f32, y0: f32, y1: f32| {
            let mut n = 0;
            for y in y0 as u32..y1 as u32 {
                for x in x0 as u32..x1 as u32 {
                    n += (pm.pixel(x, y).unwrap().red() < 150) as u32;
                }
            }
            n
        };
        let mid = t.y + t.h / 2.0;
        (ink(t.x + t.w - 24.0, t.x + t.w - 11.0, mid - 16.0, mid), ink(t.x + t.w - 32.0, t.x + t.w - 25.0, mid - 16.0, mid), ink(t.x + t.w - 11.0, t.x + t.w - 2.0, mid - 20.0, mid + 20.0))
    };
    for name in ["Home", "Grandmother's Upstairs Network 5G Extended", "WWWWWWWWWWWWWWWWWWWWWWWWWWWW"] {
        r.i.cx.control.state.network = Some(name.into());
        r.i.cx.control.state.devices = vec![name.into()];
        r.i.touch();
        r.frames(200);
        for tile in ["Wi-Fi: show all", "Bluetooth: show all"] {
            let (there, before, after) = arrow(&mut r, tile);
            assert!(there > 5, "{tile}: the arrow is there");
            assert_eq!((before, after), (0, 0), "{tile} with {name}: nothing is close to it, or to the edge");
        }
    }
}

/// Someone comes back after a while: what was there last is there at once, not an empty page that
/// loads. The hotspot, which takes the longest, holds up nothing.
#[test]
fn it_is_there_at_once() {
    let mut r = Run::new(Island::new());
    assert!(r.i.warm_control() && !r.i.warm_control(), "once after the start, before anyone opens it");
    let mut s = crate::control::tests::state();
    s.radios.bluetooth = Some(true);
    s.quick.waits = true;
    r.i.control(s.clone());
    r.i.volume(40.0, false, false);
    sound(&mut r);
    r.i.toggle_control();
    r.frames(400);
    assert_eq!(r.press("Wi-Fi: show all"), None);
    assert!(!labels(&r).contains(&"Hotspot".into()), "it has its place, and does nothing yet");
    r.ms(500);
    networks(&mut r);
    assert!(labels(&r).contains(&"Attic".into()));
    r.press("Back");
    r.ms(500);
    let place = hit(&r, "Dark mode");
    s.quick.waits = false;
    r.i.control(s);
    r.frames(300);
    assert!(labels(&r).contains(&"Hotspot".into()) && hit(&r, "Dark mode") == place, "nothing jumps when it is known");
    r.i.toggle_control();
    r.ms(900);
    r.t += Duration::from_secs(1200);
    r.ms(100);
    r.i.toggle_control();
    r.frames(400);
    assert!(labels(&r).contains(&"Night light".into()));
    r.press("Wi-Fi: show all");
    r.ms(300);
    assert!(labels(&r).contains(&"Attic".into()), "the last list, while it is looked for anew");
    assert!(matches!(r.i.ask_near()[..], [crate::control::Near::Wifi(crate::control::wifi::Ask::Look { scan: true })]) || r.i.cx.control.wifi.searching(r.t));
}

/// Win+A.
#[test]
fn the_control_center_opens_and_closes_with_its_key() {
    let mut r = Run::new(Island::new());
    r.i.toggle_control();
    r.ms(600);
    assert!(r.i.shows(PageId::Control) && r.i.mode == Some(Mode::Open));
    r.ms(3000);
    assert_eq!(r.i.mode, Some(Mode::Open), "it waits for the pointer");
    r.i.toggle_control();
    r.ms(900);
    assert_ne!(r.i.mode, Some(Mode::Open));
    r.i.open_on(PageId::Water);
    r.ms(600);
    r.i.toggle_control();
    r.ms(600);
    assert!(r.i.shows(PageId::Control), "from another page: there");
}

/// The Control Center is open, with both radios on.
pub(super) fn control_open(r: &mut Run) {
    let mut s = crate::control::tests::state();
    s.radios.bluetooth = Some(true);
    r.i.control(s);
    r.i.volume(40.0, false, false);
    r.open();
    r.i.go(PageId::Control);
    r.ms(500);
}

pub(super) fn sound(r: &mut Run) {
    r.i.sound(crate::control::sound::News(crate::control::sound::tests::state(), None));
    r.ms(50);
}

fn labels(r: &Run) -> Vec<String> {
    r.i.hits.iter().map(|h| h.label.clone()).collect()
}

fn networks(r: &mut Run) {
    r.i.wifi(crate::control::wifi::News::Seen(Ok(crate::control::wifi::tests::list())));
    r.ms(50);
}

fn devices(r: &mut Run) {
    r.i.bluetooth(crate::control::bluetooth::News::Seen { devices: crate::control::bluetooth::tests::list(), searching: false });
    r.ms(50);
}

fn esc(r: &mut Run) -> Option<Outcome> {
    r.i.key(&Key::Named(winit::keyboard::NamedKey::Escape), None, ModifiersState::empty(), &mut NoClip, &mut r.text)
}

fn enter(r: &mut Run) -> Option<Outcome> {
    r.i.key(&Key::Named(winit::keyboard::NamedKey::Enter), None, ModifiersState::empty(), &mut NoClip, &mut r.text)
}

fn note(title: &str, body: &str) -> crate::notify::Note {
    crate::notify::Note { app: "Mail".into(), title: title.into(), body: body.into(), art: None, open: Some("mail".into()) }
}

const LONG_TEXT: &str = "The room on the second floor is free from three, so we can start earlier and go through all of the drafts before the others arrive";

#[test]
fn other_programs_speak_one_after_the_other() {
    let mut r = Run::new(Island::new());
    r.ms(500);
    r.i.notify(note("Lunch", "At noon?"), &mut r.text);
    r.i.notify(note("Tomorrow", LONG_TEXT), &mut r.text);
    r.ms(700);
    assert_eq!((r.i.mode, r.i.pill_rect().3), (Some(Mode::Event), 44.0));
    assert_eq!(r.i.window_size(), (480.0, 63.0));
    assert_eq!(r.press("Open"), Some(Outcome::OpenApp("mail".into())));
    // the long one: two lines, in a window that is only as much larger
    r.ms(700);
    assert_eq!(r.i.event.as_ref().map(|e| (e.title.as_str(), e.note.as_ref().unwrap().lines.len())), Some(("Tomorrow", 2)));
    assert_eq!(r.i.pill_rect().3, 59.0);
    assert_eq!(r.i.window_size(), (480.0, 78.0));
    // it stays while the pointer is on it, and leaves a little later
    r.point(-120.0, 20.0);
    r.ms(20_000);
    assert_eq!(r.i.mode, Some(Mode::Event));
    r.i.set_pointer(None, r.t);
    for _ in 0..300 {
        r.t += Duration::from_millis(16);
        r.step();
        assert!(r.i.window_size().1 < 80.0, "never as large as a page");
    }
    assert_ne!(r.i.mode, Some(Mode::Event));
    assert_eq!(r.i.window_size(), (480.0, 63.0));
    // a click beside the button only sends it away
    r.i.notify(note("Again", ""), &mut r.text);
    r.ms(700);
    let (x, y, _, h, _) = r.i.pill_rect();
    assert_eq!(r.i.click(x + 60.0, y + h / 2.0, false), None);
    r.ms(700);
    assert_ne!(r.i.mode, Some(Mode::Event));
}

/// The banner after a picture of the screen, and the one with its text.
fn captured(r: &mut Run, text: &str) {
    use crate::capture::After;
    use crate::i18n::t;
    let after = |label, a| (t(label), Action::After(a));
    let (icon, title, body, buttons) = if text.is_empty() {
        let p = std::path::PathBuf::from("a.png");
        (Icon::Crop, t("capture"), t("capture.drag_both"), vec![after("capture.text", After::Read(p.clone())), after("capture.folder", After::Folder(p.clone())), after("capture.edit", After::Edit(p))])
    } else {
        let s = text.to_string();
        (Icon::Translate, t("capture.text_title"), text, vec![after("capture.search", After::Search(s.clone())), after("capture.translate", After::Translate(s.clone())), after("ask.copy", After::Copy(s))])
    };
    r.i.result((icon, None), title, body, buttons, &mut r.text);
    r.i.event.as_mut().unwrap().until = r.t + Duration::from_secs(12); // (tests have a clock of their own)
    r.ms(700);
}

#[test]
fn a_picture_can_be_opened_and_read() {
    use crate::capture::After;
    let mut r = Run::new(Island::new());
    control_open(&mut r);
    assert_eq!(r.press("Screenshot"), Some(Outcome::Capture));
    r.i.close();
    r.ms(600);
    captured(&mut r, "");
    assert_eq!(r.i.mode, Some(Mode::Event));
    assert_eq!(r.press("Text"), Some(Outcome::After(After::Read("a.png".into()))));
    r.ms(600);
    captured(&mut r, LONG_TEXT);
    assert_eq!(r.i.pill_rect().3, 59.0);
    assert_eq!(r.press("Translate"), Some(Outcome::After(After::Translate(LONG_TEXT.into()))));
}

/// A picture as the camera's thread hands it over.
fn seen(size: (u32, u32), shade: u8) -> crate::mirror::View {
    let mut p = Pixmap::new(size.0, size.1).unwrap();
    for (i, c) in p.data_mut().chunks_exact_mut(4).enumerate() {
        c.copy_from_slice(&[(i as u32 % size.0 / 4) as u8, shade, 90, 255]);
    }
    crate::mirror::View::Picture(p.into())
}

#[test]
fn the_camera_is_on_only_while_its_page_is_open() {
    use crate::mirror::{Fault, View};
    let mut r = Run::new(Island::new());
    control_open(&mut r);
    for _ in 0..r.i.shown.len() {
        r.i.turn(1);
        r.ms(300);
        assert_eq!(r.i.wants_camera(1.0), None, "turning the pages does not turn it on");
    }
    assert_eq!(r.i.page, PageId::Control);
    r.press("Mirror");
    r.ms(600);
    let size = r.i.wants_camera(1.5).unwrap();
    assert_eq!(size, (903, 508));
    assert!(!labels(&r).contains(&"Next page".into()));
    r.i.mirror(seen(size, 1));
    r.ms(50);
    r.press("Back");
    assert_eq!(r.i.wants_camera(1.0), None);
    r.ms(600);
    assert_eq!(r.i.page, PageId::Control);
    // not even the last picture stays
    assert!(matches!(r.i.cx.mirror, View::Starting));
    r.press("Mirror");
    r.ms(600);
    r.i.mirror(View::Failed(Fault::Busy));
    r.ms(50);
    assert_eq!(r.press("Try again"), Some(Outcome::MirrorAgain));
    r.i.mirror(View::Failed(Fault::NotAllowed));
    r.ms(50);
    if cfg!(windows) {
        assert_eq!(r.press("Settings"), Some(Outcome::Panel(crate::sys::Panel::Camera)));
        assert_eq!(r.i.wants_camera(1.0), None);
    }
    r.i.close();
    r.i.set_pointer(None, r.t);
    r.ms(600);
    // Ask from there, and back
    control_open(&mut r);
    r.press("Mirror");
    r.ms(600);
    r.i.go(PageId::Ask);
    r.ms(100);
    assert_eq!((r.i.page, r.i.wants_camera(1.0)), (PageId::Ask, None));
    // the pointer leaves: closed, and off
    r.i.go(PageId::Mirror);
    r.ms(300);
    assert!(r.i.wants_camera(1.0).is_some());
    r.i.set_pointer(None, r.t);
    r.i.lost_keyboard();
    r.i.summoned = false;
    r.ms(2000);
    assert_eq!(r.i.wants_camera(1.0), None);
    r.open();
    assert_ne!(r.i.page, PageId::Mirror, "never by itself");
}

/// Only the picture is painted again, and just as when all of it is.
#[test]
fn a_new_picture_paints_only_its_place() {
    let mut r = Run::new(Island::new());
    control_open(&mut r);
    r.press("Mirror");
    r.ms(900);
    let size = r.i.wants_camera(1.0).unwrap();
    r.i.mirror(seen(size, 10));
    r.ms(100);
    let (w, h) = r.i.win;
    let mut pm = Pixmap::new(w as u32, h as u32).unwrap();
    r.i.draw(&mut Painter::new(pm.as_mut(), 1.0, &mut r.text), true);
    r.i.mirror(seen(size, 200));
    r.t += Duration::from_millis(5);
    assert!(r.step().redraw && r.i.only_moving);
    let part = r.i.draw(&mut Painter::new(pm.as_mut(), 1.0, &mut r.text), false);
    assert!(part.2 < 606.0 && part.3 < 344.0, "{part:?}");
    let mut whole = Pixmap::new(pm.width(), pm.height()).unwrap();
    r.i.draw(&mut Painter::new(whole.as_mut(), 1.0, &mut r.text), true);
    assert!(whole.data() == pm.data());
    r.t += Duration::from_millis(5);
    assert!(!r.step().redraw, "nothing without a new one");
}

#[test]
fn notifications_do_not_disturb() {
    let mut r = Run::new(Island::new());
    r.open();
    r.i.notify(note("One", ""), &mut r.text);
    r.ms(3000);
    assert_eq!(r.i.mode, Some(Mode::Open), "it waits for the page");
    r.i.set_pointer(None, r.t);
    r.ms(3000);
    assert_eq!(r.i.event.as_ref().map(|e| e.title.as_str()), Some("One"));
    r.ms(8000);
    // too old by the time the page is closed
    r.open();
    r.i.notify(note("Old", ""), &mut r.text);
    r.ms(601_000);
    r.i.set_pointer(None, r.t);
    r.ms(3000);
    assert!(r.i.event.is_none() && r.i.notes.is_empty());
    // with a page that is kept open the system shows them itself
    r.i.toggle_pin();
    r.i.notify(note("Pinned", ""), &mut r.text);
    assert!(r.i.notes.is_empty() && !r.i.shows_notes());
    r.i.toggle_pin();
    r.ms(3000);
    assert!(r.i.shows_notes());
    // not over a full-screen program, and only so many wait
    r.i.fullscreen = true;
    r.i.notify(note("Film", ""), &mut r.text);
    assert!(r.i.notes.is_empty());
    r.i.fullscreen = false;
    // nor what came before it, but the answer to one's own doing
    for title in ["First", "Second"] {
        r.i.notify(note(title, ""), &mut r.text);
    }
    r.ms(500);
    assert!(r.i.event.is_some() && r.i.notes.len() == 1);
    r.i.fullscreen = true;
    r.ms(500);
    assert!(r.i.event.is_none() && r.i.notes.is_empty());
    captured(&mut r, "");
    r.ms(500);
    r.i.no_notes();
    assert!(r.i.event.is_some());
    r.i.event = None;
    r.i.fullscreen = false;
    for i in 0..9 {
        r.i.notify(note(&i.to_string(), ""), &mut r.text);
    }
    assert_eq!(r.i.notes.iter().map(|n| n.title.as_str()).collect::<Vec<_>>(), ["4", "5", "6", "7", "8"]);
    // turned off: gone at once
    r.ms(500);
    r.i.no_notes();
    r.ms(500);
    assert!(r.i.event.is_none() && r.i.mode != Some(Mode::Event));
    // the tile
    control_open(&mut r);
    assert_eq!(r.press("Notifications"), Some(Outcome::Notifications(false)));
    r.ms(50);
    assert_eq!(r.press("Quiet"), Some(Outcome::Notifications(true)));
}

/// It starts gently, never jumps back, and is there in good time.
#[test]
fn opens_without_a_jump() {
    for (from, to) in [(126.0, 690.0), (690.0, 126.0)] {
        for ms in [7.0f32, 16.0, 33.0] {
            let (mut at, mut speed, mut t, mut last) = (from, 0.0, 0.0, 0.0f32);
            let far: f32 = to - from;
            let mut first = None;
            while t < 0.4 {
                (at, speed) = spring(at, speed, to, ms / 1000.0);
                t += ms / 1000.0;
                let part = (at - from) / far;
                assert!(part >= last && part <= 1.0001, "{part} after {last}");
                first.get_or_insert(part);
                last = part;
            }
            assert!(ms > 16.0 || first.unwrap() < 0.07, "{first:?} of the way in the first {ms} ms");
            assert!(last > 0.995, "{last} after 0.4 s in steps of {ms} ms");
        }
    }
}

/// While the notch grows its page is a picture; at rest nothing tells that from the page itself.
#[test]
fn the_picture_of_a_page_makes_way_for_it() {
    let mut r = Run::new(Island::new());
    r.i.cx.battery = Some((0.84, false));
    r.i.open_on(PageId::Calendar);
    let mut pm = Pixmap::new(1, 1).unwrap();
    let (mut seen, mut made, mut clicks) = (false, 0, 0);
    for _ in 0..80 {
        r.t += Duration::from_millis(16);
        let step = r.i.step(r.t);
        let (w, h) = r.i.window_size();
        if (pm.width(), pm.height()) != (w as u32, h as u32) {
            pm = Pixmap::new(w as u32, h as u32).unwrap();
            r.i.win = (w, h);
            r.i.touch();
        }
        made += (step.redraw && step.moving && r.i.changed) as u32;
        if step.redraw {
            r.i.draw(&mut Painter::new(pm.as_mut(), 1.0, &mut r.text), false);
        }
        seen |= r.i.still.is_some();
        // (what is seen can be clicked, also on the way)
        let (_, _, w, _, _) = r.i.pill_rect();
        if r.i.still.is_some() && w > r.i.target[0] * 0.9 {
            clicks += 1;
            assert!(r.i.hits.len() > 5, "{} at {w}", r.i.hits.len());
        }
    }
    assert!(seen && r.i.still.is_none(), "there on the way, gone at rest");
    assert!(made <= 2 && clicks > 3, "made {made} times, {clicks} looks");
    let mut whole = Pixmap::new(pm.width(), pm.height()).unwrap();
    r.i.draw(&mut Painter::new(whole.as_mut(), 1.0, &mut r.text), true);
    assert!(whole.data() == pm.data());
}

/// The light in the glass follows the pointer and then rests; other themes have none. What is pressed gives way.
#[test]
fn glass_answers_to_the_pointer() {
    for (style, glass) in [(Style::Glass, true), (Style::Matte, false)] {
        let mut r = Run::new(Island::new());
        r.i.set_theme(Theme::of(style, true));
        r.open();
        r.frames(1500);
        let h = hit(&r, "Settings…");
        let (x, y) = (h.x + h.w / 2.0, h.y + h.h / 2.0);
        r.i.set_pointer(Some((x, y)), r.t);
        r.frames(1200);
        assert_eq!(r.i.spot.2 > 0.6, glass, "{style:?}: {:?}", r.i.spot);
        assert!(!r.step().redraw, "it rests");
        r.i.press(x, y, false, &mut r.text);
        r.frames(800);
        assert_eq!(r.i.push.is_some_and(|p| p.1 > 0.9), glass, "{style:?} gives way");
        r.i.release(true);
        r.i.set_pointer(None, r.t);
        r.frames(1200);
        assert!(r.i.push.is_none() && r.i.spot.2 == 0.0, "{style:?}: gone");
    }
}

/// How long each frame of opening takes: cargo test --release opening_times -- --ignored --nocapture
#[test]
#[ignore]
fn opening_times() {
    let pages = [PageId::Home, PageId::Music, PageId::Control, PageId::Calendar];
    for ((name, theme), page) in crate::ui::theme::all().into_iter().step_by(2).flat_map(|t| pages.map(|p| (t, p))) {
        let mut r = Run::new(Island::new());
        r.i.set_theme(theme);
        r.i.cx.battery = Some((0.84, false));
        r.i.set_media(Some(media(true)));
        r.i.control(crate::control::tests::state());
        r.ms(500);
        r.i.warm_up(1.5, &mut r.text);
        if theme.style.is_clear() {
            let (w, h) = r.i.most();
            let wall = wall((w * 1.5) as u32, (h * 1.5) as u32);
            r.i.set_glass(glass_over(&wall, crate::shell::Area { x: 0, y: 0, w: wall.width() as i32, h: wall.height() as i32 }, &theme));
        }
        r.i.open_on(page);
        let (mut pm, mut all) = (Pixmap::new(1, 1).unwrap(), Vec::new());
        for _ in 0..34 {
            r.t += Duration::from_millis(16);
            let step = r.i.step(r.t);
            let (w, h) = r.i.window_size();
            let size = ((w * 1.5) as u32, (h * 1.5) as u32);
            let t = Instant::now();
            if (pm.width(), pm.height()) != size {
                pm = Pixmap::new(size.0, size.1).unwrap();
                r.i.win = (w, h);
            }
            let changed = r.i.changed;
            if step.redraw {
                r.i.draw(&mut Painter::new(pm.as_mut(), 1.5, &mut r.text), false);
            }
            all.push(format!("{:.1}{}{}", t.elapsed().as_secs_f64() * 1000.0, if changed { "c" } else { "" }, if r.i.still.is_some() { "" } else { "-" }));
        }
        println!("{name} {page:?}: {}", all.join(" "));
        // (and to another page)
        r.i.go(PageId::Weather);
        let times: Vec<String> = (0..30).map(|_| {
            r.t += Duration::from_millis(16);
            let redraw = r.i.step(r.t).redraw;
            let t = Instant::now();
            if redraw {
                r.i.draw(&mut Painter::new(pm.as_mut(), 1.5, &mut r.text), false);
            }
            format!("{:.1}", t.elapsed().as_secs_f64() * 1000.0)
        }).collect();
        println!("{name} {page:?}>Weather: {}", times.join(" "));
    }
}

/// Only the bars are painted while music plays, and they look the same as with all the rest.
#[test]
fn bars_alone_are_enough() {
    let mut r = Run::new(Island::new());
    r.i.set_media(Some(media(true)));
    r.ms(900);
    assert_eq!(r.i.mode, Some(Mode::Live));
    let (w, h) = r.i.win;
    let mut pm = Pixmap::new(w as u32 * 2, h as u32 * 2).unwrap();
    r.i.draw(&mut Painter::new(pm.as_mut(), 2.0, &mut r.text), true);
    let mut alone = 0;
    for _ in 0..40 {
        r.t += Duration::from_millis(17);
        if !r.i.step(r.t).redraw {
            continue;
        }
        let part = r.i.draw(&mut Painter::new(pm.as_mut(), 2.0, &mut r.text), false);
        alone += (part.2 < 30.0) as u32;
        let mut whole = Pixmap::new(pm.width(), pm.height()).unwrap();
        r.i.paint(&mut Painter::new(whole.as_mut(), 2.0, &mut r.text), true);
        let off = whole.data().iter().zip(pm.data()).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
        assert!(off <= 2, "{off}");
    }
    assert!(alone >= if cfg!(windows) { 31 } else { 18 }, "{alone} of 40");
}

/// UI_GALLERY=/some/folder cargo test mirror_gallery -- --ignored
#[test]
#[ignore]
fn mirror_gallery() {
    use crate::mirror::{Fault, View};
    let Some(dir) = std::env::var_os("UI_GALLERY").map(std::path::PathBuf::from) else { return };
    let mut r = Run::new(Island::new());
    control_open(&mut r);
    sound(&mut r);
    let save = |r: &mut Run, name: &str| {
        let (w, h) = r.i.win;
        let mut pm = Pixmap::new(w as u32 * 2, h as u32 * 2).unwrap();
        r.i.draw(&mut Painter::new(pm.as_mut(), 2.0, &mut r.text), true);
        image::save_buffer(dir.join(format!("mirror-{name}.png")), pm.data(), pm.width(), pm.height(), image::ColorType::Rgba8).unwrap();
    };
    save(&mut r, "tiles");
    r.press("Mirror");
    r.ms(900);
    save(&mut r, "starting");
    r.i.mirror(View::Failed(Fault::NotAllowed));
    r.ms(50);
    save(&mut r, "not-allowed");
    let size = r.i.wants_camera(2.0).unwrap();
    r.i.mirror(seen(size, 120));
    r.ms(50);
    save(&mut r, "picture");
}

/// A message of one line stands beside its picture, not above the middle.
#[test]
fn one_line_in_the_middle() {
    let mut r = Run::new(Island::new());
    r.i.set_theme(crate::ui::theme::Theme::dark());
    r.ms(300);
    let mut middle = |title: &str, body: &str| {
        r.i.announce(title, body, "clipboard", "", &mut r.text);
        r.ms(900);
        let (w, h) = r.i.window_size();
        let mut pm = Pixmap::new(w as u32 * 2, h as u32 * 2).unwrap();
        r.i.draw(&mut Painter::new(pm.as_mut(), 2.0, &mut r.text), true);
        if let Some(dir) = std::env::var_os("UI_GALLERY").map(std::path::PathBuf::from) {
            image::save_buffer(dir.join(format!("message-{}.png", body.len())), pm.data(), pm.width(), pm.height(), image::ColorType::Rgba8).unwrap();
        }
        let (x, y, w, h, _) = r.i.pill_rect();
        let ink = |py: &u32| (((x + 47.0) * 2.0) as u32..((x + w - 16.0) * 2.0) as u32).any(|px| pm.pixel(px, *py).is_some_and(|c| c.red() > 150));
        let rows: Vec<u32> = (((y + 4.0) * 2.0) as u32..((y + h - 4.0) * 2.0) as u32).filter(ink).collect();
        (rows[0] + rows[rows.len() - 1]) as f32 / 4.0 - (y + h / 2.0)
    };
    // (capitals only: nothing reaches below the line)
    let off = middle("COPIED", "");
    assert!(off.abs() < 1.5, "{off} points from the middle");
    let off = middle("COPIED", "HELLO");
    assert!(off.abs() < 2.5, "two lines: {off} points from the middle");
}

/// UI_GALLERY=/some/folder cargo test note_gallery -- --ignored
#[test]
#[ignore]
fn note_gallery() {
    let Some(dir) = std::env::var_os("UI_GALLERY").map(std::path::PathBuf::from) else { return };
    let mut all = Pixmap::new(960, 24 * 170).unwrap();
    all.fill(tiny_skia::Color::from_rgba8(110, 130, 160, 255));
    let mut art = Pixmap::new(64, 64).unwrap();
    art.fill(tiny_skia::Color::from_rgba8(30, 160, 110, 255));
    let art = Some(std::sync::Arc::new(art));
    let notes = [
        note("Lunch", "At noon?"),
        note("Tomorrow", LONG_TEXT),
        crate::notify::Note { art: art.clone(), ..note("A very long title that has no room beside the name of its program at all", "Short") },
        crate::notify::Note { art, open: None, ..note("Mail", "New notification") },
    ];
    for (i, (_, theme)) in crate::ui::theme::all().into_iter().enumerate() {
        for (j, n) in notes.iter().enumerate() {
            let mut r = Run::new(Island::new());
            r.i.set_theme(theme);
            r.i.top = 0.0;
            r.ms(300);
            r.i.notify(n.clone(), &mut r.text);
            r.ms(900);
            let (w, h) = r.i.window_size();
            let mut pm = Pixmap::new(w as u32 * 2, h as u32 * 2).unwrap();
            r.i.draw(&mut Painter::new(pm.as_mut(), 2.0, &mut r.text), true);
            all.draw_pixmap(0, (i * 4 + j) as i32 * 170, pm.as_ref(), &tiny_skia::PixmapPaint::default(), tiny_skia::Transform::identity(), None);
        }
    }
    for (name, text) in [("captured", ""), ("read", LONG_TEXT)] {
        let mut r = Run::new(Island::new());
        r.i.top = 0.0;
        r.ms(300);
        captured(&mut r, text);
        let (w, h) = r.i.window_size();
        let mut pm = Pixmap::new(w as u32 * 2, h as u32 * 2).unwrap();
        r.i.draw(&mut Painter::new(pm.as_mut(), 2.0, &mut r.text), true);
        image::save_buffer(dir.join(format!("{name}.png")), pm.data(), pm.width(), pm.height(), image::ColorType::Rgba8).unwrap();
    }
    image::save_buffer(dir.join("notes.png"), all.data(), all.width(), all.height(), image::ColorType::Rgba8).unwrap();
}

#[test]
fn outputs_and_programs_behind_the_volume() {
    use crate::control::{sound::{Ask, Do, News, State}, Near};
    let near = |d| Some(Outcome::Near(Near::Sound(Ask::Do(d))));
    let mut r = Run::new(Island::new());
    assert_eq!(r.i.ask_sound(), None, "closed");
    control_open(&mut r);
    assert_eq!(r.i.ask_sound(), Some(Near::Sound(Ask::Look)));
    assert!(!labels(&r).iter().any(|l| l == "Microphone" || l == "Sound: show all"), "nothing is known yet");
    sound(&mut r);
    assert_eq!(r.press("Microphone"), near(Do::MuteMic(true)));
    r.ms(50);
    assert_eq!(r.press("Mic muted"), near(Do::MuteMic(false)));
    r.ms(50);
    assert_eq!(r.press("Sound: show all"), None);
    r.ms(500);
    assert_eq!(r.i.pill_rect().3, 392.0, "it has grown");
    assert!(!labels(&r).contains(&"Speakers".into()), "in use already");
    assert_eq!(r.press("Headphones"), near(Do::Output("2".into())));
    r.ms(50);
    assert!(labels(&r).contains(&"Speakers".into()) && !labels(&r).contains(&"Headphones".into()));
    let at = r.i.hits.iter().find(|h| h.label == "Google Chrome").unwrap().rect;
    let set = r.i.press(at.x + at.w / 2.0, at.y + at.h / 2.0, false, &mut r.text);
    assert_eq!(set, near(Do::App("a".into(), 0.5)), "at once, not only when it is let go");
    assert!(r.i.release(true).0);
    r.ms(50);
    assert_eq!(r.i.sound(News(State::default(), Some("no".into()))), Some("no".into()));
    r.ms(50);
    r.press("Back");
    r.ms(600);
    assert_eq!(r.i.pill_rect().3, r.i.current().size(&r.i.cx).1, "the overview again");
    assert_ne!(r.i.pill_rect().3, 392.0);
    r.i.go(PageId::Music);
    r.ms(400);
    assert_eq!(r.i.ask_sound(), None);
}

#[test]
fn a_new_network_asks_for_its_password() {
    use crate::control::{fault::Fault, wifi::{Ask, News}, Near};
    let mut r = Run::new(Island::new());
    control_open(&mut r);
    assert_eq!(r.i.ask_near(), [], "nothing on the overview");
    assert_eq!(r.press("Wi-Fi: show all"), None);
    r.ms(500);
    assert_eq!(r.i.pill_rect().3, 392.0, "it has grown");
    assert_eq!(r.i.ask_near(), [Near::Wifi(Ask::Look { scan: true })]);
    networks(&mut r);
    // a known one at once
    let ssid = |o: Option<Outcome>| match o {
        Some(Outcome::Near(Near::Wifi(Ask::Join(n, p)))) => (n.name(), p.map(|p| p.reveal().to_string())),
        o => panic!("{o:?}"),
    };
    assert_eq!(ssid(r.press("Studio North")), ("Studio North".into(), None));
    r.ms(50);
    assert!(!labels(&r).contains(&"Attic".into()), "one after the other");
    r.i.wifi(News::Joined(b"Studio North".to_vec(), Err(Fault::OutOfReach)));
    r.ms(50);
    // a new one asks first
    assert_eq!(r.press("Oak Street 12"), None);
    r.ms(50);
    assert!(r.i.wants_keyboard());
    r.type_in("short");
    assert_eq!(enter(&mut r), None, "too short");
    r.ms(50);
    assert!(!labels(&r).contains(&"Connect".into()));
    r.type_in("er password");
    r.ms(50);
    assert!(labels(&r).contains(&"Connect".into()) && labels(&r).contains(&"Show the password".into()));
    let sent = enter(&mut r);
    assert!(!format!("{sent:?}").contains("shorter"), "{sent:?}");
    assert_eq!(ssid(sent), ("Oak Street 12".into(), Some("shorter password".into())));
    r.ms(50);
    assert!(!r.i.wants_keyboard());
    // wrong: once more, with an empty field
    r.i.wifi(News::Joined(b"Oak Street 12".to_vec(), Err(Fault::WrongPassword)));
    r.ms(50);
    assert!(r.i.wants_keyboard());
    assert_eq!(r.i.fields()[0].text(), "");
    // Esc: never mind; it stays open
    assert_eq!(esc(&mut r), None);
    r.ms(50);
    assert!(!r.i.wants_keyboard() && r.i.expanded && r.i.fields().is_empty());
    assert!(r.i.cx.control.wifi.fault.is_none());
    // one for the system's settings
    assert_eq!(r.press("Campus-Secure"), None);
    r.ms(50);
    assert!(!r.i.wants_keyboard());
    assert_eq!(r.press("Disconnect"), Some(Outcome::Near(Near::Wifi(Ask::Leave))));
    r.ms(50);
    r.press("Back");
    r.ms(600);
    assert_eq!(r.i.pill_rect().3, r.i.current().size(&r.i.cx).1, "the overview again");
    assert_ne!(r.i.pill_rect().3, 392.0);
    assert_eq!(r.i.ask_near(), []);
}

#[test]
fn nothing_is_left_of_a_password_when_the_notch_closes() {
    let mut r = Run::new(Island::new());
    control_open(&mut r);
    r.press("Wi-Fi: show all");
    r.ms(500);
    networks(&mut r);
    r.press("Attic");
    r.ms(50);
    r.type_in("half a password");
    r.i.lost_keyboard();
    r.ms(1500);
    r.i.set_pointer(None, r.t);
    r.ms(100);
    r.open();
    r.i.go(PageId::Control);
    r.ms(500);
    assert!(r.i.fields().is_empty() && labels(&r).contains(&"Wi-Fi: show all".into()), "the overview again");
}

#[test]
fn a_failure_nobody_sees_is_told_in_the_pill() {
    use crate::control::{fault::Fault, wifi::News};
    let mut r = Run::new(Island::new());
    let failed = || News::Joined(b"Attic".to_vec(), Err(Fault::OutOfReach));
    assert!(r.i.wifi(failed()).is_some());
    control_open(&mut r);
    r.press("Wi-Fi: show all");
    r.ms(500);
    assert!(r.i.wifi(failed()).is_none(), "it stands in the list");
}

#[test]
fn a_list_takes_the_wheel_and_gives_it_back() {
    let mut r = Run::new(Island::new());
    control_open(&mut r);
    r.press("Wi-Fi: show all");
    r.ms(500);
    networks(&mut r);
    let y = |r: &Run, l: &str| r.i.hits.iter().find(|h| h.label == l).map(|h| h.rect.y);
    let before = y(&r, "Studio North").unwrap();
    r.point(0.0, 200.0);
    r.i.roll(1.0, r.t);
    r.ms(50);
    assert!((before - y(&r, "Studio North").unwrap() - 48.0).abs() < 0.5);
    // to the end: it stays on the page, also when the wheel goes on turning
    for _ in 0..20 {
        r.i.roll(1.0, r.t);
        r.ms(50);
    }
    assert_eq!(r.i.page, PageId::Control);
    let list = r.i.hits.iter().find(|h| h.label == "Printer Room").unwrap().rect;
    assert!(list.y + list.h <= 392.0 - 26.0, "the last one is in view");
    assert_eq!(y(&r, "Studio North"), None, "what is out of view can't be clicked");
    // not over the list: another page
    r.point(0.0, 60.0);
    r.i.roll(1.0, r.t);
    assert_ne!(r.i.page, PageId::Control);
    // after a rest at the end, too
    r.i.go(PageId::Control);
    r.ms(500);
    r.press("Wi-Fi: show all");
    r.ms(500);
    networks(&mut r);
    r.point(0.0, 200.0);
    r.i.roll(50.0, r.t);
    r.i.roll(1.0, r.t);
    assert_eq!(r.i.page, PageId::Control);
    r.ms(1000);
    r.i.roll(1.0, r.t);
    assert_ne!(r.i.page, PageId::Control);
}

#[test]
fn a_finger_moves_the_list() {
    let mut r = Run::new(Island::new());
    control_open(&mut r);
    r.press("Wi-Fi: show all");
    r.ms(500);
    networks(&mut r);
    let y = |r: &Run| r.i.hits.iter().find(|h| h.label == "Studio North").map(|h| h.rect.y);
    let (before, mid) = (y(&r).unwrap(), r.i.win.0 / 2.0);
    assert_eq!(r.finger((mid, 300.0), (mid + 5.0, 270.0), 60), None);
    r.ms(100);
    assert!((before - y(&r).unwrap() - 30.0).abs() < 0.5, "{before} {:?}", y(&r));
    assert!(r.i.expanded && r.i.cx.control.wifi.joining.is_none(), "neither closed nor clicked");
    // to the side: still another page
    r.finger((mid, 300.0), (mid - 120.0, 295.0), 60);
    assert_ne!(r.i.page, PageId::Control);
}

#[test]
fn pairing_with_a_code() {
    use crate::control::{bluetooth::{Answer, Ask, News, Question}, fault::Fault, Near};
    let near = |a| Some(Outcome::Near(Near::Bluetooth(a)));
    let mut r = Run::new(Island::new());
    control_open(&mut r);
    r.press("Bluetooth: show all");
    r.ms(500);
    assert_eq!(r.i.ask_near(), [Near::Bluetooth(Ask::Search)]);
    devices(&mut r);
    assert!(!labels(&r).contains(&"Travel Mouse".into()), "nothing to click: it connects by itself");
    assert_eq!(r.press("Disconnect"), near(Ask::Link("id-Studio Buds".into(), false)));
    r.i.bluetooth(News::Done("id-Studio Buds".into(), Ok(())));
    r.ms(50);
    let id = "id-K380 Keyboard".to_string();
    assert_eq!(r.press("K380 Keyboard"), near(Ask::Pair(id.clone())));
    // the same code?
    r.i.bluetooth(News::Question(id.clone(), Question::Same("481516".into())));
    r.i.set_pointer(None, r.t);
    r.ms(3000);
    assert!(r.i.expanded, "it waits for the answer");
    assert_eq!(r.press("Pair"), near(Ask::Answer(Answer::Yes)));
    r.ms(50);
    r.point(0.0, 200.0);
    r.i.bluetooth(News::Done(id.clone(), Err(Fault::Code)));
    r.ms(50);
    // a code to type here
    r.press("K380 Keyboard");
    r.i.bluetooth(News::Question(id.clone(), Question::Code));
    r.ms(50);
    assert!(r.i.wants_keyboard());
    assert_eq!(enter(&mut r), None, "nothing typed yet");
    r.type_in("0420");
    let sent = enter(&mut r);
    assert!(matches!(&sent, Some(Outcome::Near(Near::Bluetooth(Ask::Answer(Answer::Code(c))))) if c.reveal() == "0420"));
    r.i.bluetooth(News::Question(id.clone(), Question::Code));
    r.ms(50);
    assert_eq!(esc(&mut r), near(Ask::Answer(Answer::No)));
    r.i.bluetooth(News::Done(id, Err(Fault::Cancelled)));
    r.ms(50);
    assert!(r.i.cx.control.bluetooth.fault.is_none() && !r.i.wants_keyboard());
    // closed: the search ends
    r.i.go(PageId::Music);
    assert_eq!(r.i.ask_near(), [Near::Bluetooth(Ask::Stop)]);
}

#[test]
fn what_windows_hides_is_explained() {
    use crate::control::{fault::Fault, wifi::News};
    let mut r = Run::new(Island::new());
    control_open(&mut r);
    r.press("Wi-Fi: show all");
    r.ms(500);
    r.i.wifi(News::Seen(Err(Fault::NotAllowed)));
    r.ms(50);
    assert!(labels(&r).contains(&"Disconnect".into()), "the one in use is still there");
    assert_eq!(r.press("Open Location settings"), Some(Outcome::Panel(crate::sys::Panel::Location)));
    assert!(!r.i.expanded, "makes room for the settings");
}

#[test]
fn switching_off_from_the_list_asks_too() {
    use crate::control::Do;
    let mut r = Run::new(Island::new());
    control_open(&mut r);
    r.press("Wi-Fi: show all");
    r.ms(500);
    networks(&mut r);
    assert_eq!(r.press("Wi-Fi"), None);
    r.ms(50);
    assert!(!labels(&r).contains(&"Attic".into()));
    assert_eq!(r.press("Turn off"), Some(Outcome::Control(Do::Wifi(false))));
    r.ms(50);
    assert_eq!(r.press("Turn on"), Some(Outcome::Control(Do::Wifi(true))));
}

/// Sizes of small screens, in points.
#[test]
fn the_control_center_fits_on_small_screens() {
    for (w, h) in [(1280.0, 720.0), (853.0, 480.0), (640.0, 360.0)] {
        let mut r = Run::new(Island::new());
        r.i.max_w = w - 16.0;
        control_open(&mut r);
        r.press("Wi-Fi: show all");
        r.ms(500);
        let (_, _, pw, ph, _) = r.i.pill_rect();
        assert!(pw <= w && ph <= h, "{pw} x {ph} on {w} x {h}");
    }
}

/// Arranging needs the most room; and there are more tiles than there is room for when a second
/// screen comes back.
#[test]
fn arranging_on_a_small_screen_and_when_it_is_full() {
    let mut r = Run::new(Island::new());
    (r.i.max_w, r.i.max_h) = (853.0 - 16.0, 480.0 - 24.0);
    control_open(&mut r);
    sound(&mut r);
    click(&mut r, "Arrange the tiles");
    r.frames(600);
    let (_, _, _, ph, _) = r.i.pill_rect();
    assert!(ph <= 456.5, "{ph}");
    // full to the last cell, with one more than there is room for
    r.i.cx.tiles = crate::pages::control::every(0).concat();
    r.i.cx.tiles.iter_mut().filter(|p| crate::pages::control::written(&[**p])[0].ends_with("1x1")).take(6).for_each(|p| p.size = (2, 1));
    r.i.touch();
    r.frames(600);
    let all = r.i.cx.tiles.len();
    let left = r.i.hits.iter().filter(|h| h.label.starts_with("Remove ")).count();
    assert!(left < all, "{left} of {all}");
    for label in ["Wi-Fi", "Night light"] {
        carry(&mut r, label, (60.0, 40.0), true);
        assert_eq!(r.i.cx.tiles.len(), all, "{label} is not lost");
    }
    // someone else changes the settings while one is held
    carry(&mut r, "Wi-Fi", (90.0, 60.0), false);
    r.i.set_tiles(&["lock 1x1".into()]);
    r.i.release(true);
    assert_eq!(crate::pages::control::written(&r.i.cx.tiles), ["lock 1x1"]);
    // nothing is drawn while nobody does anything, and it closes in the end
    r.frames(900);
    assert_eq!(r.i.current().frame_every(&r.i.cx), None);
    r.i.set_pointer(None, r.t);
    r.ms(5000);
    assert_eq!(r.i.mode, Some(Mode::Open));
    r.t += Duration::from_secs(130);
    r.ms(1500);
    assert_ne!(r.i.mode, Some(Mode::Open));
}

/// The window has its largest size at once: it must not move while the page grows.
#[test]
fn a_fixed_window_has_room_for_the_lists() {
    let mut r = Run::new(Island::new());
    r.i.fixed_window = true;
    let closed = r.i.window_size();
    control_open(&mut r);
    r.press("Wi-Fi: show all");
    r.ms(500);
    assert_eq!(r.i.window_size(), closed);
    assert!(closed.1 >= 392.0);
}

#[test]
fn the_volume_beside_the_brightness() {
    let mut r = Run::new(Island::new());
    control_open(&mut r);
    let h = r.i.hits.iter().find(|h| h.label == "Volume").unwrap().rect;
    let what = r.i.press(h.x + h.w / 2.0, h.y + h.h * 0.25, false, &mut r.text);
    assert!(matches!(what, Some(Outcome::Volume(v)) if (v.level.unwrap() - 75.0).abs() < 1.0));
    r.i.release(true);
    r.ms(50);
    assert!(matches!(r.press("Mute"), Some(Outcome::Volume(v)) if v.muted == Some(true)));
    r.i.volume(20.0, false, true);
    assert!(r.i.hud.is_none(), "the slider shows it");
}

#[test]
fn a_brightness_key_moves_the_slider_instead_of_covering_the_page() {
    let mut r = Run::new(Island::new());
    r.i.control(crate::control::tests::state());
    r.open();
    r.i.go(PageId::Control);
    r.ms(400);
    r.i.brightness(20.0, true);
    r.ms(100);
    assert!(r.i.hud.is_none());
    assert_eq!((r.i.mode, r.i.cx.control.state.screens[0].level), (Some(Mode::Open), 0.2));
    r.i.go(PageId::Music);
    r.i.brightness(30.0, false);
    assert!(r.i.hud.is_none(), "turned off in the settings");
    r.i.brightness(40.0, true);
    assert!(r.i.hud.is_some());
}

/// Before the first answer the page shows where everything is going to be; nothing jumps.
#[test]
fn control_center_never_opens_half_empty() {
    let mut r = Run::new(Island::new());
    r.i.volume(40.0, false, false);
    assert!(!r.i.wants_control(), "nothing is looked at while it is closed");
    r.open();
    assert_ne!(r.i.page(), PageId::Control);
    assert!(r.i.wants_control() && !r.i.wants_control(), "once, before the page is opened");
    r.i.go(PageId::Control);
    r.ms(400);
    let find = |r: &Run, l: &str| r.i.hits.iter().find(|h| h.label == l).map(|h| h.rect);
    let volume = find(&r, "Volume").expect("known from the start");
    for l in ["Lock", "Sleep", "Wi-Fi", "Brightness"] {
        assert_eq!(find(&r, l), None, "{l} can't be pressed yet");
    }
    // its places are taken: the picture is not bare where the tiles come
    let waiting = r.draw();
    let mut s = crate::control::tests::state();
    s.screens.truncate(1);
    r.i.control(s);
    r.ms(50);
    assert_eq!(find(&r, "Volume"), Some(volume));
    let empty = { r.i.go(PageId::Water); r.ms(400); r.i.go(PageId::Control); r.ms(400); r.draw() };
    let bare = waiting.pixel(20, 100).unwrap();
    for l in ["Lock", "Sleep", "Airplane mode", "Brightness"] {
        let b = find(&r, l).unwrap();
        let (x, y) = ((b.x + 12.0) as u32, (b.y + b.h / 2.0) as u32);
        assert!(waiting.pixel(x, y).unwrap() != bare && empty.pixel(x, y).unwrap() != bare, "{l}");
    }
}

/// The switch's question takes the password's place; the list goes on afterwards.
#[test]
fn the_list_goes_on_after_a_question() {
    let mut r = Run::new(Island::new());
    r.i.control(crate::control::tests::state());
    r.open();
    r.i.go(PageId::Control);
    r.ms(400);
    r.press("Wi-Fi: show all");
    networks(&mut r);
    r.ms(400);
    let new = crate::control::wifi::tidy(crate::control::wifi::tests::list()).into_iter()
        .find(|n| n.needs() == crate::control::wifi::Needs::Password).unwrap();
    r.i.act(Action::Near(pages::control::Step::Network(new.ssid.clone())));
    r.ms(100);
    assert!(r.i.cx.control.wifi.hold);
    r.press("Wi-Fi");
    r.ms(100);
    r.press("Keep on");
    r.ms(100);
    assert!(!r.i.cx.control.wifi.hold);
    r.t += Duration::from_secs(5);
    r.step();
    assert!(!r.i.ask_near().is_empty());
}

/// Closing would call it off, and nobody would know.
#[test]
fn stays_open_while_a_device_is_paired() {
    let mut r = Run::new(Island::new());
    let mut s = crate::control::tests::state();
    s.radios.bluetooth = Some(true);
    r.i.control(s);
    r.open();
    r.i.go(PageId::Control);
    r.ms(400);
    r.press("Bluetooth: show all");
    devices(&mut r);
    r.ms(400);
    let new = crate::control::bluetooth::tests::list().into_iter().find(|d| !d.paired).unwrap().id;
    r.i.act(Action::Near(pages::control::Step::Device(new.clone())));
    r.i.set_pointer(None, r.t);
    r.ms(3000);
    assert_eq!(r.i.mode, Some(Mode::Open));
    r.i.bluetooth(crate::control::bluetooth::News::Done(new, Ok(())));
    r.ms(3000);
    assert_ne!(r.i.mode, Some(Mode::Open));
}

/// The ring beside "Searching": smooth, and only its own place is painted again.
#[test]
fn a_ring_turns_without_painting_the_page_again() {
    let mut r = Run::new(Island::new());
    r.i.control(crate::control::tests::state());
    r.open();
    r.i.go(PageId::Control);
    r.ms(400);
    r.i.cx.control.open = Some(crate::control::radio::Kind::Wifi);
    r.i.touch();
    r.ms(600);
    let (w, h) = r.i.win;
    let mut pm = Pixmap::new(w as u32, h as u32).unwrap();
    r.i.draw(&mut Painter::new(pm.as_mut(), 1.0, &mut r.text), true);
    assert_eq!(r.i.under.len(), 1);
    let mut frames = 0;
    for _ in 0..30 {
        let before = pm.clone();
        r.t += Duration::from_millis(16);
        if !r.step().redraw {
            continue;
        }
        frames += 1;
        assert!(r.i.only_moving);
        let (x, y, w, h) = r.i.draw(&mut Painter::new(pm.as_mut(), 1.0, &mut r.text), false);
        assert!(w <= 20.0 && h <= 20.0, "{w} x {h}");
        let wide = pm.width() as usize;
        let changed: Vec<usize> = before.pixels().iter().zip(pm.pixels()).enumerate().filter(|(_, (a, b))| a != b).map(|(i, _)| i).collect();
        assert!(!changed.is_empty());
        assert!(changed.into_iter().all(|i| (x..x + w).contains(&((i % wide) as f32)) && (y..y + h).contains(&((i / wide) as f32))));
    }
    assert!(frames >= 28, "{frames} of 30");
    // the same as when everything is painted
    let mut whole = Pixmap::new(pm.width(), pm.height()).unwrap();
    r.i.draw(&mut Painter::new(whole.as_mut(), 1.0, &mut r.text), true);
    assert!(whole.data() == pm.data());
    // there is a list: the page is painted once more, without the ring
    networks(&mut r);
    r.ms(5000);
    assert!(r.i.under.is_empty());
}

#[test]
fn pages_still_do_their_job() {
    let mut r = Run::new(Island::new());
    r.i.set_media(Some(media(true)));
    r.i.cx.meetings = vec![Meeting { title: "Team".into(), start: 1.0, end: 9e9, link: "https://a.b/c".into() }];
    events(&mut r, 1.0);
    r.open();
    r.i.go(PageId::Music);
    r.ms(400);
    assert_eq!(r.press("Pause"), Some(Outcome::Media(crate::model::MediaCmd::PlayPause)));
    assert!(r.i.hits.iter().all(|h| h.label != "Previous"), "the player can't go back");
    r.i.go(PageId::Focus);
    r.ms(400);
    r.press("Start");
    assert_eq!(r.i.cx.timer.left(r.t).map(f64::round), Some(1500.0));
    r.ms(100);
    r.press("Cancel");
    assert!(r.i.cx.timer.timer.is_none());
    r.i.go(PageId::Calendar);
    r.ms(400);
    assert_eq!(r.press("Join"), Some(Outcome::OpenUrl("https://a.b/c".into())));
    assert!(!r.i.expanded, "closes for the call");
}

#[test]
fn any_length_pause_and_pomodoro() {
    let mut r = Run::new(Island::new());
    let plan = Plan { focus: 60.0, short: 10.0, long: 30.0, rounds: 1 };
    r.i.set_plan(plan);
    r.open();
    r.i.go(PageId::Focus);
    r.ms(400);
    assert_eq!(drag(&mut r, "Length in minutes", 0.31), None);
    r.ms(50);
    r.press("Start");
    assert_eq!(r.i.cx.timer.length, 1200.0);
    r.ms(100);
    r.press("Pause");
    let left = r.i.cx.timer.left(r.t);
    r.ms(5000);
    assert_eq!(r.i.cx.timer.left(r.t), left);
    assert_eq!(r.i.frame_every(), None, "nothing moves while it is paused");
    r.press("Continue");
    r.ms(1000);
    assert!(r.i.cx.timer.left(r.t) < left);
    r.press("Cancel");
    r.ms(100);
    r.press("Pomodoro");
    r.ms(100);
    // its length is a setting: said once, when let go
    assert_eq!(drag(&mut r, "Length in minutes", 0.99), Some(Outcome::PomodoroFocus(60.0)));
    r.i.set_plan(plan);
    r.ms(100);
    r.press("Start");
    r.ms(100);
    r.press("Skip");
    assert_eq!(r.i.cx.timer.pomodoro().map(|p| p.phase), Some(Phase::LongBreak));
    // the next step begins by itself, and says so
    let (mut rang, end) = (None, r.t + Duration::from_secs(31));
    while r.t < end {
        r.t += Duration::from_millis(100);
        let s = r.step();
        assert_eq!(s.chime, s.notice.is_some());
        rang = rang.or(s.notice);
    }
    assert_eq!(rang.map(|n| (n.0, n.1)), Some(("Time to focus".into(), "Focus 1 of 1 · 1 minute".into())));
    assert_eq!(r.i.cx.timer.pomodoro().map(|p| p.phase), Some(Phase::Focus));
    assert_eq!(r.i.cx.timer.done_today(r.i.cx.time), 0, "skipped, not done");
    r.ms(61_000);
    assert_eq!(r.i.cx.timer.done_today(r.i.cx.time), 1);
}

#[test]
fn the_stopwatch_runs_in_the_pill_too() {
    let mut r = Run::new(Island::new());
    r.open();
    r.i.go(PageId::Focus);
    r.ms(400);
    r.press("Stopwatch");
    r.ms(50);
    r.press("Start");
    r.ms(2000);
    r.i.set_pointer(None, r.t);
    r.ms(2000);
    assert_eq!(r.i.mode, Some(Mode::Live));
    r.open();
    assert_eq!(r.i.page(), PageId::Focus);
    r.press("Stop");
    let s = r.i.cx.timer.stopwatch.read(r.t);
    assert!((4.0..6.5).contains(&s), "{s}");
    r.ms(1000);
    assert_eq!(r.i.cx.timer.stopwatch.read(r.t), s);
    r.press("Reset");
    r.ms(50);
    assert_eq!((r.i.cx.timer.stopwatch.read(r.t), r.i.frame_every()), (0.0, None));
}

#[test]
fn a_level_shows_over_an_open_page_and_goes_away_again() {
    let mut r = Run::new(Island::new());
    r.open();
    r.press("Next page");
    r.i.level("volume", 40.0, false);
    r.i.hud.as_mut().unwrap().until = r.t + HUD; // on our clock
    r.ms(800);
    assert_eq!(r.i.mode, Some(Mode::Hud));
    r.point(0.0, 100.0); // where the page was: not on the small pill
    r.ms(700);
    assert_eq!(r.i.mode, Some(Mode::Hud));
    for _ in 0..20 {
        r.ms(48);
        r.point(0.0, 100.0);
    }
    assert_eq!((r.i.mode, r.i.page()), (Some(Mode::Open), PageId::Music));
}

#[test]
fn sleeps_when_nothing_moves() {
    let mut r = Run::new(Island::new());
    let s = r.ms(500);
    assert!(s.wake > r.t + Duration::from_secs(20) && !s.redraw, "until the next minute");
    r.open();
    r.ms(500);
    r.step();
    let s = r.step();
    assert!(!s.redraw && !s.moving);
    assert!(s.wake <= r.t + Duration::from_secs(61), "the clock goes on");
    assert!(s.wake > r.t + Duration::from_millis(40));
}

#[test]
fn smaller_on_a_small_screen() {
    let mut r = Run::new(Island::new());
    r.i.max_w = 460.0;
    r.open();
    let (x, _, w, h, _) = r.i.pill_rect();
    assert_eq!(w, 460.0);
    assert!((h - HOME.1 * 460.0 / HOME.0).abs() < 0.4);
    for hit in &r.i.hits {
        assert!(hit.rect.x >= x && hit.rect.x + hit.rect.w <= x + w && hit.rect.y + hit.rect.h <= h, "{}", hit.label);
    }
    r.i.go(PageId::Focus);
    r.ms(400);
    r.press("Start");
    assert_eq!(r.i.cx.timer.length, 1500.0);
}

/// A page with a slider, for tests.
struct Slider(std::rc::Rc<std::cell::Cell<f64>>);

impl Page for Slider {
    fn id(&self) -> PageId {
        PageId::Control
    }
    fn draw(&mut self, ui: &mut Ui<Action>, _cx: &Cx, area: Rect) {
        let r = Rect::new(area.x, area.y, 200.0, 30.0);
        ui.slider(r, crate::ui::Axis::Horizontal, 0.5, None, WHITE, "Level", |v| Action::StartTimer(v as f64));
    }
    fn act(&mut self, a: Action, _cx: &mut Cx) -> Option<Outcome> {
        if let Action::StartTimer(v) = a {
            self.0.set(v);
        }
        None
    }
}

#[test]
fn a_slider_follows_the_pointer_everywhere() {
    let v = std::rc::Rc::new(std::cell::Cell::new(-1.0));
    let mut r = Run::new(Island::with_pages(vec![Box::new(Slider(v.clone()))]));
    r.open();
    assert_eq!(r.i.hits.len(), 2, "the slider and the gear: no arrows or dots with a single page");
    let at = r.i.hits.iter().find(|h| h.is_drag()).unwrap().rect;
    r.i.press(at.x + 50.0, at.y + 10.0, false, &mut r.text);
    assert!((v.get() - 0.25).abs() < 1e-3);
    r.i.set_pointer(None, r.t); // far outside, the button still down
    r.i.pull(at.x + 900.0, 700.0, &mut r.text);
    assert_eq!(v.get(), 1.0);
    r.ms(1500);
    assert!(r.i.expanded, "stays open while held");
    assert!(r.i.release(true).0);
    r.i.pull(at.x, at.y, &mut r.text);
    assert_eq!(v.get(), 1.0, "let go");
    r.ms(1500);
    assert!(!r.i.expanded);
}

#[test]
fn pinned_stays_and_is_not_forgotten_in_full_screen() {
    let mut r = Run::new(Island::new());
    r.i.toggle_pin();
    r.ms(3000); // the pointer is nowhere near
    assert_eq!(r.i.mode, Some(Mode::Open));
    r.i.click(1.0, 200.0, false);
    r.ms(600);
    assert_eq!(r.i.mode, Some(Mode::Open), "a click beside it");
    r.i.fullscreen = true;
    r.ms(600);
    assert_eq!(r.i.mode, None);
    r.i.fullscreen = false;
    r.ms(600);
    assert_eq!(r.i.mode, Some(Mode::Open));
    let s = r.step();
    assert!(s.wake > r.t + Duration::from_millis(40), "and sleeps");
    r.press("Unpin");
    r.ms(1500);
    assert_eq!(r.i.mode, Some(Mode::Idle));
}

#[test]
fn opened_by_a_shortcut_it_waits_for_the_pointer() {
    let mut r = Run::new(Island::new());
    r.i.toggle_open();
    r.ms(3000);
    assert_eq!(r.i.mode, Some(Mode::Open));
    r.point(0.0, 100.0);
    r.ms(200);
    r.i.set_pointer(None, r.t);
    r.ms(1500);
    assert_eq!(r.i.mode, Some(Mode::Idle));
    r.i.toggle_open();
    r.ms(500);
    r.i.toggle_open();
    r.ms(500);
    assert_eq!(r.i.mode, Some(Mode::Idle), "a second time closes it");
}

#[test]
fn takes_the_keyboard_only_for_a_field() {
    struct Board;
    impl Clip for Board {
        fn get(&mut self) -> Option<String> {
            None
        }
        fn set(&mut self, _: String) {}
    }
    let mut r = Run::new(Island::with_pages(vec![Box::new(pages::Typing::new()), Box::new(Slider(Default::default()))]));
    r.open();
    assert!(!r.i.wants_keyboard(), "opening is not enough");
    let press = |r: &mut Run, dx: f32, y: f32| {
        let x = r.i.win.0 / 2.0 + dx;
        r.i.press(x, y, false, &mut r.text);
        r.i.release(true).0
    };
    let field = |r: &mut Run, i: usize| r.i.fields()[i].text();
    let key = |r: &mut Run, k: Key, t: Option<&str>| r.i.key(&k, t, ModifiersState::empty(), &mut Board, &mut r.text);
    assert!(press(&mut r, 0.0, 65.0), "no click");
    assert!(r.i.wants_keyboard());
    key(&mut r, Key::Character("h".into()), Some("h"));
    r.i.input_method("i", true, &mut r.text);
    assert_eq!(field(&mut r, 0), "hi");
    assert!(press(&mut r, 0.0, 120.0));
    key(&mut r, Key::Character("x".into()), Some("x"));
    assert_eq!((field(&mut r, 0).as_str(), field(&mut r, 1).as_str()), ("hi", "x"), "one field at a time");
    // typing keeps it open with the pointer elsewhere; the caret blinks, no more
    r.i.set_pointer(None, r.t);
    r.ms(1000);
    let mut frames = 0;
    for _ in 0..200 {
        r.t += Duration::from_millis(10);
        frames += r.step().redraw as u32;
    }
    assert!(r.i.expanded);
    assert!((3..=5).contains(&frames), "{frames} frames in 2 s");
    let c = r.i.caret().unwrap();
    assert!(c.0 > 0.0 && c.1 > 90.0 && c.1 < 180.0, "{c:?}");
    // Esc gives the keyboard back
    key(&mut r, Key::Named(winit::keyboard::NamedKey::Escape), None);
    assert!(!r.i.wants_keyboard());
    r.ms(1500);
    assert!(!r.i.expanded);
    // another window takes it: closed, unless pinned
    for pinned in [false, true] {
        r.i.set_pointer(None, r.t); // it only opens when the pointer comes anew
        r.open();
        r.i.pinned = pinned;
        press(&mut r, 0.0, 65.0);
        r.i.lost_keyboard();
        assert_eq!((r.i.wants_keyboard(), r.i.expanded), (false, pinned));
        r.ms(500);
    }
    // so does another page
    press(&mut r, 0.0, 65.0);
    r.i.turn(1);
    assert!(!r.i.wants_keyboard());
}

/// The pages as pictures, in all themes: UI_GALLERY=/some/folder cargo test gallery -- --ignored
#[test]
#[ignore]
fn page_gallery() {
    let Some(dir) = std::env::var_os("UI_GALLERY").map(std::path::PathBuf::from) else { return };
    std::thread::scope(|s| crate::ui::theme::all().into_iter().for_each(|(name, th)| _ = s.spawn({ let dir = &dir; move || pages_in(dir, name, th) })));
}

/// Something like a wallpaper: an evening sky, and hills.
pub(super) fn wall(w: u32, h: u32) -> Pixmap {
    // (UI_PAPER: a picture of one's own in its place)
    if let Some(photo) = std::env::var_os("UI_PAPER") {
        return crate::model::picture_of(&image::open(photo).unwrap().to_rgba8(), w, h).unwrap();
    }
    let mut pm = Pixmap::new(w, h).unwrap();
    let mix = |a: [f32; 3], b: [f32; 3], k: f32| [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * k);
    let sky = [[24.0, 28.0, 84.0], [104.0, 62.0, 150.0], [240.0, 140.0, 120.0]];
    for (i, c) in pm.data_mut().chunks_exact_mut(4).enumerate() {
        let (x, y) = ((i as u32 % w) as f32 / w as f32, (i as u32 / w) as f32 / h as f32);
        let mut v = if y < 0.5 { mix(sky[0], sky[1], y * 2.0) } else { mix(sky[1], sky[2], y * 2.0 - 1.0) };
        for (from, dark) in [(0.62, 0.75), (0.8, 0.45)] {
            if y > from + 0.09 * (x * 9.0 + from * 20.0).sin() * (x * 4.0).cos() {
                v = mix([18.0, 14.0, 40.0], [120.0, 70.0, 150.0], dark - 0.3);
            }
        }
        c.copy_from_slice(&[v[0] as u8, v[1] as u8, v[2] as u8, 255]);
    }
    pm
}

/// The same as `App` does it: blurred, with the theme's colour over it.
pub(super) fn glass_over(wall: &Pixmap, part: crate::shell::Area, th: &Theme) -> Option<Glass> {
    let b = crate::glass::blurred(wall, part)?;
    Some((std::sync::Arc::new(crate::glass::clear(&b, th)?), (part.x, part.y)))
}

/// The notch opening, on its way to another page, and closing, frame by frame, as a strip of pictures:
/// UI_GALLERY=/some/folder cargo test motion_strip -- --ignored
#[test]
#[ignore]
fn motion_strip() {
    let Some(dir) = std::env::var_os("UI_GALLERY").map(std::path::PathBuf::from) else { return };
    let mut r = Run::new(Island::new());
    r.i.fixed_window = true;
    r.i.set_theme(Theme::of(Style::Glass, true));
    r.i.set_media(Some(media(true)));
    r.i.cx.battery = Some((0.84, false));
    cities(&mut r);
    r.i.control(crate::control::tests::state());
    r.i.open_last_page = true;
    let (w, h) = r.i.window_size();
    let (w, h) = (w as u32, h as u32);
    let wall = wall(w, h);
    r.i.set_glass(glass_over(&wall, crate::shell::Area { x: 0, y: 0, w: w as i32, h: h as i32 }, &r.i.theme));
    r.i.win = (w as f32, h as f32);
    let mut pm = Pixmap::new(w, h).unwrap();
    let mut film = |r: &mut Run, name: &str| {
        let mut all = Pixmap::new(w * 3, h * 5).unwrap();
        for i in 0..15 {
            r.t += Duration::from_millis(16);
            let step = r.step();
            if step.redraw {
                r.i.draw(&mut Painter::new(pm.as_mut(), 1.0, &mut r.text), false);
            }
            let at = ((i % 3) * w as i32, (i / 3) * h as i32);
            let plain = (tiny_skia::PixmapPaint::default(), tiny_skia::Transform::identity());
            all.draw_pixmap(at.0, at.1, wall.as_ref(), &plain.0, plain.1, None);
            all.draw_pixmap(at.0, at.1, pm.as_ref(), &plain.0, plain.1, None);
        }
        image::save_buffer(dir.join(format!("motion-{name}.png")), all.data(), all.width(), all.height(), image::ColorType::Rgba8).unwrap();
        for _ in 0..40 {
            r.t += Duration::from_millis(16);
            if r.step().redraw {
                r.i.draw(&mut Painter::new(pm.as_mut(), 1.0, &mut r.text), false);
            }
        }
    };
    film(&mut r, "pill");
    r.i.open_on(PageId::Home);
    film(&mut r, "open");
    r.i.go(PageId::Weather);
    film(&mut r, "page");
    r.i.close();
    film(&mut r, "close");
}

fn pages_in(dir: &std::path::Path, theme: &str, th: Theme) {
    let mut r = Run::new(Island::new());
    r.i.set_theme(th);
    let save = |r: &mut Run, name: &str| {
        let (w, h) = r.i.win;
        let mut pm = Pixmap::new(w as u32 * 2, h as u32 * 2).unwrap();
        pm.fill(tiny_skia::Color::from_rgba8(110, 130, 160, 255));
        if r.i.theme.style.is_clear() {
            let wall = wall(pm.width(), pm.height());
            let part = crate::shell::Area { x: 0, y: 0, w: pm.width() as i32, h: pm.height() as i32 };
            r.i.set_glass(glass_over(&wall, part, &r.i.theme));
            pm = wall;
        }
        r.i.paint(&mut Painter::new(pm.as_mut(), 2.0, &mut r.text), true);
        image::save_buffer(dir.join(format!("page-{theme}-{name}.png")), pm.data(), pm.width(), pm.height(), image::ColorType::Rgba8).unwrap();
    };
    r.open();
    for p in r.i.shown.clone() {
        r.i.go(p);
        r.ms(500);
        save(&mut r, &format!("{}-empty", p.key()));
    }
    let mut art = Pixmap::new(128, 128).unwrap();
    Painter::new(art.as_mut(), 1.0, &mut r.text).gradient_rect(0.0, 0.0, 128.0, 128.0, 0.0, (0.4, 0.2, 0.6), (1.0, 0.6, 0.3), 1.0);
    r.i.set_media(Some(MediaInfo { art: Some(std::sync::Arc::new(art)), ..media(true) }));
    let t = r.i.cx.time;
    let m = |title: &str, start: f64, link: &str| Meeting { title: title.into(), start: t + start, end: t + start + 1800.0, link: link.into() };
    r.i.cx.meetings = vec![m("Team meeting", -300.0, "https://a.b"), m("Review of the December report with everyone from the office", 600.0, "https://a.b"), m("Evening workout", 9000.0, "")];
    events(&mut r, t);
    cities(&mut r);
    r.i.cx.timer.start(r.t, 300.0);
    r.i.cx.battery = Some((0.84, false));
    r.i.volume(60.0, false, false);
    r.i.control(crate::control::tests::state());
    for p in r.i.shown.clone() {
        r.i.go(p);
        r.ms(500);
        save(&mut r, p.key());
    }
    r.i.go(PageId::Control);
    r.ms(400);
    r.press("Wi-Fi");
    r.ms(400);
    save(&mut r, "control-sure");
    r.press("Keep on");
    r.i.go(PageId::Water);
    for _ in 0..6 {
        r.i.cx.act(&Action::Drink);
    }
    r.i.cx.water.remind = true;
    r.i.cx.note.set(r.t, r.i.cx.time, |n| (n.note, n.on) = ("Mind your posture and rest your eyes".into(), true));
    r.ms(500);
    save(&mut r, "water-1200");
    r.i.go(PageId::Reminder);
    r.ms(500);
    save(&mut r, "reminder-on");
    r.press("Change the note");
    r.ms(500);
    save(&mut r, "reminder-edit");
    r.i.cx.note.set(r.t, r.i.cx.time, |n| n.on = false);
    r.i.stop_typing();
    r.i.go(PageId::Calendar);
    r.ms(500);
    save(&mut r, "calendar-day");
    r.press("Next month");
    r.ms(50);
    r.press(&crate::i18n::date(&crate::days::date(t + 20.0 * 86400.0)));
    r.ms(50);
    save(&mut r, "calendar-other");
    // six weeks, and what is on a day of the last one
    for _ in 0..2 {
        r.press("Previous month");
        r.ms(50);
    }
    let last = crate::days::from_key("2026-08-31").unwrap();
    r.i.cx.tasks.save(r.t, r.i.cx.time, None, "Hand in the report", None, Some(crate::days::at(last, 600)));
    r.press(&crate::i18n::date(&last));
    r.ms(50);
    save(&mut r, "calendar-six");
    r.i.go(PageId::Weather);
    r.ms(400);
    r.press("Another city");
    r.ms(100);
    save(&mut r, "weather-cities");
    r.press("Denpasar Selatan");
    r.ms(100);
    save(&mut r, "weather-loading");
    r.i.go(PageId::Prayer);
    r.ms(400);
    r.press("Times by hand");
    r.ms(100);
    save(&mut r, "prayer-hand");
    r.press("Cancel");
    let home = r.i.cx.places.home().unwrap().clone();
    let klang = crate::prayer::tests::city("Klang", "Klang", "Selangor", "MY");
    r.i.cx.places.set_home(r.t, klang.clone());
    r.i.touch();
    r.ms(100);
    save(&mut r, "prayer-loading");
    r.i.cx.places.set_home(r.t, crate::place::Place { code: "FR".into(), ..klang });
    r.i.touch();
    r.ms(100);
    save(&mut r, "prayer-elsewhere");
    r.i.cx.places.set_home(r.t, home);
    r.i.go(PageId::Tasks);
    let (now, t) = (r.t, r.i.cx.time);
    let list = [("Reply to client", None, Some(t + 7200.0)), ("Finish the report about the last quarter for everyone", None, Some(t - 4000.0)),
                ("Buy milk", None, None), ("Call grandma", Some(t + 90_000.0), None), ("Water the plants", None, Some(t + 2.0 * 86400.0))];
    for (text, start, due) in list {
        r.i.cx.tasks.save(now, t, None, text, start, due);
    }
    r.i.cx.act(&Action::TaskDone(3, true));
    r.i.cx.act(&Action::TaskDone(1, true));
    r.ms(500);
    save(&mut r, "tasks-list");
    r.press("More tasks");
    r.press("Change tasks");
    r.ms(100);
    save(&mut r, "tasks-pen");
    r.press("Edit");
    r.ms(100);
    save(&mut r, "tasks-form");
    r.press("Cancel");
    r.ms(50);
    r.i.go(PageId::Home);
    r.ms(500);
    save(&mut r, "home-daily");
    r.press("Work");
    (r.i.cx.load.processor, r.i.cx.load.memory) = (Some(0.37), Some(0.62));
    r.ms(300);
    save(&mut r, "home-work");
    r.press("Daily");
    r.ms(50);
    r.i.go(PageId::Music);
    r.i.cx.vinyl = false;
    r.ms(500);
    save(&mut r, "music-cover");
    r.i.cx.vinyl = true;
    r.i.go(PageId::Focus);
    r.i.cx.timer.start_pomodoro(r.t, "");
    for name in ["focus-round", "focus-break"] {
        r.ms(500);
        save(&mut r, name);
        r.i.cx.timer.skip(r.t);
    }
    r.i.cx.timer.pause(r.t);
    r.ms(500);
    save(&mut r, "focus-paused");
    let paused = r.i.cx.timer.timer.take();
    for (tab, name) in [(Tab::Timer, "focus-timer"), (Tab::Pomodoro, "focus-pomodoro"), (Tab::Stopwatch, "focus-stopwatch")] {
        r.i.cx.timer.tab = tab;
        r.i.cx.timer.stopwatch.toggle(r.t - Duration::from_millis(83_400));
        r.i.cx.timer.stopwatch.toggle(r.t);
        r.ms(500);
        save(&mut r, name);
    }
    r.i.cx.timer.stopwatch.clear();
    r.i.cx.timer.timer = paused;
    r.i.cx.meetings.clear();
    r.i.set_pointer(None, r.t);
    r.i.expanded = false;
    r.i.cx.timer.pause(r.t);
    r.i.cx.timer.skip(r.t);
    r.ms(900);
    save(&mut r, "small-pomodoro");
    r.i.cx.note.set(r.t, r.i.cx.time, |n| n.on = true);
    for k in [remind::Kind::Water, remind::Kind::Note, remind::Kind::Prayer(1), remind::Kind::PrayerSoon(3)] {
        r.i.cx.remind.snooze(k, r.i.cx.time - remind::SNOOZE);
        r.ms(900);
        save(&mut r, &format!("small-{k:?}"));
        r.i.event = None;
    }
    r.i.cx.water.remind = false;
    r.i.cx.note.set(r.t, r.i.cx.time, |n| n.on = false);
    for (name, alert, percent) in [("small-low", Alert::Low, 20), ("small-charging", Alert::Plugged, 64)] {
        r.i.battery(alert, Reading { percent, plugged: alert == Alert::Plugged, charging: alert == Alert::Plugged });
        r.i.hud.as_mut().unwrap().until = r.t + Duration::from_secs(9);
        r.ms(900);
        save(&mut r, name);
    }
    r.i.hud = None;
    r.i.cx.timer.cancel();
    for (name, start) in [("10", 595.0), ("5", 290.0), ("1", 30.0), ("begun", -5.0)] {
        r.i.cx.meetings = vec![Meeting { title: "Team meeting".into(), start: r.i.cx.time + start, end: r.i.cx.time + 3600.0, link: "https://a.b".into() }];
        r.ms(900);
        save(&mut r, &format!("small-meeting-{name}"));
    }
}

/// How much of the bar to the next meeting is filled, by its colour, in pixels.
fn filled(r: &mut Run, rgb: Rgb) -> usize {
    let (x, y, w, h, _) = r.i.pill_rect();
    let pm = r.draw();
    let near = |v: u8, c: f32| (v as f32 - c * 255.0).abs() < 12.0;
    (x as u32 + 32..(x + w) as u32 - 50)
        .filter(|&px| pm.pixel(px, (y + h / 2.0) as u32).is_some_and(|c| near(c.red(), rgb.0) && near(c.green(), rgb.1) && near(c.blue(), rgb.2)))
        .count()
}

#[test]
fn a_bar_leads_to_the_meeting() {
    let mut r = Run::new(Island::new());
    let t = r.i.cx.time;
    let m = |title: &str, start: f64, end: f64| Meeting { title: title.into(), start: t + start, end: t + end, link: "https://a.b".into() };
    // the first goes on for an hour more: it doesn't hide the next
    r.i.cx.meetings = vec![m("Long", -3600.0, 3600.0), m("Next", 601.0, 2400.0)];
    r.i.touch();
    r.ms(300);
    assert_eq!(r.i.mode, Some(Mode::Idle), "not yet");
    r.ms(1500);
    assert_eq!((r.i.mode, r.i.meeting().map(|e| e.title.as_str())), (Some(Mode::Live), Some("Next")));
    let (info, good) = (r.i.theme.info, r.i.theme.good);
    let mut last = filled(&mut r, info);
    for left in [450.0, 300.0, 150.0, 5.0] {
        r.i.epoch = Some((r.t, t + 601.0 - left));
        // it is painted again without anything else happening
        assert!((0..150).any(|_| { r.t += Duration::from_millis(16); r.step().redraw }), "{left}");
        let new = filled(&mut r, info);
        assert!(new > last + 10, "{left} s before: {last} -> {new}");
        last = new;
    }
    r.ms(8000);
    assert_eq!(filled(&mut r, info), 0);
    assert!(filled(&mut r, good) >= last, "full, and green");
}

/// The states of the Control Center, in all themes and in languages that need care:
/// UI_GALLERY=/some/folder cargo test control_gallery -- --ignored
#[test]
#[ignore]
fn control_gallery() {
    use crate::control::{bluetooth, fault::Fault, wifi};
    use crate::i18n;
    let Some(dir) = std::env::var_os("UI_GALLERY").map(std::path::PathBuf::from) else { return };
    let all = crate::ui::theme::all();
    for (lang, (theme, th)) in all.iter().map(|t| ("en", *t)).chain([("ar", all[0]), ("ru", all[3]), ("de", all[4])]) {
        i18n::choose(lang);
        let save = |r: &mut Run, name: &str| {
            let (w, h) = r.i.win;
            let mut pm = Pixmap::new(w as u32 * 2, h as u32 * 2).unwrap();
            pm.fill(tiny_skia::Color::from_rgba8(110, 130, 160, 255));
            if r.i.theme.style.is_clear() {
                pm = wall(pm.width(), pm.height());
                let part = crate::shell::Area { x: 0, y: 0, w: pm.width() as i32, h: pm.height() as i32 };
                r.i.set_glass(glass_over(&pm, part, &r.i.theme));
            }
            r.i.paint(&mut Painter::new(pm.as_mut(), 2.0, &mut r.text), true);
            // (only the notch: the window is wider)
            let (x, y, w, h, _) = r.i.pill_rect();
            let part = tiny_skia::IntRect::from_xywh((x * 2.0) as i32 - 20, y as i32, w as u32 * 2 + 40, h as u32 * 2 + 20).unwrap();
            let pm = pm.clone_rect(part).unwrap();
            image::save_buffer(dir.join(format!("control-{lang}-{theme}-{name}.png")), pm.data(), pm.width(), pm.height(), image::ColorType::Rgba8).unwrap();
        };
        let show = |name: &str| i18n::tf("control.list", &[("name", i18n::t(name))]);
        let mut r = Run::new(Island::new());
        r.i.set_theme(th);
        r.i.cx.battery = Some((0.84, false));
        control_open(&mut r);
        r.i.cx.control.state.devices = vec!["Studio Buds".into()];
        r.i.touch();
        r.ms(50);
        save(&mut r, "overview");
        sound(&mut r);
        save(&mut r, "overview-mic");
        r.i.arrows = Arrows::Bottom;
        r.i.touch();
        r.ms(50);
        save(&mut r, "arrows-below");
        r.i.arrows = Arrows::Sides;
        click(&mut r, i18n::t("control.edit"));
        r.frames(700);
        save(&mut r, "edit");
        carry(&mut r, i18n::t("control.lock"), (-120.0, -100.0), false);
        r.frames(300);
        save(&mut r, "edit-held");
        r.i.release(false);
        for t in ["control.lock", "control.vpn", "control.colour", "control.saver", "control.phone"] {
            r.press(&i18n::tf("control.remove", &[("name", i18n::t(t))]));
            r.ms(50);
        }
        r.frames(600);
        save(&mut r, "edit-shelf");
        let keep = r.i.cx.tiles.clone();
        r.i.cx.tiles = crate::pages::control::tiles(&["wifi 2x2", "media 4x1", "volume 2x1", "night_light 2x1", "energy_saver 2x1", "brightness 4x1", "power_mode 2x1", "microphone 2x1", "bluetooth 1x1", "airplane 1x1", "volume 1x3"].map(String::from));
        r.i.cx.control.state.quick.set(crate::control::quick::Switch::Night, true);
        r.i.set_media(Some(MediaInfo { art: None, ..media(true) }));
        click(&mut r, i18n::t("control.done"));
        r.frames(900);
        save(&mut r, "large");
        // names that are not ours, and have no end
        let state = r.i.cx.control.state.clone();
        let long = "Grandmother's Upstairs Network 5G Extended";
        r.i.cx.control.state.network = Some(long.into());
        r.i.cx.control.state.devices = vec!["Alexandra's Noise Cancelling Headphones".into()];
        r.i.cx.control.state.screens[0].name = "UltraWide Studio Display 34".into();
        r.i.cx.control.state.screens[0].built_in = false;
        r.i.set_media(Some(MediaInfo { title: "An Evening by the Sea, Remastered (Live at the Old Town Hall)".into(), artist: "The Long Named Orchestra of the North".into(), art: None, ..media(true) }));
        for (name, tiles) in [
            ("long", ["wifi 2x1", "bluetooth 2x1", "media 4x1", "brightness 4x1", "volume 2x1", "airplane 2x1", "captions 2x1", "nearby_sharing 2x1", "microphone 2x1"]),
            ("long-tall", ["wifi 2x2", "bluetooth 2x2", "media 2x2", "brightness 1x2", "volume 1x2", "brightness2 1x2", "", "", ""]),
        ] {
            r.i.cx.tiles = crate::pages::control::tiles(&tiles.map(String::from));
            r.i.touch();
            r.frames(700);
            save(&mut r, name);
        }
        (r.i.cx.tiles, r.i.cx.media) = (keep, None);
        r.i.cx.control.state = state;
        r.i.act(Action::Near(pages::control::Step::Tiles(pages::control::Tiles::Usual)));
        r.frames(600);
        let two = r.i.cx.control.state.screens.clone();
        r.i.cx.control.state.screens.push(crate::control::Screen { id: 9, ..two[1].clone() });
        r.i.touch();
        r.ms(50);
        save(&mut r, "overview-three");
        r.i.cx.control.state.screens.truncate(1);
        r.i.cx.control.sound.state.mic = Some(true);
        r.i.touch();
        r.ms(50);
        save(&mut r, "overview-one-screen");
        r.press(&show("control.sound"));
        r.ms(500);
        r.point(0.0, 160.0);
        r.ms(50);
        save(&mut r, "sound");
        r.i.roll(9.0, r.t);
        r.ms(50);
        save(&mut r, "sound-end");
        r.press(i18n::t("control.back"));
        r.ms(500);
        r.press(i18n::t("control.wifi"));
        r.ms(50);
        save(&mut r, "sure");
        r.press(i18n::t("control.keep"));
        r.ms(50);
        r.press(&show("control.wifi"));
        r.ms(500);
        r.i.ask_near();
        save(&mut r, "wifi-loading");
        r.ms(5000);
        networks(&mut r);
        r.point(0.0, 160.0);
        r.ms(50);
        save(&mut r, "wifi");
        r.press("Oak Street 12");
        r.ms(50);
        r.type_in("correct horse");
        r.ms(50);
        save(&mut r, "wifi-password");
        r.i.wifi(wifi::News::Joined(b"Oak Street 12".to_vec(), Err(Fault::WrongPassword)));
        enter(&mut r);
        r.ms(300);
        save(&mut r, "wifi-connecting");
        r.i.wifi(wifi::News::Joined(b"Oak Street 12".to_vec(), Err(Fault::WrongPassword)));
        r.ms(50);
        save(&mut r, "wifi-wrong");
        esc(&mut r);
        r.i.roll(9.0, r.t);
        r.ms(50);
        r.press("Campus-Secure");
        r.ms(50);
        save(&mut r, "wifi-enterprise");
        for (name, news) in [("wifi-hidden", Err(Fault::NotAllowed)), ("wifi-empty", Ok(Vec::new())), ("wifi-failed", Err(Fault::Other("The service has not been started.".into())))] {
            r.i.wifi(wifi::News::Seen(news));
            r.ms(50);
            save(&mut r, name);
        }
        r.press(i18n::t("control.back"));
        r.ms(500);
        r.press(&show("control.bluetooth"));
        r.ms(500);
        devices(&mut r);
        save(&mut r, "bluetooth");
        r.press("K380 Keyboard");
        let ask = |q| bluetooth::News::Question("id-K380 Keyboard".into(), q);
        for (name, q) in [("same", bluetooth::Question::Same("481516".into())), ("type", bluetooth::Question::Type("2342".into())), ("code", bluetooth::Question::Code)] {
            r.i.cx.control.bluetooth.question = None;
            r.i.touch();
            r.ms(50);
            r.i.bluetooth(ask(q));
            r.ms(50);
            save(&mut r, &format!("bluetooth-{name}"));
        }
        r.i.bluetooth(bluetooth::News::Done("id-K380 Keyboard".into(), Err(Fault::NotReady)));
        r.ms(50);
        save(&mut r, "bluetooth-not-ready");
        r.i.bluetooth(bluetooth::News::Seen { devices: Vec::new(), searching: false });
        r.ms(50);
        save(&mut r, "bluetooth-empty");
        r.i.cx.control.state.radios.bluetooth = Some(false);
        r.i.touch();
        r.ms(50);
        save(&mut r, "bluetooth-off");
    }
    i18n::choose("en");
}

#[test]
fn every_language_fits() {
    // (each beside the others: one after the other they take minutes)
    std::thread::scope(|s| crate::i18n::Lang::ALL.iter().for_each(|l| _ = s.spawn(|| language_fits(*l))));
}

/// The colour theme has its texts elsewhere, on narrower blocks.
#[test]
fn every_language_fits_on_the_blocks() {
    use crate::i18n;
    let fits = |l: i18n::Lang| {
        i18n::choose(l.code());
        let mut r = Run::new(Island::new());
        r.i.set_theme(Theme::of(Style::Colour, true));
        let t = r.i.cx.time;
        r.i.set_media(Some(media(true)));
        events(&mut r, t);
        cities(&mut r);
        r.i.control(crate::control::tests::state());
        r.open();
        let look = |r: &mut Run, page: PageId| {
            r.i.go(page);
            r.i.touch();
            r.ms(400);
            let screens: Vec<String> = r.i.cx.control.state.screens.iter().map(|s| s.name.clone()).collect();
            r.text.cut.retain(|s| !screens.contains(s));
            assert!(r.text.cut.is_empty(), "{} {page:?}: {:?}", l.code(), r.text.cut);
        };
        for work in [false, true] {
            r.i.cx.work = work;
            for p in r.i.shown.clone() {
                look(&mut r, p);
            }
        }
        r.i.cx.timer.start_pomodoro(r.t, "");
        for _ in 0..8 {
            look(&mut r, PageId::Focus);
            r.i.cx.timer.pause(r.t);
            look(&mut r, PageId::Focus);
            r.i.cx.timer.skip(r.t);
        }
    };
    std::thread::scope(|s| i18n::Lang::ALL.iter().for_each(|l| _ = s.spawn(|| fits(*l))));
}

fn language_fits(l: crate::i18n::Lang) {
    use crate::i18n;
    i18n::choose(l.code());
    let mut r = Run::new(Island::new());
    r.i.cx.battery = Some((0.84, false));
    r.open();
    let look = |r: &mut Run, what: &str| {
        for p in r.i.shown.clone() {
            r.i.go(p);
            r.ms(500);
            let screens: Vec<String> = r.i.cx.control.state.screens.iter().map(|s| s.name.clone()).collect();
            r.text.cut.retain(|s| !screens.contains(s)); // (not ours to shorten)
            assert!(r.text.cut.is_empty(), "{} {what} {p:?}: {:?}", l.code(), r.text.cut);
        }
    };
    look(&mut r, "empty");
    r.i.go(PageId::Tasks);
    r.ms(50);
    r.press(i18n::t("tasks.new"));
    r.ms(50);
    r.type_in("abc");
    for _ in 0..2 {
        // (the second time the first one has a day already)
        r.press_nth(i18n::t("more"), 0);
        r.ms(50);
        r.press_nth(i18n::t("more"), 3);
        r.ms(50);
    }
    assert!(r.text.cut.is_empty(), "{}: {:?}", l.code(), r.text.cut);
    r.press(i18n::t("tasks.save"));
    r.ms(50);
    r.press(i18n::t("tasks.change"));
    r.ms(50);
    r.press(i18n::t("tasks.edit"));
    r.ms(50);
    assert!(r.text.cut.is_empty(), "{}: {:?}", l.code(), r.text.cut);
    r.press(i18n::t("tasks.cancel"));
    r.i.go(PageId::Reminder);
    r.ms(50);
    r.press(i18n::t("reminder.change"));
    r.ms(500);
    assert!(r.text.cut.is_empty(), "{}: {:?}", l.code(), r.text.cut);
    r.press(i18n::t("done"));
    for (code, on) in [("ID", false), ("MY", true), ("FR", true)] {
        r.i.cx.places.set_home(r.t, crate::prayer::tests::city("Kuala Terengganu", "", "Terengganu", code));
        if on {
            r.i.cx.prayer.turn_on(r.t, r.i.cx.time);
        }
        r.i.go(PageId::Prayer);
        r.i.touch();
        r.ms(400);
        assert!(r.text.cut.is_empty(), "{} {code}: {:?}", l.code(), r.text.cut);
    }
    r.press(i18n::t("prayer.write"));
    r.ms(50);
    r.press(i18n::t("tasks.save"));
    r.ms(50);
    assert!(r.text.cut.is_empty(), "{}: {:?}", l.code(), r.text.cut);
    r.i.cx.act(&Action::Drink);
    r.i.cx.note.set(r.t, r.i.cx.time, |n| (n.on, n.minutes) = (true, 240));
    r.i.set_media(Some(media(true)));
    let t = r.i.cx.time;
    let m = |start: f64| Meeting { title: String::new(), start: t + start, end: t + start + 1800.0, link: "https://a.b".into() };
    r.i.cx.meetings = vec![m(-300.0), m(600.0), m(40_000.0)];
    events(&mut r, t);
    cities(&mut r);
    r.i.cx.timer.start(r.t, 1500.0);
    r.i.control(crate::control::tests::state());
    look(&mut r, "busy");
    add_on(&mut r, crate::addon::View { notices: Vec::new(), tabs: Vec::new(), blocks: Vec::new(), running: None, ..crate::addon::sample() });
    r.i.set_home(&["add-on medium".into()], &["add-on medium".into()]);
    r.i.go(PageId::Home);
    r.ms(500);
    assert!(r.text.cut.is_empty(), "{}: {:?}", l.code(), r.text.cut);
    for runs in [true, false] {
        let mut v = crate::addon::sample();
        v.running.as_mut().unwrap().bar.runs = runs;
        v.notices.clear();
        r.i.cx.addon.go("", Default::default());
        told(&mut r, v);
        r.ms(500);
        assert!(r.text.cut.is_empty(), "{}: {:?}", l.code(), r.text.cut);
    }
    r.i.cx.addon.set("", &Default::default());
    r.i.set_home(&[], &[]);
    r.i.go(PageId::Control);
    r.ms(400);
    r.text.cut.retain(|s| s != "DELL U2723QE"); // (a screen's own name: not ours to shorten)
    r.press(i18n::t("control.wifi"));
    r.ms(100);
    assert!(r.text.cut.is_empty(), "{}: {:?}", l.code(), r.text.cut);
    r.press(i18n::t("control.keep"));
    r.ms(50);
    every_list_fits(&mut r, l.code());
    r.i.go(PageId::Mirror);
    r.ms(600);
    for f in [crate::mirror::Fault::None, crate::mirror::Fault::NotAllowed, crate::mirror::Fault::Busy, crate::mirror::Fault::NoReader, crate::mirror::Fault::Other(String::new())] {
        r.i.mirror(crate::mirror::View::Starting);
        r.ms(50);
        r.i.mirror(crate::mirror::View::Failed(f.clone()));
        r.ms(50);
        assert!(r.text.cut.is_empty(), "{} {f:?}: {:?}", l.code(), r.text.cut);
    }
    r.i.go(PageId::Control);
    r.ms(600);
    captured(&mut r, "");
    assert!(r.text.cut.is_empty(), "{}: {:?}", l.code(), r.text.cut);
    captured(&mut r, "7");
    assert!(r.text.cut.is_empty(), "{}: {:?}", l.code(), r.text.cut);
    r.i.event = None;
    r.ms(600);
    r.i.cx.work = true;
    look(&mut r, "work");
    r.i.cx.work = false;
    r.i.cx.timer.start_pomodoro(r.t, "");
    for _ in 0..8 {
        look(&mut r, "cycle");
        r.i.cx.timer.pause(r.t);
        look(&mut r, "paused");
        r.i.cx.timer.skip(r.t);
    }
    r.i.cx.timer.cancel();
    r.i.cx.timer.stopwatch.toggle(r.t);
    r.i.cx.timer.stopwatch.toggle(r.t + Duration::from_secs(70));
    for tab in Tab::ALL {
        r.i.cx.timer.tab = tab;
        look(&mut r, "tabs");
    }
    r.i.cx.timer.tab = Tab::Timer;
    r.i.cx.timer.done = Some(r.t);
    look(&mut r, "done");
    r.i.cx.timer.done = None;
    r.i.set_pointer(None, r.t);
    r.ms(1500);
    for k in [remind::Kind::Water, remind::Kind::Note, remind::Kind::Prayer(1), remind::Kind::PrayerSoon(3)] {
        r.i.cx.remind.snooze(k, r.i.cx.time - remind::SNOOZE);
        r.ms(900);
        assert_eq!(r.i.mode, Some(Mode::Event));
        assert!(r.text.cut.is_empty(), "{} {k:?}: {:?}", l.code(), r.text.cut);
        r.i.event = None;
    }
    // a page's name ends before the battery's ring, on the longest day
    let longest = (0..366).map(|d| pages::day(t + d as f64 * 86400.0)).map(|d| r.text.width(&d, 10.5, false)).fold(0.0, f32::max);
    for p in PageId::ALL {
        let end = 30.0 + r.text.width(p.title(), 10.5, true);
        assert!(end + 8.0 < PAGE.0 / 2.0 - 20.0 - longest / 2.0 - 29.0, "{}: {}", l.code(), p.title());
    }
    // what the small pill says
    for s in [i18n::t("timer.done").to_string(), i18n::tf("meeting.in_min", &[("m", "10")])] {
        assert!(r.text.width(&s, 10.0, true) < COMPACT.0 - 48.0, "{}: {s}", l.code());
    }
    for s in [i18n::tf("meeting.in_min", &[("m", "10")]), i18n::t("meeting.now").into(), i18n::t("meeting.join").into()] {
        assert!(r.text.width(&s, 10.0, true) < COMPACT.0 - 55.0 - 40.0, "{}: no room for the bar beside {s}", l.code());
    }
    for p in [Phase::Focus, Phase::Break, Phase::LongBreak] {
        assert!(r.text.width(phase_word(p), 8.0, true) < COMPACT.0 - 51.0 - r.text.width("45:00", 10.5, true), "{}: {p:?}", l.code());
    }
    for k in ["battery.low", "battery.unplugged", "battery.charging", "battery.plugged"] {
        assert!(r.text.width(i18n::t(k), 10.0, true) < 290.0 - 134.0, "{}: {k}", l.code());
    }
}

/// Every state of the Control Center's lists.
fn every_list_fits(r: &mut Run, lang: &str) {
    use crate::control::{bluetooth, fault::Fault, wifi};
    use crate::i18n::{t, tf};
    let faults = [
        Fault::NotAllowed, Fault::WrongPassword, Fault::SavedPassword, Fault::NeedsSettings, Fault::OutOfReach, Fault::Refused, Fault::Code,
        Fault::NotReady, Fault::Other(String::new()),
    ];
    let fits = |r: &mut Run, what: &str| {
        r.i.touch();
        r.ms(50);
        let screens: Vec<String> = r.i.cx.control.state.screens.iter().map(|s| s.name.clone()).collect();
        r.text.cut.retain(|s| !screens.contains(s)); // (not ours to shorten)
        assert!(r.text.cut.is_empty(), "{lang} {what}: {:?}", r.text.cut);
    };
    r.i.cx.control.state.radios.bluetooth = Some(true);
    fits(r, "not connected");
    r.i.volume(40.0, false, false);
    sound(r);
    fits(r, "microphone");
    // all tiles in all their sizes, and what can be added
    r.i.cx.control.state.quick = crate::control::quick::Quick::all(true);
    let sizes = r.i.cx.tiles.clone();
    for size in 0..4 {
        for all in crate::pages::control::every(size) {
            r.i.cx.tiles = all;
            r.i.touch();
            r.ms(700);
            fits(r, &format!("size {size}"));
        }
    }
    r.i.cx.tiles = Vec::new();
    click(r, t("control.edit"));
    r.ms(700);
    for i in 0..4 {
        fits(r, &format!("shelf {i}"));
        if i < 3 {
            r.press(t("shell.next_page"));
            r.ms(400);
        }
    }
    r.i.cx.tiles = sizes;
    fits(r, "edit");
    click(r, t("control.done"));
    r.ms(700);
    fits(r, "done"); // (before the screens go, whose names may be cut)
    let two = r.i.cx.control.state.screens.clone();
    for n in 0..5 {
        r.i.cx.control.state.screens = (0..n).map(|i| crate::control::Screen { id: i, ..two[(i as usize).min(1)].clone() }).collect();
        r.i.touch();
        r.ms(50);
        // (the name of one that was there a moment ago is not ours to shorten either)
        r.text.cut.retain(|s| two.iter().all(|x| x.name != *s));
        fits(r, &format!("{n} screens"));
    }
    r.i.cx.control.state.screens = two;
    r.i.cx.control.sound.state.mic = Some(true);
    fits(r, "muted");
    r.i.cx.notifications = false;
    fits(r, "quiet");
    r.i.cx.notifications = true;
    r.press(&tf("control.list", &[("name", t("control.sound"))]));
    r.ms(500);
    r.point(0.0, 160.0);
    fits(r, "sound");
    r.i.roll(9.0, r.t);
    fits(r, "the end of it");
    r.i.sound(crate::control::sound::News(crate::control::sound::State::default(), None));
    fits(r, "no output");
    r.press(t("control.back"));
    r.ms(500);
    r.press(&tf("control.list", &[("name", t("control.wifi"))]));
    r.ms(500);
    fits(r, "loading");
    networks(r);
    fits(r, "networks");
    r.press("Oak Street 12");
    fits(r, "password");
    esc(r);
    for f in faults.clone() {
        for name in ["Oak Street 12", "Studio North"] {
            r.i.cx.control.wifi.fault = Some((name.into(), f.clone()));
            fits(r, &format!("{f:?}"));
        }
    }
    for list in [Ok(Vec::new()), Err(Fault::NotAllowed), Err(Fault::Other(String::new()))] {
        r.i.wifi(wifi::News::Seen(list));
        fits(r, "no list");
    }
    r.press(t("control.back"));
    r.ms(500);
    r.press(&tf("control.list", &[("name", t("control.bluetooth"))]));
    r.ms(500);
    devices(r);
    fits(r, "devices");
    r.press("K380 Keyboard");
    fits(r, "pairing");
    for q in [bluetooth::Question::Same("481516".into()), bluetooth::Question::Type("481516".into()), bluetooth::Question::Code] {
        r.i.bluetooth(bluetooth::News::Question("id-K380 Keyboard".into(), q.clone()));
        fits(r, &format!("{q:?}"));
        r.i.cx.control.bluetooth.question = None;
        fits(r, "asked");
    }
    for f in faults {
        r.i.cx.control.bluetooth.start("id-K380 Keyboard");
        r.i.bluetooth(bluetooth::News::Done("id-K380 Keyboard".into(), Err(f.clone())));
        fits(r, &format!("{f:?}"));
    }
    r.i.bluetooth(bluetooth::News::Seen { devices: Vec::new(), searching: false });
    fits(r, "no devices");
    r.i.cx.control.state.radios.bluetooth = Some(false);
    fits(r, "off");
    r.press(t("control.back"));
    r.ms(500);
}

/// A frame that only repaints what moves looks exactly like one painted whole.
#[test]
fn part_frames_match_whole_ones() {
    for (scale, max_w) in [(1.0f32, f32::INFINITY), (2.0, f32::INFINITY), (1.5, 460.0)] {
        for page in [PageId::Music, PageId::Focus, PageId::Water, PageId::Reminder, PageId::Prayer, PageId::Control] {
            let mut r = Run::new(Island::new());
            r.i.max_w = max_w;
            cities(&mut r);
            r.i.set_media(Some(media(true)));
            r.i.cx.timer.start(r.t, 60.0);
            r.i.cx.act(&Action::Drink);
            r.i.cx.note.set(r.t, r.i.cx.time, |n| n.on = true);
            r.open();
            r.i.go(page);
            r.ms(600);
            if page == PageId::Control {
                // a network it is connecting to, with something that turns
                control_open(&mut r);
                r.press("Wi-Fi: show all");
                r.ms(500);
                networks(&mut r);
                r.press("Studio North");
                r.ms(6000);
            }
            let size = |v: f32| (v * scale) as u32;
            let mut pm = Pixmap::new(size(r.i.win.0), size(r.i.win.1)).unwrap();
            r.i.draw(&mut Painter::new(pm.as_mut(), scale, &mut r.text), true);
            let before = pm.clone();
            let mut parts = 0;
            for _ in 0..60 {
                r.t += Duration::from_millis(50);
                if r.step().redraw {
                    let part = r.i.only_moving;
                    let d = r.i.draw(&mut Painter::new(pm.as_mut(), scale, &mut r.text), false);
                    parts += (part && d.3 < 200.0) as u32;
                    if part && parts % 5 == 1 {
                        let mut whole = Pixmap::new(pm.width(), pm.height()).unwrap();
                        r.i.draw(&mut Painter::new(whole.as_mut(), scale, &mut r.text), true);
                        let off: Vec<u8> = pm.data().iter().zip(whole.data()).map(|(a, b)| a.abs_diff(*b)).filter(|d| *d > 4).collect();
                        // (a round edge cut at the part's border may differ in a few pixels)
                        assert!(off.len() < 400 && off.iter().all(|d| *d < 60), "{page:?} at {scale}: {} {:?}", off.len(), off.iter().max());
                    }
                }
            }
            assert!(parts > 5, "{page:?} {parts}");
            assert!(pm.data() != before.data(), "something moved");
        }
    }
}

/// What is behind the record is painted once, not for every frame; and anew when the page changes.
#[test]
fn the_still_part_of_a_page_is_kept() {
    let mut r = Run::new(Island::new());
    r.play();
    r.open();
    r.i.go(PageId::Music);
    r.ms(600);
    let (w, h) = r.i.win;
    let mut pm = Pixmap::new(w as u32, h as u32).unwrap();
    let mut frame = |r: &mut Run| {
        r.t += Duration::from_millis(140); // (the wave goes on, too)
        assert!(r.step().redraw);
        let mut p = Painter::new(pm.as_mut(), 1.0, &mut r.text);
        r.i.draw(&mut p, false);
        p.changed.len()
    };
    frame(&mut r);
    assert_eq!(frame(&mut r), 4, "the wave, the record's label and the light on both its sides, each for itself");
    assert_eq!(r.i.beneath.len(), 3, "all of the record is kept as one, and the row with the times");
    let hits = r.i.hits.len();
    let kept: Vec<_> = r.i.beneath.iter().map(|b| b.what.data().as_ptr()).collect();
    for _ in 0..60 {
        assert_eq!(frame(&mut r), 4);
    }
    assert_eq!(kept, r.i.beneath.iter().map(|b| b.what.data().as_ptr()).collect::<Vec<_>>());
    assert_eq!(r.i.hits.len(), hits, "all can still be clicked");
    assert!(r.i.hits.iter().any(|h| h.label == t("music.progress")) && r.i.hits.iter().any(|h| h.label == t("shell.next_page")));
    r.i.touch();
    assert_eq!(frame(&mut r), 0, "all of it");
    assert!(r.i.beneath.is_empty());
}

/// The Music page with a plain cover, on a screen with 60 pictures a second.
fn playing() -> Run {
    let mut r = Run::new(Island::new());
    r.play();
    r.i.cx.vinyl = false;
    r.open();
    r.i.go(PageId::Music);
    r.ms(600);
    r.i.rhythm = Some(crate::rhythm::Rhythm { at: r.t, every: Duration::from_micros(16_667) });
    r
}

/// Run it as the app does, for so many milliseconds. Returns when frames came, and how much of the window
/// each painted (points).
fn frames_of(r: &mut Run, ms: u64) -> Vec<(Instant, f32)> {
    let mut pm = Pixmap::new(r.i.win.0 as u32, r.i.win.1 as u32).unwrap();
    let (end, mut all) = (r.t + Duration::from_millis(ms), Vec::new());
    while r.t < end {
        let s = r.step();
        if s.redraw {
            let d = r.i.draw(&mut Painter::new(pm.as_mut(), 1.0, &mut r.text), false);
            all.push((r.t, d.2 * d.3));
        }
        r.t = s.wake.max(r.t + Duration::from_millis(1));
    }
    all
}

/// Whenever it is looked, no more than the times come to the wave.
#[test]
fn only_the_times_come_to_the_wave() {
    for late in (0..1000).step_by(90) {
        let mut r = playing();
        r.t += Duration::from_millis(late);
        frames_of(&mut r, 100);
        let all = frames_of(&mut r, 2000);
        let more = all.iter().filter(|f| f.1 >= 7000.0).count();
        assert!((3..=6).contains(&more) && all.iter().all(|f| f.1 < 12_000.0), "{late} ms later: {more}");
    }
}

// (on Linux it has 15 frames a second)
#[cfg(windows)]
#[test]
fn the_wave_glides_with_the_screen() {
    let mut r = playing();
    frames_of(&mut r, 100);
    let all = frames_of(&mut r, 2000);
    assert!((119..=121).contains(&all.len()), "{} frames", all.len());
    for w in all.windows(2) {
        assert!((w[1].0 - w[0].0).abs_diff(Duration::from_micros(16_667)) < Duration::from_micros(50), "evenly");
    }
    // (the time that has gone and the one that is left change at moments of their own: three times each at most)
    let bar = all.iter().filter(|f| f.1 < 7000.0).count();
    assert!(bar >= all.len() - 6 && all.iter().all(|f| f.1 < 12_000.0), "only the bar, and each second its times: {bar}");
    // the record has every other picture; both have fewer when the battery is to last
    r.i.cx.vinyl = true;
    r.i.touch();
    assert!((59..=62).contains(&frames_of(&mut r, 2000).len()));
    r.i.cx.frugal = true;
    r.i.touch();
    assert!(frames_of(&mut r, 2000).len() <= 32);
}

#[cfg(windows)]
#[test]
fn a_pause_lets_the_wave_come_to_rest() {
    let mut r = playing();
    frames_of(&mut r, 1000);
    let now = r.t;
    if let Some(m) = &mut r.i.cx.media {
        (m.position, m.position_at, m.playing) = (m.position_now(now), now, false);
    }
    r.i.touch();
    let n = frames_of(&mut r, 1000).len();
    assert!((20..32).contains(&n), "for less than half a second: {n}");
    assert!(frames_of(&mut r, 3000).len() <= 1, "nothing to do any more");
    if let Some(m) = &mut r.i.cx.media {
        (m.position_at, m.playing) = (r.t, true);
    }
    r.i.touch();
    assert!(frames_of(&mut r, 1000).len() > 55);
}

/// Windows' "Animation effects" are off: it is open at once, and nothing glides; the times go on.
#[test]
fn nothing_moves_that_need_not() {
    let mut r = playing();
    r.i.fixed_window = true;
    r.i.close();
    r.ms(1000);
    r.i.cx.calm = true;
    r.i.open_on(PageId::Music);
    let s = r.step();
    assert!(s.redraw && !s.moving);
    let (w, h, _) = r.i.fitted(r.i.current());
    assert_eq!((r.i.cur[0], r.i.cur[1], r.i.alpha), (w, h, 1.0));
    frames_of(&mut r, 500);
    let all = frames_of(&mut r, 3000);
    assert!(all.len() <= 13, "{} looks", all.len());
    assert!((2..=6).contains(&all.iter().filter(|f| f.1 > 0.0).count()), "the two times, each second");
    r.i.turn(1);
    r.step();
    assert_eq!(r.i.slide, 0.0);
}

/// How long a frame of the Control Center takes while its tiles move, and while one plays:
/// cargo test --release tile_times -- --ignored --nocapture
#[test]
#[ignore]
fn tile_times() {
    for scale in [1.5f32, 2.0] {
        let mut r = Run::new(Island::new());
        control_open(&mut r);
        sound(&mut r);
        r.frames(600);
        let (w, h) = r.i.win;
        let mut pm = Pixmap::new((w * scale) as u32, (h * scale) as u32).unwrap();
        let mut run = |r: &mut Run, name: &str, n: usize, each: &mut dyn FnMut(&mut Run, usize)| {
            let mut all: Vec<f64> = Vec::new();
            for i in 0..n {
                each(r, i);
                r.t += Duration::from_millis(16);
                std::thread::sleep(Duration::from_millis(8));
                if r.step().redraw {
                    let t = Instant::now();
                    r.i.draw(&mut Painter::new(pm.as_mut(), scale, &mut r.text), false);
                    all.push(t.elapsed().as_secs_f64() * 1000.0);
                }
            }
            all.sort_by(f64::total_cmp);
            println!("scale {scale} {name:8} {:3} frames, middle {:5.2} ms, longest {:5.2} ms", all.len(), all[all.len() / 2], all[all.len() - 1]);
        };
        run(&mut r, "switch", 60, &mut |r, i| if i == 0 { _ = click(r, "Night light") });
        run(&mut r, "opens", 60, &mut |r, i| if i == 0 { _ = click(r, "Arrange the tiles") });
        let h = hit(&r, "Lock");
        let (x, y) = (h.x + 30.0, h.y + 30.0);
        r.i.press(x, y, false, &mut r.text);
        run(&mut r, "carry", 120, &mut |r, i| _ = r.i.pull(x + 200.0 * (i as f32 / 20.0).sin(), y - i as f32 * 1.5, &mut r.text));
    }
}

/// How long the parts of a frame take, after a pause like the ones between frames (the
/// processor slows down in them): cargo test --release frame_times -- --ignored --nocapture
#[test]
#[ignore]
fn frame_times() {
    let mut text = TextEngine::new();
    for scale in [1.0f32, 2.0] {
        let mut r = Run::new(Island::new());
        r.i.set_media(Some(media(true)));
        r.i.control(crate::control::tests::state());
        r.i.volume(40.0, false, false);
        r.open();
        let (w, h) = r.i.win;
        let mut pm = Pixmap::new((w * scale) as u32, (h * scale) as u32).unwrap();
        let mut time = |name: &str, f: &mut dyn FnMut(&mut Painter)| {
            for pause in [0, 16, 50] {
            let mut all: Vec<f64> = (0..30)
                .map(|_| {
                    std::thread::sleep(Duration::from_millis(pause));
                    let mut p = Painter::new(pm.as_mut(), scale, &mut text);
                    let t = Instant::now();
                    f(&mut p);
                    t.elapsed().as_secs_f64() * 1000.0
                })
                .collect();
            all.sort_by(f64::total_cmp);
            println!("scale {scale} pause {pause:2} {name:10} middle {:6.2} ms, longest {:6.2} ms", all[15], all[29]);
            }
        };
        let look = r.i.look(1.0, None, None);
        time("clear", &mut |p| p.clear((0.0, 0.0, w, h)));
        time("shadow", &mut |p| p.round_rect(4.0, -40.0, 702.0, 296.0, 46.0, BLACK, 0.05));
        time("shape", &mut |p| p.notch_shape(10.0, 0.0, 690.0, 247.0, 0.0, 40.0, look, NotchPart::All));
        time("cut", &mut |p| p.notch_shape(10.0, 0.0, 690.0, 247.0, 0.0, 40.0, look, NotchPart::Rim));
        for page in r.i.shown.clone() {
            r.i.page = page;
            time(page.key(), &mut |p| r.i.draw_open(p, 1.0));
        }
        r.i.page = PageId::Mirror;
        r.ms(600);
        let size = r.i.wants_camera(scale).unwrap();
        r.i.mirror(seen(size, 80));
        r.ms(100);
        time("mirror", &mut |p| {
            r.i.only_moving = true;
            r.i.draw(p, false);
        });
        r.i.page = PageId::Control;
        r.i.cx.control.open = Some(crate::control::radio::Kind::Wifi);
        r.ms(500);
        time("ring", &mut |p| {
            r.i.only_moving = true;
            r.i.draw(p, false);
        });
        networks(&mut r);
        r.ms(500);
        time("networks", &mut |p| r.i.draw_open(p, 1.0));
        r.i.cx.control.open = None;
        r.i.page = PageId::Music;
        time("faded", &mut |p| r.i.draw_open(p, 0.77));
        time("all", &mut |p| { r.i.draw(p, true); });
        time("moving", &mut |p| {
            r.i.only_moving = true;
            r.i.draw(p, false);
        });
        r.i.cur[0] -= 40.0;
        time("growing", &mut |p| { r.i.draw(p, true); });
    }
}

/// Goes on for `for_s` seconds, stepping only when asked to: the number of steps, and each mode
/// and width it came to rest at.
fn sleep_through(r: &mut Run, for_s: u64) -> (u32, Vec<(Option<Mode>, f32)>) {
    let end = r.t + Duration::from_secs(for_s);
    let (mut steps, mut seen) = (0, vec![]);
    while r.t < end {
        let s = r.step();
        steps += 1;
        let now = (r.i.mode, r.i.target[0]);
        if seen.last() != Some(&now) {
            seen.push(now);
        }
        r.t = s.wake.max(r.t + Duration::from_millis(4)).min(end);
    }
    (steps, seen)
}

#[test]
fn an_hour_at_rest() {
    let mut r = Run::new(Island::new());
    let (steps, seen) = sleep_through(&mut r, 3600);
    assert!(steps < 1200, "{steps} wake-ups");
    let widths: Vec<f32> = seen.iter().map(|s| s.1).collect();
    assert!(seen.iter().all(|s| s.0 == Some(Mode::Idle)));
    assert_eq!(widths[..4], [IDLE.0, SLIM.0, IDLE.0, SLIM.0]);
    assert!((20..=24).contains(&widths.len()), "a peek every five minutes: {}", widths.len());
}

#[test]
fn the_slim_pill_opens_too() {
    let mut r = Run::new(Island::new());
    sleep_through(&mut r, 400);
    r.ms(500);
    assert_eq!((r.i.pill_rect().2, r.i.pill_rect().3), SLIM);
    assert!(!r.i.near(100.0, 20.0) && r.i.near(240.0, 60.0));
    assert!(r.i.hit_pill(240.0, 0.0), "at the very top as well");
    r.point(0.0, 0.0);
    r.ms(100);
    assert_eq!(r.i.idle.face(), Face::Clock);
    r.ms(1500);
    assert_eq!(r.i.mode, Some(Mode::Open));
}

#[test]
fn hidden_at_rest_when_asked_so() {
    let mut r = Run::new(Island::new());
    r.i.clock = false;
    r.ms(1000);
    let s = r.step();
    assert!(!s.visible && s.wake > r.t + Duration::from_secs(1000));
    r.i.fullscreen = true;
    assert!(sleep_through(&mut r, 3600).1.iter().all(|s| s.0.is_none()), "no glances either");
}

#[test]
fn only_glances_over_a_full_screen_program() {
    let mut r = Run::new(Island::new());
    r.i.fullscreen = true;
    r.i.set_media(Some(media(true)));
    r.i.set_battery(Some((0.8, false)));
    let end = r.t + Duration::from_secs(3600);
    let (mut shown, mut what) = (0.0, vec![]);
    while r.t < end {
        let before = r.t;
        let s = r.step();
        assert!(matches!(r.i.mode, None | Some(Mode::Glance)));
        assert!(!r.i.hit_pill(240.0, 12.0) || r.i.mode.is_none(), "clicks go through");
        if let Some(g) = r.i.idle.glance() {
            if what.last() != Some(&g) {
                what.push(g);
            }
        }
        r.t = s.wake.max(r.t + Duration::from_millis(4));
        shown += if s.visible { (r.t - before).as_secs_f64() } else { 0.0 };
    }
    assert_eq!(what, [Glance::Time, Glance::Battery, Glance::Time, Glance::Battery, Glance::Time], "no timer runs");
    assert!((14.0..20.0).contains(&shown), "{shown} s in an hour");
    r.i.glances = false;
    assert!(sleep_through(&mut r, 3600).1.iter().skip(1).all(|s| s.0.is_none()));
}

#[test]
fn smiles_after_the_timer() {
    let mut r = Run::new(Island::new());
    r.i.cx.timer.start(r.t, 1.0);
    r.ms(1500);
    assert_eq!(r.i.mode, Some(Mode::Live));
    r.i.click(240.0, 12.0, false); // dismissed
    r.ms(500);
    assert_eq!((r.i.mode, r.i.idle.face()), (Some(Mode::Idle), Face::Eyes));
    r.ms(5000);
    assert_eq!(r.i.idle.face(), Face::Clock);
}

#[test]
fn a_light_pill_shows_on_white() {
    let mut r = Run::new(Island::new());
    r.i.set_theme(Theme::light());
    for open in [false, true] {
        if open {
            r.open();
        }
        r.ms(600);
        let pm = r.draw();
        let (x, y, w, h, _) = r.i.pill_rect();
        // on a white window: along the middle row and column
        let on_white = |px: u32, py: u32| pm.pixel(px, py).map_or(255, |p| p.red() as i32 + 255 - p.alpha() as i32);
        let inside = on_white((x + w / 2.0) as u32 - 50, (y + h / 2.0) as u32);
        let row = (y + h / 2.0) as u32;
        let side = ((x as u32 - 3)..(x as u32 + 3)).map(|px| on_white(px, row)).min().unwrap();
        let below = ((y + h) as u32 - 3..(y + h) as u32 + 3).map(|py| on_white((x + w / 2.0) as u32, py)).min().unwrap();
        assert!(inside > 230 && side < 225 && below < 225, "open {open}: {inside} {side} {below}");
    }
}

/// Pictures of the pill at rest, in all themes: UI_GALLERY=<folder> cargo test idle_gallery -- --ignored
#[test]
#[ignore]
fn idle_gallery() {
    let dir = std::env::var("UI_GALLERY").expect("UI_GALLERY: where to put the pictures");
    let mut all = Pixmap::new(6 * 960, 760).unwrap();
    all.fill(tiny_skia::Color::WHITE);
    for (col, (_, theme)) in crate::ui::theme::all().into_iter().enumerate() {
        for row in 0..12 {
            let mut r = Run::new(Island::new());
            r.i.set_theme(theme);
            r.i.set_battery(Some((0.82, true)));
            match row {
                0 => {}
                1..=4 => {
                    sleep_through(&mut r, 62);
                    match row {
                        2 => r.i.look_toward(Some((140.0, 60.0))),
                        3 => r.i.idle.cheer(r.t),
                        _ => {}
                    }
                    if row == 4 {
                        while r.i.idle.frame_every().is_none() {
                            r.t += Duration::from_millis(16);
                            r.step();
                        }
                        r.t += Duration::from_millis(32);
                    }
                }
                5 => drop(sleep_through(&mut r, 400)),
                6 | 7 => {
                    r.i.fullscreen = true;
                    sleep_through(&mut r, if row == 6 { 601 } else { 1201 });
                    r.t += Duration::from_millis(1);
                }
                8 => r.i.set_media(Some(media(true))),
                9 => r.i.cx.timer.start(r.t, 300.0),
                10 => {
                    r.i.level("volume", 60.0, false);
                    r.i.hud.as_mut().unwrap().until = r.t + Duration::from_secs(9);
                }
                _ => {
                    r.i.announce("Shortcut not available", "It is used by another program", "", "", &mut r.text);
                    r.i.event.as_mut().unwrap().until = r.t + Duration::from_secs(9);
                }
            }
            if row != 4 && row != 3 {
                r.ms(700);
            } else {
                r.step();
            }
            let mut pm = Pixmap::new(960, 126).unwrap();
            r.i.draw(&mut Painter::new(pm.as_mut(), 2.0, &mut r.text), true);
            let (x, y) = (col as i32 * 960 + if row % 2 == 1 { 240 } else { -240 }, row / 2 * 126);
            all.draw_pixmap(x, y, pm.as_ref(), &tiny_skia::PixmapPaint::default(), tiny_skia::Transform::identity(), None);
        }
    }
    all.save_png(format!("{dir}/idle.png")).unwrap();
}

#[test]
fn hangs_from_the_edge_without_a_gap() {
    for (top, corner) in [(0.0, 255), (3.0, 0)] {
        for theme in [Theme::dark(), Theme::light()] {
            let mut r = Run::new(Island::new());
            r.i.top = top;
            r.i.set_theme(theme);
            r.ms(500);
            let pm = r.draw();
            let (x, y, w, h, _) = r.i.pill_rect();
            assert_eq!((y, h), (top, IDLE.1));
            for px in [x + 1.0, x + w - 2.0] {
                assert!(pm.pixel(px as u32, 0).unwrap().alpha().abs_diff(corner) < 40, "gap {top}: the upper corner");
                assert!(pm.pixel(px as u32, (y + h) as u32 - 1).unwrap().alpha() < 90, "gap {top}: round below");
            }
        }
    }
}

/// Another theme while the page is open, moving or still growing: nothing of the old one stays.
#[test]
fn another_theme_at_once() {
    let all = crate::ui::theme::all();
    for page in [PageId::Control, PageId::Music, PageId::Water, PageId::Home] {
        for wait in [60, 900] {
            let look = |themes: &[Theme]| {
                let mut r = Run::new(Island::new());
                r.i.set_media(Some(media(false)));
                control_open(&mut r);
                r.i.go(page);
                r.i.cx.cassette = page == PageId::Music;
                r.i.touch();
                r.i.set_theme(themes[0]);
                // (one picture all the time: what is painted is what has changed)
                let mut pm = Pixmap::new(1, 1).unwrap();
                for t in themes {
                    r.i.set_theme(*t);
                    for _ in 0..wait / 16 {
                        r.t += Duration::from_millis(16);
                        let step = r.i.step(r.t);
                        let (w, h) = r.i.window_size();
                        if (pm.width(), pm.height()) != (w as u32, h as u32) {
                            pm = Pixmap::new(w as u32, h as u32).unwrap();
                            r.i.win = (w, h);
                            r.i.touch();
                        }
                        if step.redraw {
                            r.i.draw(&mut Painter::new(pm.as_mut(), 1.0, &mut r.text), false);
                        }
                    }
                }
                pm
            };
            for i in 0..all.len() {
                // (as it is when it was never another)
                let (other, same) = (look(&[all[(i + 1) % all.len()].1, all[i].1]), look(&[all[i].1, all[i].1]));
                // (the water moves, and may have been painted a few milliseconds later)
                let most = if page == PageId::Water { 16 } else { 8 };
                let off = other.data().iter().zip(same.data()).filter(|(a, b)| a.abs_diff(**b) > most).count();
                assert_eq!(off, 0, "{page:?} {} after {wait} ms", all[i].0);
            }
        }
    }
}

/// Every text is readable on the panel, from its top to its bottom.
#[test]
fn the_panel_is_readable() {
    let lum = |c: Rgb| [c.0, c.1, c.2].map(|v| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }).into_iter().zip([0.2126, 0.7152, 0.0722]).map(|(v, k)| v * k).sum::<f32>();
    for (name, th) in crate::ui::theme::all() {
        let mut r = Run::new(Island::new());
        r.i.set_theme(th);
        let (look, c) = (r.i.look(1.0, Some((1.0, 0.5, 0.2)), None), th.accents);
        assert!(th.style.is_clear() || (look.top, look.bottom) == (th.bg_top, th.bg_top), "{name}: one colour");
        for c in [BLUE, crate::draw::ORANGE, crate::draw::GREEN, th.accents.calendar] {
            let (back, on) = message_colours(&th, c);
            let k = (lum(back).max(lum(on)) + 0.05) / (lum(back).min(lum(on)) + 0.05);
            assert!(k >= 4.5, "{name}: a message in {c:?}: {k}");
        }
        for bg in [look.top, look.bottom] {
            for a in [th.text, th.dim, c.music, c.focus, c.water, c.prayer, c.tasks, c.calendar, c.shelf, c.income, c.expense, c.control] {
                let (a, b) = (lum(a), lum(bg));
                let k = (a.max(b) + 0.05) / (a.min(b) + 0.05);
                assert!(k >= 4.5, "{name}: {k}");
            }
        }
    }
}

/// The middle of a control, by its name.
fn middle(r: &Run, label: &str) -> (f32, f32, f32) {
    let b = r.i.hits.iter().find(|h| h.label == label).unwrap_or_else(|| panic!("no {label}")).rect;
    (b.x, b.w, b.y + b.h / 2.0)
}

#[test]
fn seeks_once_when_let_go() {
    use crate::model::MediaCmd;
    let mut r = Run::new(Island::new());
    let start = r.t;
    let song = |title: &str| MediaInfo { title: title.into(), playing: false, position_at: start, ..media(true) };
    r.i.set_media(Some(song("One")));
    r.open();
    r.i.go(PageId::Music);
    r.ms(500);
    let (x, w, y) = middle(&r, "Progress");
    let hold = |r: &mut Run| {
        assert_eq!(r.i.press(x + w * 0.2, y, false, &mut r.text), None);
        assert_eq!(r.i.pull(x + w * 0.5, y, &mut r.text), None, "nothing is sent on the way");
    };
    hold(&mut r);
    assert_eq!(r.i.cx.media.as_ref().unwrap().position, 70.0);
    let (held, what) = r.i.release(true);
    let Some(Outcome::Media(MediaCmd::Seek(to))) = what else { panic!("{what:?}") };
    assert!(held && (to - 110.0).abs() < 0.1, "{to}");
    assert!((r.i.cx.media.as_ref().unwrap().position - 110.0).abs() < 0.1, "shown at once");
    assert_eq!(r.i.release(true), (false, None));
    hold(&mut r);
    assert_eq!(r.i.release(false), (true, None), "the touch was called off");
    hold(&mut r);
    r.i.set_media(Some(song("Two")));
    assert_eq!(r.i.release(true), (true, None), "another song by now");
    r.i.set_media(Some(MediaInfo { can_seek: false, ..song("Three") }));
    r.ms(100);
    assert!(r.i.hits.iter().all(|h| h.label != "Progress"));
}

#[test]
fn sets_the_volume() {
    use crate::volume::Set;
    let mut r = Run::new(Island::new());
    r.i.set_media(Some(media(true)));
    r.open();
    r.i.go(PageId::Control);
    r.ms(500);
    assert!(r.i.hits.iter().all(|h| h.label != "Volume"), "the system does not say");
    r.i.volume(40.0, true, true);
    r.ms(100);
    assert_eq!(r.i.mode, Some(Mode::Open), "the page shows it: no level bar");
    assert_eq!(r.press("Unmute"), Some(Outcome::Volume(Set { level: None, muted: Some(false) })));
    r.i.volume(40.0, true, true);
    r.ms(100);
    let h = r.i.hits.iter().find(|h| h.label == "Volume").unwrap().rect;
    let Some(Outcome::Volume(s)) = r.i.press(h.x + h.w / 2.0, h.y + h.h * 0.25, false, &mut r.text) else { panic!() };
    assert!((s.level.unwrap() - 75.0).abs() < 1.0 && s.muted == Some(false), "{s:?}");
    r.i.volume(20.0, false, true); // an answer to an older place
    assert!(r.i.cx.volume.is_some_and(|v| (v.0 - 0.75).abs() < 0.01 && !v.1));
    assert_eq!(r.i.release(true), (true, None));
    r.i.volume(20.0, false, true);
    assert_eq!(r.i.cx.volume, Some((0.2, false)));
    // the music page has none: the keys show the level bar there, and then the page is back
    r.i.go(PageId::Music);
    r.ms(500);
    assert!(r.i.hits.iter().all(|h| !["Volume", "Mute", "Unmute"].contains(&h.label.as_ref())));
    r.i.volume(30.0, false, true);
    assert!(r.i.hud.is_some());
    r.ms(3000);
    assert_eq!((r.i.mode, r.i.page()), (Some(Mode::Open), PageId::Music));
    r.i.hud = None;
    r.i.go(PageId::Focus);
    r.ms(500);
    r.i.volume(30.0, false, true);
    assert!(r.i.hud.is_some());
}

#[test]
fn the_record_turns_only_while_it_plays() {
    let mut r = Run::new(Island::new());
    r.open();
    r.i.go(PageId::Music);
    let look = |r: &mut Run| {
        let pm = r.draw();
        let (x, _, _, _, _) = r.i.pill_rect();
        (30..190u32).map(|i| pm.pixel(x as u32 + i, 60).unwrap().red()).collect::<Vec<_>>()
    };
    let mut moved = |playing: bool, vinyl: bool| {
        r.i.cx.vinyl = vinyl;
        r.i.set_media(Some(media(playing)));
        r.ms(600);
        let before = look(&mut r);
        r.frames(500);
        before != look(&mut r)
    };
    assert!(moved(true, true));
    assert!(!moved(false, true));
    assert!(!moved(true, false));
}

#[test]
fn a_reminder_with_buttons() {
    let mut r = Run::new(Island::new());
    r.i.cx.water.remind = true;
    r.i.cx.water.every = 60.0;
    r.i.cx.water.rung(r.i.cx.time);
    r.i.cx.remind.hours = remind::Hours { from: 0, to: 0 };
    r.ms(59_000);
    assert_eq!(r.i.mode, Some(Mode::Idle));
    r.ms(2000);
    assert_eq!(r.i.mode, Some(Mode::Event));
    r.press("Drink");
    r.ms(500);
    assert_eq!((r.i.cx.water.today(r.i.cx.time), r.i.mode), (200, Some(Mode::Idle)));
    r.ms(60_000);
    r.press("Snooze");
    r.i.cx.water.remind = false;
    r.ms(500);
    assert_eq!(r.i.mode, Some(Mode::Idle));
    // two at once: one after the other, each until it is dealt with or half a minute is over
    r.i.cx.remind.snooze(remind::Kind::Note, r.i.cx.time - remind::SNOOZE);
    r.i.cx.remind.snooze(remind::Kind::Water, r.i.cx.time - remind::SNOOZE);
    r.ms(500);
    r.press("Drink");
    r.ms(500);
    assert_eq!(r.i.mode, Some(Mode::Event));
    r.ms(28_000);
    r.point(0.0, 12.0);
    r.ms(10_000);
    assert_eq!(r.i.mode, Some(Mode::Event), "someone is reading it");
    r.i.set_pointer(None, r.t);
    r.ms(4000);
    assert_eq!(r.i.mode, Some(Mode::Idle));
    assert_eq!(r.i.cx.water.today(r.i.cx.time), 400);
}

#[test]
fn a_reminder_waits_while_someone_types() {
    let mut r = Run::new(Island::new());
    r.open();
    r.i.go(PageId::Reminder);
    r.ms(400);
    r.press("Change the note");
    r.ms(50);
    r.i.cx.remind.snooze(remind::Kind::Water, r.i.cx.time - remind::SNOOZE);
    r.type_in("Sit");
    r.ms(500);
    assert_eq!(r.i.mode, Some(Mode::Open));
    click(&mut r, "Done");
    r.ms(500);
    assert_eq!((r.i.cx.note.text().as_str(), r.i.mode), ("Sit", Some(Mode::Event)));
    r.press("Drink");
    r.ms(500);
    // it counts from when it is turned on
    r.press("Reminder");
    assert_eq!(r.i.cx.note.next().map(|n| (n - r.i.cx.time).round()), Some(1800.0));
}

pub(super) struct NoClip;
impl Clip for NoClip {
    fn get(&mut self) -> Option<String> {
        None
    }
    fn set(&mut self, _: String) {}
}

#[test]
fn a_task_from_writing_to_deleting() {
    let mut r = Run::new(Island::new());
    r.open();
    r.i.go(PageId::Tasks);
    let press = |r: &mut Run, label: &str| {
        r.ms(50);
        let out = r.press(label);
        r.ms(50);
        out
    };
    r.ms(400);
    press(&mut r, "New task");
    press(&mut r, "Save"); // nothing is written yet
    r.type_in("Write the report");
    r.press_nth("More", 1); // due: the next full hour
    press(&mut r, "Save");
    let task = |r: &Run| r.i.cx.tasks.list(r.i.cx.time).first().map(|t| (*t).clone()).unwrap();
    let due = task(&r).due.unwrap();
    assert!(due > r.i.cx.time && due <= r.i.cx.time + 3600.0 && due % 3600.0 == 0.0);
    press(&mut r, "Change tasks");
    press(&mut r, "Edit");
    assert_eq!(r.i.typing_in().unwrap().text(), "Write the report");
    r.type_in(" now");
    r.press_nth("More", 1); // a day later
    r.i.key(&Key::Named(winit::keyboard::NamedKey::Enter), None, ModifiersState::empty(), &mut NoClip, &mut r.text);
    assert_eq!((task(&r).text.as_str(), task(&r).due), ("Write the report now", Some(due + 86400.0)));
    press(&mut r, "Change tasks");
    press(&mut r, "Write the report now");
    assert!(task(&r).done.is_some());
    press(&mut r, "Write the report now");
    assert!(task(&r).done.is_none());
    press(&mut r, "Focus"); // (the page's dot has that name, too: it comes last)
    r.ms(400);
    assert_eq!((r.i.page(), r.i.cx.timer.name.as_str()), (PageId::Focus, "Write the report now"));
    r.i.go(PageId::Tasks);
    r.ms(400);
    press(&mut r, "Change tasks");
    press(&mut r, "Delete");
    assert!(r.i.cx.tasks.list(r.i.cx.time).is_empty());
}

/// Search opens one of them, and what was half written there is kept.
#[test]
fn a_task_opens_from_search() {
    use crate::pages::tasks::Do;
    let mut r = Run::new(Island::new());
    let (now, time) = (r.i.cx.now, r.i.cx.time);
    let id = r.i.cx.tasks.save(now, time, None, "Call Mira", None, None);
    r.i.cx.tasks.set_done(now, time - 3.0 * 86400.0, id, true);
    r.i.from_widget(Action::Tasks(Do::New));
    r.ms(400);
    r.type_in("Buy tea");
    r.i.from_widget(Action::Tasks(Do::Edit(id)));
    r.ms(400);
    assert_eq!(r.i.page(), PageId::Tasks);
    assert_eq!(r.i.typing_in().unwrap().text(), "Call Mira");
    assert_eq!(r.i.cx.tasks.list(r.i.cx.time).iter().map(|t| t.text.as_str()).collect::<Vec<_>>(), ["Buy tea"]);
    r.i.from_widget(Action::TaskDone(id, false));
    assert!(r.i.cx.tasks.get(id).unwrap().done.is_none());
}

/// What is to be done is on its own page: the calendar only says how much that is, on that day.
#[test]
fn the_calendar_has_events_and_only_counts_the_tasks() {
    let mut r = Run::new(Island::new());
    let day = crate::days::from_key("2026-10-14").unwrap();
    for (text, done) in [("Dentist", false), ("Post", false), ("Bread", true)] {
        r.i.cx.tasks.save(r.t, r.i.cx.time, None, text, None, Some(crate::days::at(day, 540)));
        let id = r.i.cx.tasks.on(day).find(|t| t.0.text == text).unwrap().0.id;
        r.i.cx.tasks.set_done(r.t, r.i.cx.time, id, done);
    }
    r.open();
    r.i.go(PageId::Calendar);
    r.ms(400);
    assert_eq!(r.i.wants_month(false), crate::days::from_key("2026-09-01"));
    assert!(r.i.hits.iter().all(|h| !h.label.contains("task")), "nothing today");
    r.press("Next month");
    r.ms(50);
    assert_eq!(r.i.wants_month(false), crate::days::from_key("2026-10-01"));
    r.press(&crate::i18n::date(&day));
    r.ms(50);
    r.press("2 tasks");
    r.ms(400);
    assert_eq!(r.i.page(), PageId::Tasks);
    r.i.go(PageId::Calendar);
    r.ms(400);
    assert_eq!(r.i.wants_month(false), crate::days::from_key("2026-09-01"), "today again");
    r.i.arrange_pages(&[], &["tasks".into()], "");
    r.press("Next month");
    r.ms(50);
    r.press(&crate::i18n::date(&day));
    r.ms(50);
    assert!(r.i.hits.iter().all(|h| h.label != "2 tasks"), "there is no such page");
}

/// Home as it is and while it is arranged, the tasks and the calendar, in all themes (UI_LOOK, UI_PAPER):
/// UI_GALLERY=/some/folder cargo test home_gallery -- --ignored
#[test]
#[ignore]
fn home_gallery() {
    let Some(dir) = std::env::var_os("UI_GALLERY").map(std::path::PathBuf::from) else { return };
    std::thread::scope(|s| crate::ui::theme::all().into_iter().for_each(|(name, th)| _ = s.spawn({ let dir = &dir; move || {
        let mut r = Run::new(Island::new());
        r.i.fixed_window = true;
        r.i.set_theme(th);
        let save = |r: &mut Run, what: &str| {
            r.i.win = r.i.window_size();
            r.frames(700);
            let mut pm = wall((r.i.win.0 * 1.5) as u32, (r.i.win.1 * 1.5) as u32);
            let part = crate::shell::Area { x: 0, y: 0, w: pm.width() as i32, h: pm.height() as i32 };
            if th.style.is_clear() {
                r.i.set_glass(glass_over(&pm, part, &th));
            }
            // (the small pictures come a few at a time)
            (0..6).for_each(|_| r.i.paint(&mut Painter::new(pm.clone().as_mut(), 1.5, &mut r.text), true));
            r.i.paint(&mut Painter::new(pm.as_mut(), 1.5, &mut r.text), true);
            image::save_buffer(dir.join(format!("{name}-{what}.png")), pm.data(), pm.width(), pm.height(), image::ColorType::Rgba8).unwrap();
        };
        let mut art = Pixmap::new(300, 300).unwrap();
        let mut p = Painter::new(art.as_mut(), 1.0, &mut r.text);
        p.gradient_rect(0.0, 0.0, 300.0, 300.0, 0.0, (0.25, 0.16, 0.45), (0.95, 0.52, 0.35), 1.0);
        p.circle(190.0, 130.0, 60.0, (1.0, 0.85, 0.6), 1.0);
        r.i.set_media(Some(MediaInfo { art: Some(std::sync::Arc::new(art)), ..media(true) }));
        cities(&mut r);
        r.i.cx.battery = Some((0.84, false));
        (r.i.cx.load.processor, r.i.cx.load.memory) = (Some(0.37), Some(0.62));
        r.open();
        r.i.go(PageId::Home);
        save(&mut r, "home");
        click(&mut r, "Arrange the tiles");
        save(&mut r, "home-edit");
        carry(&mut r, "Water", (-250.0, 40.0), false);
        save(&mut r, "home-carry");
        r.i.release(false);
        click(&mut r, "Work");
        click(&mut r, "Done");
        save(&mut r, "work-empty");
        r.i.go(PageId::Tasks);
        save(&mut r, "tasks-empty");
        r.i.go(PageId::Calendar);
        save(&mut r, "calendar-empty");
        let t = r.i.cx.time;
        for (i, text) in ["Finish the report", "Buy milk", "Call grandma", "Water the plants", "Book the train"].into_iter().enumerate() {
            r.i.cx.tasks.save(r.t, t, None, text, None, (i < 3).then_some(t + 3600.0 * (i as f64 + 1.0)));
        }
        save(&mut r, "calendar");
        r.i.go(PageId::Tasks);
        save(&mut r, "tasks");
        r.i.go(PageId::Home);
        save(&mut r, "work");
    } })));
}

/// Home is a row of widgets that everyone chooses: moved, resized, taken out and added; one for every day, one for work.
#[test]
fn home_is_arranged() {
    let mut r = Run::new(Island::new());
    r.i.fixed_window = true;
    r.open();
    r.i.win = r.i.window_size();
    r.i.go(PageId::Home);
    r.frames(700);
    let (usual, month) = (r.i.pill_rect(), crate::i18n::t("widget.month"));
    let list = |o: Option<Outcome>| match o { Some(Outcome::Home(work, all)) => (work, all), o => panic!("{o:?}") };
    click(&mut r, "Arrange the tiles");
    r.frames(700);
    let wide = r.i.pill_rect();
    assert!(wide.3 > usual.3 + 80.0 && r.i.hits.iter().all(|h| h.label != "+200 ml"), "nothing on them can be pressed now");
    // it is full: nothing more can be added, nor made larger
    let full = |r: &mut Run, label: &str| { let h = hit(r, label); let (x, y) = (h.x + h.w / 2.0, h.y + h.h / 2.0); r.i.press(x, y, false, &mut r.text); r.i.release(true).1 };
    assert!(matches!(full(&mut r, "Clock"), Some(Outcome::Say(_))) && matches!(full(&mut r, "Resize Water"), Some(Outcome::Say(_))));
    assert_eq!(list(click(&mut r, "Remove Water")), (false, vec!["music medium".into(), "month small".into(), "weather small".into()]));
    r.frames(600);
    // pressed it goes to the end, dragged to where it is let go
    let out = full(&mut r, "Clock");
    assert_eq!(list(out).1.last().unwrap(), "clock small");
    r.frames(600);
    let out = carry(&mut r, "Clock", (-900.0, 0.0), true);
    assert_eq!(list(out).1, ["clock small", "music medium", "month small", "weather small"]);
    // its corner, and out of the row
    let out = full(&mut r, "Resize Music");
    assert_eq!(list(out).1[1], "music small");
    r.frames(400);
    let out = carry(&mut r, "Resize Music", (150.0, 0.0), true);
    assert_eq!(list(out).1[1], "music medium");
    let out = carry(&mut r, month, (0.0, 260.0), true);
    assert_eq!(list(out).1, ["clock small", "music medium", "weather small"]);
    // called off: as it was
    carry(&mut r, "Clock", (400.0, 0.0), false);
    r.i.release(false);
    r.frames(400);
    assert_eq!(super::super::pages::home::written(&r.i.cx.home[0]), ["clock small", "music medium", "weather small"]);
    // the other one is its own
    assert_eq!(click(&mut r, "Work"), Some(Outcome::Work(true)));
    r.frames(300);
    assert_eq!(list(click(&mut r, "Remove Computer")).0, true);
    click(&mut r, "Done");
    r.frames(700);
    assert!((r.i.pill_rect().3 - usual.3).abs() < 1.0);
    click(&mut r, "Daily");
    r.frames(300);
    let tile = |r: &Run, name: &str| r.i.hits.iter().any(|h| h.label == name && h.rect.h > 100.0);
    assert!(tile(&r, "Weather") && !tile(&r, "Water"), "{:?}", r.i.hits.iter().map(|h| h.label.clone()).collect::<Vec<_>>());
}

#[test]
fn choosing_a_city() {
    use crate::online::{Answer, Ask};
    use crate::place::Place;
    let mut r = Run::new(Island::new());
    r.open();
    r.i.go(PageId::Weather);
    r.ms(400);
    assert!(r.i.asks().is_empty(), "nothing is asked before there is a city");
    let caret = r.i.pages.iter_mut().find(|p| p.id() == PageId::Weather).unwrap();
    caret.fields(&r.i.cx)[0].focus(true);
    r.type_in("Ubud");
    r.i.key(&Key::Named(winit::keyboard::NamedKey::Enter), None, ModifiersState::empty(), &mut NoClip, &mut r.text);
    assert_eq!(r.i.asks(), [Ask::Find("Ubud".into())]);
    let ubud = Place { name: "Ubud".into(), lat: -8.5, lon: 115.0, zone: "Asia/Makassar".into(), ..Place::default() };
    r.i.cx.answer(Answer::Found("Ubu".into(), Ok(Vec::new())));
    r.i.cx.answer(Answer::Found("Ubud".into(), Ok(vec![ubud.clone()])));
    r.i.touch();
    r.ms(50);
    r.press("Keep with a star");
    r.ms(50);
    r.press("Ubud");
    r.ms(50);
    assert_eq!((r.i.cx.places.home(), r.i.cx.places.starred(&ubud)), (Some(&ubud), true));
    assert_eq!(r.i.asks(), [Ask::Weather(ubud.clone())]);
    assert!(r.i.asks().is_empty(), "once");
    r.i.cx.answer(Answer::Weather(ubud, Err("no connection".into())));
    r.i.touch();
    r.ms(50);
    r.press("Try again");
    assert_eq!(r.i.asks().len(), 1);
}

#[test]
fn prayer_times() {
    let mut r = Run::new(Island::new());
    cities(&mut r);
    r.open();
    r.i.go(PageId::Prayer);
    r.ms(400);
    r.press("Times by hand");
    r.ms(50);
    r.i.key(&Key::Character("a".into()), None, ModifiersState::CONTROL, &mut NoClip, &mut r.text);
    r.type_in("5:00 12:00");
    r.press("Save");
    r.ms(50);
    assert!(r.i.cx.prayer.hand().is_none(), "not five");
    r.type_in(" 15:00 18:00 19:00");
    r.press("Save");
    r.ms(50);
    assert_eq!(r.i.cx.prayer.hand(), Some([300, 720, 900, 1080, 1140]));
    r.i.cx.prayer.sounding = true;
    r.i.touch();
    r.ms(50);
    assert_eq!(r.press("Stop"), Some(Outcome::Silence));
    r.press("Times by hand");
    r.ms(50);
    r.press("Official times");
    assert_eq!(r.i.cx.prayer.hand(), None);
    // in Malaysia: another zone means other times
    let klang = crate::prayer::tests::city("Klang", "Klang", "Selangor", "MY");
    r.i.cx.places.set_home(r.t, klang);
    r.i.touch();
    r.ms(50);
    assert_eq!(r.i.asks().len(), 1);
    r.press("Next zone");
    assert_eq!(r.i.asks().len(), 1);
}

#[test]
fn home_shares_what_the_pages_have() {
    let mut r = Run::new(Island::new());
    cities(&mut r);
    r.i.set_media(Some(media(true)));
    r.i.cx.tasks.save(r.t, r.i.cx.time, None, "Call grandma", None, None);
    r.open();
    r.i.go(PageId::Home);
    r.ms(400);
    r.press("+200 ml");
    assert_eq!(r.i.cx.water.today(r.i.cx.time), 200, "the Water page's own number");
    assert_eq!(r.press("Pause"), Some(Outcome::Media(crate::model::MediaCmd::PlayPause)));
    assert!(r.i.cx.load.memory.is_none(), "not read for Daily");
    assert_eq!(r.press("Work"), Some(Outcome::Work(true)));
    r.i.asks();
    assert!(r.i.cx.load.memory.is_some());
    r.i.touch();
    r.ms(50);
    r.press("Call grandma");
    assert!(r.i.cx.tasks.list(r.i.cx.time).iter().all(|t| t.done.is_some()));
    r.press("Daily");
    r.ms(50);
    for p in [PageId::Music, PageId::Calendar, PageId::Weather, PageId::Water] {
        r.i.go(PageId::Home);
        r.ms(500);
        let tile = r.i.hits.iter().find(|h| h.label == p.title() && h.rect.h > 40.0).expect("a tile").rect;
        let (x, y) = (tile.x + 4.0, tile.y + 4.0);
        r.i.set_pointer(Some((x, y)), r.t);
        r.i.click(x, y, false);
        r.ms(500);
        assert_eq!(r.i.page(), p);
    }
}

/// What can be pressed on a widget does something on Home, too, as it does on the desktop.
#[test]
fn everything_on_home_can_be_pressed() {
    let mut r = Run::new(Island::new());
    let all = || crate::widgets::KINDS.iter().map(|k| k.key).chain(["clips"]);
    for (key, size) in all().flat_map(|k| [(k, "small"), (k, "medium")]) {
        let tile = vec![format!("{key} {size}")];
        r.i.set_home(&tile, &[]);
        if super::super::pages::home::written(&r.i.cx.home[0]) != tile {
            continue; // (it has no such size, or is not for Home)
        }
        r.i.open_on(PageId::Home);
        r.ms(400);
        let on = |r: &Run| { let p = r.i.pill_rect(); r.i.hits.iter().filter(|h| h.rect.y > p.1 + 45.0).map(|h| h.action(h.rect.x, h.rect.y)).collect::<Vec<_>>() };
        for a in on(&r) {
            r.i.set_media(Some(media(true)));
            let page = r.i.page();
            let out = r.i.act(a.clone());
            assert!(out.is_some() || r.i.page() != page || matches!(a, Action::Drink | Action::TaskDone(..) | Action::Tool(_)), "{key} {size}: {a:?}");
            assert_eq!(out == Some(Outcome::TaskManager), !r.i.expanded && key == "system");
            r.i.open_on(PageId::Home);
        }
    }
}

/// How much of the time goes into drawing Home, at rest and under a pointer that moves:
/// cargo test home_load -- --ignored --nocapture
#[test]
#[ignore]
fn home_load() {
    for (name, th) in [("gradient", Theme::of(Style::Gradient, true)), ("matte", Theme::of(Style::Matte, true))] {
        let mut r = Run::new(Island::new());
        r.i.fixed_window = true;
        r.i.set_theme(th);
        let mut art = Pixmap::new(300, 300).unwrap();
        Painter::new(art.as_mut(), 1.0, &mut r.text).gradient_rect(0.0, 0.0, 300.0, 300.0, 0.0, (0.25, 0.16, 0.45), (0.95, 0.52, 0.35), 1.0);
        r.i.set_media(Some(MediaInfo { art: Some(std::sync::Arc::new(art)), ..media(true) }));
        cities(&mut r);
        r.open();
        r.i.win = r.i.window_size();
        let (w, h) = ((r.i.win.0 * 1.5) as u32, (r.i.win.1 * 1.5) as u32);
        if th.style.is_clear() {
            r.i.set_glass(glass_over(&wall(w, h), crate::shell::Area { x: 0, y: 0, w: w as i32, h: h as i32 }, &th));
        }
        r.i.go(PageId::Home);
        r.frames(1500);
        let mut pm = Pixmap::new(w, h).unwrap();
        r.i.draw(&mut Painter::new(pm.as_mut(), 1.5, &mut r.text), true);
        for moves in [false, true] {
            let (mut spent, mut frames, mut whole) = (Duration::ZERO, 0, 0);
            for i in 0..300 {
                r.t += Duration::from_millis(16);
                if moves {
                    r.i.set_pointer(Some((r.i.win.0 / 2.0 + 330.0 * (i as f32 / 20.0).sin(), 120.0)), r.t);
                }
                if r.i.step(r.t).redraw {
                    whole += !r.i.only_moving as u32;
                    let t = Instant::now();
                    r.i.draw(&mut Painter::new(pm.as_mut(), 1.5, &mut r.text), false);
                    (spent, frames) = (spent + t.elapsed(), frames + 1);
                }
            }
            println!("{name}, pointer moves {moves}: {frames} frames, {whole} whole, {:.1} ms each, {:.0} % of a core", spent.as_secs_f64() * 1000.0 / frames.max(1) as f64, spent.as_secs_f64() / 4.8 * 100.0);
        }
    }
}

/// A page with much text, as a browser has it.
fn page_of_text(w: u32, h: u32, e: &mut TextEngine) -> Pixmap {
    let mut pm = Pixmap::new(w, h).unwrap();
    pm.fill(tiny_skia::Color::WHITE);
    let mut p = Painter::new(pm.as_mut(), 1.5, e);
    p.gradient_rect(60.0, 60.0, 520.0, 300.0, 14.0, (0.98, 0.45, 0.30), (0.45, 0.20, 0.75), 1.0);
    p.gradient_rect(820.0, 420.0, 400.0, 280.0, 14.0, (0.15, 0.65, 0.55), (0.10, 0.30, 0.75), 1.0);
    for i in 0..34 {
        let y = 24.0 + i as f32 * 23.0;
        if i < 15 { p.text("Glass is only as good as what can be read on it, wherever it lies.", 620.0, y, 12.0, i % 6 == 0, (0.1, 0.1, 0.12), 1.0, None, Align::Left); }
        if i > 14 { p.text("A page of plain words, some of them long and some of them short, one after the other.", 60.0, y, 12.0, i % 6 == 0, (0.1, 0.1, 0.12), 1.0, None, Align::Left); }
    }
    pm
}

/// A desktop with the notch and widgets of glass, on a wallpaper of one's own or before a page of text:
/// SCENES=home,control-dark UI_PAPER=/a/picture.jpg UI_GALLERY=/some/folder cargo test glass_desktop -- --ignored
#[test]
#[ignore]
fn glass_desktop() {
    use crate::shell::Area;
    use crate::widgets::{KINDS, Size};
    let dir = std::path::PathBuf::from(std::env::var_os("UI_GALLERY").unwrap());
    const S: f32 = 1.5;
    let (w, h) = (1920u32, 1200u32);
    let mut e = TextEngine::new();
    let scenes = std::env::var("SCENES").unwrap_or_default();
    for scene in scenes.split(',') {
        let dark = scene.contains("dark");

        let th = Theme::of(Style::Glass, dark);
        let wall = match std::env::var_os("UI_PAPER") {
            Some(p) => crate::model::picture_of(&image::open(p).unwrap().to_rgba8(), w, h).unwrap(),
            None if scene.contains("text") => page_of_text(w, h, &mut e),
            None => wall(w, h),
        };
        let all = Area { x: 0, y: 0, w: w as i32, h: h as i32 };
        let behind = crate::glass::blurred(&wall, all).unwrap();
        let mut r = Run::new(Island::new());
        r.i.fixed_window = true;
        r.i.set_theme(th);
        let mut art = Pixmap::new(300, 300).unwrap();
        let mut p = Painter::new(art.as_mut(), 1.0, &mut r.text);
        p.gradient_rect(0.0, 0.0, 300.0, 300.0, 0.0, (0.25, 0.16, 0.45), (0.95, 0.52, 0.35), 1.0);
        p.circle(190.0, 130.0, 60.0, (1.0, 0.85, 0.6), 1.0);
        r.i.set_media(Some(MediaInfo { art: Some(std::sync::Arc::new(art)), ..media(true) }));
        cities(&mut r);
        r.i.cx.battery = Some((0.84, false));
        (r.i.cx.load.processor, r.i.cx.load.memory) = (Some(0.37), Some(0.62));
        r.i.control(crate::control::tests::state());
        r.open();
        r.i.go(if scene.starts_with("control") { PageId::Control } else if scene == "music" { PageId::Music } else { PageId::Home });
        r.i.win = r.i.window_size();
        r.frames(900);
        let (nw, nh) = ((r.i.win.0 * S) as i32, (r.i.win.1 * S) as i32);
        let nx = (w as i32 - nw) / 2;
        r.i.set_glass(Some((std::sync::Arc::new(crate::glass::clear(&behind.cut(Area { x: nx, y: 0, w: nw, h: nh }).unwrap(), &th).unwrap()), { let b = behind.cut(Area { x: nx, y: 0, w: nw, h: nh }).unwrap(); (b.part.x - nx, b.part.y) })));
        let mut cx = crate::widgets::tests::busy(Instant::now(), 1_798_230_600.0);
        cx.battery = Some((0.84, false));
        let mut hist = crate::clipboard::History::default();
        hist.turn(true);
        for s in ["Thank you for your message. I will look at the plan this afternoon and write to you before the end of the day.", "#ff8800", "https://example.com/a/page", "Buy bread and milk", "let x = map.get(&key)?; return x;", "See you at 10:30"] { hist.add(s.into()); }
        {
            let (pm, r, e) = (&mut wall.clone(), &mut r, &mut e);
            if !scene.starts_with("clips") {
                let mut one = Pixmap::new(nw as u32, nh as u32).unwrap();
                r.i.dirty = true;
                r.i.paint(&mut Painter::new(one.as_mut(), S, &mut r.text), false);
                pm.draw_pixmap(nx, 0, one.as_ref(), &Default::default(), tiny_skia::Transform::identity(), None);
            }
            if scene.starts_with("home") {
                for (key, size, x, y) in [("weather", Size::Medium, 120.0, 300.0), ("clock", Size::Small, 120.0, 476.0), ("month", Size::Small, 296.0, 476.0), ("music", Size::Medium, 824.0, 300.0), ("system", Size::Medium, 824.0, 476.0), ("prayer", Size::Medium, 472.0, 476.0), ("agenda", Size::Medium, 472.0, 300.0)] {
                    let k = KINDS.iter().find(|k| k.key == key).unwrap();
                    let (ww, hh) = (size.points().0 as f32, size.points().1 as f32);
                    let (px, py) = ((x * S) as i32, (y * S) as i32);
                    let cut = behind.cut(Area { x: px, y: py, w: (ww * S) as i32, h: (hh * S) as i32 }).unwrap();
                    let (sheet, corner) = crate::glass::clear_part(&behind, Area { x: px, y: py, w: (ww * S) as i32, h: (hh * S) as i32 }, &th).unwrap();
                    let _ = &cut;
                    let mut one = Pixmap::new((ww * S) as u32 + 40, (hh * S) as u32 + 40).unwrap();
                    crate::widgets::draw(&mut Painter::new(one.as_mut(), S, e), &th, &cx, (k.make)().as_mut(), Rect::new(12.0, 12.0, ww, hh), size, None, false, Some((&sheet, (corner.0 - px + 18, corner.1 - py + 18))));
                    pm.draw_pixmap(px - 18, py - 18, one.as_ref(), &Default::default(), tiny_skia::Transform::identity(), None);
                }
            }
            if scene.starts_with("clips") {
                let size = crate::clips::SIZE;
                let (pw, ph) = ((size.0 * S) as i32, (size.1 * S) as i32);
                let (px, py) = ((w as i32 - pw) / 2, (h as i32 - ph) / 2);
                let cut = behind.cut(Area { x: px, y: py, w: pw, h: ph }).unwrap();
                let mut v = crate::clips::View::new(&hist, e);
                v.glass = Some((std::sync::Arc::new(crate::glass::calm(&cut, &th).unwrap()), (cut.part.x - px, cut.part.y - py)));
                let mut one = Pixmap::new(pw as u32, ph as u32).unwrap();
                v.draw(&mut Painter::new(one.as_mut(), S, e), &th, Instant::now(), &hist);
                pm.draw_pixmap(px, py, one.as_ref(), &Default::default(), tiny_skia::Transform::identity(), None);
            }
            image::save_buffer(dir.join(format!("{scene}.png")), pm.data(), w, h, image::ColorType::Rgba8).unwrap();
        }
    }
}

/// What glass costs, beside a plain theme: cargo test --release glass_times -- --ignored --nocapture
#[test]
#[ignore]
fn glass_times() {
    use crate::shell::Area;
    const S: f32 = 1.5;
    let mid = |mut v: Vec<f64>| { v.sort_by(f64::total_cmp); (v[v.len() / 2], v[v.len() * 95 / 100]) };
    let big = wall(1920, 1200);
    let all = Area { x: 0, y: 0, w: 1920, h: 1200 };
    let behind = crate::glass::blurred(&big, all).unwrap();
    let glass = Theme::of(Style::Glass, true);
    for (name, at) in [("the notch", Area { x: 200, y: 0, w: 1500, h: 700 }), ("a full screen", all)] {
        let t = mid((0..15).map(|_| { let t = Instant::now(); let b = behind.cut(at).unwrap(); let g = crate::glass::clear(&b, &glass).unwrap(); let t = t.elapsed().as_secs_f64() * 1000.0; drop(g); t }).collect());
        println!("new picture of what is behind, {name}: {:.1} ms (95 %: {:.1})", t.0, t.1);
    }
    for (name, th) in [("Glass", glass), ("Matte", Theme::of(Style::Matte, true))] {
        for page in [PageId::Control, PageId::Home, PageId::Music] {
            let mut r = Run::new(Island::new());
            r.i.fixed_window = true;
            r.i.set_theme(th);
            r.i.set_media(Some(media(true)));
            cities(&mut r);
            r.i.control(crate::control::tests::state());
            r.open();
            r.i.go(page);
            r.i.win = r.i.window_size();
            r.frames(900);
            let (w, h) = ((r.i.win.0 * S) as u32, (r.i.win.1 * S) as u32);
            if th.style.is_clear() { r.i.set_glass(glass_over(&wall(w, h), Area { x: 0, y: 0, w: w as i32, h: h as i32 }, &th)); }
            let mut pm = Pixmap::new(w, h).unwrap();
            let whole = mid((0..40).map(|_| { r.i.dirty = true; let t = Instant::now(); r.i.draw(&mut Painter::new(pm.as_mut(), S, &mut r.text), true); t.elapsed().as_secs_f64() * 1000.0 }).collect());
            // (the notch closes and opens: each picture on the way)
            let mut v = Vec::new();
            for _ in 0..3 {
                r.i.close();
                for _ in 0..45 { r.t += Duration::from_millis(16); if r.i.step(r.t).redraw { let t = Instant::now(); r.i.draw(&mut Painter::new(pm.as_mut(), S, &mut r.text), false); v.push(t.elapsed().as_secs_f64() * 1000.0); } }
                r.i.open_on(page);
                for _ in 0..45 { r.t += Duration::from_millis(16); if r.i.step(r.t).redraw { let t = Instant::now(); r.i.draw(&mut Painter::new(pm.as_mut(), S, &mut r.text), false); v.push(t.elapsed().as_secs_f64() * 1000.0); } }
            }
            let moves = mid(v);
            println!("{name} {}: whole page {:.1} ms (95 %: {:.1}); opening and closing {:.1} ms (95 %: {:.1})", page.key(), whole.0, whole.1, moves.0, moves.1);
        }
    }
}

/// An add-on that has told this.
fn add_on(r: &mut Run, v: crate::addon::View) {
    let cx = &mut r.i.cx;
    cx.addon.set("https://example.org/x", &Default::default());
    cx.addon.go("", Default::default());
    told(r, v);
}

/// It answers the question that waits.
fn told(r: &mut Run, v: crate::addon::View) -> serde_json::Value {
    let c = r.i.cx.addon.calls().pop().expect("a question");
    let (turn, page, body) = c.parts();
    r.i.cx.addon.take(r.i.cx.time, turn, page, Ok(Box::new(v)));
    r.i.touch();
    r.ms(100);
    body
}

#[test]
fn an_add_on_is_written_in_and_sent() {
    let quiet = || crate::addon::View { notices: Vec::new(), ..crate::addon::sample() };
    let mut r = Run::new(Island::new());
    r.open();
    r.i.go(PageId::AddOn);
    r.ms(500);
    add_on(&mut r, quiet());
    r.press("Water the roses");
    r.ms(50);
    r.press("Mow the lawn");
    r.ms(50);
    r.press("Water the roses");
    r.ms(50);
    r.press("Plant tulips");
    r.ms(50);
    r.press("Save");
    let sent = told(&mut r, crate::addon::View { form: "today 2".into(), say: "Saved".into(), ..quiet() });
    assert_eq!(sent["do"], "save");
    assert_eq!(sent["fields"], serde_json::json!({"done": "Mowed the lawn", "plan": "Plant tulips", "marks": ["done 2", "plan 3"]}));
    // a new form: what was written is gone
    r.press("Save");
    assert_eq!(told(&mut r, quiet())["fields"], serde_json::json!({"done": "", "plan": "", "marks": []}));
}

/// An add-on with several pages: `at` is open, with a field and a button.
fn pages_of(at: &str, form: &str, note: &str) -> crate::addon::View {
    let tabs: Vec<_> = ["day", "jobs", "new", "code", "options"].map(|t| serde_json::json!({"at": t, "label": format!("Page {t}")})).into();
    serde_json::from_value::<crate::addon::View>(serde_json::json!({
        "name": "Garden club", "at": at, "form": form, "tabs": tabs, "every": 3600,
        "blocks": [
            {"kind": "field", "id": "note", "label": "Note", "lines": 3, "value": note},
            {"kind": "buttons", "items": [{"label": "Keep it", "do": "keep", "main": true, "fields": true}]},
        ],
    })).unwrap()
}

#[test]
fn an_add_on_is_simple_at_first() {
    let mut r = Run::new(Island::new());
    r.open();
    r.i.go(PageId::AddOn);
    r.ms(300);
    add_on(&mut r, pages_of("day", "1", ""));
    let there = |r: &Run, s: &str| r.i.hits.iter().any(|h| h.label == s);
    // the first pages are in front, the others behind a button; and someone can change that
    assert!(there(&r, "Page day") && there(&r, "Page new") && !there(&r, "Page code"));
    assert_eq!(r.press("Its pages"), None);
    r.ms(50);
    assert!(there(&r, "Page code"));
    let b = r.i.hits.iter().find(|h| h.of == "Page code").unwrap().rect;
    assert_eq!(r.i.click(b.x + 5.0, b.y + 5.0, false), Some(Outcome::AddOnFront(["day", "jobs", "new", "code"].map(String::from).into())));
    r.i.cx.addon.call("Mine", &["new".into(), "code".into()]);
    assert_eq!(r.press("Done"), None);
    r.ms(50);
    assert!(there(&r, "Page code") && there(&r, "Page day") && !there(&r, "Page jobs"), "the open one is always there");
    assert_eq!(PageId::AddOn.title(), "Mine");
    r.press("Keep it");
    r.ms(50);
    assert!(!there(&r, "Keep it") && !r.i.current().spinners(&r.i.cx).is_empty(), "it shows that it works");
    let c = r.i.cx.addon.calls().pop().unwrap();
    r.i.cx.addon.take(r.i.cx.time, c.parts().0, true, Err("Something is missing".into()));
    r.i.touch();
    r.ms(50);
    // its button stays in sight, however much is above it
    let b = r.i.hits.iter().find(|h| h.label == "Keep it").unwrap().rect;
    let mut long = pages_of("day", "1", "");
    long.blocks.splice(0..0, (0..12).map(|i| crate::addon::Block::Text { text: format!("Line {i}"), warn: false }));
    r.i.cx.addon.look(r.i.cx.time + 1e5);
    told(&mut r, long);
    let now = r.i.hits.iter().find(|h| h.label == "Keep it").unwrap().rect;
    assert!(now.h == b.h && now.y + now.h <= r.i.pill_rect().3 - 20.0, "{now:?}");
    // a page nobody knows yet: grey lines, and its name is chosen at once
    r.press("Page new");
    r.ms(50);
    assert!(r.i.cx.addon.blank && r.i.fields().is_empty());
    assert!(r.i.hits.iter().any(|h| h.label == "Page new" && h.is == crate::ui::access::Is::Choice(true)));
}

#[test]
fn what_is_written_in_an_add_on_is_not_lost() {
    let write = |r: &mut Run, s: &str| {
        let (_, f) = (r.ms(20), r.i.fields().into_iter().next().unwrap() as *mut crate::ui::textfield::TextField);
        // SAFETY: the field stays where it is while this is done.
        unsafe { &mut *f }.insert(s, &mut r.text);
        r.i.touch();
        r.ms(20);
    };
    let text = |r: &mut Run| r.i.fields()[0].text();
    let mut r = Run::new(Island::new());
    r.open();
    r.i.go(PageId::AddOn);
    r.ms(300);
    add_on(&mut r, pages_of("day", "1", ""));
    write(&mut r, "Mowed");
    // it is asked again, and even has another form by now: what is written stays, and so does the caret
    r.i.cx.addon.look(r.i.cx.time + 1e5);
    told(&mut r, pages_of("day", "2", ""));
    assert_eq!(text(&mut r), "Mowed");
    write(&mut r, " it");
    // on another page and back
    r.press("Page jobs");
    told(&mut r, pages_of("jobs", "1", ""));
    assert_eq!(text(&mut r), "");
    r.press("Page day");
    r.ms(50);
    assert_eq!(text(&mut r), "Mowed it", "at once");
    assert_eq!(told(&mut r, pages_of("day", "2", ""))["do"], serde_json::Value::Null);
    // sent: what was written meanwhile is still new
    r.press("Keep it");
    write(&mut r, "!");
    assert_eq!(told(&mut r, pages_of("day", "3", ""))["fields"]["note"], "Mowed it");
    assert_eq!(text(&mut r), "Mowed it!");
    r.press("Keep it");
    told(&mut r, pages_of("day", "4", ""));
    assert_eq!(text(&mut r), "", "all of it was sent");
    // nothing saves by itself, unless someone turns that on for this page
    write(&mut r, "x");
    r.ms(5000);
    assert!(r.i.rests(r.t).is_none() && r.i.cx.addon.calls().is_empty());
    let mut r = Run::new(Island::new());
    r.open();
    r.i.go(PageId::AddOn);
    r.ms(300);
    r.i.cx.addon.saves = vec!["day".into()];
    add_on(&mut r, pages_of("day", "1", ""));
    r.i.rests(r.t);
    r.ms(5000);
    r.i.rests(r.t);
    assert!(r.i.cx.addon.calls().is_empty(), "there is nothing to save");
    write(&mut r, "Mow");
    r.i.rests(r.t);
    r.ms(1000);
    write(&mut r, "ed");
    r.i.rests(r.t);
    r.ms(1000);
    r.i.rests(r.t);
    assert!(r.i.cx.addon.calls().is_empty(), "someone still writes");
    r.ms(600);
    r.i.rests(r.t);
    assert_eq!(told(&mut r, pages_of("day", "1", "Mowed"))["fields"]["note"], "Mowed");
    r.ms(3000);
    r.i.rests(r.t);
    assert!(r.i.cx.addon.calls().is_empty() && text(&mut r) == "Mowed" && r.i.cx.addon.stopped.is_none(), "once is enough");
    write(&mut r, "!");
    r.i.go(PageId::Home);
    r.ms(500);
    // (and if that began something new, the app is told to stop)
    assert_eq!(told(&mut r, pages_of("day", "2", ""))["fields"]["note"], "Mowed!", "also when someone goes away");
    assert_eq!(r.i.cx.addon.stopped.as_deref(), Some("day"));
}

/// A task of one's own is written on the add-on's page for new ones; nothing goes there unless someone sends it.
#[test]
fn a_task_is_handed_to_an_add_on() {
    let d = crate::store::TestDir::new("hand");
    let mut r = Run::new(Island::new());
    r.i.cx.tasks.load(crate::store::Store::load_in(&d.0, "tasks", 1, |_, v| v).0);
    let id = r.i.cx.tasks.save(r.t, r.i.cx.time, None, "Water the roses", None, None);
    r.open();
    r.i.go(PageId::Tasks);
    r.ms(500);
    let there = |r: &Run, s: &str| r.i.hits.iter().any(|h| h.label == s);
    assert!(!there(&r, "Send to Garden club"), "there is no add-on");
    add_on(&mut r, pages_of("day", "1", ""));
    r.i.touch();
    r.ms(50);
    // the first time it is asked where new ones are made
    assert_eq!(r.press("Send to Garden club"), None);
    r.ms(50);
    assert!(r.i.cx.addon.calls().is_empty());
    assert_eq!(r.press("Page new"), Some(Outcome::AddOnTasks("new".into())));
    r.i.go(PageId::AddOn);
    r.ms(100);
    assert!(r.i.rests(r.t).is_none());
    let asked = told(&mut r, pages_of("new", "1", ""));
    assert_eq!((&asked["at"], &asked["do"]), (&"new".into(), &serde_json::Value::Null), "only its page is asked for");
    r.i.rests(r.t);
    r.i.touch();
    r.ms(50);
    assert_eq!(r.i.fields()[0].text(), "Water the roses");
    assert!(r.i.cx.addon.calls().is_empty() && !r.i.cx.tasks.get(id).unwrap().sent);
    // refused, and then taken
    r.press("Keep it");
    let c = r.i.cx.addon.calls().pop().unwrap();
    r.i.cx.addon.take(r.i.cx.time, c.parts().0, true, Err("Not now".into()));
    r.i.rests(r.t);
    assert!(!r.i.cx.tasks.get(id).unwrap().sent);
    r.i.touch();
    r.ms(50);
    r.press("Keep it");
    assert_eq!(told(&mut r, pages_of("new", "2", ""))["fields"]["note"], "Water the roses");
    r.i.rests(r.t);
    assert!(r.i.cx.tasks.get(id).unwrap().sent);
    r.i.go(PageId::Tasks);
    r.ms(500);
    assert!(!there(&r, "Send to Garden club"), "it is there already");
    if let Some(dir) = std::env::var_os("UI_GALLERY") {
        r.i.cx.tasks.save(r.t, r.i.cx.time, None, "Order seeds", None, None);
        r.i.touch();
        let mut pm = Pixmap::new(1520, 600).unwrap();
        r.i.draw(&mut Painter::new(pm.as_mut(), 2.0, &mut r.text), true);
        image::save_buffer(std::path::Path::new(&dir).join("tasks-send.png"), pm.data(), 1520, 600, image::ColorType::Rgba8).unwrap();
        return;
    }
    // the next one goes straight there, but not over what someone is writing
    r.i.cx.tasks.save(r.t, r.i.cx.time, None, "Mow the lawn", None, None);
    r.i.touch();
    r.ms(50);
    r.press("Send to Garden club");
    r.ms(500);
    assert_eq!(r.i.page, PageId::AddOn);
    told(&mut r, pages_of("new", "2", ""));
    r.i.rests(r.t);
    r.i.touch();
    r.ms(50);
    assert_eq!(r.i.fields()[0].text(), "Mow the lawn");
    // another one meanwhile: in a field with several lines it comes below, and neither goes
    r.i.cx.addon.hand(77, "Order seeds");
    told(&mut r, pages_of("new", "2", ""));
    r.i.rests(r.t);
    r.i.touch();
    r.ms(50);
    assert_eq!(r.i.fields()[0].text(), "Mow the lawn\nOrder seeds");
    r.press("Keep it");
    told(&mut r, pages_of("new", "3", ""));
    r.i.rests(r.t);
    assert!(r.i.cx.tasks.list(r.i.cx.time).iter().all(|t| t.sent) && r.i.cx.tasks.list(r.i.cx.time).len() == 2);
}

/// One line has room for one task: the next waits until that is sent. And what the service has written stays.
#[test]
fn no_task_takes_the_place_of_another() {
    let page = |form: &str, title: &str| serde_json::from_value::<crate::addon::View>(serde_json::json!({
        "name": "Garden club", "at": "new", "form": form, "every": 3600, "tabs": [{"at": "new", "label": "New"}],
        "blocks": [{"kind": "field", "id": "title", "label": "Title", "value": title}, {"kind": "buttons", "items": [{"label": "Add", "do": "add", "main": true, "fields": true}]}],
    })).unwrap();
    let mut r = Run::new(Island::new());
    r.open();
    r.i.go(PageId::AddOn);
    r.ms(300);
    add_on(&mut r, page("1", ""));
    r.i.cx.addon.tasks = "new".into();
    let look = |r: &mut Run| {
        r.i.rests(r.t);
        r.i.touch();
        r.ms(50);
        r.i.fields()[0].text()
    };
    for (id, text) in [(1, "One"), (2, "Two"), (3, "Three"), (2, "Two")] {
        r.i.cx.addon.hand(id, text);
        told(&mut r, page("1", ""));
        assert_eq!(look(&mut r), "One");
    }
    assert_eq!(r.i.cx.addon.said, "It comes when this one is sent");
    // each is sent for itself, one after the other
    for (n, text) in ["One", "Two", "Three"].into_iter().enumerate() {
        assert_eq!(look(&mut r), text);
        r.press("Add");
        let sent = told(&mut r, page(&format!("{}", n + 2), ""));
        assert_eq!((&sent["do"], &sent["fields"]["title"]), (&"add".into(), &text.into()));
    }
    assert_eq!(look(&mut r), "", "each only once");
    // what the page has in it already is not replaced either
    r.i.cx.addon.look(r.i.cx.time + 1e5);
    told(&mut r, page("9", "From the service"));
    r.i.cx.addon.hand(4, "Four");
    told(&mut r, page("9", "From the service"));
    assert_eq!(look(&mut r), "From the service");
}

/// A page with several boxes, and a morning and an evening: someone says which box, and the time of day stays.
#[test]
fn a_task_goes_into_the_box_someone_says() {
    let page = |when: &str| serde_json::from_value::<crate::addon::View>(serde_json::json!({
        "name": "Garden club", "at": format!("day?when={when}"), "form": when, "every": 3600, "tabs": [{"at": "day", "label": "Day"}, {"at": "jobs", "label": "Jobs"}],
        "blocks": [
            {"kind": "choice", "id": "when", "label": "Day", "values": [{"value": "morning", "label": "Morning"}, {"value": "evening", "label": "Evening"}], "value": [when], "go": "day"},
            {"kind": "columns", "parts": [[{"kind": "field", "id": "done", "label": "Done today", "lines": 3}], [{"kind": "field", "id": "plan", "label": "Plan for tomorrow", "lines": 3}]]},
            {"kind": "field", "id": "stops", "label": "In the way", "hint": "if anything"},
            {"kind": "buttons", "items": [{"label": "Save", "do": "save", "main": true, "fields": true}]},
        ],
    })).unwrap();
    let mut r = Run::new(Island::new());
    r.open();
    r.i.go(PageId::AddOn);
    r.ms(300);
    add_on(&mut r, page("evening"));
    r.i.cx.addon.tasks = "day".into();
    let look = |r: &mut Run| {
        r.i.rests(r.t);
        r.i.touch();
        r.ms(50);
    };
    // someone has the morning open: it stays that one
    r.press("Morning");
    told(&mut r, page("morning"));
    r.i.cx.addon.hand(1, "Order seeds");
    assert_eq!(told(&mut r, page("morning"))["at"], "day?when=morning");
    look(&mut r);
    assert!(r.i.fields().is_empty(), "first it is asked where it goes");
    if let Some(dir) = std::env::var_os("UI_GALLERY") {
        let mut pm = Pixmap::new(r.i.win.0 as u32 * 2, r.i.win.1 as u32 * 2).unwrap();
        pm.fill(tiny_skia::Color::from_rgba8(60, 70, 96, 255));
        r.i.draw(&mut Painter::new(pm.as_mut(), 2.0, &mut r.text), true);
        image::save_buffer(std::path::Path::new(&dir).join("into.png"), pm.data(), pm.width(), pm.height(), image::ColorType::Rgba8).unwrap();
    }
    // (it is seen which one that is, and can be changed there)
    r.press("Evening");
    assert_eq!(told(&mut r, page("evening"))["at"], "day");
    look(&mut r);
    assert!(r.i.fields().is_empty());
    r.press("Morning");
    told(&mut r, page("morning"));
    look(&mut r);
    r.press("Plan for tomorrow");
    look(&mut r);
    let texts = |r: &mut Run| r.i.fields().into_iter().map(|f| f.text()).collect::<Vec<_>>();
    assert_eq!(texts(&mut r), ["", "Order seeds", ""]);
    // the next one may be for the other box; and what is there stays
    for (id, text, to) in [(2, "Mowed the lawn", "Done today"), (3, "Plant tulips", "Plan for tomorrow")] {
        r.i.cx.addon.hand(id, text);
        told(&mut r, page("morning"));
        look(&mut r);
        r.press(to);
        look(&mut r);
    }
    assert_eq!(texts(&mut r), ["Mowed the lawn", "Order seeds\nPlant tulips", ""]);
    // or for none of them
    r.i.cx.addon.hand(4, "Nothing");
    told(&mut r, page("morning"));
    look(&mut r);
    r.press("Cancel");
    look(&mut r);
    assert_eq!(texts(&mut r)[0], "Mowed the lawn");
    r.press("Save");
    let sent = told(&mut r, page("morning"));
    assert_eq!((&sent["at"], &sent["fields"]["done"], &sent["fields"]["plan"], &sent["fields"]["when"][0]), (&"day?when=morning".into(), &"Mowed the lawn".into(), &"Order seeds\nPlant tulips".into(), &"morning".into()));
}

/// In the app's own list a new task comes to the others.
#[test]
fn a_new_task_joins_the_others() {
    let d = crate::store::TestDir::new("joins");
    let mut r = Run::new(Island::new());
    r.i.cx.tasks.load(crate::store::Store::load_in(&d.0, "tasks", 1, |_, v| v).0);
    r.open();
    r.i.go(PageId::Tasks);
    r.ms(500);
    for (n, text) in ["One", "Two", "Two", "Three"].into_iter().enumerate() {
        r.press("New task");
        r.ms(50);
        let f = r.i.fields().into_iter().next().unwrap() as *mut crate::ui::textfield::TextField;
        // SAFETY: the field stays where it is while this is done.
        unsafe { &mut *f }.insert(text, &mut r.text);
        r.press("Save");
        r.ms(50);
        assert_eq!(r.i.cx.tasks.list(r.i.cx.time).len(), n + 1);
    }
    let all: Vec<_> = r.i.cx.tasks.list(r.i.cx.time).iter().map(|t| t.text.clone()).collect();
    assert_eq!(all, ["One", "Two", "Two", "Three"]);
}

#[test]
fn an_add_ons_list_glides() {
    let mut r = Run::new(Island::new());
    r.open();
    r.i.go(PageId::AddOn);
    r.ms(300);
    let rows: Vec<_> = (0..30).map(|i| serde_json::json!({"kind": "row", "title": format!("Job {i}"), "sub": format!("open · #{i}"), "at": format!("job {i}")})).collect();
    let v = || serde_json::from_value::<crate::addon::View>(serde_json::json!({"name": "Garden club", "at": "jobs", "form": "1", "blocks": rows})).unwrap();
    add_on(&mut r, v());
    // (the lower edge: the upper one is cut)
    let place = |r: &Run, s: &str| r.i.hits.iter().find(|h| h.label == s && h.of.is_empty()).map(|h| h.rect.y + h.rect.h);
    let from = place(&r, "Job 2").unwrap();
    r.point(0.0, 200.0);
    r.i.roll(1.0, r.t);
    let mut was = from;
    for _ in 0..40 {
        r.t += Duration::from_millis(16);
        r.step();
        r.draw();
        let now = place(&r, "Job 2").unwrap();
        assert!(now <= was && was - now < 14.0, "a little at a time: {was} {now}");
        was = now;
    }
    assert!((from - was - 48.0).abs() < 1.0, "{from} {was}");
    // it is asked again: the place stays
    r.i.cx.addon.look(r.i.cx.time + 1e5);
    told(&mut r, v());
    assert_eq!(place(&r, "Job 2").unwrap(), was);
    // the number of a row leads to its issue, once someone has said where that is (and the notch closes then)
    assert!(!r.i.hits.iter().any(|h| h.label == "Open the link"), "nobody has said where it is");
    r.i.cx.addon.repo = Some("me/garden".into());
    r.point(0.0, 200.0);
    r.i.touch();
    r.ms(50);
    let n = r.i.hits.iter().position(|h| h.label == "Open the link").unwrap();
    let of: String = r.i.hits[n].of.chars().filter(char::is_ascii_digit).collect();
    assert_eq!(r.press("Open the link"), Some(Outcome::OpenUrl(format!("https://github.com/me/garden/issues/{of}"))));
}

#[test]
fn an_add_on_reminds_and_its_task_is_in_the_pill_and_on_home() {
    let mut r = Run::new(Island::new());
    add_on(&mut r, crate::addon::sample());
    r.ms(900);
    assert_eq!(r.i.mode, Some(Mode::Event));
    r.press("Write");
    r.ms(200);
    assert_eq!((r.i.mode, r.i.page), (Some(Mode::Open), PageId::AddOn));
    assert_eq!(told(&mut r, crate::addon::sample())["at"], "today");
    r.i.expanded = false;
    r.i.set_pointer(None, r.t);
    r.ms(1500);
    assert!(!r.i.pings(), "it was seen on its page");
    r.i.task_shown = crate::addon::Shown::Always;
    r.ms(500);
    assert_eq!(r.i.mode, Some(Mode::Live), "the task runs");
    assert!(r.i.task_in_pill().is_some());
    r.i.set_home(&["add-on medium".into()], &[]);
    r.open();
    r.i.go(PageId::Home);
    r.ms(500);
    r.press("Pomodoro");
    r.ms(50);
    assert!(r.i.cx.timer.pomodoro().is_some());
    r.press("Pause");
    let sent = told(&mut r, crate::addon::sample());
    assert_eq!((&sent["do"], &sent["page"]), (&"pause 3".into(), &false.into()));
}

/// The task that runs is seen for a moment when it begins, and then every so many minutes.
#[test]
fn a_task_is_seen_now_and_then() {
    use crate::addon::Shown;
    let mut r = Run::new(Island::new());
    let task = |id: &str, runs: bool| {
        let mut v = crate::addon::sample();
        v.notices.clear();
        let t = v.running.as_mut().unwrap();
        (t.id, t.bar.runs) = (id.into(), runs);
        v
    };
    // in so many minutes: the seconds at which it comes, and how long it is there altogether
    let watch = |r: &mut Run, minutes: u64| {
        let (from, mut came, mut there, mut steps) = (r.t, vec![], 0.0, 0);
        let end = from + Duration::from_secs(60 * minutes);
        while r.t < end {
            let (was, s) = (r.i.pings(), r.step());
            r.i.cx.addon.calls();
            if r.i.pings() && !was {
                came.push((r.t - from).as_secs());
            }
            if r.i.pings() {
                assert_eq!(r.i.mode, Some(Mode::Live));
                assert!(r.i.task_in_pill().is_some() && r.i.agent_in_pill().is_none() && !r.i.only_bars());
            }
            let next = s.wake.max(r.t + Duration::from_millis(4)).min(end);
            there += if r.i.pings() { (next - r.t).as_secs_f64() } else { 0.0 };
            r.t = next;
            steps += 1;
        }
        (came, there, steps)
    };
    r.i.task_shown = Shown::Every(Duration::from_secs(600));
    add_on(&mut r, task("1", true));
    assert!(r.i.pings(), "it has just begun");
    let begun = r.i.pinged.as_ref().unwrap().1.unwrap();
    r.t = begun;
    let (came, there, steps) = watch(&mut r, 25);
    assert_eq!(came, [600, 1200]);
    assert!((23.0..26.0).contains(&there), "{there} s");
    assert!(steps < 20_000, "{steps}");
    assert_eq!(r.i.mode, Some(Mode::Idle), "not in between");
    // also while music plays, which comes back
    r.i.set_media(Some(media(true)));
    assert_eq!(watch(&mut r, 10).0, [300]);
    assert!(r.i.music_in_pill());
    // not over a timer or a full-screen program, but after it
    r.i.cx.timer.start(r.t, 900.0);
    assert!(watch(&mut r, 12).0.is_empty());
    r.i.cx.timer.cancel();
    r.i.fullscreen = true;
    assert!(watch(&mut r, 1).0.is_empty());
    r.i.fullscreen = false;
    assert_eq!(watch(&mut r, 1).0, [0]);
    // another one begins; one that rests is not seen, and is when it goes on
    let tell = |r: &mut Run, v| {
        r.i.cx.addon.go("", Default::default());
        told(r, v);
    };
    assert!(!r.i.pings());
    tell(&mut r, task("2", true));
    assert!(r.i.pings());
    tell(&mut r, task("2", false));
    assert!(watch(&mut r, 15).0.is_empty());
    tell(&mut r, task("2", true));
    r.ms(500);
    assert!(r.i.pings());
    // opened then, it is on the task's page; and that counts as seen
    r.open();
    assert_eq!((r.i.page, r.i.pings()), (PageId::AddOn, false));
    r.i.expanded = false;
    r.i.set_pointer(None, r.t);
    assert!(watch(&mut r, 5).0.is_empty());
    // sooner from now on; always; never
    r.i.task_shown = Shown::Every(Duration::from_secs(60));
    assert_eq!(watch(&mut r, 2).0, [0, 60]);
    r.i.set_media(None);
    r.i.task_shown = Shown::Never;
    r.ms(100);
    assert!(watch(&mut r, 5).0.is_empty());
    assert_eq!(r.i.mode, Some(Mode::Idle));
    r.i.task_shown = Shown::Always;
    r.ms(500);
    assert!(r.i.task_in_pill().is_some() && r.i.mode == Some(Mode::Live) && !r.i.pings());
    assert_eq!(Shown::named("every", 0.0), Shown::Every(Duration::from_secs(60)));
}

/// The task as it comes up, as pictures: UI_GALLERY=/some/folder cargo test picture_of_a_task_seen -- --ignored
#[test]
#[ignore]
fn picture_of_a_task_seen() {
    let Some(dir) = std::env::var_os("UI_GALLERY").map(std::path::PathBuf::from) else { return };
    for (theme, th) in crate::ui::theme::all().into_iter().filter(|(n, _)| ["gradient-dark", "matte-light"].contains(&n.as_ref())) {
        for (name, all) in [("free", 0.0), ("on-time", 7200.0), ("late", 2000.0)] {
            let mut r = Run::new(Island::new());
            r.i.set_theme(th);
            let mut v = crate::addon::sample();
            v.notices.clear();
            let t = v.running.as_mut().unwrap();
            (t.title, t.bar.done, t.bar.all, t.bar.runs) = ("Paint the garden fence".into(), 2700.0, all, true);
            add_on(&mut r, v);
            r.ms(900);
            assert!(r.i.pings());
            let (w, h) = r.i.win;
            let mut pm = Pixmap::new((w * 3.0) as u32, (h * 3.0) as u32).unwrap();
            pm.fill(tiny_skia::Color::from_rgba8(120, 140, 160, 255));
            r.i.draw(&mut Painter::new(pm.as_mut(), 3.0, &mut r.text), true);
            image::save_buffer(dir.join(format!("ping-{theme}-{name}.png")), pm.data(), pm.width(), pm.height(), image::ColorType::Rgba8).unwrap();
        }
    }
}

/// An add-on's answers as pictures: ADD_ON=/folder/with/json UI_GALLERY=/some/folder cargo test add_on_gallery -- --ignored
#[test]
#[ignore]
fn add_on_gallery() {
    let Some(dir) = std::env::var_os("UI_GALLERY").map(std::path::PathBuf::from) else { return };
    let from = std::env::var_os("ADD_ON").map(std::path::PathBuf::from).expect("ADD_ON: where the answers are");
    for f in std::fs::read_dir(from).unwrap().flatten().map(|f| f.path()).filter(|f| f.extension().is_some_and(|e| e == "json")) {
        let name = f.file_stem().unwrap().to_string_lossy().into_owned();
        let v: crate::addon::View = serde_json::from_slice(&std::fs::read(&f).unwrap()).unwrap();
        for (look, theme) in [("dark", crate::ui::theme::Theme::dark()), ("glass", crate::ui::theme::choose("glass", "light", Some(false)))] {
            let mut r = Run::new(Island::new());
            r.i.set_theme(theme);
            let mut quiet = v.clone();
            let bells = std::mem::take(&mut quiet.notices);
            add_on(&mut r, quiet.clone());
            r.i.set_home(&["add-on medium".into(), "music medium".into(), "water small".into()], &[]);
            let save = |r: &mut Run, what: &str| {
                let (w, h) = r.i.win;
                let mut pm = Pixmap::new(w as u32 * 2, h as u32 * 2).unwrap();
                pm.fill(tiny_skia::Color::from_rgba8(110, 130, 160, 255));
                r.i.draw(&mut Painter::new(pm.as_mut(), 2.0, &mut r.text), false);
                image::save_buffer(dir.join(format!("{name}-{look}-{what}.png")), pm.data(), pm.width(), pm.height(), image::ColorType::Rgba8).unwrap();
            };
            r.ms(1500);
            save(&mut r, "pill");
            r.open();
            r.i.go(PageId::Home);
            r.ms(900);
            save(&mut r, "home");
            r.i.go(PageId::AddOn);
            r.ms(900);
            save(&mut r, "page");
            r.i.expanded = false;
            r.i.set_pointer(None, r.t);
            r.i.cx.addon.go("", Default::default());
            told(&mut r, crate::addon::View { notices: bells, ..quiet });
            r.ms(1500);
            save(&mut r, "told");
        }
    }
}

/// The page of an add-on in use, as pictures: UI_GALLERY=/some/folder cargo test add_on_in_use -- --ignored
#[test]
#[ignore]
fn add_on_in_use() {
    use serde_json::json;
    let Some(dir) = std::env::var_os("UI_GALLERY").map(std::path::PathBuf::from) else { return };
    let tabs = json!([{"at": "day", "label": "Day"}, {"at": "jobs", "label": "Jobs"}, {"at": "new", "label": "New job"}, {"at": "shed", "label": "Shed"}, {"at": "options", "label": "Options"}]);
    let view = |at: &str, blocks: serde_json::Value| serde_json::from_value::<crate::addon::View>(json!({"name": "Garden club", "at": at, "form": at, "tabs": tabs, "blocks": blocks})).unwrap();
    let chips = |into: &str| json!([{"label": "J-12 Water the roses", "text": "Water the roses", "mark": format!("{into} 1")}, {"label": "J-14 Mow the lawn", "text": "Mow the lawn", "mark": format!("{into} 2")}, {"label": "J-15 Mend the fence behind the shed", "text": "Mend the fence", "mark": format!("{into} 3")}, {"label": "J-18 Order seeds", "text": "Order seeds", "mark": format!("{into} 4")}, {"label": "J-19 Sharpen the tools", "text": "Sharpen", "mark": format!("{into} 5")}]);
    let day = view("day", json!([
        {"kind": "columns", "parts": [
            [{"kind": "field", "id": "done", "label": "Done today", "lines": 3}, {"kind": "chips", "into": "done", "items": chips("done")}],
            [{"kind": "field", "id": "plan", "label": "Plan for tomorrow", "lines": 3}, {"kind": "chips", "into": "plan", "items": chips("plan")}],
        ]},
        {"kind": "field", "id": "stops", "label": "In the way", "hint": "if anything"},
        {"kind": "buttons", "items": [{"label": "Save", "do": "save", "main": true, "fields": true}]},
    ]));
    let new = view("new", json!([
        {"kind": "field", "id": "title", "label": "What is to be done?"},
        {"kind": "field", "id": "about", "label": "More about it", "lines": 3},
        {"kind": "choice", "id": "size", "label": "How large", "values": [{"value": "s", "label": "Small"}, {"value": "m", "label": "Medium"}, {"value": "l", "label": "Large"}], "value": ["m"]},
        {"kind": "buttons", "items": [{"label": "Add the job", "do": "add", "main": true, "fields": true}]},
    ]));
    let row = |i: usize| json!({"kind": "row", "title": format!("J-{} {}", 12 + i, ["Water the roses", "Mow the lawn and rake the leaves", "Mend the fence behind the shed", "Order seeds", "Sharpen the tools"][i % 5]), "sub": format!("{} · #{}", ["In progress", "Not started", "On hold"][i % 3], 300 + 7 * i),
        "bar": {"done": 900 * i, "all": if i % 2 == 0 { 7200 } else { 0 }, "runs": i == 0}, "buttons": [{"icon": if i == 0 { "pause" } else { "play" }, "label": "Go", "do": format!("go {i}"), "main": true}, {"icon": "check", "label": "Done", "do": format!("done {i}")}]});
    let jobs = view("jobs", (0..14).map(row).collect());
    for (theme, th) in crate::ui::theme::all().into_iter().filter(|(n, _)| ["gradient-dark", "glass-light"].contains(&n.as_ref())) {
        for what in ["day", "written", "new", "jobs", "scrolled", "blank", "pages"] {
            let mut r = Run::new(Island::new());
            r.i.set_theme(th);
            r.i.win = (760.0, 460.0);
            r.open();
            r.i.go(PageId::AddOn);
            r.ms(300);
            r.i.cx.addon.repo = Some("me/garden".into());
            r.i.cx.addon.saves = if what == "written" { vec!["day".into()] } else { Vec::new() };
            add_on(&mut r, match what { "new" => new.clone(), "jobs" | "scrolled" => jobs.clone(), _ => day.clone() });
            match what {
                "written" => ["J-12 Water the roses", "J-18 Order seeds"].iter().for_each(|c| _ = (r.press(c), r.ms(50))),
                "scrolled" => {
                    r.press("Go");
                    r.point(0.0, 200.0);
                    (0..4).for_each(|_| r.i.roll(1.0, r.t));
                    glide(&mut r, 900);
                }
                "blank" => _ = (r.press("New job"), r.ms(50)),
                "pages" => _ = (r.press("Its pages"), r.ms(50)),
                _ => {}
            }
            let (w, h) = (r.i.win.0 as u32 * 2, 920);
            let mut pm = wall(w, h);
            if th.style.is_clear() {
                r.i.set_glass(glass_over(&pm, crate::shell::Area { x: 0, y: 0, w: w as i32, h: h as i32 }, &th));
            }
            r.i.paint(&mut Painter::new(pm.as_mut(), 2.0, &mut r.text), true);
            image::save_buffer(dir.join(format!("addon-{theme}-{what}.png")), pm.data(), w, h, image::ColorType::Rgba8).unwrap();
        }
    }
}

/// Someone uses the camera or the microphone: it is told once, and a sign stays in the pill as long as that lasts.
/// Pictures: UI_GALLERY=/some/folder cargo test who_uses_the_microphone
#[test]
fn who_uses_the_microphone_is_told_and_seen() {
    let user = |name: &str, microphone, camera| crate::sensors::User { id: name.into(), name: name.into(), microphone, camera };
    let shot = |r: &mut Run, name: &str| {
        let Some(dir) = std::env::var_os("UI_GALLERY") else { return };
        let mut pm = Pixmap::new(1500, 150).unwrap();
        pm.fill(tiny_skia::Color::from_rgba8(150, 170, 200, 255));
        r.i.draw(&mut Painter::new(pm.as_mut(), 3.0, &mut r.text), true);
        pm.save_png(std::path::Path::new(&dir).join(format!("sensors-{name}.png"))).unwrap();
    };
    for (theme, th) in crate::ui::theme::all() {
        let mut r = Run::new(Island::new());
        r.i.set_theme(th);
        r.i.win = (500.0, 50.0);
        r.ms(600);
        let rest = r.i.pill_rect().2;
        r.t = r.t.max(Instant::now());
        r.i.cx.now = r.t;
        r.i.sensors(vec![user("Talk", true, true)], &mut r.text);
        r.ms(700);
        assert_eq!(r.i.mode, Some(Mode::Event), "{theme}");
        assert_eq!(r.i.event.as_ref().map(|e| (e.title.as_str(), e.note.as_ref().unwrap().lines[0].as_str())), Some(("Talk", "is using the camera and microphone")));
        shot(&mut r, &format!("{theme}-told"));
        r.ms(12_000);
        assert_eq!(r.i.mode, Some(Mode::Idle), "{theme}");
        assert!(r.i.pill_rect().2 > rest + 2.0 * SIGN - 2.0, "{theme}: there is room for two signs");
        shot(&mut r, &format!("{theme}-both"));
        // with music beside it
        r.i.set_media(Some(media(true)));
        r.ms(700);
        assert!((r.i.pill_rect().2 - COMPACT.0 - r.i.signs().1).abs() < 1.0, "{theme}");
        shot(&mut r, &format!("{theme}-music"));
        r.i.set_media(None);
        // it stops and begins again: that is no news
        r.i.sensors(Vec::new(), &mut r.text);
        r.ms(700);
        assert!((r.i.pill_rect().2 - rest).abs() < 1.0, "{theme}");
        r.i.sensors(vec![user("Talk", true, false)], &mut r.text);
        r.ms(700);
        assert_eq!((r.i.mode, r.i.cx.camera, r.i.cx.microphone), (Some(Mode::Idle), false, true), "{theme}");
        // where nothing is shown at rest there is only the sign
        r.i.clock = false;
        r.ms(700);
        assert!(r.i.mode == Some(Mode::Idle) && r.i.pill_rect().2 < 60.0, "{theme}");
        shot(&mut r, &format!("{theme}-alone"));
        r.i.sensors(Vec::new(), &mut r.text);
        r.ms(700);
        assert_eq!(r.i.mode, None, "{theme}");
    }
}

/// A picture of the screen can be dragged out of the pill; its buttons are still buttons, and a click beside them
/// sends it away. What Windows' own tool says of it is not told as well.
/// Pictures: UI_GALLERY=/some/folder cargo test a_screenshot_can_be_dragged
#[test]
fn a_screenshot_can_be_dragged_out() {
    use crate::capture::After;
    let file = std::path::PathBuf::from("/pictures/one.png");
    let mut small = Pixmap::new(128, 128).unwrap();
    small.fill(tiny_skia::Color::from_rgba8(90, 140, 220, 255));
    let small = std::sync::Arc::new(small);
    let mut r = Run::new(Island::new());
    r.i.win = (700.0, 60.0);
    r.ms(600);
    let note = |from: &str| crate::notify::Note { app: "x".into(), title: from.into(), body: "y".into(), art: None, open: Some(from.into()) };
    r.i.notify(note("Tool.Shots_1!App"), &mut r.text);
    r.i.notify(note("Mail!App"), &mut r.text);
    r.i.forget_notes_of("Tool.Shots");
    assert_eq!(r.i.notes.iter().map(|n| n.title.as_str()).collect::<Vec<_>>(), ["Mail!App"]);
    r.i.notes.clear();
    let buttons = |f: &std::path::Path| vec![(t("capture.save"), Action::After(After::Save(f.into()))), (t("capture.edit"), Action::After(After::Edit(f.into())))];
    r.i.shot(small.clone(), file.clone(), t("capture.drag"), buttons(&file), &mut r.text);
    r.ms(700);
    r.i.event.as_mut().unwrap().until = r.t + Duration::from_secs(30);
    if let Some(dir) = std::env::var_os("UI_GALLERY") {
        let mut pm = Pixmap::new(1400, 120).unwrap();
        pm.fill(tiny_skia::Color::from_rgba8(150, 170, 200, 255));
        r.i.draw(&mut Painter::new(pm.as_mut(), 2.0, &mut r.text), true);
        pm.save_png(std::path::Path::new(&dir).join("shot-pill.png")).unwrap();
    }
    r.draw();
    let (x, y, _, h, _) = r.i.pill_rect();
    let at = (x + 25.0, y + h / 2.0);
    assert_eq!(r.i.press(at.0, at.1, false, &mut r.text), None);
    assert!(r.i.pull(at.0 + 2.0, at.1, &mut r.text).is_none(), "not yet");
    assert_eq!(r.i.pull(at.0 + 30.0, at.1 + 20.0, &mut r.text), Some(Outcome::DragOut(vec![file])));
    assert!(r.i.release(true).0, "that was no click");
    // a button is no handle
    let b = r.i.hits.last().unwrap().rect;
    let at = (b.x + b.w / 2.0, b.y + b.h / 2.0);
    r.i.press(at.0, at.1, false, &mut r.text);
    assert!(r.i.pull(at.0 + 40.0, at.1, &mut r.text).is_none());
    assert!(!r.i.release(true).0);
}

/// What programs have told, one for each line: (id, program, title, text, minutes ago).
fn were_told(r: &mut Run, all: &[(u32, &str, &str, &str, f64)]) {
    let time = r.i.cx.time;
    let art = |n: u32| {
        let mut p = Pixmap::new(64, 64).unwrap();
        p.fill(tiny_skia::Color::from_rgba8((n * 90 % 200) as u8 + 40, (n * 50 % 180) as u8 + 50, 200, 255));
        std::sync::Arc::new(p)
    };
    r.i.set_notes(all.iter().map(|(id, app, title, body, ago)| crate::notify::Kept {
        id: *id, time: time - ago * 60.0,
        note: crate::notify::Note { app: app.to_string(), title: title.to_string(), body: body.to_string(), art: Some(art(app.len() as u32)), open: (*app != "Backup").then(|| format!("{app}!App")) },
    }).collect());
}

/// The notification centre: opened and closed with its key, cleared one by one, by program and all together.
/// Pictures: UI_GALLERY=/some/folder cargo test the_notification_centre
#[test]
fn the_notification_centre() {
    let all = [
        (9, "Mail", "Lunch on Friday?", "Hi! Shall we meet at noon at the place by the river? I can book a table for four if everyone comes along.", 0.2),
        (8, "Messages", "Sam", "On my way", 4.0), (7, "Mail", "Your invoice", "The invoice for December is ready.", 47.0),
        (6, "Messages", "Family", "Who brings the cake?", 95.0), (5, "Backup", "Backup finished", "", 200.0), (4, "Mail", "Newsletter", "Ten ideas for the winter", 1500.0),
    ];
    for (theme, th) in crate::ui::theme::all() {
        let mut r = Run::new(Island::new());
        r.i.set_theme(th);
        r.i.win = (760.0, 460.0);
        were_told(&mut r, &all);
        r.i.toggle_notes();
        r.ms(800);
        assert_eq!((r.i.mode, r.i.page), (Some(Mode::Open), PageId::Notes), "{theme}");
        r.draw();
        assert!(r.text.cut.iter().all(|c| c.starts_with("Hi! Shall")), "{theme}: {:?}", r.text.cut);
        if let Some(dir) = std::env::var_os("UI_GALLERY") {
            let (w, h) = (r.i.win.0 as u32 * 2, 920);
            let mut pm = wall(w, h);
            if th.style.is_clear() {
                r.i.set_glass(glass_over(&pm, crate::shell::Area { x: 0, y: 0, w: w as i32, h: h as i32 }, &th));
            }
            // (as many programs as lie behind each other)
            let more: Vec<_> = all.iter().copied().chain([(3, "Calendar", "Dentist at 10:30", "Tomorrow", 1600.0), (2, "Updates", "Ready to install", "Restart when you like", 3000.0), (1, "Notes", "Shared with you", "", 5000.0)]).collect();
            were_told(&mut r, &more);
            r.i.set_pointer(Some((r.i.win.0 / 2.0, 195.0)), r.t);
            r.ms(300);
            r.i.paint(&mut Painter::new(pm.as_mut(), 2.0, &mut r.text), true);
            image::save_buffer(std::path::Path::new(&dir).join(format!("notes-{theme}.png")), pm.data(), w, h, image::ColorType::Rgba8).unwrap();
        }
    }
    let mut r = Run::new(Island::new());
    r.i.win = (760.0, 460.0);
    were_told(&mut r, &all);
    r.i.toggle_notes();
    r.ms(800);
    let left = |r: &Run| r.i.cx.notes.iter().map(|k| k.id).collect::<Vec<_>>();
    let there = |r: &Run, s: &str| r.i.hits.iter().any(|h| h.label.starts_with(s));
    let rect = |r: &Run, s: &str| r.i.hits.iter().find(|h| h.label.starts_with(s)).unwrap_or_else(|| panic!("no {s}")).rect;
    // a stack fans out first; then one is read: its program opens, and it goes
    assert!(there(&r, "Sam") && !there(&r, "Family"));
    assert_eq!(r.press("Sam, On my way"), None);
    glide(&mut r, 900);
    assert!(there(&r, "Family"));
    assert_eq!(r.press("Sam, On my way"), Some(Outcome::NotesGone(vec![8], Some("Messages!App".into()))));
    glide(&mut r, 900);
    assert_eq!(left(&r), [9, 7, 6, 5, 4]);
    // all of a program: only its latest is there, and more of it on request
    assert!(there(&r, "Lunch") && !there(&r, "Your invoice"));
    assert_eq!(r.press("Show all of this program"), None);
    glide(&mut r, 900);
    assert!(there(&r, "Your invoice"));
    assert_eq!(r.press("Show less"), None);
    glide(&mut r, 900);
    assert!(!there(&r, "Your invoice"));
    // pulled to the left a little: its buttons; a click on it puts them away again
    let pull = |r: &mut Run, s: &str, by: f32| {
        // (one that opens nothing has only its small button)
        let b = r.i.hits.iter().find(|h| h.label.starts_with(s) || h.of.starts_with(s)).unwrap_or_else(|| panic!("no {s}: {:?}", r.i.hits.iter().map(|h| h.name()).collect::<Vec<_>>())).rect;
        let (x, y) = (r.i.win.0 / 2.0, b.y + b.h / 2.0 + if b.h < 30.0 { 14.0 } else { 0.0 });
        assert!(r.i.press(x, y, false, &mut r.text).is_none());
        for i in 1..=5 {
            assert!(r.i.pull(x + by * i as f32 / 5.0, y, &mut r.text).is_none());
            r.ms(32);
        }
        let (moved, what) = r.i.release(true);
        assert!(moved, "that was no click");
        glide(r, 900);
        what
    };
    assert_eq!(pull(&mut r, "Backup finished", -120.0), None);
    assert!(there(&r, "Options"));
    assert_eq!(pull(&mut r, "Backup finished", 40.0), None);
    assert_eq!(pull(&mut r, "Backup finished", 130.0), None);
    assert!(!there(&r, "Options"));
    // what can be done with a program: the pill does not tell of it for a while
    assert_eq!(pull(&mut r, "Backup finished", -120.0), None);
    assert_eq!(r.press("Options"), None);
    glide(&mut r, 900);
    let Some(Outcome::Quiet(q)) = r.press("Mute always") else { panic!("not muted") };
    assert_eq!(q.into_iter().collect::<Vec<_>>(), [("Backup".to_string(), 0.0)]);
    glide(&mut r, 300);
    // its buttons stop growing at their size, however far it is pulled, and fade before it goes
    let wide = |r: &Run| r.i.hits.iter().find(|h| h.label == "Options").map(|h| h.rect.w);
    let b = r.i.hits.iter().find(|h| h.of.starts_with("Backup finished")).unwrap().rect;
    let (x, y) = (r.i.win.0 / 2.0, b.y + 24.0);
    r.i.press(x, y, false, &mut r.text);
    let mut seen = Vec::new();
    for by in [60.0, 120.0, 180.0, 200.0, 240.0] {
        r.i.pull(x - by, y, &mut r.text);
        r.ms(32);
        seen.push(wide(&r));
    }
    assert!(seen[0] < seen[1] && seen[1] < seen[2] && seen[2] == seen[3] && seen[4].is_none(), "{seen:?}");
    r.i.release(false);
    glide(&mut r, 900);
    // pulled far it goes: one, or the whole stack; to either side
    assert_eq!(pull(&mut r, "Backup finished", -420.0), Some(Outcome::NotesGone(vec![5], None)));
    assert_eq!(pull(&mut r, "Lunch", 420.0), Some(Outcome::NotesGone(vec![9, 7, 4], None)));
    assert_eq!(left(&r), [6]);
    // all: that is asked for once more, and not for ever
    assert_eq!(r.press("Clear all"), None);
    r.ms(100);
    assert!(there(&r, "Clear all?"));
    r.ms(5000);
    r.i.touch();
    r.ms(100);
    assert_eq!(r.press("Clear all"), None);
    r.ms(100);
    assert_eq!(r.press("Clear all?"), Some(Outcome::NotesGone(vec![6], None)));
    glide(&mut r, 1500);
    assert!(r.i.cx.notes.is_empty() && (r.i.pill_rect().3 - PAGE.1).abs() < 1.0);
    // many: the wheel goes through them, and no further than the last; two fingers to the side clear one
    let names: Vec<&str> = "a b c d e f g h i j k l m n o p q r s t".split(' ').collect();
    let many: Vec<_> = (0..20).map(|i| (100 - i, names[i as usize], "One more", "with a text", i as f64)).collect();
    were_told(&mut r, &many);
    glide(&mut r, 1200);
    r.point(0.0, 200.0);
    let page = r.i.page;
    assert!((0..60).filter(|_| {
        r.i.roll(1.0, r.t);
        r.ms(32);
        r.i.page != page || r.i.current().frame_every(&r.i.cx).is_some()
    }).count() > 10);
    if r.i.page != page {
        r.i.go(page); // (at the end the wheel turns the page)
        glide(&mut r, 1200);
    }
    r.point(0.0, 200.0);
    assert!(r.i.pan(-200.0, r.t) && r.i.pan(-200.0, r.t));
    assert_eq!(r.i.rests(r.t), None, "the fingers are still there");
    r.ms(200);
    assert!(matches!(r.i.rests(r.t), Some(Outcome::NotesGone(ids, None)) if ids.len() == 1));
    glide(&mut r, 900);
    assert_eq!(left(&r).len(), 19);
    // while it is pulled the notch stays, wherever the pointer goes
    let b = rect(&r, "One more");
    r.i.press(b.x + 60.0, b.y + 30.0, false, &mut r.text);
    r.i.set_pointer(Some((-50.0, 600.0)), r.t);
    r.i.pull(b.x + 20.0, b.y + 30.0, &mut r.text);
    glide(&mut r, 1500);
    assert_eq!(r.i.mode, Some(Mode::Open));
    r.i.release(false);
    r.point(0.0, 200.0);
    glide(&mut r, 900);
    assert_eq!(left(&r).len(), 19);
    // held, it shows all of its text
    were_told(&mut r, &[(1, "Mail", "Long", &"many words that go on and on ".repeat(20), 1.0)]);
    glide(&mut r, 1200);
    let b = rect(&r, "Long");
    r.i.press(b.x + 200.0, b.y + 60.0, false, &mut r.text);
    glide(&mut r, 700);
    assert!(r.i.release(true).0, "that was no click");
    glide(&mut r, 600);
    assert!(rect(&r, "Long").h > b.h + 30.0);
    // at rest nothing is painted
    assert_eq!(r.i.current().frame_every(&r.i.cx), None);
    // a button that is held is a click all the same; and a short text has nothing to open
    let b = r.i.hits.iter().find(|h| h.label == "Open").unwrap().rect;
    r.i.press(b.x + b.w / 2.0, b.y + b.h / 2.0, false, &mut r.text);
    glide(&mut r, 900);
    assert!(!r.i.release(true).0);
    were_told(&mut r, &[(2, "Mail", "Short", "a few words", 1.0)]);
    glide(&mut r, 1200);
    let b = rect(&r, "Short");
    r.i.press(b.x + 200.0, b.y + 60.0, false, &mut r.text);
    glide(&mut r, 900);
    assert!(!r.i.release(true).0);
    // muted without pulling, as with the keyboard
    assert_eq!(r.press("Mute"), None);
    glide(&mut r, 300);
    assert!(there(&r, "Mute for 1 hour"));
    assert_eq!(r.press("Back"), None);
    glide(&mut r, 300);
    // and with motion turned off a card can be pulled just the same
    r.i.cx.calm = true;
    assert_eq!(pull(&mut r, "Short", -420.0), Some(Outcome::NotesGone(vec![2], None)));
    r.i.cx.calm = false;
    // the key once more closes it; and turned off there is a way to turn it on
    r.i.toggle_notes();
    r.ms(800);
    assert_ne!(r.i.mode, Some(Mode::Open));
    r.i.set_notes(Vec::new());
    r.i.cx.notifications = false;
    r.i.toggle_notes();
    r.ms(800);
    assert_eq!(r.press("Turn on"), Some(Outcome::Notifications(true)));
}

/// It goes on for so long, with a picture now and then: each takes a while in a test.
fn glide(r: &mut Run, ms: u64) {
    (0..ms / 48).for_each(|_| _ = r.ms(48));
}

/// Pictures of the notification centre as it is used: UI_GALLERY=/some/folder cargo test notes_in_use -- --ignored
#[test]
#[ignore]
fn notes_in_use() {
    let Some(dir) = std::env::var_os("UI_GALLERY").map(std::path::PathBuf::from) else { return };
    let long = "Hi! Shall we meet at noon at the place by the river? I can book a table for four if everyone comes along. If it rains we could also go to the old mill, they have a fire there and the soup is very good.";
    let all = [
        (9, "Mail", "Lunch on Friday?", long, 0.2), (8, "Messages", "Sam", "On my way", 4.0), (7, "Mail", "Your invoice", "The invoice for December is ready.", 47.0),
        (6, "Messages", "Family", "Who brings the cake?", 95.0), (5, "Backups", "Backup finished", "", 200.0), (4, "Mail", "Newsletter", "Ten ideas for the winter", 1500.0),
        (3, "Calendar", "Dentist at 10:30", "Tomorrow", 1600.0), (2, "Updates", "Ready to install", "Restart when you like", 3000.0), (1, "Notes", "Shared with you", "", 5000.0),
    ];
    for (theme, th) in crate::ui::theme::all().into_iter().filter(|(n, _)| ["gradient-dark", "glass-light"].contains(&n.as_ref())) {
        for what in ["stack", "pulled", "options", "scrolled", "going", "sure", "long"] {
            let mut r = Run::new(Island::new());
            r.i.set_theme(th);
            r.i.win = (760.0, 520.0);
            were_told(&mut r, &all);
            r.i.toggle_notes();
            glide(&mut r, 900);
            let hold = |r: &mut Run, y: f32, by: f32| {
                let x = r.i.win.0 / 2.0;
                r.i.press(x, y, false, &mut r.text);
                r.i.pull(x + by, y, &mut r.text);
                r.ms(48);
            };
            match what {
                "stack" => _ = (r.press("Sam, On my way"), glide(&mut r, 900)),
                "pulled" => _ = (hold(&mut r, 165.0, -190.0), r.i.release(true), glide(&mut r, 900)),
                "options" => _ = (hold(&mut r, 165.0, -190.0), r.i.release(true), glide(&mut r, 900), r.press("Options"), glide(&mut r, 900)),
                "scrolled" => _ = (r.i.pages.iter_mut().find(|p| p.id() == PageId::Notes).unwrap().scroll((0.0, 0.0), 100.0), glide(&mut r, 900)),
                "going" => _ = (hold(&mut r, 165.0, 330.0), r.i.release(true), r.ms(96)),
                "sure" => _ = (r.press("Clear all"), r.ms(48)),
                _ => _ = (hold(&mut r, 100.0, 0.0), glide(&mut r, 900), r.i.release(true), glide(&mut r, 600)),
            }
            let (w, h) = (r.i.win.0 as u32 * 2, 1040);
            let mut pm = wall(w, h);
            if th.style.is_clear() {
                r.i.set_glass(glass_over(&pm, crate::shell::Area { x: 0, y: 0, w: w as i32, h: h as i32 }, &th));
            }
            r.i.paint(&mut Painter::new(pm.as_mut(), 2.0, &mut r.text), true);
            image::save_buffer(dir.join(format!("use-{theme}-{what}.png")), pm.data(), w, h, image::ColorType::Rgba8).unwrap();
        }
    }
}

/// A card on its way out, frame by frame: UI_GALLERY=/some/folder cargo test notes_going -- --ignored
#[test]
#[ignore]
fn notes_going() {
    let Some(dir) = std::env::var_os("UI_GALLERY").map(std::path::PathBuf::from) else { return };
    for (name, by) in [("click", -190.0f32), ("left", -300.0), ("right", 230.0)] {
        let mut r = Run::new(Island::new());
        r.i.set_theme(Theme::of(Style::Gradient, true));
        r.i.win = (760.0, 520.0);
        were_told(&mut r, &[(3, "Mail", "Lunch on Friday?", "Hi! Shall we meet?", 0.2), (2, "Messages", "Sam", "On my way", 4.0), (1, "Backups", "Backup finished", "", 200.0)]);
        r.i.toggle_notes();
        glide(&mut r, 900);
        let (w, h) = (r.i.win.0 as u32 * 2, 440);
        let mut strip = Pixmap::new(w, h * 12).unwrap();
        let mut n = 0;
        let mut shot = |r: &mut Run| {
            let mut pm = wall(w, 1040);
            r.i.set_glass(glass_over(&pm, crate::shell::Area { x: 0, y: 0, w: w as i32, h: 1040 }, &r.i.theme));
            r.i.paint(&mut Painter::new(pm.as_mut(), 2.0, &mut r.text), true);
            let (one, from) = ((w * h * 4) as usize, (w * 180 * 4) as usize);
            strip.data_mut()[n * one..(n + 1) * one].copy_from_slice(&pm.data()[from..from + one]);
            n += 1;
        };
        let (x, y) = (r.i.win.0 / 2.0, 165.0);
        r.i.press(x, y, false, &mut r.text);
        for i in 1..=5 {
            r.i.pull(x + by * i as f32 / 5.0, y, &mut r.text);
            r.ms(16);
            shot(&mut r);
        }
        r.i.release(true);
        if name == "click" {
            glide(&mut r, 600);
            let b = r.i.hits.iter().find(|h| h.label == "Clear" && h.rect.w > 50.0).unwrap().rect;
            r.i.click(b.x + b.w / 2.0, b.y + b.h / 2.0, false);
        }
        for _ in 0..7 {
            r.ms(32);
            shot(&mut r);
        }
        image::save_buffer(dir.join(format!("going-{name}.png")), strip.data(), w, h * 12, image::ColorType::Rgba8).unwrap();
    }
}

/// How long each frame takes while the notch opens and closes, and while what is behind it changes:
/// cargo test frame_time -- --ignored --nocapture
#[test]
#[ignore]
fn frame_time() {
    use crate::shell::Area;
    const S: f32 = 1.5;
    for page in [PageId::Notes, PageId::Control, PageId::Music, PageId::Home] {
        for dark in [true, false] {
            let th = Theme::of(Style::Glass, dark);
            let mut r = Run::new(Island::new());
            r.i.fixed_window = true;
            r.i.set_theme(th);
            r.i.set_notes((0..30).map(|id| crate::notify::Kept { id, note: crate::notify::Note { app: format!("App {}", id % 5), title: format!("Title {id}"), body: "Some words that say a little more about it, over two lines of the card".into(), ..Default::default() }, time: 1_790_000_000.0 }).collect());
            let mut art = Pixmap::new(300, 300).unwrap();
            Painter::new(art.as_mut(), 1.0, &mut r.text).gradient_rect(0.0, 0.0, 300.0, 300.0, 0.0, (0.25, 0.16, 0.45), (0.95, 0.52, 0.35), 1.0);
            r.i.set_media(Some(MediaInfo { art: Some(std::sync::Arc::new(art)), ..media(true) }));
            r.i.win = r.i.window_size();
            let (w, h) = ((r.i.win.0 * S) as u32, (r.i.win.1 * S) as u32);
            let glass = |n: u32| {
                let mut p = wall(w, h);
                p.data_mut()[(n as usize * 40)..].iter_mut().take(4000).for_each(|v| *v = 200);
                glass_over(&p, Area { x: 0, y: 0, w: w as i32, h: h as i32 }, &th)
            };
            r.i.set_glass(glass(0));
            r.i.go(page);
            r.ms(800);
            r.i.set_pointer(None, r.t);
            let mut pm = Pixmap::new(w, h).unwrap();
            // (what is behind it is another picture each 200 ms, as over a window that changes)
            let mut run = |r: &mut Run, what: &str, n: u32, changes: bool| {
                let mut all: Vec<f64> = Vec::new();
                for i in 0..n {
                    r.t += Duration::from_millis(16);
                    if changes && i % 12 == 5 {
                        r.i.set_glass(glass(i));
                    }
                    let t = Instant::now();
                    if r.i.step(r.t).redraw {
                        r.i.draw(&mut Painter::new(pm.as_mut(), S, &mut r.text), false);
                        all.push(t.elapsed().as_secs_f64() * 1000.0);
                    }
                }
                let (sum, most) = (all.iter().sum::<f64>(), all.iter().copied().fold(0.0, f64::max));
                println!("{page:?} dark {dark} {what}: {} frames, {:.1} ms each, {most:.1} the longest, {} over 12", all.len(), sum / all.len().max(1) as f64, all.iter().filter(|a| **a > 12.0).count());
            };
            for _ in 0..2 {
                r.i.open_on(page);
                run(&mut r, "opens", 40, false);
                run(&mut r, "stays", 120, true);
                r.i.close();
                run(&mut r, "closes", 40, false);
            }
        }
    }
}
