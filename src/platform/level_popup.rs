//! Windows' own volume and brightness popup. The pill shows the same level, so the popup is
//! put away each time the pill does. Windows has no setting for this.
//!
//! On Windows 11 it is one window of the Explorer, which is shown and hidden again and again
//! (seen on build 26300). It also tells of other things, such as airplane mode, so it is only
//! hidden around a change of level that the pill shows. Hiding changes nothing for good: the
//! Explorer shows it again the next time.
//!
//! A thread is told by Windows when the Explorer shows a window; nothing is polled for it.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowExW, GetClassNameW, GetMessageW, GetShellWindow, GetWindowLongPtrW, GetWindowThreadProcessId,
    IsWindowVisible, SetTimer, ShowWindowAsync, EVENT_OBJECT_SHOW, GWL_EXSTYLE, MSG, OBJID_WINDOW, SW_HIDE,
    WINEVENT_OUTOFCONTEXT, WS_EX_NOACTIVATE,
};

const CLASS: &str = "XamlExplorerHostIslandWindow";
/// The popup comes a little before or after we hear of the new level.
const AROUND: Duration = Duration::from_millis(700);
/// How often to look whether the Explorer was started again.
const CHECK_MS: u32 = 10_000;

/// Hide the popup until then (milliseconds since `clock` began).
static UNTIL: AtomicU64 = AtomicU64::new(0);

fn clock() -> u64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_millis() as u64
}

/// The task switcher has the same class, but not this style.
fn looks_like_it(class: &str, ex_style: u32) -> bool {
    class == CLASS && ex_style & WS_EX_NOACTIVATE.0 != 0
}

fn is_popup(h: HWND) -> bool {
    let mut name = [0u16; 64];
    let n = unsafe { GetClassNameW(h, &mut name) }.max(0) as usize;
    let style = unsafe { GetWindowLongPtrW(h, GWL_EXSTYLE) } as u32;
    looks_like_it(&String::from_utf16_lossy(&name[..n]), style)
}

fn hide(h: HWND) {
    unsafe {
        let _ = ShowWindowAsync(h, SW_HIDE);
    }
}

/// The pill shows a new level: put the popup away, also if it only comes in a moment.
pub fn hide_level_popup() {
    UNTIL.store(clock() + AROUND.as_millis() as u64, Ordering::Relaxed);
    let mut last = None;
    // a handful of windows have this class; the limit is for windows coming and going meanwhile
    for _ in 0..64 {
        let Ok(h) = (unsafe { FindWindowExW(None, last, w!("XamlExplorerHostIslandWindow"), PCWSTR::null()) }) else { return };
        if h.is_invalid() {
            return;
        }
        if is_popup(h) && unsafe { IsWindowVisible(h) }.as_bool() {
            hide(h);
        }
        last = Some(h);
    }
}

unsafe extern "system" fn shown(_: HWINEVENTHOOK, _: u32, h: HWND, object: i32, _: i32, _: u32, _: u32) {
    if object != OBJID_WINDOW.0 || !is_popup(h) {
        return;
    }
    if clock() < UNTIL.load(Ordering::Relaxed) {
        hide(h); // one key press after another
    }
    crate::volume::look_now(); // or else the first press would show it for up to 250 ms
}

/// Watch for the popup on a thread of its own.
pub fn watch_level_popup() {
    let _ = std::thread::Builder::new().name("level popup".into()).spawn(|| unsafe {
        let mut hook: Option<HWINEVENTHOOK> = None;
        let mut explorer = 0;
        SetTimer(None, 0, CHECK_MS, None);
        let mut msg = MSG::default();
        loop {
            let mut pid = 0;
            GetWindowThreadProcessId(GetShellWindow(), Some(&mut pid));
            if pid != 0 && pid != explorer {
                if let Some(old) = hook.take() {
                    let _ = UnhookWinEvent(old);
                }
                hook = Some(SetWinEventHook(
                    EVENT_OBJECT_SHOW, EVENT_OBJECT_SHOW, None, Some(shown), pid, 0, WINEVENT_OUTOFCONTEXT,
                ));
                explorer = pid;
            }
            // the hook's calls arrive in here; it returns for the timer
            if GetMessageW(&mut msg, None, 0, 0).0 <= 0 {
                return;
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
        assert!(!looks_like_it(CLASS, 0x0020_0088)); // the task switcher
        assert!(!looks_like_it("XamlExplorerHostIslandWindow_WASDK", 0x0820_0088));
        assert!(!looks_like_it("Shell_TrayWnd", 0x0820_0088));
    }
}
