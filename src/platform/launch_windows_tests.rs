use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::time::SystemTime;

use windows::Win32::Graphics::Gdi::{InvalidateRect, BitBlt, SRCCOPY, BeginPaint, CreateSolidBrush, EndPaint, FillRect, GetDC, GetPixel, ReleaseDC, PAINTSTRUCT};
use windows::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows::Win32::UI::WindowsAndMessaging::{FindWindowExW, GetClientRect, ShowWindow, SW_HIDE, SW_SHOWMINNOACTIVE, SW_SHOWNOACTIVATE, WM_PAINT, WS_CAPTION, WS_OVERLAPPEDWINDOW, WS_SYSMENU};

use super::*;
use crate::genie::Face;

// ---- a program that starts: this one again, told what to do ----

const CHILD: &str = "CREATIVE_ISLAND_LAUNCH_CHILD";

/// It has nothing on its window yet.
static EMPTY: AtomicBool = AtomicBool::new(false);

fn clock() -> f64 {
    SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64() * 1000.0)
}

/// The program: it does what its words say, one after the other.
#[test]
#[ignore]
fn launch_child() {
    unsafe extern "system" fn colours(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        unsafe {
            if m != WM_PAINT {
                return DefWindowProcW(h, m, w, l);
            }
            let (mut p, mut r) = (PAINTSTRUCT::default(), RECT::default());
            let dc = BeginPaint(h, &mut p);
            let _ = GetClientRect(h, &mut r);
            if !EMPTY.load(Ordering::SeqCst) {
                for (i, c) in [0x2040C0, 0x40C020, 0xC02040, 0x20C0C0, 0xC0C020, 0xC020C0, 0x808080, 0x4080FF].into_iter().enumerate() {
                    let (x, y) = (i as i32 % 4, i as i32 / 4);
                    let brush = CreateSolidBrush(COLORREF(c));
                    FillRect(dc, &RECT { left: r.right * x / 4, top: r.bottom * y / 2, right: r.right * (x + 1) / 4, bottom: r.bottom * (y + 1) / 2 }, brush);
                    let _ = DeleteObject(brush.into());
                }
            }
            let _ = EndPaint(h, &p);
        }
        LRESULT(0)
    }
    let Ok(words) = std::env::var(CHILD) else { return };
    let _ = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    std::thread::spawn(|| {
        let _ = std::io::stdin().read_line(&mut String::new());
        std::process::exit(0);
    });
    let class = w!("creative-island launch test");
    unsafe { RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(colours), lpszClassName: class, ..Default::default() }) };
    let mut last = HWND::default();
    let say = |what: &str, h: HWND| {
        println!("{what} {} {:.2}", h.0 as u64, clock());
        let _ = std::io::stdout().flush();
    };
    let turn = |ms: u64| {
        let until = Instant::now() + Duration::from_millis(ms);
        let mut m = MSG::default();
        loop {
            while unsafe { PeekMessageW(&mut m, None, 0, 0, PM_REMOVE) }.as_bool() {
                unsafe { DispatchMessageW(&m) };
            }
            if Instant::now() >= until {
                break;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    };
    for word in words.split(',') {
        let (what, n) = word.split_once(' ').unwrap_or((word, "0"));
        let all: Vec<i32> = n.split(' ').filter_map(|n| n.parse().ok()).collect();
        match what {
            "wait" => turn(all[0] as u64),
            "make" | "splash" | "dialog" => {
                let (x, y, w, h) = (all[0], all[1], all[2], all[3]);
                let (ex, how) = match what {
                    "make" => (Default::default(), WS_OVERLAPPEDWINDOW),
                    "splash" => (WS_EX_TOOLWINDOW | WS_EX_TOPMOST, WS_POPUP),
                    _ => (WS_EX_TOPMOST, WS_POPUP | WS_CAPTION | WS_SYSMENU),
                };
                last = unsafe { CreateWindowExW(ex, class, w!("test"), how, x, y, w, h, None, None, None, None) }.unwrap();
                say("made", last);
            }
            "empty" => EMPTY.store(true, Ordering::SeqCst),
            "paint" => {
                EMPTY.store(false, Ordering::SeqCst);
                let _ = unsafe { InvalidateRect(Some(last), None, true) };
            }
            "move" => _ = unsafe { SetWindowPos(last, None, all[0], all[1], all[2], all[3], SWP_NOACTIVATE | SWP_NOZORDER) },
            "top" => _ = unsafe { SetWindowPos(last, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE) },
            "hide" => _ = unsafe { ShowWindow(last, SW_HIDE) },
            "close" => _ = unsafe { DestroyWindow(last) },
            "small" => _ = unsafe { ShowWindow(last, SW_SHOWMINNOACTIVE) },
            "show" => {
                say("shows", last);
                let _ = unsafe { ShowWindow(last, SW_SHOWNOACTIVATE) };
            }
            _ => panic!("{what}"),
        }
    }
    turn(20_000);
}

struct Program {
    child: Child,
    _until: ChildStdin,
    said: Receiver<(String, u64, f64)>,
}

impl Program {
    fn new(words: &str) -> Program {
        let _ = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args(["platform::genie::launch::tests::launch_child", "--exact", "--ignored", "--nocapture"])
            .env(CHILD, words).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
        let (until, out) = (child.stdin.take().unwrap(), child.stdout.take().unwrap());
        let (tell, said) = channel();
        std::thread::spawn(move || {
            for l in BufReader::new(out).lines().map_while(Result::ok) {
                let w: Vec<&str> = l.split(' ').collect();
                // (the first line has the name of the test before it)
                if let [.., what, id, at] = w[..] {
                    if let (Ok(id), Ok(at)) = (id.parse(), at.parse()) {
                        let _ = tell.send((what.to_string(), id, at));
                    }
                }
            }
        });
        Program { child, _until: until, said }
    }
}

impl Drop for Program {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

thread_local! {
    static NEW: RefCell<Vec<(u32, u64, f64)>> = const { RefCell::new(Vec::new()) };
}

fn colour(x: i32, y: i32) -> u32 {
    unsafe {
        let dc = GetDC(None);
        let c = GetPixel(dc, x, y).0;
        ReleaseDC(None, dc);
        c
    }
}

/// What Windows lets us do to a window of another program that is just being made: when we hear of it, whether
/// its opening animation can still be turned off, and what is seen of it.
#[test]
#[ignore = "shows windows"]
fn what_can_be_done_to_a_new_window() {
    unsafe extern "system" fn new(_: HWINEVENTHOOK, what: u32, h: HWND, object: i32, child: i32, _: u32, _: u32) {
        if object == OBJID_WINDOW.0 && child == 0 && is_called(h, &["creative-island launch test"]) {
            if what == EVENT_OBJECT_CREATE && CALMS.get() {
                set(h, DWMWA_TRANSITIONS_FORCEDISABLED, true);
            }
            NEW.with_borrow_mut(|n| n.push((what, h.0 as u64, clock())));
        }
    }
    thread_local!(static CALMS: Cell<bool> = const { Cell::new(false) });
    for (calms, gap) in [(false, 100), (true, 100), (true, 5), (true, 0)] {
        CALMS.set(calms);
        for _ in 0..3 {
            let hook = Hook(unsafe { SetWinEventHook(EVENT_OBJECT_CREATE, EVENT_OBJECT_SHOW, None, Some(new), 0, 0, WINEVENT_OUTOFCONTEXT) });
            let p = Program::new(&format!("make 300 200 700 500,wait {gap},show,wait 5000"));
            let (mut seen, mut m, begun) = (Vec::new(), MSG::default(), Instant::now());
            // (a corner that is outside of it as long as Windows draws it smaller, and its middle)
            while begun.elapsed() < Duration::from_millis(2500) && seen.len() < 40 {
                while unsafe { PeekMessageW(&mut m, None, 0, 0, PM_REMOVE) }.as_bool() {
                    unsafe { DispatchMessageW(&m) };
                }
                if NEW.with_borrow(|n| n.iter().any(|n| n.0 == EVENT_OBJECT_SHOW)) {
                    seen.push((clock(), colour(330, 260), colour(400, 300)));
                    std::thread::sleep(Duration::from_millis(4));
                } else {
                    std::thread::sleep(Duration::from_micros(200));
                }
            }
            drop(hook);
            let said: Vec<_> = p.said.try_iter().collect();
            let new = NEW.take();
            let at = |what: &str| said.iter().find(|s| s.0 == what).map(|s| s.2).unwrap();
            let heard = |what: u32| new.iter().find(|n| n.0 == what).map(|n| n.2).unwrap();
            let last = seen.last().unwrap();
            let there = seen.iter().find(|s| (s.1, s.2) == (last.1, last.2)).unwrap();
            // (only whether it changed, never what was there)
            let steps = { let mut c: Vec<_> = seen.iter().map(|s| s.2).collect(); c.dedup(); c.len() };
            println!(
                "calm first: {calms}, {gap} ms from made to shown: heard {:.1} ms after it was made, {:.1} ms after it was to be shown; as it stays {:.0} ms after that, in {steps} steps",
                heard(EVENT_OBJECT_CREATE) - at("made"), heard(EVENT_OBJECT_SHOW) - at("shows"), there.0 - at("shows")
            );
        }
    }
}

// ---- the whole way ----

const ICON: Area = Area { x: 1100, y: 800, w: 64, h: 64 };
/// The card's own colour, which nothing else has; and those of the window's first part and its last.
const CARD: u32 = 0xF000F0;
const FIRST: u32 = 0x2040C0;
const LAST: u32 = 0x4080FF;

/// An icon in one colour with a white spot, so that one can tell what is seen.
fn face() -> Face {
    let mut p = Pixmap::new(128, 128).unwrap();
    for (i, c) in p.pixels_mut().iter_mut().enumerate() {
        let (x, y) = (i % 128, i / 128);
        let spot = (48..80).contains(&x) && (48..80).contains(&y);
        *c = if spot { tiny_skia::PremultipliedColorU8::from_rgba(255, 255, 255, 255) } else { tiny_skia::PremultipliedColorU8::from_rgba(0xF0, 0, 0xF0, 255) }.unwrap();
    }
    Face(std::sync::Arc::new(crate::shell::Art::new(p).unwrap()))
}

fn launch(place: Option<Area>) -> Launch {
    let key = format!("file:{}", std::env::current_exe().unwrap().display());
    Launch { id: crate::launch::number(), key, icon: ICON, rests: ICON, face: Some(face()), place, others: Vec::new() }
}

/// How many of our windows of this test someone can see.
fn shown() -> usize {
    let (mut last, mut n) = (None, 0);
    while let Some(h) = unsafe { FindWindowExW(None, last, w!("creative-island genie"), None) }.ok().filter(|h| !h.is_invalid()) {
        last = Some(h);
        n += (is_ours(h) && !cloaked(h) && unsafe { IsWindowVisible(h) }.as_bool()) as usize;
    }
    n
}

/// Whose colour is seen at a point; nothing else about it is looked at.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Seen {
    Else,
    Card,
    Window,
}

fn seen(x: i32, y: i32, window: u32) -> Seen {
    whose(colour(x, y), window)
}

fn whose(c: u32, window: u32) -> Seen {
    let near = |a: u32| (0..3).all(|i| ((a >> (8 * i) & 255) as i32 - (c >> (8 * i) & 255) as i32).abs() < 12);
    if near(CARD) { Seen::Card } else if near(window) { Seen::Window } else { Seen::Else }
}

/// What was seen when a program was started.
#[derive(Debug)]
struct Went {
    /// Since the click (ms): the first picture of the card at the icon, and when all was over.
    first: f64,
    over: f64,
    /// At two corners of the window, one after the other, and since when (ms).
    corners: [Vec<(Seen, f64)>; 2],
    told: Vec<Vec<Flies>>,
    at: Option<Area>,
    looks: u32,
}

impl Went {
    /// The card came first, from its icon on, and the window is seen in the end; and never before the card was
    /// at both corners.
    fn is_good(&self) -> bool {
        let when = |i: usize, s: Seen| self.corners[i].iter().find(|c| c.0 == s).map(|c| c.1);
        let far = when(0, Seen::Window).zip(when(1, Seen::Card)).is_some_and(|(w, c)| w > c + 40.0);
        self.ways() == [Way::Out] && far && [0, 1].iter().all(|i| [&[Seen::Window][..], &[Seen::Card, Seen::Window]].contains(&&self.order(*i)[..]))
    }

    fn order(&self, i: usize) -> Vec<Seen> {
        self.corners[i].iter().map(|c| c.0).filter(|s| *s != Seen::Else).collect()
    }

    fn ways(&self) -> Vec<Way> {
        let mut all: Vec<Way> = self.told.iter().filter_map(|t| Some(t.first()?.way)).collect();
        all.dedup();
        all
    }
}

struct Stage {
    g: Genie,
    told: Receiver<Vec<Flies>>,
    _dir: crate::store::TestDir,
}

impl Stage {
    fn new(name: &str) -> Stage {
        let _ = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
        let (tell, told) = channel();
        let dir = crate::store::TestDir::new(name);
        let g = Genie::with(dir.0.join("genie.txt"), Box::new(move |f| _ = tell.send(f))).unwrap();
        g.set(Layout { look: Look::Card, ..Default::default() });
        std::thread::sleep(Duration::from_millis(400));
        Stage { g, told, _dir: dir }
    }

    /// Start the program that does this, and look on for so long. `window`: where it will be, `then`: what is
    /// done meanwhile.
    fn run(&self, words: &str, place: Option<Area>, window: Area, long: u64, prime: bool, mut then: impl FnMut(f64, &Launch)) -> Went {
        assert_eq!(shown(), 0);
        let l = launch(place);
        if prime {
            self.g.prime(l.clone());
            std::thread::sleep(Duration::from_millis(150));
        }
        while self.told.try_recv().is_ok() {}
        let points = [(window.x + 40, window.y + 60, FIRST), (window.x + window.w - 40, window.y + window.h - 30, LAST)];
        let ms = |t: Instant| t.elapsed().as_secs_f64() * 1000.0;
        // (one look at all points for each picture of the screen: they are read together)
        let (icon, all) = ((ICON.x + 8, ICON.y + 32), around(window, ICON));
        let mut canvas = Canvas::new(all.w, all.h).unwrap();
        let mut look = || {
            unsafe {
                let dc = GetDC(None);
                let _ = BitBlt(canvas.dc, 0, 0, all.w, all.h, Some(dc), all.x, all.y, SRCCOPY);
                ReleaseDC(None, dc);
            }
            let b = canvas.bytes();
            [icon, (points[0].0, points[0].1), (points[1].0, points[1].1)].map(|(x, y)| {
                let i = ((y - all.y) * all.w + x - all.x) as usize * 4;
                b[i + 2] as u32 | (b[i + 1] as u32) << 8 | (b[i] as u32) << 16
            })
        };
        let begun = Instant::now();
        self.g.begin(l.clone());
        let p = Program::new(words);
        let mut w = Went { first: f64::MAX, over: 0.0, corners: Default::default(), told: Vec::new(), at: None, looks: 0 };
        let mut id = None;
        while ms(begun) < long as f64 {
            let now = look();
            w.looks += 1;
            if w.first == f64::MAX && whose(now[0], 1) == Seen::Card {
                w.first = ms(begun);
            }
            for (((.., c), at), all) in points.iter().zip(&now[1..]).zip(&mut w.corners) {
                let s = whose(*at, *c);
                if all.last().is_none_or(|l| l.0 != s) {
                    all.push((s, ms(begun)));
                }
            }
            if shown() > 0 {
                w.over = ms(begun);
            }
            w.told.extend(self.told.try_iter());
            for (_, i, _) in p.said.try_iter().filter(|s| s.0 == "made") {
                id = Some(i);
            }
            if let Some(a) = id.and_then(|i| visible(handle(i))).filter(|a| a.w > 0) {
                w.at = Some(a);
            }
            then(ms(begun), &l);
        }
        w
    }
}

const WINDOW: Area = Area { x: 300, y: 200, w: 800, h: 520 };

fn made(first: &str, last: &str) -> String {
    format!("{first}make {} {} {} {},wait 30,show{last}", WINDOW.x, WINDOW.y, WINDOW.w, WINDOW.h)
}

/// A program is started: where its window was the last time is known or not, it is quick or slow, it opens
/// elsewhere. Nobody sees the window before the card is there, and nothing is left. (Don't click meanwhile: a
/// card makes way for that.)
#[test]
#[ignore = "shows windows"]
fn real_start() {
    use Seen::Window;
    let s = Stage::new("start");
    let nothing = |_: f64, _: &Launch| {};
    let tell = |what: &str, w: &Went| println!("{what}: first after {:.0} ms, over {:.0} ms, {} looks, corners {:.0?}", w.first, w.over, w.looks, w.corners);
    // it is not known where: the icon waits, then the card flies out of it
    let w = s.run(&made("wait 500,", ""), None, WINDOW, 3000, false, nothing);
    tell("place unknown", &w);
    let at = w.at.unwrap();
    assert!(w.is_good() && shown() == 0);
    for prime in [false, true] {
        for (what, wait) in [("at once", ""), ("after 300 ms", "wait 300,"), ("after 900 ms", "wait 900,")] {
            let w = s.run(&made(wait, ""), Some(at), WINDOW, 2800, prime, nothing);
            tell(&format!("place known, laid out before: {prime}, {what}"), &w);
            assert!(w.is_good() && (!prime || w.first < 60.0) && shown() == 0);
            assert!(w.told.last().unwrap().is_empty() && w.told.iter().flatten().any(|f| f.brings) && w.told.iter().flatten().any(|f| !f.brings));
        }
    }
    // it is somewhere else by now
    for wait in ["", "wait 800,"] {
        let w = s.run(&made(wait, ""), Some(Area { x: 900, y: 300, w: 500, h: 300 }), WINDOW, 2800, true, nothing);
        tell("elsewhere", &w);
        assert_eq!((w.order(0).last(), w.order(1).last(), w.ways(), shown()), (Some(&Window), Some(&Window), vec![Way::Out], 0));
    }
}

/// The pointer stays on the icon, so a click would put the window away: its picture is asked for while the card
/// is still out. The click does so then, and again when the window is back.
#[test]
#[ignore = "shows windows"]
fn real_start_then_put_away() {
    let s = Stage::new("start-away");
    let its = || unsafe { FindWindowExW(None, None, w!("creative-island launch test"), None) }.ok().filter(|h| !h.is_invalid());
    for (looks, clicks) in [(250.0, 1500.0), (250.0, 420.0), (120.0, 330.0)] {
        let (mut set, mut told, mut clicked, mut away) = (false, false, None, None);
        s.run(&made("", ""), Some(WINDOW), WINDOW, 3600, true, |t, _| {
            let Some(h) = its().filter(|h| visible(*h).is_some_and(|a| a.w > 0) && unsafe { IsWindowVisible(*h) }.as_bool()) else { return };
            let id = h.0 as u64;
            if !std::mem::replace(&mut set, true) {
                let area = visible(h).unwrap_or_default();
                s.g.set(Layout { look: Look::Card, spots: vec![crate::genie::Spot { id, minimised: false, area, icon: ICON, alone: false }], ..Default::default() });
                away = None;
                clicked = Some(t);
            }
            let since = t - clicked.unwrap_or(t);
            if since > looks && !std::mem::replace(&mut told, true) {
                s.g.expect(id, Way::In);
            }
            if since > clicks && away.is_none() {
                s.g.minimise(id);
                away = Some(t);
            }
            if away.is_some_and(|a| t > a + 1000.0) {
                assert!(unsafe { IsIconic(h) }.as_bool(), "{looks} {clicks}: it is put away");
            }
        });
        assert!(away.is_some());
        s.g.set(Layout { look: Look::Card, ..Default::default() });
        // (what was laid out for a click is kept for a while, too faint to be seen)
        assert!(until(KEPT + Duration::from_millis(500), || shown() == 0), "nothing is left");
    }
}

/// Programs that do something else than to open their window.
#[test]
#[ignore = "shows windows"]
fn real_start_of_strange_programs() {
    use Seen::{Card, Window};
    let s = Stage::new("start-strange");
    let nothing = |_: f64, _: &Launch| {};
    let tell = |what: &str, w: &Went| println!("{what}: first {:.0} ms, over {:.0} ms, {:?}, corners {:.0?}", w.first, w.over, w.ways(), w.corners);
    let at = s.run(&made("", ""), None, WINDOW, 2200, false, nothing).at.unwrap();
    let here = |words: &str, place: Option<Area>, long: u64| {
        let w = s.run(words, place, WINDOW, long, true, nothing);
        assert_eq!(shown(), 0, "something is left");
        w
    };
    let w = here("wait 9000", Some(at), 3000);
    tell("no window ever", &w);
    assert!(w.ways() == [Way::Out, Way::In] && w.over < 2150.0 && w.order(0) == [Card]);
    let w = here(&made("wait 2300,", ""), Some(at), 4600);
    tell("after 2.3 s", &w);
    assert!(w.ways() == [Way::Out, Way::In, Way::Out] && w.order(0) == [Card, Card, Window] || w.order(0) == [Card, Window]);
    let w = here(&format!("make {} {} {} {},wait 2300,show", WINDOW.x, WINDOW.y, WINDOW.w, WINDOW.h), Some(at), 4600);
    tell("made at once, shown after 2.3 s", &w);
    assert_eq!((w.ways(), w.order(0)), (vec![Way::Out], vec![Card, Window]));
    let w = here(&made("wait 200,splash 500 350 400 250,show,wait 700,close,", ""), Some(at), 3800);
    tell("a start picture first", &w);
    assert_eq!((w.ways(), w.order(0).last()), (vec![Way::Out], Some(&Window)));
    let w = here("wait 200,dialog 500 350 400 250,show,wait 5000", Some(at), 2500);
    tell("a question", &w);
    assert!(w.over < 700.0 + w.told.len() as f64, "it is not covered");
    let w = here(&format!("wait 800,make {} {} {} {},top,empty,show,wait 300,paint", WINDOW.x, WINDOW.y, WINDOW.w, WINDOW.h), Some(at), 3200);
    tell("always on top, and empty for 300 ms", &w);
    assert_eq!((w.ways(), w.order(0)), (vec![Way::Out], vec![Card, Window]));
    let w = here(&made("empty,", ",wait 350,paint"), Some(at), 3200);
    tell("empty for 350 ms", &w);
    assert_eq!(w.order(0), [Card, Window]);
    let w = here(&made("empty,", ""), Some(at), 3200);
    tell("empty for good", &w);
    let w = here(&made("", ",wait 150,hide,wait 120,show"), Some(at), 3200);
    tell("hides for a moment", &w);
    assert_eq!((w.ways(), w.order(0).last()), (vec![Way::Out], Some(&Window)));
    let w = here(&made("", ",wait 150,close"), Some(at), 2500);
    tell("closes at once", &w);
    assert!(w.over < 1500.0);
    let w = here(&format!("make {} {} {} {},small", WINDOW.x, WINDOW.y, WINDOW.w, WINDOW.h), Some(at), 2500);
    tell("opens put away", &w);
    assert_eq!(w.ways(), [Way::Out, Way::In]);
    let w = here(&made("", ",wait 200,move 200 150 700 500"), Some(at), 3000);
    tell("moves while it opens", &w);
    assert_eq!((w.ways(), w.order(0).last()), (vec![Way::Out], Some(&Window)));
}

/// Someone calls it back, starts another one, or the effect ends in the middle.
#[test]
#[ignore = "shows windows"]
fn real_start_that_is_broken_off() {
    let s = Stage::new("start-off");
    let at = Area { x: 311, y: 200, w: 778, h: 509 };
    let mut done = false;
    let w = s.run("wait 9000", Some(at), WINDOW, 2500, true, |t, l| if t > 700.0 && !std::mem::replace(&mut done, true) { s.g.recall(l.id) });
    println!("called back: over {:.0} ms, {:?}", w.over, w.ways());
    assert!(w.ways() == [Way::Out, Way::In] && w.over < 1400.0 && shown() == 0);
    done = false;
    let w = s.run("wait 9000", Some(at), WINDOW, 3000, true, |t, l| if t > 400.0 && !std::mem::replace(&mut done, true) { s.g.begin(Launch { id: crate::launch::number(), key: "file:another".into(), ..l.clone() }) });
    println!("another one: over {:.0} ms", w.over);
    assert!(w.told.iter().all(|t| t.len() <= 1) && w.told.iter().flatten().map(|f| f.id).collect::<HashSet<_>>().len() == 2 && shown() == 0);
    // (Win+D, as the keys tell it)
    done = false;
    let w = s.run("wait 9000", Some(at), WINDOW, 1500, true, |t, _| if t > 400.0 && !std::mem::replace(&mut done, true) { say(SETTLE); });
    println!("something else: over {:.0} ms", w.over);
    assert!(w.over < 700.0);
    s.g.begin(launch(Some(at)));
    let _p = Program::new(&made("", ""));
    std::thread::sleep(Duration::from_millis(100));
    drop(s);
    std::thread::sleep(Duration::from_millis(60));
    assert_eq!(shown(), 0, "the effect has ended");
}

/// How evenly the screen shows a card that flies to a large window, as Windows itself counts its pictures.
#[test]
#[ignore = "shows windows"]
fn how_smooth_a_start_is() {
    let s = Stage::new("start-smooth");
    let deck = card::Deck::new().unwrap();
    let all = all_screens();
    let place = Area { x: all.x + 60, y: all.y + 60, w: (all.w - 120).min(1800), h: (all.h - 120).min(1050) };
    let every = period().as_secs_f64() * 1000.0;
    let (mut gaps, mut waits) = (Vec::new(), Vec::new());
    for _ in 0..8 {
        let l = launch(Some(place));
        s.g.prime(l.clone());
        std::thread::sleep(Duration::from_millis(200));
        let t = Instant::now();
        s.g.begin(l.clone());
        while seen(place.x + place.w / 2, place.y + 300, 1) != Seen::Card && t.elapsed() < Duration::from_millis(500) {}
        waits.push(t.elapsed().as_secs_f64() * 1000.0);
        let (mut last, begun) = (deck.last_picture().unwrap(), Instant::now());
        while begun.elapsed() < Duration::from_millis(400) {
            let _ = unsafe { DwmFlush() };
            let now = deck.last_picture().unwrap();
            if now > last {
                gaps.push((now - last) * 1000.0);
            }
            last = now;
        }
        s.g.recall(l.id);
        std::thread::sleep(Duration::from_millis(700));
        while s.told.try_recv().is_ok() {}
    }
    let late = gaps.iter().filter(|g| **g > every * 1.5).count();
    println!("{} pictures, {late} late, at most {:.1} ms apart (the screen: {every:.1} ms); in the middle of its way after {waits:.0?} ms", gaps.len(), gaps.iter().copied().fold(0.0, f64::max));
    assert_eq!(shown(), 0);
}
