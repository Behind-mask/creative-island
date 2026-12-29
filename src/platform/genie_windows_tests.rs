use std::cell::Cell;
use std::collections::HashSet;
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Command, Stdio};

use windows::Win32::Graphics::Dwm::DWMWA_CLOAKED;
use windows::Win32::Graphics::Gdi::{BeginPaint, CreateSolidBrush, EndPaint, FillRect, UpdateWindow, PAINTSTRUCT};
use windows::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowExW, GetClientRect, GetWindowRect, RemovePropW, PostMessageW, ShowWindow, SW_SHOWMINNOACTIVE, SW_SHOWNOACTIVATE, WM_PAINT, WS_OVERLAPPEDWINDOW,
};

use super::*;
use crate::genie::Spot;
use crate::store::TestDir;

// ---- giving back ----

/// Windows 1 to 9 belong to program 7; 5 is of one with more rights.
#[derive(Default)]
struct Fake {
    calm: RefCell<HashSet<u64>>,
    calls: Cell<u32>,
    /// These have another owner by now.
    others: RefCell<HashSet<u64>>,
}

impl System for Fake {
    fn owner(&self, id: u64) -> Option<u32> {
        if self.others.borrow().contains(&id) { return Some(8) }
        (1..10).contains(&id).then_some(7)
    }

    fn animate(&self, id: u64, on: bool) -> bool {
        self.calls.set(self.calls.get() + 1);
        if id == 5 {
            return false;
        }
        if on { self.calm.borrow_mut().remove(&id) } else { self.calm.borrow_mut().insert(id) };
        true
    }
}

#[test]
fn every_window_gets_its_animation_back() {
    let d = TestDir::new("genie-note");
    let note = d.0.join("sub").join("genie.txt");
    let (f, mut c) = (Fake::default(), Calm::default());
    give_back(&note, &f); // (nothing to do)
    c.follow([1, 2, 5, 77].into_iter(), &note, &f).unwrap();
    assert_eq!(*f.calm.borrow(), HashSet::from([1, 2]));
    assert!(c.has(1) && !c.has(5) && !c.has(77));
    // the same again: nothing is done, also not for the one that refused
    let calls = f.calls.get();
    c.follow([1, 2, 5].into_iter(), &note, &f).unwrap();
    assert_eq!(f.calls.get(), calls);
    // one that the Dock no longer shows is still written down
    c.follow([3].into_iter(), &note, &f).unwrap();
    assert_eq!(std::fs::read_to_string(&note).unwrap(), "1 7\n2 7\n3 7\n");
    // (the app was killed: only the note is left)
    drop(c);
    f.others.borrow_mut().insert(2);
    let calls = f.calls.get();
    give_back(&note, &f);
    assert_eq!((f.calls.get() - calls, f.calm.borrow().clone()), (2, HashSet::from([2])), "a number that was given again is left alone");
    assert!(!note.exists());
    give_back(&note, &f);
    assert_eq!(f.calls.get(), calls + 2);
}

/// Firefox turns Windows' animation on again each time it comes back: it is off again before the next one.
#[test]
fn who_switches_it_on_again_is_calmed_again() {
    let (d, s) = (TestDir::new("genie-again"), Fake::default());
    let mut c = Calm::default();
    c.follow([1, 5].into_iter(), &d.0.join("genie.txt"), &s).unwrap();
    s.calm.borrow_mut().clear();
    c.again(&s);
    assert_eq!(*s.calm.borrow(), HashSet::from([1]), "not the one that refused");
    c.end(&s);
    assert!(s.calm.borrow().is_empty());
}

/// A window that has not painted itself shows Windows' soft picture of the wallpaper: many colours, but
/// nothing drawn. One with a line of text on it is a window.
#[test]
fn an_unpainted_window_is_blank() {
    let shot = |text: bool| {
        let mut canvas = Canvas::new(640, 400).unwrap();
        for (i, p) in canvas.bytes().chunks_exact_mut(4).enumerate() {
            let (x, y) = (i % 640, i / 640);
            let ink = text && (100..112).contains(&y) && x > 60 && x < 500 && x % 7 < 2;
            p.copy_from_slice(&if ink { [240, 240, 240, 255] } else { [120 + (x / 16) as u8, 130 + (y / 8) as u8, 140, 255] });
        }
        Shot { canvas, turned: None, edge: Edge::Bottom, look: Look::Card, at: Area { x: 0, y: 0, w: 640, h: 400 }, point: 1.0, taken: Instant::now(), room: None }
    };
    assert!(shot(false).is_blank() && !shot(true).is_blank());
    // (of a program that has just opened its title alone says nothing)
    assert!(shot(false).is_empty() && !shot(true).is_empty() && Shot { point: 3.0, ..shot(true) }.is_empty());
}

/// Only a press that begins on the button is one: not a drag across it, nor one that is held.
#[test]
fn a_press_on_the_button_counts_once_and_only_there() {
    let t = Instant::now();
    let hover = || Hover { sure: true, tick: 1, window: HWND::default(), at: (100, 10), since: t, up: false };
    let mut h = hover();
    assert_eq!(h.next((100, 10), true, t), Hovers::On, "it was down when it came");
    assert_eq!(h.next((102, 10), false, t), Hovers::On);
    assert_eq!(h.next((102, 10), true, t), Hovers::Pressed);
    let mut h = hover();
    h.next((100, 10), false, t);
    assert_eq!(h.next((100 + NEARBY + 1, 10), true, t), Hovers::Over { rests: false }, "pressed elsewhere");
    assert_eq!(hover().next((100, 10), false, t + HOVERING * 2), Hovers::Over { rests: true });
    // two windows, or two places on screens left of the first: not the same
    let w = |n: usize| HWND(n as *mut _);
    assert!(place(w(1), (5, 5)) != place(w(2), (5, 5)) && place(w(1), (-5, 5)) != place(w(1), (5, 5)));
}

/// What lies see-through over the whole screen (while it is recorded, for example) would be a solid sheet as a
/// live picture. (Nothing is shown here: the windows stay hidden.)
#[test]
fn what_is_see_through_is_not_on_the_veil() {
    use windows::Win32::UI::WindowsAndMessaging::{SetWindowDisplayAffinity, WDA_EXCLUDEFROMCAPTURE, WINDOW_EX_STYLE};
    let make = |how: WINDOW_EX_STYLE| unsafe { CreateWindowExW(how, w!("Static"), None, WS_POPUP, 0, 0, 1900, 1100, None, None, None, None) }.unwrap();
    let all = Area { x: 0, y: 0, w: 1900, h: 1100 };
    let ghost = |h: HWND, at: Area| {
        let is = is_ghost(h, at);
        unsafe { DestroyWindow(h) }.unwrap();
        is
    };
    let alpha = |h: HWND, a: u8| {
        unsafe { SetLayeredWindowAttributes(h, COLORREF(0), a, LWA_ALPHA) }.unwrap();
        h
    };
    assert!(!ghost(make(WS_EX_TOPMOST), all), "one of a program");
    assert!(ghost(make(WS_EX_LAYERED | WS_EX_TOPMOST), all), "it was never given anything to show");
    assert!(ghost(make(WS_EX_LAYERED | WS_EX_TRANSPARENT), all));
    assert!(!ghost(make(WS_EX_LAYERED | WS_EX_TOPMOST), Area { w: 300, h: 400, ..all }), "a menu that paints itself");
    assert!(!ghost(make(WS_EX_LAYERED), all), "a program that paints itself");
    assert!(ghost(alpha(make(WS_EX_LAYERED), 0), all) && !ghost(alpha(make(WS_EX_LAYERED), 200), all));
    let h = make(WS_EX_TOPMOST);
    // (older systems don't know this)
    if unsafe { SetWindowDisplayAffinity(h, WDA_EXCLUDEFROMCAPTURE) }.is_ok() {
        assert!(ghost(h, all));
    }
}

#[test]
fn nothing_is_calm_without_a_note() {
    let d = TestDir::new("genie-no-note");
    // a file where the folder should be
    std::fs::write(d.0.join("x"), "").unwrap();
    let (f, mut c) = (Fake::default(), Calm::default());
    assert!(c.follow([1].into_iter(), &d.0.join("x").join("genie.txt"), &f).is_err());
    assert_eq!((f.calls.get(), c.has(1)), (0, false));
}

/// Also when its note is gone.
#[test]
fn all_comes_back_from_memory() {
    let d = TestDir::new("genie-memory");
    let note = d.0.join("genie.txt");
    let (f, mut c) = (Fake::default(), Calm::default());
    c.follow([1, 2, 3].into_iter(), &note, &f).unwrap();
    std::fs::remove_file(&note).unwrap();
    f.others.borrow_mut().insert(2);
    c.end(&f);
    assert_eq!((f.calm.borrow().iter().copied().collect::<Vec<_>>(), c.has(1)), (vec![2], false), "2 is another's by now");
}

#[test]
fn strange_notes_do_no_harm() {
    let d = TestDir::new("genie-strange");
    let note = d.0.join("genie.txt");
    std::fs::write(&note, "\n?\n1\n1 x\n-1 7\n3 7\n99999999999999999999999 7\n").unwrap();
    let f = Fake::default();
    f.calm.borrow_mut().insert(3);
    give_back(&note, &f);
    assert!(f.calm.borrow().is_empty() && f.calls.get() == 1 && !note.exists());
}

// ---- places and pictures ----

#[test]
fn where_a_window_comes_back() {
    let a = |x, y, w, h| Area { x, y, w, h };
    let (screen, work) = (a(0, 0, 1920, 1200), a(0, 48, 1920, 1152));
    // (measured: such a window shows 1382 x 891 at 209, 100)
    assert_eq!(place_from(a(200, 100, 1400, 900), false, (1382, 891), screen, screen), a(209, 100, 1382, 891));
    assert_eq!(place_from(a(200, 100, 1400, 900), false, (1382, 891), screen, work), a(209, 148, 1382, 891));
    assert_eq!(place_from(a(200, 100, 1400, 900), true, (1920, 1152), screen, work), work);
    assert_eq!(around(a(10, 10, 5, 5), a(-3, 12, 4, 40)), a(-3, 10, 18, 42));
    assert_eq!((both((0, 0, 0, 0), (3, 4, 5, 6)), both((3, 4, 5, 6), (1, 9, 2, 2))), ((3, 4, 5, 6), (1, 4, 7, 7)));
}

#[test]
fn where_minimised_ones_are() {
    let at = |x, y| is_parked(Area { x, y, w: 215, h: 28 });
    assert!(at(-31989, -32000) && !at(0, 0) && !at(-3840, -2160));
}

#[test]
fn round_corners_are_see_through() {
    let mut pm = Pixmap::new(60, 40).unwrap();
    for (i, p) in pm.data_mut().as_chunks_mut::<4>().0.iter_mut().enumerate() {
        // (the top left one is black; at the bottom right the window has none)
        *p = if i == 0 { [0; 4] } else { [200, 200, 200, 0] };
    }
    cut_corners(&mut pm.as_mut(), 12);
    let at = |x: usize, y: usize| <[u8; 4]>::try_from(&pm.data()[(y * 60 + x) * 4..][..4]).unwrap();
    assert_eq!((at(0, 0), at(1, 1), at(30, 0), at(12, 12)), ([0; 4], [0; 4], [200, 200, 200, 255], [200, 200, 200, 255]));
    assert_eq!([at(59, 0), at(59, 39)], [[200, 200, 200, 255]; 2]);
    assert!(pm.data().as_chunks::<4>().0.iter().all(|p| p[..3].iter().all(|c| *c <= p[3])));
}

// ---- the real thing, with a window of a second program: this one again ----

const CHILD: &str = "CREATIVE_ISLAND_GENIE_CHILD";

/// The second program: a window with eight colours, until it is no longer needed.
#[test]
#[ignore]
fn genie_child() {
    unsafe extern "system" fn colours(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        unsafe {
            if m == WM_APP {
                std::thread::sleep(Duration::from_millis(1500)); // (it hangs)
            }
            if m != WM_PAINT {
                return DefWindowProcW(h, m, w, l);
            }
            let (mut p, mut r) = (PAINTSTRUCT::default(), RECT::default());
            let dc = BeginPaint(h, &mut p);
            let _ = GetClientRect(h, &mut r);
            for (i, c) in [0x2040C0, 0x40C020, 0xC02040, 0x20C0C0, 0xC0C020, 0xC020C0, 0x808080, 0x4080FF].into_iter().enumerate() {
                let (x, y) = (i as i32 % 4, i as i32 / 4);
                let brush = CreateSolidBrush(COLORREF(c));
                FillRect(dc, &RECT { left: r.right * x / 4, top: r.bottom * y / 2, right: r.right * (x + 1) / 4, bottom: r.bottom * (y + 1) / 2 }, brush);
                let _ = DeleteObject(brush.into());
            }
            let _ = EndPaint(h, &p);
        }
        LRESULT(0)
    }
    if std::env::var_os(CHILD).is_none() {
        return;
    }
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let class = w!("creative-island genie test");
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(colours), lpszClassName: class, ..Default::default() });
        let top = if std::env::var(CHILD).is_ok_and(|c| c == "plain") { WS_EX_NOACTIVATE } else { WS_EX_NOACTIVATE | WS_EX_TOPMOST };
        let h = CreateWindowExW(top, class, w!("test"), WS_OVERLAPPEDWINDOW, 200, 100, 1400, 900, None, None, None, None).unwrap();
        let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
        println!("window {}", h.0 as u64);
        let _ = std::io::stdout().flush();
        std::thread::spawn(|| {
            let _ = std::io::stdin().read_line(&mut String::new());
            std::process::exit(0);
        });
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).0 > 0 {
            DispatchMessageW(&m);
        }
    }
}

const ICON: Area = Area { x: 900, y: 1120, w: 72, h: 72 };

struct Other {
    program: Child,
    _until: ChildStdin,
    id: u64,
}

impl Other {
    fn new() -> Other {
        Other::kind("1")
    }

    /// "plain": not before all others.
    fn kind(kind: &str) -> Other {
        let _ = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
        let mut program = Command::new(std::env::current_exe().unwrap())
            .args(["platform::genie::tests::genie_child", "--exact", "--ignored", "--nocapture"])
            .env(CHILD, kind).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
        let until = program.stdin.take().unwrap();
        let id = BufReader::new(program.stdout.take().unwrap()).lines().map_while(Result::ok)
            .find_map(|l| l.split_once("window ")?.1.trim().parse().ok()).unwrap();
        std::thread::sleep(Duration::from_millis(300));
        Other { program, _until: until, id }
    }

    fn iconic(&self) -> bool {
        unsafe { IsIconic(handle(self.id)) }.as_bool()
    }

    fn layout(&self) -> Layout {
        let area = visible(handle(self.id)).unwrap();
        Layout { spots: vec![Spot { id: self.id, minimised: self.iconic(), area, icon: ICON, alone: false }], ..Default::default() }
    }
}

impl Drop for Other {
    fn drop(&mut self) {
        let _ = self.program.kill();
        let _ = self.program.wait();
    }
}

/// Windows takes a window of ours that covers the screen for no full-screen program: the pill and
/// the Dock went away for it, and came back with a flash.
#[test]
#[ignore]
fn a_pane_is_no_full_screen_program() {
    use windows::Win32::UI::Shell::{SHQueryUserNotificationState, QUNS_BUSY};
    let _ = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    let _ = unsafe { GetMonitorInfoW(MonitorFromRect(&RECT::default(), MONITOR_DEFAULTTONEAREST), &mut info) };
    let screen = area(info.rcMonitor);
    let full = |p: &Pane| {
        // (nothing is on it to see)
        p.picture(&Canvas::new(screen.w, screen.h).unwrap(), screen, None);
        p.show(&[], None);
        let t = Instant::now();
        let mut full = false;
        while !full && t.elapsed() < Duration::from_millis(400) {
            full = unsafe { SHQueryUserNotificationState() }.is_ok_and(|s| s == QUNS_BUSY);
            std::thread::sleep(Duration::from_millis(5));
        }
        p.hide();
        std::thread::sleep(Duration::from_millis(300));
        full
    };
    let p = Pane::sky().unwrap();
    assert!(!full(&p));
    // (that says something: without its mark it is one. Not so while the screen is locked)
    let _ = unsafe { RemovePropW(p.0, w!("NonRudeHWND")) };
    assert!(full(&p));
}

/// Our windows of this test that someone can see.
fn panes() -> Vec<Pane> {
    let mut last = None;
    std::iter::from_fn(|| {
        last = unsafe { FindWindowExW(None, last, w!("creative-island genie"), None) }.ok().filter(|h| !h.is_invalid());
        last
    }).filter(|h| {
        let (mut pid, mut hidden) = (0, 0u32);
        unsafe { GetWindowThreadProcessId(*h, Some(&mut pid)) };
        let _ = unsafe { DwmGetWindowAttribute(*h, DWMWA_CLOAKED, &mut hidden as *mut _ as *mut _, 4) };
        pid == std::process::id() && hidden == 0 && unsafe { IsWindowVisible(*h) }.as_bool()
    }).map(Pane).collect()
}

fn shown() -> usize {
    panes().into_iter().map(std::mem::forget).count() // (they are not ours to close)
}

/// The effect, and what it tells the Dock.
struct Flown {
    g: Genie,
    told: Receiver<Vec<Flies>>,
}

/// What is told of a window that flies alone.
fn one(id: u64, way: Way) -> Vec<Flies> {
    vec![Flies { id, way, icon: ICON, brings: false }]
}

impl Flown {
    fn new(note: PathBuf) -> Flown {
        let (tell, told) = channel();
        Flown { g: Genie::with(note, Box::new(move |f| _ = tell.send(f))).unwrap(), told }
    }

    /// Wait until nothing flies any more; what it has told until then.
    fn over(&self) -> Vec<Vec<Flies>> {
        std::iter::from_fn(|| Some(self.told.recv_timeout(Duration::from_secs(3)).unwrap()).filter(|f| !f.is_empty())).collect()
    }
}

/// How even the pictures of the last flight came.
fn even() -> String {
    let all = std::mem::take(&mut *FRAMES.lock().unwrap());
    let gaps: Vec<f64> = all.windows(2).map(|w| (w[1].0 - w[0].0).as_secs_f64() * 1000.0).collect();
    let mut took: Vec<f64> = all.iter().map(|f| f.1.as_secs_f64() * 1000.0).collect();
    took.sort_by(f64::total_cmp);
    format!(
        "{} pictures, {:.1} to {:.1} ms apart, each took {:.1} ms (at most {:.1})", all.len(),
        gaps.iter().copied().fold(f64::MAX, f64::min), gaps.iter().copied().fold(0.0, f64::max), took[took.len() / 2], took[took.len() - 1]
    )
}

/// There and back, each looked at on its way: UI_GALLERY=/some/folder cargo test real_genie -- --ignored --nocapture
#[test]
#[ignore]
fn real_genie() {
    let (o, d) = (Other::new(), TestDir::new("genie-real"));
    let f = Flown::new(d.0.join("genie.txt"));
    // (another program's window can be calmed. That says something: another attribute is refused)
    assert!(!set(handle(o.id), DWMWA_CLOAK, true));
    let from = visible(handle(o.id)).unwrap();
    f.g.set(o.layout());
    std::thread::sleep(Duration::from_millis(200));
    for (name, way, expected) in [("in", Way::In, false), ("out", Way::Out, false), ("in, expected", Way::In, true), ("out, expected", Way::Out, true)] {
        if expected {
            f.g.expect(o.id, way);
            std::thread::sleep(Duration::from_millis(150));
            assert_eq!((shown(), o.iconic()), (0, way == Way::Out), "nobody sees that it is made ready");
        }
        // someone who looks at the sky meanwhile
        let look = std::env::var_os("UI_GALLERY").map(|dir| std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(330));
            for p in panes() {
                let mut r = RECT::default();
                let _ = unsafe { GetClientRect(p.0, &mut r) };
                let mut c = Canvas::new(r.right, r.bottom).unwrap();
                let _ = unsafe { PrintWindow(p.0, c.dc, EVERYTHING) };
                let mut pm = c.pixels().unwrap().to_owned();
                pm.data_mut().as_chunks_mut::<4>().0.iter_mut().for_each(|c| *c = [c[2], c[1], c[0], 255]);
                pm.save_png(PathBuf::from(&dir).join(format!("real-genie-{name}.png"))).unwrap();
                std::mem::forget(p);
            }
        }));
        FRAMES.lock().unwrap().clear();
        let t = Instant::now();
        if way == Way::In { f.g.minimise(o.id) } else { f.g.show(o.id) }
        while shown() == 0 && t.elapsed() < Duration::from_secs(1) {
            std::hint::spin_loop();
        }
        let first = t.elapsed();
        assert_eq!(f.over(), [one(o.id, way)]);
        println!("{name}: something is to be seen after {:.0} ms, over after {:.0}; {}", first.as_secs_f64() * 1000.0, t.elapsed().as_secs_f64() * 1000.0, even());
        assert_eq!((o.iconic(), shown()), (way == Way::In, 0), "{name}");
        if let Some(l) = look {
            l.join().unwrap();
        }
    }
    // where it comes back, without having seen it before
    f.g.minimise(o.id);
    f.over();
    let stage = Pane::stage().unwrap();
    let t = Thumbnail::new(stage.0, handle(o.id)).unwrap();
    assert_eq!(place_of(handle(o.id), t.size().unwrap(), None), Some(from));
}

/// DWM gives no picture: the window is put away and comes back all the same, before long. And once it does again, it
/// flies.
#[test]
#[ignore = "shows windows"]
fn real_genie_when_no_picture_comes() {
    let (o, d) = (Other::new(), TestDir::new("genie-stalls"));
    let f = Flown::new(d.0.join("genie.txt"));
    f.g.set(o.layout());
    std::thread::sleep(Duration::from_millis(200));
    STALLS.store(true, Ordering::SeqCst);
    for (way, n) in [(Way::In, 1), (Way::Out, 2), (Way::In, 3), (Way::Out, 4), (Way::In, 5)] {
        let t = Instant::now();
        if way == Way::In { f.g.minimise(o.id) } else { f.g.show(o.id) }
        assert!(until(Duration::from_secs(2), || o.iconic() == (way == Way::In)), "{n}: it stays as it was");
        println!("{n}: {way:?} after {:?}", t.elapsed());
        // (three wait for a picture; from then on nobody asks for another one)
        assert!(t.elapsed() < if n > 3 { WAITS / 2 } else { WAITS + Duration::from_millis(250) }, "{n}: {:?}", t.elapsed());
        std::thread::sleep(Duration::from_millis(150));
    }
    STALLS.store(false, Ordering::SeqCst);
    std::thread::sleep(Duration::from_millis(900));
    while f.told.try_recv().is_ok() {}
    f.g.show(o.id);
    assert_eq!(f.over(), [one(o.id, Way::Out)]);
    assert_eq!((o.iconic(), shown()), (false, 0));
    // and at the end nobody waits for those who hang
    STALLS.store(true, Ordering::SeqCst);
    f.g.expect(o.id, Way::In);
    std::thread::sleep(Duration::from_millis(50));
    let t = Instant::now();
    drop(f);
    assert!(t.elapsed() < ENDS_IN + Duration::from_millis(400), "{:?}", t.elapsed());
    STALLS.store(false, Ordering::SeqCst);
}

/// A program that is to be left alone: its window goes at once, as Windows does it, and flies again when that is wanted.
#[test]
#[ignore = "shows windows"]
fn real_genie_leaves_one_alone() {
    let (o, d) = (Other::new(), TestDir::new("genie-alone"));
    let f = Flown::new(d.0.join("genie.txt"));
    let with = |alone: bool| {
        let mut l = o.layout();
        l.spots[0].alone = alone;
        f.g.set(l);
        std::thread::sleep(Duration::from_millis(200));
    };
    with(false); // (it was calm once)
    with(true);
    let taken = SHOTS.load(Ordering::SeqCst);
    for way in [Way::In, Way::Out] {
        f.g.expect(o.id, way);
        if way == Way::In { f.g.minimise(o.id) } else { f.g.show(o.id) }
        assert!(until(Duration::from_millis(300), || o.iconic() == (way == Way::In)), "{way:?}");
        std::thread::sleep(Duration::from_millis(400));
    }
    assert_eq!((f.told.try_recv().is_err(), shown(), SHOTS.load(Ordering::SeqCst)), (true, 0, taken), "nothing flies, and no picture is taken");
    with(false);
    f.g.minimise(o.id);
    assert_eq!(f.over(), [one(o.id, Way::In)]);
}

/// After the computer was asleep, or the screens have changed, the next one flies: also as a card.
#[test]
#[ignore = "shows windows"]
fn real_genie_after_sleep() {
    let (o, d) = (Other::new(), TestDir::new("genie-sleep"));
    let f = Flown::new(d.0.join("genie.txt"));
    f.g.set(Layout { look: Look::Card, ..o.layout() });
    std::thread::sleep(Duration::from_millis(300));
    for (n, way) in [Way::In, Way::Out, Way::In, Way::Out, Way::In, Way::Out].into_iter().enumerate() {
        // (as Windows says it: to every window)
        f.g.expect(o.id, way);
        std::thread::sleep(Duration::from_millis(100));
        // (and a driver that begins anew: nobody says that, and a card lies ready already)
        if n < 4 { assert!(say(ANEW)) } else { BREAKS.store(true, Ordering::SeqCst) }
        std::thread::sleep(Duration::from_millis(if n < 2 { 0 } else { 200 }));
        if way == Way::In { f.g.minimise(o.id) } else { f.g.show(o.id) }
        let told = f.over();
        assert!(told.iter().flatten().all(|t| (t.id, t.way) == (o.id, way)), "{n}: {told:?}");
        // (only a card brings its window to the icon: it is not painted instead)
        assert!(way == Way::Out || told.iter().flatten().any(|t| t.brings), "{n}: {told:?}");
        assert_eq!((o.iconic(), shown(), BREAKS.load(Ordering::SeqCst)), (way == Way::In, 0, false), "{n}");
    }
}

/// What a window answers where the pointer is.
#[test]
fn only_the_right_button_or_none_at_all() {
    use windows::Win32::UI::WindowsAndMessaging::{HTCLOSE, HTMAXBUTTON, HTTOP};
    assert_eq!([HTMINBUTTON, HTCLIENT, HTCAPTION].map(says), [Some(true), None, None]);
    assert_eq!([HTCLOSE, HTMAXBUTTON, HTTOP].map(says), [Some(false); 3]);
}

/// A window that somebody wants to be left alone gets its animation back, and loses it when it is wanted again.
#[test]
fn one_alone_is_not_calm() {
    let (d, s) = (TestDir::new("genie-left"), Fake::default());
    let (note, mut c) = (d.0.join("genie.txt"), Calm::default());
    c.follow([1, 2].into_iter(), &note, &s).unwrap();
    c.leave(|id| id == 1, &s);
    assert!(!c.has(1) && c.has(2) && *s.calm.borrow() == HashSet::from([2]));
    let calls = s.calls.get();
    c.leave(|id| id == 1, &s);
    assert_eq!(s.calls.get(), calls, "once is enough");
    c.follow([1, 2].into_iter(), &note, &s).unwrap();
    assert!(c.has(1) && *s.calm.borrow() == HashSet::from([1, 2]));
}

/// Two windows on their way at the same time, each to its icon; and many that go at once.
#[test]
#[ignore]
fn real_genie_with_two() {
    let (a, b, d) = (Other::new(), Other::new(), TestDir::new("genie-two"));
    let f = Flown::new(d.0.join("genie.txt"));
    let spots = [&a, &b].map(|o| o.layout().spots[0]);
    f.g.set(Layout { spots: spots.to_vec(), ..Default::default() });
    std::thread::sleep(Duration::from_millis(200));
    let of = |o: &Other, way| one(o.id, way)[0];
    let (go, come) = ((of(&a, Way::In), of(&b, Way::In)), (of(&a, Way::Out), of(&b, Way::Out)));
    f.g.minimise(b.id);
    std::thread::sleep(Duration::from_millis(200));
    f.g.minimise(a.id);
    std::thread::sleep(Duration::from_millis(150));
    assert_eq!((shown(), a.iconic(), b.iconic()), (2, true, true), "both fly");
    assert_eq!(f.over(), [vec![go.1], vec![go.1, go.0], vec![go.0]], "the first is there before the second");
    println!("two at once: {}", even());
    f.g.show(a.id);
    f.g.show(b.id);
    let told = f.over();
    assert_eq!(told[..2], [vec![come.0], vec![come.0, come.1]], "{told:?}");
    assert_eq!((shown(), a.iconic(), b.iconic()), (0, false, false));
    // "show the desktop": one of them flies, and no picture stays behind
    let _ = [&a, &b].map(|o| unsafe { ShowWindowAsync(handle(o.id), SW_SHOWMINNOACTIVE) });
    let told = f.over();
    // (it may be thought at first that both do)
    assert!(told.last().is_some_and(|t| t.len() == 1), "{told:?}");
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!((shown(), a.iconic(), b.iconic()), (0, true, true));
}

/// With its own button, and other things that happen.
#[test]
#[ignore]
fn real_genie_by_itself() {
    let (o, d) = (Other::new(), TestDir::new("genie-itself"));
    let note = d.0.join("genie.txt");
    let f = Flown::new(note.clone());
    f.g.set(o.layout());
    std::thread::sleep(Duration::from_millis(200));
    assert!(note.exists() && shown() == 0);
    // (the window does it, as with its button)
    let itself = || _ = unsafe { ShowWindowAsync(handle(o.id), SW_SHOWMINNOACTIVE) };
    itself();
    let t = Instant::now();
    while shown() == 0 && t.elapsed() < Duration::from_secs(1) {
        std::hint::spin_loop();
    }
    println!("something is in its place {:.1} ms after the click", t.elapsed().as_secs_f64() * 1000.0);
    assert!(shown() > 0);
    // (from now on until it is over there is always something)
    while t.elapsed() < Duration::from_millis(400) {
        assert!(shown() > 0, "after {:?}", t.elapsed());
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(f.over(), [one(o.id, Way::In)]);
    assert!(shown() == 0 && o.iconic());
    // a double click: the Dock asks for the way back with the second one, and that is not meant
    f.g.show(o.id);
    std::thread::sleep(Duration::from_millis(130));
    f.g.minimise(o.id);
    assert_eq!(f.over(), [one(o.id, Way::Out)]);
    assert!(shown() == 0 && !o.iconic());
    f.g.minimise(o.id);
    f.over();
    // (what comes later is; the flight may begin some 50 ms after the click)
    let later = twice() + Duration::from_millis(90);
    assert!(later < Duration::from_millis(400), "someone clicks slowly here: nothing turns around");
    // back, and away again in the middle of it: the same picture turns around
    f.g.show(o.id);
    std::thread::sleep(later);
    assert_eq!((shown(), o.iconic()), (1, true));
    f.g.minimise(o.id);
    std::thread::sleep(Duration::from_millis(60));
    assert_eq!((shown(), o.iconic()), (1, true), "it has not come back for that");
    assert_eq!(f.over(), [one(o.id, Way::Out), one(o.id, Way::In)]);
    assert!(shown() == 0 && o.iconic());
    f.g.show(o.id);
    f.over();
    assert!(shown() == 0 && !o.iconic());
    // away, and wanted back on the way
    f.g.minimise(o.id);
    std::thread::sleep(later);
    f.g.show(o.id);
    assert_eq!(f.over(), [one(o.id, Way::In), one(o.id, Way::Out)]);
    assert!(shown() == 0 && !o.iconic());
    // landed, it is made ready for the way back; and what is expected in vain is forgotten
    f.g.minimise(o.id);
    std::thread::sleep(Duration::from_millis(100));
    f.g.expect(o.id, Way::Out);
    f.over();
    std::thread::sleep(Duration::from_millis(150));
    let t = Instant::now();
    f.g.show(o.id);
    while shown() == 0 && t.elapsed() < Duration::from_secs(1) {
        std::hint::spin_loop();
    }
    assert!(t.elapsed() < Duration::from_millis(20), "{:?}", t.elapsed());
    f.over();
    // one that hangs does not hold us up
    let _ = unsafe { PostMessageW(Some(handle(o.id)), WM_APP, WPARAM(0), LPARAM(0)) };
    std::thread::sleep(Duration::from_millis(50));
    let t = Instant::now();
    f.g.minimise(o.id);
    assert_eq!(f.over(), [one(o.id, Way::In), one(o.id, Way::Out)], "its icon takes nothing in");
    assert!(shown() == 0 && t.elapsed() < Duration::from_millis(700), "after {:?}", t.elapsed());
    std::thread::sleep(Duration::from_millis(1500));
    assert!(o.iconic(), "it has gone in the end");
    // the effect ends while a window comes back: it does all the same
    f.g.show(o.id);
    std::thread::sleep(Duration::from_millis(200));
    assert!(o.iconic());
    drop(f);
    std::thread::sleep(Duration::from_millis(200));
    assert!(!note.exists() && shown() == 0 && !o.iconic());
    // one that was told to go, has not done so yet, and is called back
    let from = visible(handle(o.id));
    let _ = unsafe { PostMessageW(Some(handle(o.id)), WM_APP, WPARAM(0), LPARAM(0)) };
    std::thread::sleep(Duration::from_millis(50));
    plainly(o.id, Way::In);
    call_back(o.id);
    std::thread::sleep(Duration::from_millis(1700));
    assert_eq!((o.iconic(), visible(handle(o.id))), (false, from));
}

/// The layout changes while a window is made ready, or while its picture is taken.
#[test]
#[ignore]
fn real_genie_and_the_icon() {
    let (o, d) = (Other::new(), TestDir::new("genie-icon"));
    let f = Flown::new(d.0.join("genie.txt"));
    let there = Area { x: ICON.x + 850, ..ICON };
    let with = |icon: Area, minimised: bool| {
        let mut l = o.layout();
        (l.spots[0].icon, l.spots[0].minimised) = (icon, minimised);
        l
    };
    // how far to the right its picture may go
    let right = || panes().into_iter().map(|p| {
        let mut r = RECT::default();
        let _ = unsafe { GetWindowRect(p.0, &mut r) };
        std::mem::forget(p);
        r.right
    }).max().unwrap_or(0);
    f.g.set(with(ICON, false));
    std::thread::sleep(Duration::from_millis(200));
    // made ready, and then the Dock's icons have moved: it flies to where its icon is
    f.g.expect(o.id, Way::In);
    std::thread::sleep(Duration::from_millis(150));
    f.g.set(with(there, false));
    f.g.minimise(o.id);
    std::thread::sleep(Duration::from_millis(200));
    assert!(right() >= there.x + there.w, "{}", right());
    assert_eq!(f.over(), [vec![Flies { id: o.id, way: Way::In, icon: there, brings: false }]]);
    f.g.show(o.id);
    f.over();
    // it has set out, and counts as minimised before its picture is there: it goes where it was said to
    f.g.set(with(ICON, false));
    std::thread::sleep(Duration::from_millis(50));
    f.g.minimise(o.id);
    f.g.set(with(there, true));
    std::thread::sleep(Duration::from_millis(200));
    assert!((1..there.x).contains(&right()), "{}", right());
    assert_eq!(f.over(), [one(o.id, Way::In)]);
}

/// A window of which there is no picture (it is all black) is not tried again and again while the
/// pointer moves at its buttons.
#[test]
#[ignore]
fn real_genie_without_a_picture() {
    let _ = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    unsafe extern "system" fn plain(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        unsafe { DefWindowProcW(h, m, w, l) }
    }
    let class = w!("creative-island genie black");
    let h = unsafe {
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(plain), lpszClassName: class, hbrBackground: CreateSolidBrush(COLORREF(0)), ..Default::default() });
        CreateWindowExW(WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW, class, w!("test"), WS_POPUP, 60, 700, 120, 80, None, None, None, None)
    }.unwrap();
    let _ = unsafe { ShowWindow(h, SW_SHOWNOACTIVATE) };
    let _ = unsafe { UpdateWindow(h) };
    let (id, d) = (h.0 as u64, TestDir::new("genie-black"));
    let f = Flown::new(d.0.join("genie.txt"));
    f.g.set(Layout { spots: vec![Spot { id, minimised: false, area: visible(h).unwrap(), icon: ICON, alone: false }], ..Default::default() });
    std::thread::sleep(Duration::from_millis(200));
    let before = SHOTS.load(Ordering::SeqCst);
    let looks = |n: u32| (0..n).for_each(|_| {
        f.g.expect(id, Way::In);
        std::thread::sleep(Duration::from_millis(33));
    });
    looks(20);
    assert_eq!(SHOTS.load(Ordering::SeqCst) - before, 1, "in {:?}", Duration::from_millis(660));
    looks(12);
    assert_eq!(SHOTS.load(Ordering::SeqCst) - before, 2, "after a while it may be different");
    drop(f);
    let _ = unsafe { DestroyWindow(h) };
}

/// What is on the screen there.
fn colour(x: i32, y: i32) -> u32 {
    use windows::Win32::Graphics::Gdi::{GetDC, GetPixel, ReleaseDC};
    unsafe {
        let dc = GetDC(None);
        let c = GetPixel(dc, x, y).0;
        ReleaseDC(None, dc);
        c
    }
}

/// What the veil shows is what is on the screen: nobody sees when it comes.
#[test]
#[ignore]
fn real_veil() {
    let _ = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let (o, d) = (Other::kind("plain"), TestDir::new("veil"));
    let f = Flown::new(d.0.join("genie.txt"));
    let veil = Pane::stage().unwrap();
    let t = Instant::now();
    let all = all_screens();
    let points: Vec<(i32, i32)> = (1..24).flat_map(|x| (1..15).map(move |y| (all.x + all.w * x / 24, all.y + all.h * y / 15))).collect();
    let look = || unsafe {
        use windows::Win32::Graphics::Gdi::{BitBlt, GetDC, ReleaseDC, SRCCOPY};
        let mut c = Canvas::new(all.w, all.h).unwrap();
        let dc = GetDC(None);
        BitBlt(c.dc, 0, 0, all.w, all.h, Some(dc), all.x, all.y, SRCCOPY).unwrap();
        ReleaseDC(None, dc);
        let b = c.bytes();
        if let Some(dir) = std::env::var_os("UI_GALLERY") {
            static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
            let data = b.as_chunks::<4>().0.iter().flat_map(|p| [p[2], p[1], p[0], 255]).collect();
            let img = image::RgbaImage::from_raw(all.w as u32, all.h as u32, data).unwrap();
            img.save(PathBuf::from(dir).join(format!("veil-{}.png", N.fetch_add(1, Ordering::SeqCst)))).unwrap();
        }
        points.iter().map(|(x, y)| { let i = ((y - all.y) * all.w + x - all.x) as usize * 4; [b[i], b[i + 1], b[i + 2]] }).collect::<Vec<_>>()
    };
    let keep: Vec<_> = behind(&[], &[]).into_iter().filter_map(|(h, at)| {
        let l = Thumbnail::new(veil.0, h)?;
        l.place(Area { x: at.x - all.x, y: at.y - all.y, ..at });
        Some(l)
    }).collect();
    println!("{} windows, ready after {:?}", keep.len(), t.elapsed());
    let before = look();
    veil.show(&[], Some(all));
    std::thread::sleep(Duration::from_millis(120));
    let with = look();
    veil.hide();
    let far = |a: &[u8; 3], b: &[u8; 3]| a.iter().zip(b).any(|(a, b)| a.abs_diff(*b) > 24);
    let differs: Vec<_> = points.iter().zip(before.iter().zip(&with)).filter(|(_, (a, b))| far(a, b)).collect();
    println!("{} of {} points differ: {:?}", differs.len(), points.len(), &differs[..differs.len().min(12)]);
    drop((o, f));
    assert!(differs.len() * 20 < points.len(), "it is to be seen that it is another picture");
}

/// Brought back by someone else, as with a swipe: it flies, and nobody sees it before.
#[test]
#[ignore]
fn real_genie_brought_back() {
    ["plain", "1"].into_iter().for_each(brought_back);
}

fn brought_back(kind: &str) {
    let (o, d) = (Other::kind(kind), TestDir::new("genie-back"));
    let f = Flown::new(d.0.join("genie.txt"));
    // (something of ours is before it, as the Dock)
    let dock = Pane::sky().unwrap();
    dock.picture(&Canvas::new(40, 40).unwrap(), Area { x: 0, y: 0, w: 40, h: 40 }, None);
    dock.show(&[], None);
    f.g.set(Layout { over: vec![dock.0.0 as u64], ..o.layout() });
    std::thread::sleep(Duration::from_millis(200));
    // (far away from the icon: there the picture comes last)
    let at = visible(handle(o.id)).unwrap();
    let (x, y) = (at.x + 60, at.y + 90);
    let own = colour(x, y);
    let itself = |how| _ = unsafe { ShowWindowAsync(handle(o.id), how) };
    // (a plain one is to be before the others all the same: as if it was in use)
    let front = || {
        if kind == "plain" {
            for top in [HWND_TOPMOST, windows::Win32::UI::WindowsAndMessaging::HWND_NOTOPMOST] {
                let _ = unsafe { SetWindowPos(handle(o.id), Some(top), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) };
            }
        }
    };
    front();
    std::thread::sleep(Duration::from_millis(100));
    let own = if kind == "plain" { colour(x, y) } else { own };
    for round in 0..8 {
        f.g.minimise(o.id);
        assert_eq!(f.over(), [one(o.id, Way::In)]);
        std::thread::sleep(Duration::from_millis(250));
        let desktop = colour(x, y);
        assert_ne!(desktop, own, "nothing can be told apart here");
        let (t, mut seen) = (Instant::now(), Vec::new());
        itself(SW_RESTORE);
        // (not all the time: to look at the screen holds up DWM, and with it what is looked at)
        // (nobody said before that it comes, so for one picture it may be there; with a swipe Windows does)
        for ms in [50 + round * 10, 220, 330] {
            std::thread::sleep((t + Duration::from_millis(ms)).saturating_duration_since(Instant::now()));
            seen.push((t.elapsed().as_millis(), colour(x, y)));
        }
        std::thread::sleep(Duration::from_millis(600));
        let first = seen.iter().find(|s| s.1 == own).map_or(999, |s| s.0);
        println!("{kind} {round}: {}", seen.iter().map(|(ms, c)| format!("{ms} ms {}", if *c == own { "window" } else if *c == desktop { "desktop" } else { "other" })).collect::<Vec<_>>().join(", "));
        assert_eq!(f.over(), [one(o.id, Way::Out)]);
        assert!(shown() == 1 && !o.iconic() && colour(x, y) == own);
        println!("  the veil took {:?}", std::mem::take(&mut *VEILED.lock().unwrap()));
        assert!(first > 100 || std::env::var_os("ANYHOW").is_some(), "it was to be seen after {first} ms");
    }
    // on the way back it is put away again, and the other way round
    f.g.minimise(o.id);
    f.over();
    itself(SW_RESTORE);
    std::thread::sleep(Duration::from_millis(150));
    itself(SW_SHOWMINNOACTIVE);
    assert_eq!(f.over(), [one(o.id, Way::Out), one(o.id, Way::In)]);
    assert!(shown() == 1 && o.iconic());
    f.g.show(o.id);
    f.over();
    itself(SW_SHOWMINNOACTIVE);
    std::thread::sleep(Duration::from_millis(150));
    itself(SW_RESTORE);
    assert_eq!(f.over(), [one(o.id, Way::In), one(o.id, Way::Out)]);
    assert!(shown() == 1 && !o.iconic());
    // the effect ends meanwhile: there it is, and nothing is before it
    f.g.minimise(o.id);
    f.over();
    itself(SW_RESTORE);
    std::thread::sleep(Duration::from_millis(120));
    drop(f);
    std::thread::sleep(Duration::from_millis(50));
    assert!(shown() == 1 && !o.iconic() && colour(x, y) == own);
}

/// The pictures of the last flights: how many, how many of them came late, the longest gap (ms), and how
/// long they took to make.
fn late() -> (usize, usize, f64, String) {
    let all = std::mem::take(&mut *FRAMES.lock().unwrap());
    // (with a pause in between they belong to different flights)
    let gaps: Vec<f64> = all.windows(2).map(|w| (w[1].0 - w[0].0).as_secs_f64() * 1000.0).filter(|g| *g < 200.0).collect();
    let every = period().as_secs_f64() * 1000.0;
    let mut took: Vec<f64> = all.iter().map(|f| f.1.as_secs_f64() * 1000.0).collect();
    took.sort_by(f64::total_cmp);
    let most = gaps.iter().copied().fold(0.0, f64::max);
    let late = gaps.iter().filter(|g| **g > every * 1.5).count();
    (all.len(), late, most, format!("{} pictures, {late} late, at most {most:.1} ms apart, each took {:.1} ms (at most {:.1})", all.len(), took[took.len() / 2], took[took.len() - 1]))
}

/// Many large windows come back at once, as with a swipe: none is to be seen before it flies, and it
/// is smooth all the same.
#[test]
#[ignore]
fn real_genie_with_many() {
    // (first of all: otherwise the screen seems smaller than it is, and so are the windows)
    let _ = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let d = TestDir::new("genie-many");
    let screen = all_screens();
    for n in [1, 2, 3, 5] {
        let all: Vec<Other> = (0..n).map(|_| Other::kind("plain")).collect();
        for (i, o) in all.iter().enumerate() {
            let i = i as i32 * 12;
            for top in [HWND_TOPMOST, windows::Win32::UI::WindowsAndMessaging::HWND_NOTOPMOST] {
                let _ = unsafe { SetWindowPos(handle(o.id), Some(top), i, i, screen.w - 60, screen.h - 100, SWP_NOACTIVATE) };
            }
        }
        std::thread::sleep(Duration::from_millis(300));
        let f = Flown::new(d.0.join("genie.txt"));
        let layout = || Layout { spots: all.iter().map(|o| o.layout().spots[0]).collect(), ..Default::default() };
        f.g.set(layout());
        std::thread::sleep(Duration::from_millis(200));
        let own = colour(120, 160);
        let itself = |how| all.iter().for_each(|o| _ = unsafe { ShowWindowAsync(handle(o.id), how) });
        for round in 0..3 {
            let foremost = || in_order(&all.iter().map(|o| o.id).collect::<Vec<_>>())[0].0 as u64;
            let front = foremost();
            itself(SW_SHOWMINNOACTIVE);
            // (one behind it may go long before it, and is taken for the one at first)
            assert_eq!(f.over().last(), Some(&one(front, Way::In)), "{n}");
            std::thread::sleep(Duration::from_millis(300));
            let away = late().3;
            f.g.set(layout());
            std::thread::sleep(Duration::from_millis(150));
            let desktop = colour(120, 160);
            let t = Instant::now();
            itself(SW_RESTORE);
            if round == 2 {
                std::thread::sleep((t + Duration::from_millis(60)).saturating_duration_since(Instant::now()));
                assert!(desktop == own || colour(120, 160) != own, "{n}: one was to be seen");
            }
            let told = f.over();
            let took = t.elapsed();
            std::thread::sleep(Duration::from_millis(200));
            let (pictures, late, most, text) = late();
            println!("{n} windows, round {round}: {} fly, over after {took:.0?}: {text}\n    (away: {away})", told.iter().map(Vec::len).max().unwrap_or(0));
            assert!(shown() == 0 && all.iter().all(|o| !o.iconic()));
            // (the one in front, however many there are)
            assert_eq!(told.last(), Some(&one(foremost(), Way::Out)), "{n}: {told:?}");
            // (to look at the screen holds up a picture)
            assert!(std::env::var_os("ANYHOW").is_some() || round == 2 || late <= if n == 1 { 1 } else { 2 } && pictures > 30 && most < 60.0, "{n}: that is not smooth");
        }
    }
}

/// Windows sometimes makes a window that comes back one that is always on top. That is undone, unless it was
/// one before.
#[test]
#[ignore = "shows windows"]
fn real_genie_keeps_nobody_on_top() {
    use windows::Win32::UI::WindowsAndMessaging::HWND_NOTOPMOST;
    let (o, d) = (Other::kind("plain"), TestDir::new("genie-top"));
    let f = Flown::new(d.0.join("genie.txt"));
    f.g.set(o.layout());
    let put = |top| _ = unsafe { SetWindowPos(handle(o.id), Some(top), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) };
    let itself = |how| _ = unsafe { ShowWindowAsync(handle(o.id), how) };
    for (before, late) in [(HWND_NOTOPMOST, 0), (HWND_NOTOPMOST, 250), (HWND_TOPMOST, 0)] {
        put(before);
        std::thread::sleep(Duration::from_millis(1000));
        itself(SW_SHOWMINNOACTIVE);
        f.over();
        itself(SW_RESTORE);
        std::thread::sleep(Duration::from_millis(late));
        put(HWND_TOPMOST);
        f.over();
        std::thread::sleep(Duration::from_millis(300));
        assert!(!o.iconic() && is_on_top(o.id) == (before == HWND_TOPMOST), "{late}");
    }
    // (someone wants that now)
    put(HWND_NOTOPMOST);
    std::thread::sleep(Duration::from_millis(1000));
    put(HWND_TOPMOST);
    std::thread::sleep(Duration::from_millis(1000));
    assert!(is_on_top(o.id));
}

/// The same as a card: there and back, prepared or not, turned around on the way, and by itself.
#[test]
#[ignore = "shows windows"]
fn real_card() {
    let _ = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let (o, d) = (Other::kind("plain"), TestDir::new("card-real"));
    let f = Flown::new(d.0.join("genie.txt"));
    f.g.set(Layout { look: Look::Card, ..o.layout() });
    std::thread::sleep(Duration::from_millis(200));
    let ways = |all: Vec<Vec<Flies>>| { let mut w: Vec<Way> = all.into_iter().map(|t| t[0].way).collect(); w.dedup(); w };
    let itself = |how| _ = unsafe { ShowWindowAsync(handle(o.id), how) };
    for (way, expected) in [(Way::In, false), (Way::Out, false), (Way::In, true), (Way::Out, true), (Way::In, true), (Way::Out, true)] {
        if expected {
            f.g.expect(o.id, way);
            std::thread::sleep(Duration::from_millis(200));
            // (it is there, but too faint to be seen)
            assert_eq!((shown(), o.iconic()), (1, way == Way::Out));
        }
        let t = Instant::now();
        if way == Way::In { f.g.minimise(o.id) } else { f.g.show(o.id) }
        while shown() == 0 && t.elapsed() < Duration::from_secs(1) {
            std::thread::sleep(Duration::from_micros(200));
        }
        let first = t.elapsed();
        let told = f.over();
        println!("{way:?}, expected {expected}: seen after {:.0} ms, over after {:.0}", first.as_secs_f64() * 1000.0, t.elapsed().as_secs_f64() * 1000.0);
        // (there is one icon only, both ways; and in the end it is in the Dock)
        assert!(told.iter().any(|t| t[0].brings) && !told.last().unwrap()[0].brings);
        assert_eq!(ways(told), [way]);
        assert_eq!((o.iconic(), shown()), (way == Way::In, 0));
    }
    // by itself, and turned around
    itself(SW_SHOWMINNOACTIVE);
    assert_eq!(ways(f.over()), [Way::In]);
    itself(SW_RESTORE);
    assert_eq!(ways(f.over()), [Way::Out]);
    assert!(shown() == 0 && !o.iconic());
    f.g.minimise(o.id);
    std::thread::sleep(twice() + Duration::from_millis(100));
    f.g.show(o.id);
    assert_eq!(ways(f.over()), [Way::In, Way::Out]);
    assert!(shown() == 0 && !o.iconic());
    // the other look from now on, and nothing is left when it ends on the way
    f.g.set(o.layout());
    f.g.minimise(o.id);
    assert_eq!(f.over(), [one(o.id, Way::In)]);
    f.g.set(Layout { look: Look::Card, ..o.layout() });
    f.g.show(o.id);
    std::thread::sleep(Duration::from_millis(150));
    drop(f);
    std::thread::sleep(Duration::from_millis(50));
    assert!(shown() == 0 && !o.iconic());
}

/// One that is open behind another flies to the front, too, when it is chosen; not the one in front.
#[test]
#[ignore = "shows windows"]
fn real_card_from_behind() {
    use windows::Win32::System::Threading::AttachThreadInput;
    use windows::Win32::UI::WindowsAndMessaging::{BringWindowToTop, SetForegroundWindow};
    use windows::Win32::UI::WindowsAndMessaging::HWND_NOTOPMOST;
    let _ = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let (a, b, d) = (Other::kind("plain"), Other::kind("plain"), TestDir::new("card-behind"));
    for o in [&a, &b] {
        for top in [HWND_TOPMOST, HWND_NOTOPMOST] {
            let _ = unsafe { SetWindowPos(handle(o.id), Some(top), 200, 150, 900, 600, SWP_NOACTIVATE) };
        }
    }
    std::thread::sleep(Duration::from_millis(300));
    let f = Flown::new(d.0.join("genie.txt"));
    f.g.set(Layout { look: Look::Card, spots: [&a, &b].map(|o| o.layout().spots[0]).to_vec(), ..Default::default() });
    std::thread::sleep(Duration::from_millis(500));
    let first = || in_order(&[a.id, b.id])[0].0 as u64;
    // (Windows lets a program do that only when it is in use: this one is, as long as it is tied to that)
    let choose = |id: u64| {
        // (nobody is quicker than that)
        settle();
        std::thread::sleep(Duration::from_millis(40));
        switches();
        std::thread::sleep(Duration::from_millis(8));
        unsafe {
            let (me, other) = (GetCurrentThreadId(), GetWindowThreadProcessId(GetForegroundWindow(), None));
            let tied = AttachThreadInput(me, other, true).as_bool();
            let _ = SetForegroundWindow(handle(id));
            let _ = BringWindowToTop(handle(id));
            if tied {
                let _ = AttachThreadInput(me, other, false);
            }
        }
    };
    assert_eq!(first(), b.id);
    choose(b.id);
    std::thread::sleep(Duration::from_millis(1000));
    while f.told.try_recv().is_ok() {}
    for o in [&a, &b, &a] {
        choose(o.id);
        let told = f.over();
        assert!(told.iter().all(|t| t[0].id == o.id && t[0].way == Way::Out), "{told:?}");
        assert_eq!((first(), shown(), a.iconic(), b.iconic()), (o.id, 0, false, false), "a is {}", a.id);
        assert!(!is_on_top(a.id) && !is_on_top(b.id));
        std::thread::sleep(Duration::from_millis(100));
    }
    let quiet = |why: &str| assert!(f.told.recv_timeout(Duration::from_millis(700)).is_err() && shown() == 0, "{why}");
    choose(a.id);
    quiet("it is in front already");
    // someone chooses a window, and then none; or the same one; or lets go of the keys for nothing
    for _ in 0..3 {
        settle();
        switches();
        std::thread::sleep(Duration::from_millis(40));
        assert_eq!(shown(), 1, "the veil");
        std::thread::sleep(Duration::from_millis(250));
        assert_eq!(shown(), 0, "it goes by itself");
    }
    quiet("none was chosen");
    // one always on top stays so, before and after
    let top = |id: u64, on: bool| _ = unsafe { SetWindowPos(handle(id), Some(if on { HWND_TOPMOST } else { HWND_NOTOPMOST }), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) };
    top(a.id, true);
    std::thread::sleep(Duration::from_millis(100));
    choose(b.id);
    std::thread::sleep(Duration::from_millis(1200));
    while f.told.try_recv().is_ok() {}
    assert!(is_on_top(a.id) && !is_on_top(b.id) && shown() == 0);
    top(a.id, false);
    std::thread::sleep(Duration::from_millis(100));
    // the next one is chosen while the last one still flies
    choose(b.id);
    std::thread::sleep(Duration::from_millis(900));
    choose(a.id);
    std::thread::sleep(Duration::from_millis(250));
    settle();
    std::thread::sleep(Duration::from_millis(60));
    assert_eq!((shown(), first()), (0, a.id), "it is there at once");
    choose(b.id);
    std::thread::sleep(Duration::from_millis(900));
    assert_eq!((shown(), first()), (0, b.id));
    while f.told.try_recv().is_ok() {}
    // side by side, both are to be seen: nothing flies
    let _ = unsafe { SetWindowPos(handle(a.id), None, 1100, 150, 700, 600, SWP_NOACTIVATE | SWP_NOZORDER) };
    let area = |o: &Other| visible(handle(o.id)).unwrap();
    f.g.set(Layout { look: Look::Card, spots: [&a, &b].map(|o| o.layout().spots[0]).to_vec(), ..Default::default() });
    std::thread::sleep(Duration::from_millis(400));
    assert!(area(&a).x >= area(&b).x + area(&b).w);
    choose(a.id);
    quiet("side by side");
    // it is closed on the way
    let _ = unsafe { SetWindowPos(handle(a.id), None, 200, 150, 900, 600, SWP_NOACTIVATE | SWP_NOZORDER) };
    f.g.set(Layout { look: Look::Card, spots: [&a, &b].map(|o| o.layout().spots[0]).to_vec(), ..Default::default() });
    std::thread::sleep(Duration::from_millis(400));
    choose(b.id);
    std::thread::sleep(Duration::from_millis(200));
    drop(b);
    std::thread::sleep(Duration::from_millis(900));
    assert_eq!(shown(), 0, "nothing stays of one that is gone");
    // and the effect ends in the middle of it
    f.g.minimise(a.id);
    std::thread::sleep(Duration::from_millis(150));
    drop(f);
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(shown(), 0);
}

/// It goes while its picture is taken, before we hear of it: that picture is the one that flies, and it is
/// not taken a second time.
#[test]
#[ignore = "shows windows"]
fn real_genie_gone_before_its_picture() {
    let (o, d) = (Other::new(), TestDir::new("genie-gone"));
    let f = Flown::new(d.0.join("genie.txt"));
    f.g.set(o.layout());
    std::thread::sleep(Duration::from_millis(200));
    for wait in [0, 10, 20, 30, 45, 60] {
        let before = SHOTS.load(Ordering::SeqCst);
        f.g.expect(o.id, Way::In);
        std::thread::sleep(Duration::from_millis(wait));
        let _ = unsafe { ShowWindowAsync(handle(o.id), SW_SHOWMINNOACTIVE) };
        assert_eq!(f.told.recv_timeout(Duration::from_secs(2)).unwrap(), one(o.id, Way::In));
        assert_eq!(SHOTS.load(Ordering::SeqCst) - before, 1, "{wait} ms");
        f.over();
        f.g.show(o.id);
        f.over();
        std::thread::sleep(Duration::from_millis(900));
    }
}
