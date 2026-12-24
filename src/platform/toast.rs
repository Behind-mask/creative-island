//! Windows' own popup for notifications. The pill shows the same, so it is kept out of sight;
//! no setting of Windows is changed, and all of them stay in its notification centre.
//!
//! It is one window of the ShellExperienceHost, used again and again (seen on build 26300): off
//! the screen it is 0 high in the corner. Made fully see-through, and to let clicks through, it
//! stays so from one time to the next. Its title is in the language of the system, so it is told
//! from its neighbours by its place and width.
//!
//! What stays longer than a notification does is a call, an alarm or a reminder, and has buttons
//! that the pill does not have. That one is let through.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use windows::core::{w, PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, COLORREF, HWND, RECT};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST};
use windows::Win32::System::Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowExW, GetWindowLongPtrW, GetWindowRect, GetWindowThreadProcessId, SetLayeredWindowAttributes, SetWindowLongPtrW, SystemParametersInfoW,
    GWL_EXSTYLE, LWA_ALPHA, SPI_GETMESSAGEDURATION, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, WS_EX_LAYERED, WS_EX_TRANSPARENT,
};

/// Its width in points at 100 %.
const WIDTH: f32 = 396.0;
/// So much longer than usual, and it is no ordinary one.
const LONGER: Duration = Duration::from_secs(4);
/// So long after its news a popup is taken for the one that came.
const PASS: Duration = Duration::from_secs(3);
const VEIL: u32 = WS_EX_LAYERED.0 | WS_EX_TRANSPARENT.0;

/// The pill shows notifications, so that Windows' popup is not needed.
static USED: AtomicBool = AtomicBool::new(false);
/// It can do so just now: not while a page is kept open, or over a full-screen program.
static SHOWS: AtomicBool = AtomicBool::new(true);

pub fn pill_shows(on: bool) {
    SHOWS.store(on, Ordering::SeqCst);
}

/// Whether a window of this place is the popup, on a screen of that place.
fn looks_like_it(r: RECT, screen: RECT, scale: f32) -> bool {
    let (wide, high) = ((r.right - r.left) as f32 / scale, r.bottom - r.top);
    let beside = (r.right - screen.right).abs() <= 2 || (r.left - screen.left).abs() <= 2;
    // (the notification centre is narrower, and as high as the screen)
    (wide - WIDTH).abs() <= 3.0 && beside && high < (screen.bottom - screen.top) * 9 / 10
}

fn place(h: HWND) -> Option<RECT> {
    let mut r = RECT::default();
    unsafe { GetWindowRect(h, &mut r) }.ok().map(|_| r)
}

fn is_popup(h: HWND) -> bool {
    unsafe {
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let known = GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut info).as_bool();
        known && place(h).is_some_and(|r| looks_like_it(r, info.rcMonitor, GetDpiForWindow(h).max(96) as f32 / 96.0)) && of_the_shell(h)
    }
}

fn of_the_shell(h: HWND) -> bool {
    unsafe {
        let mut pid = 0;
        GetWindowThreadProcessId(h, Some(&mut pid));
        let Ok(p) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return false };
        let mut path = [0u16; 512];
        let mut n = path.len() as u32;
        let ok = QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(path.as_mut_ptr()), &mut n).is_ok();
        let _ = CloseHandle(p);
        ok && String::from_utf16_lossy(&path[..n as usize]).to_lowercase().ends_with(r"\shellexperiencehost.exe")
    }
}

fn windows() -> impl Iterator<Item = HWND> {
    let mut last = None;
    // (the limit is for windows coming and going meanwhile)
    std::iter::from_fn(move || {
        last = unsafe { FindWindowExW(None, last, w!("Windows.UI.Core.CoreWindow"), PCWSTR::null()) }.ok().filter(|h| !h.is_invalid());
        last
    }).take(500)
}

fn style(h: HWND) -> u32 {
    unsafe { GetWindowLongPtrW(h, GWL_EXSTYLE) as u32 }
}

fn veil(h: HWND) {
    unsafe {
        SetWindowLongPtrW(h, GWL_EXSTYLE, (style(h) | VEIL) as isize);
        let _ = SetLayeredWindowAttributes(h, COLORREF(0), 0, LWA_ALPHA);
    }
}

/// Leave no trace.
fn give_back(h: HWND) {
    unsafe {
        let _ = SetLayeredWindowAttributes(h, COLORREF(0), 255, LWA_ALPHA);
        SetWindowLongPtrW(h, GWL_EXSTYLE, (style(h) & !VEIL) as isize);
    }
}

fn on_screen(h: HWND) -> bool {
    let mut hidden = 0u32;
    let _ = unsafe { DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut hidden as *mut _ as *mut _, 4) };
    hidden == 0
}

/// How long Windows shows one (a setting, 5 seconds at first).
fn usual() -> Duration {
    let mut s = 5u32;
    let _ = unsafe { SystemParametersInfoW(SPI_GETMESSAGEDURATION, 0, Some(&mut s as *mut _ as *mut _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)) };
    Duration::from_secs(s.clamp(5, 300) as u64)
}

/// Whether the pill shows notifications. False also when quitting or crashing, and for what a
/// killed app has left.
pub fn replace(on: bool) {
    USED.store(on, Ordering::SeqCst);
    if !on {
        // (nothing else of the shell's has both of these)
        windows().filter(|h| style(*h) & VEIL == VEIL && of_the_shell(*h)).for_each(give_back);
    }
}

/// Keeps the popup out of sight; `look` again and again.
#[derive(Default)]
pub struct Popup {
    /// Since when it has been on the screen like this.
    since: Option<(Instant, WhichAndWhere)>,
    through: bool,
    /// One came that the pill can't show: what appears until then is let through.
    pass: Option<Instant>,
}

type WhichAndWhere = (isize, [i32; 4]);

/// What to do with a popup that has been there, unchanged, for `long`.
fn is_no_ordinary_one(long: Duration, usual: Duration) -> bool {
    long >= usual + LONGER
}

impl Popup {
    /// The pill can't show what has just come.
    pub fn let_through(&mut self) {
        self.pass = Some(Instant::now() + PASS);
    }

    pub fn look(&mut self) {
        if !USED.load(Ordering::SeqCst) {
            return;
        }
        if !SHOWS.load(Ordering::SeqCst) {
            windows().filter(|h| style(*h) & VEIL == VEIL && of_the_shell(*h)).for_each(give_back);
            (self.since, self.through) = (None, false);
            return;
        }
        // (cheap: there are a few dozen windows of this class at most)
        for h in windows() {
            let veiled = style(h) & VEIL == VEIL;
            if !veiled && !is_popup(h) {
                continue;
            }
            let Some(r) = place(h).filter(|_| on_screen(h)) else {
                if !veiled {
                    self.veil_if_used(h);
                }
                if self.since.is_some_and(|(_, (w, _))| w == h.0 as isize) {
                    (self.since, self.through) = (None, false);
                }
                continue;
            };
            if self.pass.is_some_and(|t| Instant::now() < t) && !self.through {
                self.through = true;
                give_back(h);
            }
            let now = (h.0 as isize, [r.left, r.top, r.right, r.bottom]);
            match self.since {
                Some((t, was)) if was == now => {
                    if !self.through && is_no_ordinary_one(t.elapsed(), usual()) {
                        self.through = true;
                        give_back(h);
                    }
                }
                _ => {
                    // (a new one, or one more; one that was let through stays until all are gone)
                    self.since = Some((Instant::now(), now));
                }
            }
            if !self.through && !veiled {
                self.veil_if_used(h);
            }
        }
    }

    /// The app may just be giving it back, on another thread: then look again.
    fn veil_if_used(&self, h: HWND) {
        veil(h);
        if !USED.load(Ordering::SeqCst) {
            give_back(h);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_popup() {
        let screen = RECT { left: 0, top: 0, right: 1920, bottom: 1200 };
        let at = |l, t, w, h| RECT { left: l, top: t, right: l + w, bottom: t + h };
        assert!(looks_like_it(at(1326, 1200, 594, 0), screen, 1.5), "waiting");
        assert!(looks_like_it(at(1326, 972, 594, 228), screen, 1.5));
        assert!(looks_like_it(at(0, 972, 594, 228), screen, 1.5), "written from right to left");
        assert!(!looks_like_it(at(1380, 0, 540, 1200), screen, 1.5), "the notification centre");
        assert!(!looks_like_it(at(656, 987, 477, 141), screen, 1.5), "a list of the task bar");
        assert!(!looks_like_it(at(0, 0, 1, 1), screen, 1.5) && !looks_like_it(at(0, 0, 0, 0), screen, 1.0));
        let second = RECT { left: -1920, top: 0, right: 0, bottom: 1080 };
        assert!(looks_like_it(at(-396, 1080, 396, 0), second, 1.0));
    }

    #[test]
    fn calls_and_alarms_come_through() {
        let five = Duration::from_secs(5);
        assert!(!is_no_ordinary_one(Duration::from_secs(7), five) && is_no_ordinary_one(Duration::from_secs(9), five));
        assert!(!is_no_ordinary_one(Duration::from_secs(20), Duration::from_secs(30)), "someone wants to read longer");
    }

    /// Prints how the popup and its neighbours look now; changes nothing.
    #[test]
    #[ignore]
    fn real_popup() {
        use windows::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
        // (as winit does for the app: else sizes are not in pixels)
        let _ = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
        for h in windows().filter(|h| of_the_shell(*h)) {
            println!("popup {} veiled {} on screen {}", is_popup(h), style(h) & VEIL == VEIL, on_screen(h));
        }
        assert_eq!(windows().filter(|h| is_popup(*h)).count(), 1);
    }
}
