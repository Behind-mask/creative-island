//! The popup for Caps Lock and Num Lock that comes with some laptops. Windows has none itself; the
//! pill shows it now, so the maker's is kept out of sight.
//!
//! It is one window for all of the maker's messages (the microphone's key, say), and those are to
//! show as before. So it is only made see-through from the moment one of the two keys goes down,
//! which we hear of first, until its message is over.

use std::sync::atomic::{AtomicU64, Ordering};

use windows::core::{BOOL, PWSTR};
use windows::Win32::Foundation::{CloseHandle, COLORREF, HWND, LPARAM};
use windows::Win32::System::Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetClassNameW, GetLayeredWindowAttributes, GetWindowLongPtrW, GetWindowThreadProcessId, IsWindow, SetLayeredWindowAttributes, SetWindowLongPtrW,
    GWL_EXSTYLE, LAYERED_WINDOW_ATTRIBUTES_FLAGS, LWA_ALPHA, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOPMOST,
};

/// The programs that show one: Lenovo's (seen on a ThinkBook with Windows 11, build 26300).
const MAKERS: [&str; 1] = ["FnHotkeyUtility.exe"];
/// So long its message shows, and a little more (ms).
pub const SHOWS: u32 = 4400;

/// The window, once it was found.
static FOUND: AtomicU64 = AtomicU64::new(0);

fn ex_style(h: HWND) -> u32 {
    unsafe { GetWindowLongPtrW(h, GWL_EXSTYLE) as u32 }
}

fn looks_like_it(class: &str, ex: u32) -> bool {
    class == "#32770" && [WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOPMOST].iter().all(|s| ex & s.0 != 0)
}

fn program(h: HWND) -> Option<String> {
    let (mut pid, mut text, mut n) = (0, [0u16; 512], 512);
    unsafe {
        GetWindowThreadProcessId(h, Some(&mut pid));
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let done = QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(text.as_mut_ptr()), &mut n);
        let _ = CloseHandle(p);
        done.ok()?;
    }
    String::from_utf16_lossy(&text[..n as usize]).rsplit('\\').next().map(str::to_string)
}

fn is_it(h: HWND) -> bool {
    let mut name = [0u16; 32];
    let n = unsafe { GetClassNameW(h, &mut name) }.max(0) as usize;
    looks_like_it(&String::from_utf16_lossy(&name[..n]), ex_style(h)) && program(h).is_some_and(|p| MAKERS.iter().any(|m| m.eq_ignore_ascii_case(&p)))
}

unsafe extern "system" fn see(h: HWND, to: LPARAM) -> BOOL {
    let it = is_it(h);
    if it {
        unsafe { *(to.0 as *mut u64) = h.0 as u64 };
    }
    BOOL::from(!it)
}

/// None: this computer has none.
fn find() -> Option<HWND> {
    let known = HWND(FOUND.load(Ordering::Relaxed) as *mut _);
    if !known.is_invalid() && unsafe { IsWindow(Some(known)) }.as_bool() && is_it(known) {
        return Some(known);
    }
    let mut found = 0u64;
    let _ = unsafe { EnumWindows(Some(see), LPARAM(&mut found as *mut _ as isize)) };
    FOUND.store(found, Ordering::Relaxed);
    (found != 0).then(|| HWND(found as *mut _))
}

/// How see-through it is; None: it paints itself in the other way, which knows nothing of this.
fn alpha(h: HWND) -> Option<u8> {
    let (mut key, mut a, mut how) = (COLORREF(0), 0, LAYERED_WINDOW_ATTRIBUTES_FLAGS(0));
    unsafe { GetLayeredWindowAttributes(h, Some(&mut key), Some(&mut a), Some(&mut how)) }.ok()?;
    how.contains(LWA_ALPHA).then_some(a)
}

/// Its layer begins anew: it may choose again how it paints itself.
fn anew(h: HWND) {
    let ex = ex_style(h);
    unsafe {
        SetWindowLongPtrW(h, GWL_EXSTYLE, (ex & !WS_EX_LAYERED.0) as isize);
        SetWindowLongPtrW(h, GWL_EXSTYLE, (ex | WS_EX_LAYERED.0) as isize);
    }
}

/// Whether this computer has one, as far as is known.
pub fn there() -> bool {
    FOUND.load(Ordering::Relaxed) != 0
}

/// Find it beforehand: that takes a moment.
pub fn prepare() {
    find();
}

/// Out of sight, before its next message. What it paints then fails, and nobody sees it.
pub fn veil() {
    if let Some(h) = find().filter(|h| alpha(*h) != Some(0)) {
        anew(h);
        let _ = unsafe { SetLayeredWindowAttributes(h, COLORREF(0), 0, LWA_ALPHA) };
    }
}

/// As it was: its next message shows. Does nothing when it is not out of sight.
pub fn give_back() {
    if let Some(h) = find().filter(|h| alpha(*h) == Some(0)) {
        anew(h);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_makers_popup() {
        assert!(looks_like_it("#32770", 0x080800A8));
        assert!(!looks_like_it("#32770", 0x00010101), "an ordinary dialog");
        assert!(!looks_like_it("Shell_TrayWnd", 0x080800A8));
    }

    /// Finds it, puts it out of sight and gives it back: cargo test real_maker -- --ignored --nocapture
    #[test]
    #[ignore]
    fn real_maker_popup() {
        let Some(h) = find() else { return println!("none here") };
        println!("{:?} alpha {:?} ex {:X}", program(h), alpha(h), ex_style(h));
        veil();
        assert_eq!(alpha(h), Some(0));
        give_back();
        assert!(alpha(h) != Some(0) && ex_style(h) & WS_EX_LAYERED.0 != 0);
    }
}
