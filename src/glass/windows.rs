//! Windows: the wallpaper, as Windows' own windows have it behind them.
//!
//! On demand also what other windows show, by the magnifier: it can leave windows out. Unlike a
//! window that is kept out of all pictures (`WDA_EXCLUDEFROMCAPTURE`), ours stays in everybody
//! else's; and unlike `PrintWindow`, no other program has to paint for it. But it takes some 40 MB.
//! Whether it really leaves ours out is found out while our window is there; until then, and
//! wherever it does not work, it is the wallpaper as well.

use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime};

use image::RgbImage;
use tiny_skia::Pixmap;
use windows::core::{s, w, BOOL, PCSTR, PCWSTR, PWSTR};
use windows::Win32::Foundation::{FreeLibrary, HMODULE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS};
use windows::Win32::Graphics::Gdi::HRGN;
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_ALL};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32};
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::Magnification::MAGIMAGEHEADER;
use windows::Win32::UI::Shell::{DesktopWallpaper, IDesktopWallpaper, DWPOS_CENTER, DWPOS_FIT, DWPOS_SPAN, DWPOS_STRETCH, DWPOS_TILE};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, EnumWindows, GetClassNameW, GetForegroundWindow, GetSystemMetrics,
    GetWindowLongPtrW, GetWindowThreadProcessId, IsIconic, IsWindowVisible, MsgWaitForMultipleObjects, PeekMessageW, PostThreadMessageW,
    RegisterClassW, SetWindowPos, EVENT_OBJECT_CLOAKED, EVENT_OBJECT_DESTROY, EVENT_OBJECT_HIDE, EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_SHOW,
    EVENT_OBJECT_UNCLOAKED, EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_MINIMIZEEND, EVENT_SYSTEM_MINIMIZESTART, GWL_EXSTYLE, MSG, OBJID_WINDOW,
    PM_NOREMOVE, PM_REMOVE, QS_ALLINPUT, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SWP_NOACTIVATE,
    SWP_NOZORDER, WINEVENT_OUTOFCONTEXT, WM_APP, WM_DISPLAYCHANGE, WM_QUIT, WM_SETTINGCHANGE, WNDCLASSW, WS_CHILD, WS_EX_LAYERED,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP, WS_VISIBLE,
};

use super::{is_empty, shrink, Pace, See, Told, EVERY, SMALLER};
use crate::shell::Area;

/// Many events come at once: look when they have been coming for so long.
const SETTLE: Duration = Duration::from_millis(60);
/// Only the wallpaper is there: some change it without telling anyone.
const RARELY: Duration = Duration::from_secs(20);
/// "Another part is asked for."
const ASKED: u32 = WM_APP + 1;

/// The thread that waits for events; 0: not yet, 1: it is not to begin.
#[derive(Clone, Default)]
pub struct Stop {
    thread: Arc<AtomicU32>,
    part: Arc<Mutex<Area>>,
}

impl Stop {
    fn post(thread: u32, message: u32) {
        if thread > 1 {
            let _ = unsafe { PostThreadMessageW(thread, message, WPARAM(0), LPARAM(0)) };
        }
    }

    pub fn now(&self) {
        Stop::post(self.thread.swap(1, Ordering::SeqCst), WM_QUIT);
    }

    pub fn ask(&self, part: Area) {
        let old = std::mem::replace(&mut *self.part.lock().unwrap_or_else(PoisonError::into_inner), part);
        if old != part {
            Stop::post(self.thread.load(Ordering::SeqCst), ASKED);
        }
    }

    fn part(&self) -> Area {
        *self.part.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

thread_local! {
    /// Something has happened to a window, or to the wallpaper.
    static NEWS: Cell<bool> = const { Cell::new(false) };
    /// What the magnifier saw.
    static SEEN: RefCell<Option<Pixmap>> = const { RefCell::new(None) };
}

unsafe extern "system" fn heard(_: HWINEVENTHOOK, event: u32, h: HWND, object: i32, child: i32, _: u32, _: u32) {
    if object != OBJID_WINDOW.0 || child != 0 || h.is_invalid() {
        return;
    }
    // things move all the time: only where the window in use goes
    if event != EVENT_OBJECT_LOCATIONCHANGE || h == unsafe { GetForegroundWindow() } {
        NEWS.set(true);
    }
}

/// Says when windows come, go and move, until it is dropped.
struct Hooks([HWINEVENTHOOK; 6]);

impl Hooks {
    fn new() -> Hooks {
        Hooks([
            (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND),
            (EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND),
            (EVENT_OBJECT_DESTROY, EVENT_OBJECT_DESTROY),
            (EVENT_OBJECT_SHOW, EVENT_OBJECT_HIDE),
            (EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_LOCATIONCHANGE),
            (EVENT_OBJECT_CLOAKED, EVENT_OBJECT_UNCLOAKED),
        ].map(|(from, to)| unsafe { SetWinEventHook(from, to, None, Some(heard), 0, 0, WINEVENT_OUTOFCONTEXT) }))
    }
}

impl Drop for Hooks {
    fn drop(&mut self) {
        for h in self.0.iter().filter(|h| !h.is_invalid()) {
            let _ = unsafe { UnhookWinEvent(*h) };
        }
    }
}

pub fn watch(stop: &Stop, see: See, tell: &mut dyn FnMut(Area, Option<Pixmap>) -> Told) {
    let mut m = MSG::default();
    unsafe {
        let _ = PeekMessageW(&mut m, None, 0, 0, PM_NOREMOVE); // (from now on it can be sent messages)
        if stop.thread.compare_exchange(0, GetCurrentThreadId(), Ordering::SeqCst, Ordering::SeqCst).is_err() {
            return;
        }
    }
    let mut eyes: Option<Eyes> = None;
    let mut proven = false;
    let mut pace = Pace(EVERY);
    let (mut asked, mut due, mut last) = (true, None::<Instant>, None::<Instant>);
    loop {
        // (the hooks are called while it takes its messages)
        while unsafe { PeekMessageW(&mut m, None, 0, 0, PM_REMOVE) }.as_bool() {
            match m.message {
                WM_QUIT => return,
                ASKED => asked = true,
                _ => _ = unsafe { DispatchMessageW(&m) },
            }
        }
        let part = stop.part();
        if is_empty(&part) {
            (eyes, due) = (None, None);
        } else {
            let eyes = eyes.get_or_insert_with(|| Eyes::new(see));
            let now = Instant::now();
            if std::mem::take(&mut asked) || NEWS.take() {
                pace = Pace(EVERY);
                let soon = last.map_or(now, |l| (l + EVERY).max(now + SETTLE));
                due = Some(due.map_or(soon, |d| d.min(soon)));
            }
            if due.is_none_or(|d| d <= now) {
                last = Some(now);
                let (small, covered) = eyes.look(part, &mut proven);
                let told = tell(part, small);
                if told == Told::Over {
                    return;
                }
                let next = pace.next(told == Told::New);
                due = Some(Instant::now() + if covered { next } else { RARELY });
            }
        }
        let ms = due.map_or(u32::MAX, |d| d.saturating_duration_since(Instant::now()).as_millis() as u32 + 1);
        unsafe { MsgWaitForMultipleObjects(None, false, ms, QS_ALLINPUT) };
    }
}

/// What it needs while something is asked for. (The magnifier goes before its host.)
struct Eyes {
    windows: Option<(Magnifier, Hooks)>,
    wallpaper: Wallpaper,
    _host: Option<Host>,
}

impl Eyes {
    fn new(see: See) -> Eyes {
        let host = Host::new();
        let magnifier = host.as_ref().filter(|_| see == See::Windows).and_then(Magnifier::new);
        Eyes { windows: magnifier.map(|m| (m, Hooks::new())), wallpaper: Wallpaper::default(), _host: host }
    }

    /// What is there, sharp, and whether there is another window. `proven`: the magnifier has
    /// shown that it can leave ours out.
    fn look(&mut self, part: Area, proven: &mut bool) -> (Option<Pixmap>, bool) {
        let Some((m, _)) = &mut self.windows else { return (self.wallpaper.picture(part), false) };
        let (ours, covered) = around(part);
        let mut look = || {
            let without = m.picture(part, &ours)?;
            if !*proven && !ours.is_empty() {
                let (with, again) = (m.picture(part, &[])?, m.picture(part, &ours)?);
                *proven = left_out(&without, &with, &again);
            }
            proven.then_some(without)
        };
        let seen = look();
        // (without a proof yet: our window may not be there at all, so go on trying)
        (seen.or_else(|| self.wallpaper.picture(part)), covered || !*proven)
    }
}

/// Our own windows that are on top of everything, and whether someone else's is at `part`.
fn around(part: Area) -> (Vec<HWND>, bool) {
    unsafe extern "system" fn one(h: HWND, all: LPARAM) -> BOOL {
        // SAFETY: `all` is the list below, which outlives the call.
        unsafe { &mut *(all.0 as *mut Vec<HWND>) }.push(h);
        true.into()
    }
    let mut all: Vec<HWND> = Vec::new();
    let _ = unsafe { EnumWindows(Some(one), LPARAM(&mut all as *mut _ as isize)) };
    all.retain(|h| unsafe { IsWindowVisible(*h) }.as_bool());
    let style = |h: HWND| unsafe { GetWindowLongPtrW(h, GWL_EXSTYLE) } as u32;
    let own = |h: &HWND| {
        let mut pid = 0;
        unsafe { GetWindowThreadProcessId(*h, Some(&mut pid)) };
        pid == std::process::id()
    };
    let (ours, others): (Vec<HWND>, Vec<HWND>) = all.into_iter().partition(own);
    let covered = others.into_iter().any(|h| style(h) & WS_EX_TRANSPARENT.0 == 0 && place(h).is_some_and(|a| a.meets(&part)));
    (ours.into_iter().filter(|h| style(*h) & WS_EX_TOPMOST.0 != 0).collect(), covered)
}

/// Where one can see a window; None: nowhere, or it is the desktop itself.
fn place(h: HWND) -> Option<Area> {
    unsafe {
        let (mut hidden, mut r, mut name) = (0u32, RECT::default(), [0u16; 32]);
        let n = GetClassNameW(h, &mut name) as usize;
        if IsIconic(h).as_bool() || ["Progman", "WorkerW"].contains(&String::from_utf16_lossy(&name[..n]).as_str()) {
            return None;
        }
        // (on another desktop, or a program from the Store that sleeps)
        let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut hidden as *mut _ as *mut c_void, 4);
        DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, &mut r as *mut _ as *mut c_void, size_of::<RECT>() as u32).ok()?;
        (hidden == 0).then_some(area(r))
    }
}

fn area(r: RECT) -> Area {
    Area { x: r.left, y: r.top, w: r.right - r.left, h: r.bottom - r.top }
}

/// Whether ours is only in the picture `with` it, and not in those before and after.
fn left_out(before: &Pixmap, with: &Pixmap, after: &Pixmap) -> bool {
    let other = |a: &Pixmap, b: &Pixmap| {
        a.data().chunks_exact(4).zip(b.data().chunks_exact(4)).filter(|(a, b)| a.iter().zip(*b).any(|(a, b)| a.abs_diff(*b) > 24)).count()
    };
    let black = before.data().chunks_exact(4).all(|c| c[..3].iter().all(|v| *v < 4));
    let (ours, moving) = (other(before, with), other(before, after));
    // (something may be moving there meanwhile; and all black is what is not to be seen)
    !black && ours > before.pixels().len() / 50 && ours > 8 * moving
}

type Scaled = unsafe extern "system" fn(HWND, *mut c_void, MAGIMAGEHEADER, *mut c_void, MAGIMAGEHEADER, RECT, RECT, HRGN) -> BOOL;

/// Taken from the library while the app runs: one of them is old, and the app is to start
/// even when it is gone some day.
struct Calls {
    library: HMODULE,
    end: unsafe extern "system" fn() -> BOOL,
    source: unsafe extern "system" fn(HWND, RECT) -> BOOL,
    filter: unsafe extern "system" fn(HWND, u32, i32, *mut HWND) -> BOOL,
}

/// A window that never shows, but hears what all windows are told.
struct Host(HWND);

impl Host {
    fn new() -> Option<Host> {
        let class = w!("creative-island-glass");
        let style = WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
        unsafe {
            RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(hosts), lpszClassName: class, ..Default::default() }); // (once is enough)
            CreateWindowExW(style, class, w!(""), WS_POPUP, 0, 0, 0, 0, None, None, None, None).ok().map(Host)
        }
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        let _ = unsafe { DestroyWindow(self.0) };
    }
}

unsafe extern "system" fn hosts(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if m == WM_SETTINGCHANGE || m == WM_DISPLAYCHANGE {
        NEWS.set(true);
    }
    unsafe { DefWindowProcW(h, m, w, l) }
}

/// Windows' magnifying glass, on that window.
struct Magnifier {
    calls: Calls,
    host: HWND,
    glass: HWND,
    size: (i32, i32),
}

/// It is called before `MagSetWindowSource` comes back, on the same thread.
unsafe extern "system" fn scaled(_: HWND, data: *mut c_void, h: MAGIMAGEHEADER, _: *mut c_void, _: MAGIMAGEHEADER, _: RECT, _: RECT, _: HRGN) -> BOOL {
    let small = (!data.is_null() && h.cbSize <= 1 << 28).then(|| {
        // SAFETY: the magnifier says that so many bytes are there, until this returns.
        let data = unsafe { std::slice::from_raw_parts(data as *const u8, h.cbSize) };
        shrink(data.get(h.offset as usize..)?, (h.width, h.height), h.stride as usize, true)
    });
    let _ = SEEN.try_with(|s| s.replace(small.flatten()));
    true.into()
}

impl Magnifier {
    fn new(host: &Host) -> Option<Magnifier> {
        unsafe {
            let library = LoadLibraryExW(w!("magnification.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
            let m = Magnifier::with(library, host.0);
            if m.is_none() {
                let _ = FreeLibrary(library);
            }
            m
        }
    }

    /// # Safety
    /// `library` is magnification.dll.
    unsafe fn with(library: HMODULE, host: HWND) -> Option<Magnifier> {
        // SAFETY: the types are those of the library's documentation.
        unsafe {
            let find = |name: PCSTR| GetProcAddress(library, name);
            let start: unsafe extern "system" fn() -> BOOL = std::mem::transmute(find(s!("MagInitialize"))?);
            let callback: unsafe extern "system" fn(HWND, Option<Scaled>) -> BOOL = std::mem::transmute(find(s!("MagSetImageScalingCallback"))?);
            let calls = Calls {
                library,
                end: std::mem::transmute(find(s!("MagUninitialize"))?),
                source: std::mem::transmute(find(s!("MagSetWindowSource"))?),
                filter: std::mem::transmute(find(s!("MagSetWindowFilterList"))?),
            };
            if !start().as_bool() {
                return None;
            }
            let glass = CreateWindowExW(Default::default(), w!("Magnifier"), w!(""), WS_CHILD | WS_VISIBLE, 0, 0, 0, 0, Some(host), None, None, None).ok();
            if let Some(glass) = glass {
                if callback(glass, Some(scaled)).as_bool() {
                    return Some(Magnifier { calls, host, glass, size: (0, 0) });
                }
                let _ = DestroyWindow(glass);
            }
            let _ = (calls.end)();
            None
        }
    }

    /// `SMALLER` times smaller. `without`: these windows, in front of it or not.
    fn picture(&mut self, part: Area, without: &[HWND]) -> Option<Pixmap> {
        // (never an empty list: our host is nowhere to be seen anyway)
        let mut list: Vec<HWND> = without.iter().copied().chain([self.host]).collect();
        let from = RECT { left: part.x, top: part.y, right: part.x + part.w, bottom: part.y + part.h };
        SEEN.take();
        unsafe {
            if self.size != (part.w, part.h) {
                SetWindowPos(self.glass, None, 0, 0, part.w, part.h, SWP_NOZORDER | SWP_NOACTIVATE).ok()?;
                self.size = (part.w, part.h);
            }
            const EXCLUDE: u32 = 0;
            if !(self.calls.filter)(self.glass, EXCLUDE, list.len() as i32, list.as_mut_ptr()).as_bool() {
                return None;
            }
            (self.calls.source)(self.glass, from).as_bool().then_some(())?;
        }
        // (at the edge of the desktop it gives less than it was asked for)
        SEEN.take().filter(|p| (p.width(), p.height()) == small(part))
    }
}

impl Drop for Magnifier {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.glass);
            let _ = (self.calls.end)();
            let _ = FreeLibrary(self.calls.library);
        }
    }
}

fn small(part: Area) -> (u32, u32) {
    (part.w.max(0).cast_unsigned().div_ceil(SMALLER), part.h.max(0).cast_unsigned().div_ceil(SMALLER))
}

/// What Windows knows of the wallpaper on one screen.
#[derive(Clone, Debug, PartialEq)]
struct Paper {
    /// None: only a colour.
    file: Option<(PathBuf, Option<SystemTime>)>,
    /// `DWPOS_...`
    how: i32,
    colour: [u8; 3],
    screen: Area,
    /// All screens together.
    all: Area,
}

/// The one that is there, and its whole screen, `SMALLER` times smaller.
#[derive(Default)]
struct Wallpaper(Option<(Paper, Pixmap)>);

impl Wallpaper {
    fn picture(&mut self, part: Area) -> Option<Pixmap> {
        let middle = Area { x: part.x + part.w / 2, y: part.y + part.h / 2, w: 1, h: 1 };
        // (to ask takes a millisecond or two; to paint it, much longer)
        let new = Paper::at(middle).ok().flatten();
        if self.0.as_ref().map(|(p, _)| p) != new.as_ref() {
            self.0 = new.and_then(|p| Some((p.paint()?, p))).map(|(pm, p)| (p, pm));
        }
        let (paper, all) = self.0.as_ref()?;
        cut(all, ((part.x - paper.screen.x) / SMALLER as i32, (part.y - paper.screen.y) / SMALLER as i32), small(part))
    }
}

impl Paper {
    fn at(middle: Area) -> windows::core::Result<Option<Paper>> {
        let text = |p: PWSTR| unsafe {
            let s = p.to_string().unwrap_or_default();
            CoTaskMemFree(Some(p.0 as *const c_void));
            s
        };
        unsafe {
            let desktop: IDesktopWallpaper = CoCreateInstance(&DesktopWallpaper, None, CLSCTX_ALL)?;
            for i in 0..desktop.GetMonitorDevicePathCount()? {
                let id = desktop.GetMonitorDevicePathAt(i)?;
                // (one that is not connected now has no place)
                let screen = desktop.GetMonitorRECT(PCWSTR(id.0)).map(area).unwrap_or_default();
                if !screen.meets(&middle) {
                    CoTaskMemFree(Some(id.0 as *const c_void));
                    continue;
                }
                let file = desktop.GetWallpaper(PCWSTR(id.0)).map(text).unwrap_or_default();
                CoTaskMemFree(Some(id.0 as *const c_void));
                let [r, g, b, _] = desktop.GetBackgroundColor()?.0.to_le_bytes();
                let of = |i| GetSystemMetrics(i);
                return Ok(Some(Paper {
                    file: (!file.is_empty()).then(|| {
                        let changed = std::fs::metadata(&file).and_then(|m| m.modified()).ok();
                        (PathBuf::from(file), changed)
                    }),
                    how: desktop.GetPosition()?.0,
                    colour: [r, g, b],
                    screen,
                    all: Area { x: of(SM_XVIRTUALSCREEN), y: of(SM_YVIRTUALSCREEN), w: of(SM_CXVIRTUALSCREEN), h: of(SM_CYVIRTUALSCREEN) },
                }));
            }
        }
        Ok(None)
    }

    /// Its whole screen, `SMALLER` times smaller.
    fn paint(&self) -> Option<Pixmap> {
        let (w, h) = small(self.screen);
        let mut to = Pixmap::new(w, h)?;
        let [r, g, b] = self.colour;
        to.fill(tiny_skia::Color::from_rgba8(r, g, b, 255));
        if let Some(img) = self.file.as_ref().and_then(|(f, _)| read(f).or_else(|| read(&copy()?))) {
            self.lay(&img, &mut to);
        }
        Some(to)
    }

    /// Where the picture goes, from the screen's corner; None: side by side, as often as it fits.
    fn place(&self, (w, h): (u32, u32)) -> Option<Area> {
        let (w, h) = (w as f64, h as f64);
        let within = |a: Area, k: f64| {
            let (tw, th) = ((w * k).round() as i32, (h * k).round() as i32);
            Area { x: a.x - self.screen.x + (a.w - tw) / 2, y: a.y - self.screen.y + (a.h - th) / 2, w: tw, h: th }
        };
        let each = |a: Area| (a.w as f64 / w, a.h as f64 / h);
        let (kx, ky) = each(self.screen);
        Some(match self.how {
            i if i == DWPOS_TILE.0 => return None,
            i if i == DWPOS_CENTER.0 => within(self.screen, 1.0),
            i if i == DWPOS_STRETCH.0 => Area { x: 0, y: 0, ..self.screen },
            i if i == DWPOS_FIT.0 => within(self.screen, kx.min(ky)),
            i if i == DWPOS_SPAN.0 => {
                let (kx, ky) = each(self.all);
                within(self.all, kx.max(ky))
            }
            _ => within(self.screen, kx.max(ky)),
        })
    }

    fn lay(&self, img: &RgbImage, to: &mut Pixmap) {
        let (w, h) = img.dimensions();
        if w == 0 || h == 0 {
            return;
        }
        let (line, step) = (to.width() as usize * 4, SMALLER as i32);
        let Some(at) = self.place((w, h)) else {
            for (y, row) in to.data_mut().chunks_exact_mut(line).enumerate() {
                for (x, c) in row.chunks_exact_mut(4).enumerate() {
                    c[..3].copy_from_slice(&img.get_pixel((x as u32 * SMALLER + 2) % w, (y as u32 * SMALLER + 2) % h).0);
                }
            }
            return;
        };
        // only what is on the screen, in small pixels, and where that is in the picture
        let from = |a: i32, len: i32, most: u32| (a.max(0) / step, ((a + len) / step).clamp(0, most as i32));
        let ((x0, x1), (y0, y1)) = (from(at.x, at.w, to.width()), from(at.y, at.h, to.height()));
        if x1 <= x0 || y1 <= y0 {
            return;
        }
        let back = |v: i32, a: i32, len: i32, most: u32| (((v * step - a).max(0) as f64 / len as f64 * most as f64) as u32).min(most);
        let (sx, sy) = (back(x0, at.x, at.w, w).min(w - 1), back(y0, at.y, at.h, h).min(h - 1));
        let (sw, sh) = ((back(x1, at.x, at.w, w) - sx).max(1), (back(y1, at.y, at.h, h) - sy).max(1));
        let cut = image::imageops::crop_imm(img, sx, sy, sw, sh);
        let part = image::imageops::thumbnail(&*cut, (x1 - x0) as u32, (y1 - y0) as u32);
        for (row, new) in to.data_mut().chunks_exact_mut(line).skip(y0 as usize).zip(part.rows()) {
            for (c, p) in row[x0 as usize * 4..].chunks_exact_mut(4).zip(new) {
                c[..3].copy_from_slice(&p.0);
            }
        }
    }
}

fn read(file: &Path) -> Option<RgbImage> {
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(256 << 20);
    let mut r = image::ImageReader::open(file).ok()?.with_guessed_format().ok()?;
    r.limits(limits);
    Some(r.decode().ok()?.into_rgb8())
}

/// Windows' own copy, for a picture of a kind that we can't read, or one that is gone.
fn copy() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("APPDATA")?).join(r"Microsoft\Windows\Themes\TranscodedWallpaper"))
}

/// A part of a picture; beyond its edges they go on.
fn cut(all: &Pixmap, (x, y): (i32, i32), (w, h): (u32, u32)) -> Option<Pixmap> {
    let mut to = Pixmap::new(w, h)?;
    let spot = |v: i32, i: usize, most: u32| v.saturating_add(i as i32).clamp(0, most as i32 - 1) as usize;
    for (i, row) in to.data_mut().chunks_exact_mut(w as usize * 4).enumerate() {
        let from = &all.data()[spot(y, i, all.height()) * all.width() as usize * 4..];
        for (j, c) in row.chunks_exact_mut(4).enumerate() {
            c.copy_from_slice(&from[spot(x, j, all.width()) * 4..][..4]);
        }
    }
    Some(to)
}

pub fn saving_power() -> bool {
    let mut p = SYSTEM_POWER_STATUS::default();
    let saver = unsafe { GetSystemPowerStatus(&mut p) }.is_ok() && p.SystemStatusFlag == 1;
    let (mut on, mut n) = (1u32, 4u32);
    let place = w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
    let known = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, place, w!("EnableTransparency"), RRF_RT_REG_DWORD, None, Some(&mut on as *mut _ as *mut c_void), Some(&mut n))
    };
    saver || (known.is_ok() && on == 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Foundation::{COLORREF, FILETIME, POINT, SIZE};
    use windows::Win32::Graphics::Gdi::*;
    use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
    use windows::Win32::UI::WindowsAndMessaging::{
        IsWindow, SetWindowDisplayAffinity, ShowWindow, UpdateLayeredWindow, SM_CXSCREEN, SM_CYSCREEN, SW_SHOWNOACTIVATE, ULW_ALPHA, WDA_EXCLUDEFROMCAPTURE,
    };

    fn plain(w: u32, h: u32, c: [u8; 3]) -> Pixmap {
        let mut p = Pixmap::new(w, h).unwrap();
        p.fill(tiny_skia::Color::from_rgba8(c[0], c[1], c[2], 255));
        p
    }

    fn at(p: &Pixmap, x: u32, y: u32) -> [u8; 3] {
        let c = p.pixel(x, y).unwrap();
        [c.red(), c.green(), c.blue()]
    }

    #[test]
    fn a_proof_that_ours_is_left_out() {
        let (behind, mut with) = (plain(100, 10, [9, 200, 9]), plain(100, 10, [9, 200, 9]));
        assert!(!left_out(&behind, &with, &behind), "ours is not there, or never");
        with.data_mut()[..2000].fill(255);
        assert!(left_out(&behind, &with, &behind));
        assert!(!left_out(&behind, &with, &with), "a film behind it");
        assert!(!left_out(&with, &with, &with), "it is always in the picture");
        assert!(!left_out(&plain(100, 10, [0; 3]), &with, &plain(100, 10, [0; 3])), "black instead of ours");
    }

    /// Red on the left, blue on the right.
    fn two(w: u32, h: u32) -> RgbImage {
        RgbImage::from_fn(w, h, |x, _| image::Rgb(if x < w / 2 { [250, 0, 0] } else { [0, 0, 250] }))
    }

    #[test]
    fn each_way_to_lay_a_wallpaper() {
        let screen = Area { x: 800, y: 0, w: 800, h: 400 };
        let mut p = Paper { file: None, how: 0, colour: [7, 8, 9], screen, all: Area { x: 0, y: 0, w: 1600, h: 400 } };
        let mut lay = |how: i32, (w, h)| {
            p.how = how;
            let mut to = p.paint().unwrap();
            p.lay(&two(w, h), &mut to);
            assert_eq!((to.width(), to.height()), (200, 100));
            [at(&to, 1, 50), at(&to, 60, 50), at(&to, 140, 50), at(&to, 198, 50), at(&to, 60, 1)]
        };
        let (none, red, blue) = ([7, 8, 9], [250, 0, 0], [0, 0, 250]);
        assert_eq!(lay(DWPOS_CENTER.0, (400, 200)), [none, red, blue, none, none]);
        assert_eq!(lay(DWPOS_STRETCH.0, (10, 90)), [red, red, blue, blue, red]);
        assert_eq!(lay(DWPOS_FIT.0, (300, 300)), [none, red, blue, none, red]);
        assert_eq!(lay(4, (300, 300)), [red, red, blue, blue, red], "it fills the screen");
        assert_eq!(lay(4, (20_000, 20))[1..3], [red, blue], "however long it is");
        assert_eq!(lay(DWPOS_SPAN.0, (1600, 400)), [blue; 5], "its right half is on this screen");
        assert_eq!(lay(DWPOS_TILE.0, (400, 100)), [red, blue, red, blue, blue]);
    }

    #[test]
    fn a_part_of_the_wallpaper() {
        let mut p = plain(4, 2, [1, 1, 1]);
        p.data_mut()[12..16].copy_from_slice(&[9, 9, 9, 255]);
        let c = cut(&p, (2, -1), (3, 2)).unwrap();
        assert_eq!([0, 1, 2].map(|x| at(&c, x, 1)[0]), [1, 9, 9]);
        assert_eq!(small(Area { x: 0, y: 0, w: 1101, h: 110 }), (276, 28));
    }

    /// Prints only times and sizes.
    #[test]
    #[ignore]
    fn real_wallpaper() {
        crate::control::prepare_thread();
        let part = Area { x: 100, y: 100, w: 1100, h: 110 };
        let mut wall = Wallpaper::default();
        for what in ["first", "again"] {
            let t = Instant::now();
            let got = wall.picture(part).map(|p| (p.width(), p.height()));
            println!("{what}: {got:?} after {:?}", t.elapsed());
        }
        let t = Instant::now();
        let p = Paper::at(part).unwrap().unwrap();
        println!("only asked: {:?}; a file: {}, screen {:?}, laid {}", t.elapsed(), p.file.is_some(), p.screen, p.how);
        println!("a file we can read: {:?}", p.file.map(|(f, _)| read(&f).is_some()));
        let t = Instant::now();
        println!("saving power: {}, {:?}", saving_power(), t.elapsed());
    }

    fn cpu() -> f64 {
        let (mut a, mut b, mut k, mut u) = Default::default();
        unsafe { GetProcessTimes(GetCurrentProcess(), &mut a, &mut b, &mut k, &mut u) }.unwrap();
        let ms = |t: FILETIME| ((t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64) as f64 / 10_000.0;
        ms(k) + ms(u)
    }

    fn pump() {
        let mut m = MSG::default();
        while unsafe { PeekMessageW(&mut m, None, 0, 0, PM_REMOVE) }.as_bool() {
            unsafe { DispatchMessageW(&m) };
        }
    }

    /// A green window of our own with a pink one over it, like the Dock: what does each way see,
    /// and does the watch send green? Not on a locked screen: there nobody sees them.
    #[test]
    #[ignore]
    fn real_ways() {
        const PINK: [u8; 3] = [255, 0, 255];
        const GREEN: [u8; 3] = [0, 200, 0];
        crate::control::prepare_thread();
        unsafe {
            let (w, h) = (900, 110);
            let part = Area { x: (GetSystemMetrics(SM_CXSCREEN) - w) / 2, y: GetSystemMetrics(SM_CYSCREEN) - h - 260, w, h };
            unsafe extern "system" fn plain_window(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
                unsafe { DefWindowProcW(h, m, w, l) }
            }
            let class = w!("creative-island-test-glass");
            let brush = CreateSolidBrush(COLORREF(0x00_C8_00));
            RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(plain_window), lpszClassName: class, hbrBackground: brush, ..Default::default() });
            let style = WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
            let new = |style, by: i32| {
                CreateWindowExW(style, class, w!(""), WS_POPUP, part.x - by, part.y - by, w + 2 * by, h + 2 * by, None, None, None, None).unwrap()
            };
            let (back, front) = (new(style, 20), new(style | WS_EX_LAYERED | WS_EX_TRANSPARENT, 0));
            let _ = ShowWindow(back, SW_SHOWNOACTIVATE);
            let (screen, dc) = (GetDC(None), CreateCompatibleDC(None));
            let head = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() };
            let mut bits = std::ptr::null_mut();
            let bitmap = CreateDIBSection(Some(dc), &BITMAPINFO { bmiHeader: head, ..Default::default() }, DIB_RGB_COLORS, &mut bits, None, 0).unwrap();
            let old = SelectObject(dc, bitmap.into());
            let bits = std::slice::from_raw_parts_mut(bits as *mut u8, (w * h * 4) as usize);
            bits.chunks_exact_mut(4).for_each(|c| c.copy_from_slice(&[255, 0, 255, 255]));
            let (to, size, from) = (POINT { x: part.x, y: part.y }, SIZE { cx: w, cy: h }, POINT::default());
            let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8, ..Default::default() };
            UpdateLayeredWindow(front, None, Some(&to), Some(&size), Some(dc), Some(&from), COLORREF(0), Some(&blend), ULW_ALPHA).unwrap();
            let _ = ShowWindow(front, SW_SHOWNOACTIVATE);
            for _ in 0..10 {
                pump();
                std::thread::sleep(Duration::from_millis(30));
            }
            let what = |p: &Pixmap| {
                let share = |c: [u8; 3]| p.data().chunks_exact(4).filter(|p| p[..3] == c).count() * 100 / p.pixels().len();
                format!("behind {} %, ours {} %", share(GREEN), share(PINK))
            };
            let blit = |bits: &mut [u8], how| {
                let _ = BitBlt(dc, 0, 0, w, h, Some(screen), part.x, part.y, how);
                let _ = GdiFlush();
                shrink(bits, (w as u32, h as u32), w as usize * 4, true).unwrap()
            };
            println!("BitBlt: {}", what(&blit(bits, SRCCOPY)));
            println!("BitBlt with CAPTUREBLT: {}", what(&blit(bits, SRCCOPY | CAPTUREBLT)));
            let hidden = Host::new().unwrap();
            let mut m = Magnifier::new(&hidden).unwrap();
            println!("magnifier: {}", what(&m.picture(part, &[]).unwrap()));
            println!("magnifier without ours: {}", what(&m.picture(part, &[front]).unwrap()));
            let (c, t) = (cpu(), Instant::now());
            (0..40).for_each(|_| _ = m.picture(part, &[front]));
            println!("  {:?} each, {:.2} ms of the processor", t.elapsed() / 40, (cpu() - c) / 40.0);
            println!("  others' pictures meanwhile: {}", what(&blit(bits, SRCCOPY)));
            drop(m);

            // the whole thread, for some seconds (our windows are those of this test)
            for see in [See::Wallpaper, See::Windows] {
                let stop = Stop::default();
                stop.ask(part);
                let (tx, rx) = std::sync::mpsc::channel();
                let handle = stop.clone();
                let c = cpu();
                let thread = std::thread::spawn(move || {
                    crate::control::prepare_thread();
                    let (mut news, mut looks) = (super::super::News::default(), 0);
                    watch(&handle, see, &mut |part, small| {
                        looks += 1;
                        news.tell(part, small, &mut |b| tx.send(b.map(|b| b.picture)).is_ok())
                    });
                    looks
                });
                let (t, mut first) = (Instant::now(), 0.0);
                while t.elapsed() < Duration::from_secs(8) {
                    if t.elapsed() < Duration::from_secs(3) {
                        first = cpu();
                    }
                    pump();
                    std::thread::sleep(Duration::from_millis(20));
                }
                let later = cpu() - first;
                stop.now();
                let looks = thread.join().unwrap();
                let all: Vec<_> = rx.iter().map(|p| p.map(|p| what(&p))).collect();
                println!("{see:?}: {looks} looks in 8 s, processor: {:.0} ms in the first 3 s, {later:.0} ms after, sent {all:?}", first - c);
            }

            let _ = SetWindowDisplayAffinity(front, WDA_EXCLUDEFROMCAPTURE);
            std::thread::sleep(Duration::from_millis(60));
            println!("kept out of all pictures, BitBlt: {}", what(&blit(bits, SRCCOPY)));
            for h in [front, back] {
                let _ = DestroyWindow(h);
                assert!(!IsWindow(Some(h)).as_bool());
            }
            SelectObject(dc, old);
            let _ = DeleteObject(bitmap.into());
            let _ = DeleteDC(dc);
            ReleaseDC(None, screen);
        }
    }
}
