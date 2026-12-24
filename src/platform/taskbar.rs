//! Windows' own task bar, out of sight while the Dock takes its place.
//!
//! It is told to hide by itself, which gives its room to the windows, and then its windows are
//! hidden, too. How it was before is written down first. It comes back when the Dock is turned
//! off, when the app quits, and when it crashes or is killed: the guard sees to that. Should that
//! one be killed as well, the next start of the app does it.

use std::path::PathBuf;

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM};
use windows::Win32::UI::Shell::{SHAppBarMessage, ABM_GETSTATE, ABM_SETSTATE, ABS_AUTOHIDE, APPBARDATA};
use windows::Win32::UI::WindowsAndMessaging::{FindWindowExW, IsWindowVisible, ShowWindowAsync, SW_HIDE, SW_SHOWNA};

/// Holds how the task bar was; there as long as it is hidden.
fn note() -> PathBuf {
    crate::store::data_dir().join("taskbar.txt")
}

/// The main one, and one on each other screen.
fn bars() -> Vec<HWND> {
    let all = |class: PCWSTR| {
        let mut last = None;
        std::iter::from_fn(move || {
            last = unsafe { FindWindowExW(None, last, class, None) }.ok().filter(|h| !h.is_invalid());
            last
        })
    };
    all(w!("Shell_TrayWnd")).chain(all(w!("Shell_SecondaryTrayWnd"))).collect()
}

fn data() -> APPBARDATA {
    APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, hWnd: bars().first().copied().unwrap_or_default(), ..Default::default() }
}

fn state() -> u32 {
    unsafe { SHAppBarMessage(ABM_GETSTATE, &mut data()) as u32 }
}

fn set_state(s: u32) {
    let mut d = data();
    d.lParam = LPARAM(s as isize);
    unsafe { SHAppBarMessage(ABM_SETSTATE, &mut d) };
}

/// How it was, from what was written down. Anything strange: as Windows has it at first.
fn read(text: &str) -> u32 {
    text.trim().parse().unwrap_or(0)
}

pub fn hide() -> Result<(), String> {
    if bars().is_empty() {
        return Ok(()); // another shell
    }
    super::guard::ensure()?; // (nobody to bring it back after a crash: then rather leave it)
    if !note().exists() {
        std::fs::create_dir_all(crate::store::data_dir()).and_then(|_| std::fs::write(note(), state().to_string())).map_err(|e| e.to_string())?;
    }
    set_state(state() | ABS_AUTOHIDE);
    keep_hidden();
    Ok(())
}

/// The Explorer shows it again now and then, and makes a new one when it starts anew.
pub fn keep_hidden() {
    for b in bars() {
        if unsafe { IsWindowVisible(b) }.as_bool() {
            let _ = unsafe { ShowWindowAsync(b, SW_HIDE) };
        }
    }
}

/// As it was before. Does nothing when it is not hidden by us.
pub fn restore() {
    let Ok(text) = std::fs::read_to_string(note()) else { return };
    set_state(read(&text));
    for b in bars() {
        let _ = unsafe { ShowWindowAsync(b, SW_SHOWNA) };
    }
    let _ = std::fs::remove_file(note());
}

#[cfg(test)]
#[test]
fn how_it_was() {
    assert_eq!([read("1"), read("0\n"), read("3"), read("?"), read("")], [1, 0, 3, 0, 0]);
}
