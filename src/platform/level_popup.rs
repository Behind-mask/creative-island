//! Windows' own volume and brightness popup. The pill shows the same level, so the popup is
//! kept out of sight. Windows has no setting for this.
//!
//! On Windows 11 it is one window of the Explorer, which is shown and hidden again and again
//! (seen on build 26300). We are only told after it was shown, so hiding it then lets it flash
//! for a frame or three. It is therefore made fully see-through beforehand, which stays so
//! from one time to the next.
//!
//! The popup also tells of what the pill does not: a volume key at 100 %, say. When it shows
//! and no new level comes in within `WAIT`, it is made visible until it goes away.
//!
//! A thread is told by Windows what the Explorer does with its windows; nothing is polled for
//! it. When the app quits or crashes the popup is as before. If the app is killed, it stays see-through
//! until the app runs again or the Explorer starts anew.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HWND};
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowExW, GetClassNameW, GetMessageW, GetShellWindow, GetWindowLongPtrW, GetWindowThreadProcessId,
    IsWindowVisible, KillTimer, SetLayeredWindowAttributes, SetTimer, SetWindowLongPtrW, ShowWindowAsync,
    EVENT_OBJECT_CREATE, EVENT_OBJECT_HIDE, EVENT_OBJECT_SHOW, GWL_EXSTYLE, LWA_ALPHA, MSG, OBJID_WINDOW, SW_HIDE,
    WINEVENT_OUTOFCONTEXT, WM_TIMER, WS_EX_LAYERED, WS_EX_NOACTIVATE,
};

const CLASS: &str = "XamlExplorerHostIslandWindow";
/// The popup and our news of the level belong together when they are this close.
const AROUND: Duration = Duration::from_millis(700);
/// How long a popup waits for a new level before it is made visible.
const WAIT: Duration = Duration::from_millis(400);
/// How often to look whether the Explorer was started again.
const CHECK_MS: u32 = 10_000;

/// Whether the pill shows levels at all.
static USED: AtomicBool = AtomicBool::new(false);
/// The pill has the news: no popup until then (milliseconds since `clock` began).
static UNTIL: AtomicU64 = AtomicU64::new(0);

fn clock() -> u64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_millis() as u64
}

fn pill_has_it() -> bool {
    clock() < UNTIL.load(Ordering::Relaxed)
}

/// The task switcher has the same class, but not this style.
fn looks_like_it(class: &str, ex_style: u32) -> bool {
    class == CLASS && ex_style & WS_EX_NOACTIVATE.0 != 0
}

fn ex_style(h: HWND) -> u32 {
    unsafe { GetWindowLongPtrW(h, GWL_EXSTYLE) as u32 }
}

fn is_popup(h: HWND) -> bool {
    let mut name = [0u16; 64];
    let n = unsafe { GetClassNameW(h, &mut name) }.max(0) as usize;
    looks_like_it(&String::from_utf16_lossy(&name[..n]), ex_style(h))
}

fn each_popup(mut f: impl FnMut(HWND)) {
    let mut last = None;
    // a handful of windows have this class; the limit is for windows coming and going meanwhile
    for _ in 0..64 {
        let next = unsafe { FindWindowExW(None, last, w!("XamlExplorerHostIslandWindow"), PCWSTR::null()) };
        let Some(h) = next.ok().filter(|h| !h.is_invalid()) else { return };
        if is_popup(h) {
            f(h);
        }
        last = Some(h);
    }
}

/// Make it see-through, or visible again.
fn veil(h: HWND, on: bool) {
    unsafe {
        let style = ex_style(h);
        if on && style & WS_EX_LAYERED.0 == 0 {
            SetWindowLongPtrW(h, GWL_EXSTYLE, (style | WS_EX_LAYERED.0) as isize);
        }
        if on || style & WS_EX_LAYERED.0 != 0 {
            let _ = SetLayeredWindowAttributes(h, COLORREF(0), if on { 0 } else { 255 }, LWA_ALPHA);
        }
    }
}

/// Leave no trace.
fn give_back(h: HWND) {
    veil(h, false);
    unsafe {
        SetWindowLongPtrW(h, GWL_EXSTYLE, (ex_style(h) & !WS_EX_LAYERED.0) as isize);
    }
}

/// On the watching thread: veil it, unless the app is just giving it back. That happens on the
/// window's thread, so look again afterwards. (No lock: changing the Explorer's window can call
/// `event` again from within.)
fn veil_if_used(h: HWND) {
    if USED.load(Ordering::SeqCst) {
        veil(h, true);
        if !USED.load(Ordering::SeqCst) {
            give_back(h);
        }
    }
}

/// See-through it still takes clicks, so it is hidden, too.
fn hide(h: HWND) {
    unsafe {
        let _ = ShowWindowAsync(h, SW_HIDE);
    }
}

/// Whether the pill shows levels, so that Windows' popup is not needed. False when quitting or
/// crashing (from any thread).
pub fn replace_level_popup(on: bool) {
    // (off: always, for what a killed app may have left)
    if USED.swap(on, Ordering::SeqCst) != on || !on {
        each_popup(|h| if on { veil(h, true) } else { give_back(h) });
    }
}

/// The pill shows a new level: put the popup away, also if it only comes in a moment.
pub fn hide_level_popup() {
    UNTIL.store(clock() + AROUND.as_millis() as u64, Ordering::Relaxed);
    each_popup(|h| {
        veil(h, true);
        if unsafe { IsWindowVisible(h) }.as_bool() {
            hide(h);
        }
    });
}

unsafe extern "system" fn event(_: HWINEVENTHOOK, what: u32, h: HWND, object: i32, child: i32, _: u32, _: u32) {
    if object != OBJID_WINDOW.0 || child != 0 || !USED.load(Ordering::Relaxed) || !is_popup(h) {
        return;
    }
    veil_if_used(h); // a new one, or ready for the next time
    if what == EVENT_OBJECT_SHOW {
        if pill_has_it() {
            hide(h); // one key press after another
        } else {
            unsafe { SetTimer(None, 0, WAIT.as_millis() as u32, None) };
        }
        crate::volume::look_now(); // or else the pill would follow up to 250 ms later
    }
}

/// `WAIT` is over: the pill had nothing to show, so the popup may.
fn reveal() {
    if USED.load(Ordering::Relaxed) && !pill_has_it() {
        each_popup(|h| {
            if unsafe { IsWindowVisible(h) }.as_bool() {
                veil(h, false);
            }
        });
    }
}

/// Watch the popup on a thread of its own.
pub fn watch_level_popup() {
    let _ = std::thread::Builder::new().name("level popup".into()).spawn(|| unsafe {
        let mut hook: Option<HWINEVENTHOOK> = None;
        let mut explorer = 0;
        let check = SetTimer(None, 0, CHECK_MS, None);
        let mut msg = MSG::default();
        loop {
            let mut pid = 0;
            GetWindowThreadProcessId(GetShellWindow(), Some(&mut pid));
            if pid != 0 && pid != explorer {
                if let Some(old) = hook.take() {
                    let _ = UnhookWinEvent(old);
                }
                hook = Some(SetWinEventHook(
                    EVENT_OBJECT_CREATE, EVENT_OBJECT_HIDE, None, Some(event), pid, 0, WINEVENT_OUTOFCONTEXT,
                ));
                explorer = pid;
                each_popup(veil_if_used);
            }
            // the hook's calls arrive in here; it returns for the timers
            if GetMessageW(&mut msg, None, 0, 0).0 <= 0 {
                return;
            }
            if msg.message == WM_TIMER && msg.wParam.0 != check {
                let _ = KillTimer(None, msg.wParam.0);
                reveal();
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_popup() {
        assert!(looks_like_it(CLASS, 0x0820_0088)); // the popup
        assert!(looks_like_it(CLASS, 0x0828_0088)); // made see-through
        assert!(!looks_like_it(CLASS, 0x0020_0088)); // the task switcher
        assert!(!looks_like_it("XamlExplorerHostIslandWindow_WASDK", 0x0820_0088));
        assert!(!looks_like_it("Shell_TrayWnd", 0x0820_0088));
    }
}
