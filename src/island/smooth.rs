//! How smooth the notch is on a real screen: a window of our own, for half a minute, with a song that
//! does not exist. It takes no clicks and no keyboard. BUSY=8: so many threads work beside it.
//!
//! cargo test --release real_smoothness -- --ignored --nocapture

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::HANDLE;
use windows::Win32::Graphics::Gdi::{GetDC, GetPixel, ReleaseDC};
use windows::Win32::System::Threading::GetCurrentThread;
use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::platform::windows::EventLoopBuilderExtWindows;
use winit::window::WindowId;

use super::tests::media;
use super::*;
use crate::platform::{self, Haste};
use crate::surface::{Place, Surface};

const SCALE: f32 = 1.5;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn QueryThreadCycleTime(thread: HANDLE, ticks: *mut u64) -> i32;
}

/// One picture: how long it took to paint and in all, when it was handed over, and whether the pill
/// was moving.
struct Frame {
    drawing: f64,
    all: f64,
    given: Instant,
    moving: bool,
}

/// What to do, and how many milliseconds to look at it then.
type Part = (&'static str, u64, fn(&mut Island));

struct Watch {
    i: Island,
    text: TextEngine,
    surface: Option<Surface>,
    plan: Vec<Part>,
    at: usize,
    since: Instant,
    used: (u64, u64),
    frames: Vec<Frame>,
    wakes: u32,
    haste: Haste,
}

/// How long this thread has worked, and all the time there was (both in the processor's ticks).
fn used() -> (u64, u64) {
    let mut worked = 0;
    // SAFETY: it only writes that number; every x86-64 processor has the counter.
    unsafe {
        let _ = QueryThreadCycleTime(GetCurrentThread(), &mut worked);
        (worked, std::arch::x86_64::_rdtsc())
    }
}

/// The middle one, and the most.
fn middle(mut v: Vec<f64>) -> (f64, f64) {
    v.sort_by(f64::total_cmp);
    v.last().map_or((0.0, 0.0), |most| (v[v.len() / 2], *most))
}

impl Watch {
    /// What has been seen since the last thing was done.
    fn tell(&mut self) {
        let took = self.since.elapsed().as_secs_f64();
        let now = used();
        let (draw, most) = middle(self.frames.iter().map(|f| f.drawing).collect());
        let (whole, longest) = middle(self.frames.iter().map(|f| f.all).collect());
        // how many of the screen's pictures each of ours was to be seen
        let mut seen = BTreeMap::new();
        if let Some(r) = platform::rhythm() {
            let start = r.at.checked_sub(r.every * 6000).unwrap_or(r.at);
            let of = |f: &Frame| f.given.saturating_duration_since(start).as_nanos() / r.every.as_nanos().max(1);
            // (while it moves, only that counts)
            let only = self.frames.iter().any(|f| f.moving);
            for w in self.frames.windows(2).filter(|w| !only || w[0].moving && w[1].moving) {
                *seen.entry(of(&w[1]) - of(&w[0])).or_insert(0) += 1;
            }
        }
        println!(
            "{:9} {:5.1} frames a second, {:5.1} wake-ups; seen for so many of the screen's: {seen:?}; painting {draw:5.2} ms, longest {most:5.2}; with handing over {whole:5.2}, longest {longest:5.2}; processor {:4.1} %",
            self.plan[self.at].0, self.frames.len() as f64 / took, self.wakes as f64 / took, (now.0 - self.used.0) as f64 / (now.1 - self.used.1) as f64 * 100.0,
        );
        (self.frames, self.wakes) = (Vec::new(), 0);
    }
}

impl ApplicationHandler<()> for Watch {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.surface.is_some() {
            return;
        }
        let (w, h) = self.i.window_size();
        let at = Place { x: 40, y: 500, w: (w * SCALE).ceil() as u32, h: (h * SCALE).ceil() as u32 };
        let Ok(mut s) = Surface::overlay(el, "creative-island test", Some(at)) else { return el.exit() };
        s.scale = SCALE as f64;
        s.place(at);
        s.click_areas(&[], false);
        s.show(true);
        self.i.warm_up(SCALE, &mut self.text);
        self.surface = Some(s);
        (self.since, self.used) = (Instant::now(), used());
    }

    fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, _: WindowEvent) {}

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        let now = Instant::now();
        if self.at >= self.plan.len() {
            return;
        }
        if now >= self.since + Duration::from_millis(self.plan[self.at].1) {
            self.tell();
            self.at += 1;
            let Some(next) = self.plan.get(self.at) else { return el.exit() };
            (next.2)(&mut self.i);
            (self.since, self.used) = (Instant::now(), used());
        }
        self.wakes += 1;
        self.i.rhythm = if self.i.keeps_time() { platform::rhythm() } else { None };
        let step = self.i.step(now);
        let Some(s) = &mut self.surface else { return };
        let much = if step.moving { Haste::Full } else if self.i.glides() { Haste::Some } else { Haste::None };
        if std::mem::replace(&mut self.haste, much) != much {
            platform::hurry(much);
        }
        if step.redraw {
            let island = &mut self.i;
            let took = s.paint(false, &mut self.text, |p, full, size| {
                island.win = size;
                island.draw(p, full)
            });
            if let Some(t) = took {
                self.frames.push(Frame { drawing: t.drawing, all: t.all, given: Instant::now(), moving: step.moving });
            }
        }
        // (the app looks where the pointer is, too)
        let wake = step.wake.min(now + Duration::from_millis(33));
        let earliest = now + Duration::from_millis(1);
        el.set_control_flow(ControlFlow::WaitUntil(wake.max(earliest)));
    }
}

/// Opening and closing some times, then each way the Music page looks, then a pause.
fn plan() -> Vec<Part> {
    let mut all: Vec<Part> = vec![("pill", 2000, |_| {})];
    for _ in 0..4 {
        all.push(("opens", 600, |i| i.open_on(PageId::Music)));
        all.push(("closes", 600, |i| i.close()));
    }
    let more: [Part; 8] = [
        ("opens", 600, |i| i.open_on(PageId::Music)),
        ("wave", 4000, |_| {}),
        ("turns", 600, |i| i.turn(1)),
        ("back", 600, |i| i.turn(-1)),
        ("record", 4000, |i| (i.cx.vinyl, i.dirty) = (true, true)),
        ("cassette", 3000, |i| (i.cx.cassette, i.dirty) = (true, true)),
        ("wave", 1000, |i| (i.cx.vinyl, i.cx.cassette, i.dirty) = (false, false, true)),
        ("paused", 2000, |i| {
            let now = Instant::now();
            if let Some(m) = &mut i.cx.media {
                (m.position, m.position_at, m.playing) = (m.position_now(now), now, false);
            }
            i.touch();
        }),
    ];
    all.extend(more);
    all
}

#[test]
#[ignore = "shows a window for half a minute"]
fn real_smoothness() {
    static OVER: AtomicBool = AtomicBool::new(false);
    let busy: usize = std::env::var("BUSY").ok().and_then(|n| n.parse().ok()).unwrap_or(0);
    let others: Vec<_> = (0..busy).map(|_| std::thread::spawn(|| while !OVER.load(Ordering::Relaxed) { std::hint::spin_loop() })).collect();
    let mut i = Island::new();
    i.fixed_window = true;
    i.set_theme(crate::ui::theme::choose("glass", "dark", None));
    i.set_media(Some(media(true)));
    i.cx.vinyl = false;
    let mut w = Watch { i, text: TextEngine::new(), surface: None, plan: plan(), at: 0, since: Instant::now(), used: used(), frames: Vec::new(), wakes: 0, haste: Haste::None };
    let ran = EventLoop::builder().with_any_thread(true).build().map(|el| el.run_app(&mut w));
    OVER.store(true, Ordering::Relaxed);
    others.into_iter().for_each(|t| _ = t.join());
    assert!(matches!(ran, Ok(Ok(()))));
}

/// A window with a picture, of which another part is painted then.
struct Parts(Option<Surface>, TextEngine, u32, Vec<u32>);

impl ApplicationHandler<()> for Parts {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        let at = Place { x: 40, y: 500, w: 200, h: 100 };
        let Ok(mut s) = Surface::overlay(el, "creative-island test", Some(at)) else { return el.exit() };
        s.scale = 1.0;
        self.0 = Some(s);
    }

    fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, _: WindowEvent) {}

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        let (Some(s), t) = (&mut self.0, &mut self.1) else { return };
        self.2 += 1;
        let green = (50.0, 20.0, 30.0, 40.0);
        match self.2 {
            1 => {
                s.paint(true, t, |p, _, _| {
                    p.round_rect(0.0, 0.0, 200.0, 100.0, 0.0, (1.0, 0.0, 0.0), 1.0);
                    (0.0, 0.0, 200.0, 100.0)
                });
                s.show(true);
            }
            10 => {
                s.paint(false, t, |p, _, _| {
                    p.round_rect(green.0, green.1, green.2, green.3, 0.0, (0.0, 1.0, 0.0), 1.0);
                    green
                });
            }
            20 => {
                // (only where our own window is)
                let screen = unsafe { GetDC(None) };
                self.3 = [(60, 30), (20, 30), (150, 80)].map(|(x, y)| unsafe { GetPixel(screen, 40 + x, 500 + y) }.0).to_vec();
                unsafe { ReleaseDC(None, screen) };
                return el.exit();
            }
            _ => {}
        }
        el.set_control_flow(ControlFlow::WaitUntil(Instant::now() + Duration::from_millis(16)));
    }
}

/// A part that is handed over is to be seen, and the rest stays (Windows says yes in either case):
/// cargo test real_parts_are_seen -- --ignored
#[test]
#[ignore = "shows a window for a moment"]
fn real_parts_are_seen() {
    let mut w = Parts(None, TextEngine::new(), 0, Vec::new());
    let ran = EventLoop::builder().with_any_thread(true).build().map(|el| el.run_app(&mut w));
    assert!(matches!(ran, Ok(Ok(()))));
    assert_eq!(w.3, [0x00_FF00, 0x00_00FF, 0x00_00FF], "green, red, red (blue first)");
}
