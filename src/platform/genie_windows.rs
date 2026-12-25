//! The genie effect on Windows: other programs' windows pour into the Dock and back.
//!
//! A picture of a window comes from the system, not from the program: DWM shows a live picture of
//! it (a "thumbnail") on a window of ours, the stage, and that one is what gets copied. So a
//! program that hangs can't hold us up, none has to paint anything anew, nothing that lies over
//! the window is in the picture, and it also works for windows that are minimised already: DWM
//! keeps what they last showed.
//!
//! The effect itself is painted on a second window of ours, the sky, with `crate::genie`. (DWM
//! can't bend its pictures. Cut into strips they would do as a funnel, but with hard steps at the
//! sides.)
//!
//! Windows' own animation would show at the same time, so it is turned off, for each window by
//! itself: no setting of the system is changed. This lasts as long as the window does, also when
//! we have ended, so all of them are written down first, and get it back when the effect is turned
//! off, when the app quits or crashes, from the guard when it was killed, and at the next start.
//!
//! Put away with a click in the Dock, a window is covered with its own picture before it goes.
//! With its own button, it is gone when we hear of it (some 2 ms later): the stage takes its place
//! at once, but for one frame the desktop may show through. Only code inside of every program
//! could prevent that, which we don't want. One that is brought back in another way than by the
//! Dock just appears.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use tiny_skia::{Pixmap, PixmapMut};
use windows::core::{w, BOOL};
use windows::Win32::Foundation::{HANDLE, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DwmFlush, DwmGetWindowAttribute, DwmQueryThumbnailSourceSize, DwmRegisterThumbnail, DwmSetWindowAttribute, DwmUnregisterThumbnail,
    DwmUpdateThumbnailProperties, DWMWA_CLOAK, DWMWA_EXTENDED_FRAME_BOUNDS, DWMWA_TRANSITIONS_FORCEDISABLED, DWMWINDOWATTRIBUTE,
    DWM_THUMBNAIL_PROPERTIES, DWM_TNP_OPACITY, DWM_TNP_RECTDESTINATION, DWM_TNP_VISIBLE,
};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetMonitorInfoW, MonitorFromRect, SelectObject, AC_SRC_ALPHA, AC_SRC_OVER,
    BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS, HBITMAP, HDC, HGDIOBJ, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::Storage::Xps::{PrintWindow, PRINT_WINDOW_FLAGS};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW, GetWindowPlacement, GetWindowThreadProcessId, IsIconic, IsWindow,
    PeekMessageW, PostThreadMessageW, RegisterClassW, SetPropW, SetWindowPos, SystemParametersInfoW, UpdateLayeredWindowIndirect, ANIMATIONINFO,
    EVENT_SYSTEM_MINIMIZESTART, HWND_TOPMOST, MSG, OBJID_WINDOW, PM_NOREMOVE, PM_REMOVE, SPI_GETANIMATION, SPI_GETCLIENTAREAANIMATION,
    SWP_HIDEWINDOW, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, ULW_ALPHA,
    UPDATELAYEREDWINDOWINFO, WINDOWPLACEMENT, WINEVENT_OUTOFCONTEXT, WM_APP, WM_QUIT, WNDCLASSW, WPF_RESTORETOMAXIMIZED, WS_EX_LAYERED,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

use crate::genie::{frame, half, moment, Edge, Layout, Painted, Way};
use crate::shell::{act, Area, Do};
use crate::ui::Rect;

/// PW_RENDERFULLCONTENT: with what DWM draws.
const EVERYTHING: PRINT_WINDOW_FLAGS = PRINT_WINDOW_FLAGS(2);
/// A window has so long to go away, or to come back.
const PATIENCE: Duration = Duration::from_millis(300);
/// ... and so long to paint itself, under the picture, when it is back.
const PAINTS: Duration = Duration::from_millis(150);
/// Windows that are minimised within this time go together.
const AT_ONCE: Duration = Duration::from_millis(200);
/// More pixels than this are too much to paint (three large screens).
const LARGEST: i64 = 30_000_000;

// ---- Windows' own animation ----

/// Whether Windows animates windows at all. Who has turned that off wants no genie either.
pub fn allowed() -> bool {
    let (mut minimise, mut inside) = (ANIMATIONINFO { cbSize: size_of::<ANIMATIONINFO>() as u32, iMinAnimate: 1 }, BOOL(1));
    let none = SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0);
    unsafe {
        let _ = SystemParametersInfoW(SPI_GETANIMATION, minimise.cbSize, Some(&mut minimise as *mut _ as *mut _), none);
        let _ = SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some(&mut inside as *mut _ as *mut _), none);
    }
    minimise.iMinAnimate != 0 && inside.as_bool()
}

/// What `Calm` needs of the system.
trait System {
    /// The program a window belongs to; None: it is gone.
    fn owner(&self, id: u64) -> Option<u32>;
    /// Whether Windows animates it. False: we may not say so.
    fn animate(&self, id: u64, on: bool) -> bool;
}

struct Real;

impl System for Real {
    fn owner(&self, id: u64) -> Option<u32> {
        let mut pid = 0;
        unsafe { GetWindowThreadProcessId(handle(id), Some(&mut pid)) };
        (pid != 0).then_some(pid)
    }

    fn animate(&self, id: u64, on: bool) -> bool {
        set(handle(id), DWMWA_TRANSITIONS_FORCEDISABLED, !on)
    }
}

/// The windows that Windows does not animate, and who they belong to (a number is given again
/// some day).
#[derive(Default)]
struct Calm {
    windows: Vec<(u64, u32)>,
    /// Those of programs with more rights than we have.
    refused: Vec<(u64, u32)>,
}

impl Calm {
    /// Windows animates all of them again.
    fn end(&mut self, system: &impl System) {
        for (id, pid) in self.windows.drain(..) {
            if system.owner(id) == Some(pid) {
                system.animate(id, true);
            }
        }
    }

    fn has(&self, id: u64) -> bool {
        self.windows.iter().any(|w| w.0 == id)
    }

    /// Also these, from now on. Never without a note: otherwise nobody could give it back.
    fn follow(&mut self, ids: impl Iterator<Item = u64>, note: &Path, system: &impl System) -> Result<(), String> {
        let there = |w: &(u64, u32)| system.owner(w.0) == Some(w.1);
        self.windows.retain(there);
        self.refused.retain(there);
        let new: Vec<(u64, u32)> = ids.filter_map(|id| Some((id, system.owner(id)?)))
            .filter(|w| !self.windows.contains(w) && !self.refused.contains(w)).collect();
        if new.is_empty() {
            return Ok(());
        }
        let text: String = self.windows.iter().chain(&new).map(|(id, pid)| format!("{id} {pid}\n")).collect();
        if let Some(dir) = note.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        crate::store::write_atomic(note, text.as_bytes(), false).map_err(|e| e.to_string())?;
        for w in new {
            if system.animate(w.0, false) { self.windows.push(w) } else { self.refused.push(w) }
        }
        Ok(())
    }
}

/// Give back what the note tells. Does nothing without one.
fn give_back(note: &Path, system: &impl System) {
    let Ok(text) = std::fs::read_to_string(note) else { return };
    for line in text.lines() {
        let Some((id, pid)) = line.split_once(' ').and_then(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?))) else { continue };
        if system.owner(id) == Some(pid) {
            system.animate(id, true);
        }
    }
    let _ = std::fs::remove_file(note);
}

/// The number of a window of ours.
pub fn id(window: &winit::window::Window) -> u64 {
    super::windows::hwnd(window).map_or(0, |h| h.0 as u64)
}

/// Holds which windows are calm; there as long as there are any.
fn note() -> PathBuf {
    crate::store::data_dir().join("genie.txt")
}

/// The app ends: nothing is calmed any more, on whatever thread.
static ENDS: AtomicBool = AtomicBool::new(false);

/// Windows' own animation comes back, for all windows. Does nothing when it is not off by us.
pub fn restore() {
    give_back(&note(), &Real);
}

/// The app quits or crashes.
pub fn end() {
    ENDS.store(true, Ordering::SeqCst);
    restore();
}

// ---- what the Dock says ----

enum Order {
    Layout(Layout),
    Fly(u64, Way),
    Stop,
}

/// Waits on a thread of its own, and costs nothing then. All comes back when it is dropped.
pub struct Genie {
    orders: Sender<Order>,
    thread: u32,
    worker: Option<JoinHandle<()>>,
    note: PathBuf,
}

impl Genie {
    pub fn start() -> Result<Genie, String> {
        super::guard::ensure()?;
        Genie::with(note())
    }

    fn with(note: PathBuf) -> Result<Genie, String> {
        let (orders, inbox) = channel();
        let (tell, ready) = channel();
        let to = note.clone();
        let worker = std::thread::Builder::new().name("genie".into()).spawn(move || work(inbox, to, tell)).map_err(|e| e.to_string())?;
        let thread = ready.recv().map_err(|_| "no window for the genie effect")?;
        Ok(Genie { orders, thread, worker: Some(worker), note })
    }

    /// Where windows and icons are now. Call it whenever that has changed; it does not wait.
    pub fn set(&self, layout: Layout) {
        self.send(Order::Layout(layout));
    }

    /// Put a window away. Should the effect not be possible, it is done without.
    pub fn minimise(&self, id: u64) {
        self.send(Order::Fly(id, Way::In));
    }

    /// Bring a window to the front, out of its icon if it is minimised.
    pub fn show(&self, id: u64) {
        self.send(Order::Fly(id, Way::Out));
    }

    fn send(&self, o: Order) {
        if let Err(e) = self.orders.send(o) {
            // (its thread is gone)
            if let Order::Fly(id, way) = e.0 {
                plainly(id, way);
            }
            return;
        }
        let _ = unsafe { PostThreadMessageW(self.thread, WM_APP, WPARAM(0), LPARAM(0)) };
    }
}

impl Drop for Genie {
    fn drop(&mut self) {
        self.send(Order::Stop);
        if let Some(w) = self.worker.take() {
            let _ = w.join();
        }
        give_back(&self.note, &Real);
    }
}

fn plainly(id: u64, way: Way) {
    act(if way == Way::In { Do::Minimise(id) } else { Do::Show(id) });
}

// ---- its thread ----

thread_local! {
    /// Windows that were just minimised, by whomever.
    static WENT: RefCell<Vec<u64>> = const { RefCell::new(Vec::new()) };
}

unsafe extern "system" fn heard(_: HWINEVENTHOOK, _: u32, h: HWND, object: i32, child: i32, _: u32, _: u32) {
    if object == OBJID_WINDOW.0 && child == 0 {
        WENT.with_borrow_mut(|w| w.push(h.0 as u64));
        // (waiting for a message does not end by itself when this is called)
        let _ = unsafe { PostThreadMessageW(GetCurrentThreadId(), WM_APP, WPARAM(0), LPARAM(0)) };
    }
}

/// Tells when a window is minimised, by whomever.
struct Hook(HWINEVENTHOOK);

impl Drop for Hook {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            let _ = unsafe { UnhookWinEvent(self.0) };
        }
    }
}

fn work(inbox: Receiver<Order>, note: PathBuf, tell: Sender<u32>) {
    let mut m = MSG::default();
    let _ = unsafe { PeekMessageW(&mut m, None, 0, 0, PM_NOREMOVE) }; // (from now on it can be sent messages)
    let Some(mut w) = Worker::new(inbox, note) else { return };
    if tell.send(unsafe { GetCurrentThreadId() }).is_err() {
        return;
    }
    // (the hook is called while it waits here)
    while !w.stops && unsafe { GetMessageW(&mut m, None, 0, 0) }.0 > 0 {
        unsafe { DispatchMessageW(&m) };
        w.do_all();
    }
    // (from what we know ourselves: the note is for when we can't do this)
    w.calm.end(&Real);
}

/// What is to be done with a window; or, when it was put away without us, only to be shown: then
/// nothing may be done to it, it may have hidden itself since.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Flight {
    id: u64,
    way: Way,
    gone: bool,
}

/// Whether this order is new: a second click comes while the first one is still being done.
fn is_new(f: Flight, flies: Option<Flight>, waiting: &[Flight]) -> bool {
    let same = |o: &Flight| (o.id, o.way) == (f.id, f.way);
    match waiting.last() {
        Some(last) => !same(last),
        None => !flies.as_ref().is_some_and(same),
    }
}

struct Worker {
    inbox: Receiver<Order>,
    note: PathBuf,
    stage: Pane,
    sky: Pane,
    _hook: Hook,
    /// Windows to fly, in the order they came.
    waiting: Vec<Flight>,
    layout: Layout,
    /// Where windows were when they were last seen.
    areas: HashMap<u64, Area>,
    calm: Calm,
    /// What we have put away ourselves just now: that is no news.
    ours: Vec<(u64, Instant)>,
    stops: bool,
    /// How long the last flight's frames took to paint and to show, in ms.
    frames: Vec<(f64, f64)>,
}

impl Worker {
    fn new(inbox: Receiver<Order>, note: PathBuf) -> Option<Worker> {
        let hook = unsafe { SetWinEventHook(EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZESTART, None, Some(heard), 0, 0, WINEVENT_OUTOFCONTEXT) };
        Some(Worker {
            inbox,
            note,
            stage: Pane::new()?,
            sky: Pane::new()?,
            _hook: Hook(hook),
            waiting: Vec::new(),
            layout: Layout::default(),
            areas: HashMap::new(),
            calm: Calm::default(),
            ours: Vec::new(),
            stops: false,
            frames: Vec::new(),
        })
    }

    /// Listen to what is new, without waiting. `flies`: this one is on its way, since then.
    fn listen(&mut self, flies: Option<(Flight, Instant)>) {
        let mut m = MSG::default();
        while unsafe { PeekMessageW(&mut m, None, 0, 0, PM_REMOVE) }.as_bool() {
            self.stops |= m.message == WM_QUIT;
            unsafe { DispatchMessageW(&m) };
        }
        while let Ok(o) = self.inbox.try_recv() {
            match o {
                Order::Layout(l) => self.set(l),
                Order::Fly(id, way) => {
                    let new = Flight { id, way, gone: false };
                    if is_new(new, flies.map(|f| f.0), &self.waiting) {
                        self.waiting.push(new);
                    }
                }
                Order::Stop => self.stops = true,
            }
        }
        self.ours.retain(|(_, t)| t.elapsed() < Duration::from_secs(1));
        // (many that go at once can't all fly)
        let busy = flies.is_some_and(|(_, since)| since.elapsed() < AT_ONCE);
        for id in WENT.take().into_iter().filter(|_| !busy) {
            let known = self.calm.has(id) && self.layout.spots.iter().any(|s| s.id == id);
            let ours = flies.is_some_and(|f| f.0.id == id) || self.ours.iter().any(|o| o.0 == id);
            if known && !ours && !self.waiting.iter().any(|f| (f.id, f.way) == (id, Way::In)) {
                self.waiting.push(Flight { id, way: Way::In, gone: true });
            }
        }
    }

    fn set(&mut self, l: Layout) {
        self.areas.retain(|id, _| l.spots.iter().any(|s| s.id == *id));
        self.areas.extend(l.spots.iter().filter(|s| !s.minimised).map(|s| (s.id, s.area)));
        if !ENDS.load(Ordering::SeqCst) && allowed() {
            if let Err(e) = self.calm.follow(l.spots.iter().map(|s| s.id), &self.note, &Real) {
                eprintln!("creative-island: no genie effect for new windows: {e}");
            }
            // (the app may have ended meanwhile)
            if ENDS.load(Ordering::SeqCst) {
                give_back(&self.note, &Real);
            }
        }
        self.layout = l;
    }

    fn do_all(&mut self) {
        loop {
            self.listen(None);
            let Some(last) = self.waiting.pop() else { return };
            // many at once ("show the desktop"): only the last one flies
            for f in std::mem::take(&mut self.waiting) {
                self.plainly(f);
            }
            if self.stops || self.fly(last).is_none() {
                self.plainly(last);
            }
            self.stage.hide();
            self.sky.hide();
            // (the system keeps the picture of a hidden window: a small one will do)
            if let Some(c) = Canvas::new(1, 1) {
                self.stage.picture(&c, Area { x: 0, y: 0, w: 1, h: 1 }, None);
                self.sky.picture(&c, Area { x: 0, y: 0, w: 1, h: 1 }, None);
            }
        }
    }

    fn plainly(&mut self, f: Flight) {
        if f.gone {
            return;
        }
        if f.way == Way::In {
            self.ours.push((f.id, Instant::now()));
        }
        plainly(f.id, f.way);
    }

    /// None: it can't, and nothing has been done.
    fn fly(&mut self, flight: Flight) -> Option<()> {
        let Flight { id, way, gone } = flight;
        let (h, since) = (handle(id), Instant::now());
        let icon = self.layout.spots.iter().find(|s| s.id == id)?.icon;
        let minimised = unsafe { IsIconic(h) }.as_bool();
        if gone && !minimised {
            return None; // (it is back already)
        }
        if !self.calm.has(id) || !allowed() || way == Way::Out && !minimised {
            return None;
        }
        let edge = self.layout.edge;
        let picture = Thumbnail::new(&self.stage, h)?;
        let size = picture.size()?;
        let from = if minimised { place_of(h, size, self.areas.get(&id).copied())? } else { visible(h)? };
        let all = around(from, icon);
        if from.w <= 0 || from.h <= 0 || all.w as i64 * all.h as i64 > LARGEST {
            return None;
        }
        let mut canvas = Canvas::new(all.w, all.h)?;
        // on the way in, the stage stands for the window from now on; else nobody is to see it
        self.stage.cloak(way == Way::Out);
        self.stage.picture(&canvas, from, None);
        self.stage.show(self.layout.dock);
        picture.fill(from.w, from.h);
        let whole = self.stage.copy(from.w, from.h, 8 * unsafe { GetDpiForWindow(h) } / 96)?;
        // (columns take longer than rows)
        let small = if edge == Edge::Bottom { None } else { half(&whole) };
        let (from, to) = (rect(from), rect(icon));
        let mut last: Painted = (0, 0, 0, 0);
        let mut paint = |sky: &Pane, t: f32| {
            canvas.clear(last);
            let picture = small.as_ref().filter(|_| t > 0.0).unwrap_or(&whole);
            let now = canvas.pixels().map_or((0, 0, 0, 0), |mut p| frame(picture, from, to, edge, t, &mut p, (all.x, all.y)));
            sky.picture(&canvas, all, Some(both(last, now)));
            last = now;
        };
        self.frames.clear();
        paint(&self.sky, if way == Way::In { 0.0 } else { 1.0 });
        self.sky.show(self.layout.dock);
        // (both are to be on the screen before the first one goes)
        let _ = unsafe { DwmFlush() };
        let _ = unsafe { DwmFlush() };
        self.stage.hide();
        drop(picture);
        if way == Way::In && !minimised {
            self.plainly(flight);
            // one that hangs stays where it is
            if !until(|| unsafe { IsIconic(h) }.as_bool()) {
                return Some(());
            }
        }
        let begun = Instant::now();
        while let Some(t) = moment(begun.elapsed(), way) {
            self.listen(Some((flight, since)));
            if self.stops || !self.waiting.is_empty() {
                break; // (what comes next is more important)
            }
            let ms = |t: Instant| t.elapsed().as_secs_f64() * 1000.0;
            let started = Instant::now();
            paint(&self.sky, t);
            let took = ms(started);
            let _ = unsafe { DwmFlush() };
            self.frames.push((took, ms(started)));
        }
        if way == Way::Out {
            paint(&self.sky, 0.0);
            act(Do::Show(id));
            if self.waiting.is_empty() && !self.stops && until(|| !unsafe { IsIconic(h) }.as_bool()) {
                std::thread::sleep(PAINTS);
            }
        }
        Some(())
    }
}

/// Whether it became so before long.
fn until(so: impl Fn() -> bool) -> bool {
    let begun = Instant::now();
    while !so() {
        if begun.elapsed() > PATIENCE {
            return false;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    true
}

// ---- places ----

fn handle(id: u64) -> HWND {
    HWND(id as *mut _)
}

fn rect(a: Area) -> Rect {
    Rect::new(a.x as f32, a.y as f32, a.w as f32, a.h as f32)
}

fn area(r: RECT) -> Area {
    Area { x: r.left, y: r.top, w: r.right - r.left, h: r.bottom - r.top }
}

fn around(a: Area, b: Area) -> Area {
    let (x, y) = (a.x.min(b.x), a.y.min(b.y));
    Area { x, y, w: (a.x + a.w).max(b.x + b.w) - x, h: (a.y + a.h).max(b.y + b.h) - y }
}

/// Both parts of a picture.
fn both(a: Painted, b: Painted) -> Painted {
    if a.2 == 0 {
        return b;
    }
    if b.2 == 0 {
        return a;
    }
    let (x, y) = (a.0.min(b.0), a.1.min(b.1));
    (x, y, (a.0 + a.2).max(b.0 + b.2) - x, (a.1 + a.3).max(b.1 + b.3) - y)
}

/// Its frame, without the shadow.
fn visible(h: HWND) -> Option<Area> {
    let mut r = RECT::default();
    unsafe { DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, &mut r as *mut _ as *mut _, size_of::<RECT>() as u32) }.ok()?;
    Some(area(r))
}

/// Where a minimised window of this size was, and will be again.
fn place_of(h: HWND, size: (i32, i32), seen: Option<Area>) -> Option<Area> {
    // (this also knows of those that were put to a side of the screen)
    if let Some(a) = seen.filter(|a| (a.w - size.0).abs() <= 2 && (a.h - size.1).abs() <= 2) {
        return Some(a);
    }
    let mut p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe {
        GetWindowPlacement(h, &mut p).ok()?;
        GetMonitorInfoW(MonitorFromRect(&p.rcNormalPosition, MONITOR_DEFAULTTONEAREST), &mut info).ok().ok()?;
    }
    let maximised = p.flags.contains(WPF_RESTORETOMAXIMIZED);
    Some(place_from(area(p.rcNormalPosition), maximised, size, area(info.rcMonitor), area(info.rcWork)))
}

/// The same, from what Windows has written down: `normal` counts from the corner of the work area,
/// and has borders that can't be seen at the sides and below.
fn place_from(normal: Area, maximised: bool, (w, h): (i32, i32), screen: Area, work: Area) -> Area {
    if maximised {
        return work;
    }
    Area { x: normal.x + work.x - screen.x + (normal.w - w).max(0) / 2, y: normal.y + work.y - screen.y, w, h }
}

// ---- windows and pictures of ours ----

/// Turn something of DWM's on or off for a window.
fn set(h: HWND, what: DWMWINDOWATTRIBUTE, on: bool) -> bool {
    let on = BOOL::from(on);
    unsafe { DwmSetWindowAttribute(h, what, &on as *const _ as *const _, size_of::<BOOL>() as u32) }.is_ok()
}

/// A see-through window of ours that lets clicks through; hidden at first.
struct Pane(HWND);

impl Pane {
    fn new() -> Option<Pane> {
        unsafe extern "system" fn plain(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
            unsafe { DefWindowProcW(h, m, w, l) }
        }
        let class = w!("creative-island genie");
        let ex = WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
        let h = unsafe {
            // (the second time it is there already)
            RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(plain), lpszClassName: class, ..Default::default() });
            CreateWindowExW(ex, class, w!(""), WS_POPUP, 0, 0, 1, 1, None, None, None, None)
        }.ok()?;
        set(h, DWMWA_TRANSITIONS_FORCEDISABLED, true);
        // (it may cover the whole screen, which Windows would take for a full-screen program)
        let _ = unsafe { SetPropW(h, w!("NonRudeHWND"), Some(HANDLE(1 as *mut _))) };
        Some(Pane(h))
    }

    /// Directly behind this window (0: before all others).
    fn show(&self, behind: u64) {
        let after = if behind != 0 && unsafe { IsWindow(Some(handle(behind))) }.as_bool() { handle(behind) } else { HWND_TOPMOST };
        let _ = unsafe { SetWindowPos(self.0, Some(after), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW) };
    }

    fn hide(&self) {
        let _ = unsafe { SetWindowPos(self.0, None, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOZORDER | SWP_HIDEWINDOW) };
    }

    /// Shown, but nobody sees it.
    fn cloak(&self, on: bool) {
        set(self.0, DWMWA_CLOAK, on);
    }

    /// It gets this place, and the canvas from its corner on. `part`: only that is new.
    fn picture(&self, c: &Canvas, at: Area, part: Option<Painted>) {
        let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
        let (place, size, from) = (POINT { x: at.x, y: at.y }, SIZE { cx: at.w, cy: at.h }, POINT::default());
        let part = part.map(|p| RECT { left: p.0 as i32, top: p.1 as i32, right: (p.0 + p.2) as i32, bottom: (p.1 + p.3) as i32 });
        let _ = unsafe {
            UpdateLayeredWindowIndirect(self.0, &UPDATELAYEREDWINDOWINFO {
                cbSize: size_of::<UPDATELAYEREDWINDOWINFO>() as u32,
                pptDst: &place,
                psize: &size,
                hdcSrc: c.dc,
                pptSrc: &from,
                pblend: &blend,
                dwFlags: ULW_ALPHA,
                prcDirty: part.as_ref().map_or(std::ptr::null(), |p| p),
                ..Default::default()
            })
        };
    }

    /// What DWM shows on it, with round corners (pixels). None: nothing at all.
    fn copy(&self, w: i32, h: i32, round: u32) -> Option<Pixmap> {
        let mut c = Canvas::new(w, h)?;
        let done = unsafe { PrintWindow(self.0, c.dc, EVERYTHING) }.as_bool();
        let mut pm = Pixmap::new(w as u32, h as u32)?;
        pm.data_mut().copy_from_slice(c.pixels()?.data_mut());
        if !done || pm.data().as_chunks::<4>().0.iter().all(|p| p[..3] == [0; 3]) {
            return None;
        }
        cut_corners(&mut pm, round);
        Some(pm)
    }
}

impl Drop for Pane {
    fn drop(&mut self) {
        let _ = unsafe { DestroyWindow(self.0) };
    }
}

/// A copied picture is solid, and black where the window's round corners let something through.
fn cut_corners(pm: &mut Pixmap, round: u32) {
    let (w, h) = (pm.width(), pm.height());
    let (all, _) = pm.data_mut().as_chunks_mut::<4>();
    all.iter_mut().for_each(|p| p[3] = 255);
    if w < round * 2 || h < round * 2 {
        return;
    }
    for (right, below) in [(false, false), (true, false), (false, true), (true, true)] {
        let at = |x: u32, y: u32| ((if below { h - 1 - y } else { y }) * w + if right { w - 1 - x } else { x }) as usize;
        if all[at(0, 0)][..3] != [0; 3] {
            continue;
        }
        for (x, y) in (0..round).flat_map(|y| (0..round).map(move |x| (x, y))) {
            let from = |v: u32| round as f32 - v as f32 - 0.5;
            let cover = (round as f32 + 0.5 - from(x).hypot(from(y))).clamp(0.0, 1.0);
            let p = &mut all[at(x, y)];
            p[3] = (cover * 255.0) as u8;
            *p = p.map(|c| c.min(p[3]));
        }
    }
}

/// A picture of ours that Windows can show and paint on. Empty at first.
struct Canvas {
    dc: HDC,
    bitmap: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u8,
    size: (u32, u32),
}

impl Canvas {
    fn new(w: i32, h: i32) -> Option<Canvas> {
        let mut info = BITMAPINFO::default();
        info.bmiHeader = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h, // top-down
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        };
        unsafe {
            let dc = CreateCompatibleDC(None);
            if dc.is_invalid() {
                return None;
            }
            let mut bits = std::ptr::null_mut();
            let Ok(bitmap) = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0) else {
                let _ = DeleteDC(dc);
                return None;
            };
            Some(Canvas { dc, bitmap, old: SelectObject(dc, bitmap.into()), bits: bits as *mut u8, size: (w as u32, h as u32) })
        }
    }

    fn bytes(&mut self) -> &mut [u8] {
        // SAFETY: the bitmap has four bytes for each pixel, and lives as long as `self`.
        unsafe { std::slice::from_raw_parts_mut(self.bits, self.size.0 as usize * self.size.1 as usize * 4) }
    }

    fn pixels(&mut self) -> Option<PixmapMut<'_>> {
        let (w, h) = self.size;
        PixmapMut::from_bytes(self.bytes(), w, h)
    }

    fn clear(&mut self, (x, y, w, h): Painted) {
        let line = self.size.0 as usize * 4;
        for row in self.bytes().chunks_exact_mut(line).skip(y as usize).take(h as usize) {
            row[x as usize * 4..][..w as usize * 4].fill(0);
        }
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            let _ = DeleteObject(self.bitmap.into());
            let _ = DeleteDC(self.dc);
        }
    }
}

/// A live picture of a window on one of ours; gone when it is dropped.
struct Thumbnail(isize);

impl Thumbnail {
    fn new(on: &Pane, of: HWND) -> Option<Thumbnail> {
        unsafe { DwmRegisterThumbnail(on.0, of) }.ok().map(Thumbnail)
    }

    fn size(&self) -> Option<(i32, i32)> {
        unsafe { DwmQueryThumbnailSourceSize(self.0) }.ok().map(|s| (s.cx, s.cy))
    }

    fn fill(&self, w: i32, h: i32) {
        let how = DWM_THUMBNAIL_PROPERTIES {
            dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_VISIBLE | DWM_TNP_OPACITY,
            rcDestination: RECT { left: 0, top: 0, right: w, bottom: h },
            opacity: 255,
            fVisible: true.into(),
            ..Default::default()
        };
        let _ = unsafe { DwmUpdateThumbnailProperties(self.0, &how) };
    }
}

impl Drop for Thumbnail {
    fn drop(&mut self) {
        let _ = unsafe { DwmUnregisterThumbnail(self.0) };
    }
}

#[cfg(test)]
#[path = "genie_windows_tests.rs"]
mod tests;
