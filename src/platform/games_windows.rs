//! Which windows are games in full screen: Windows keeps a list of the games it has seen on this computer. A game
//! is left alone while it has the whole screen: nothing of ours goes before it, and no picture is taken of it.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use windows::core::{w, PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, HWND};
use windows::Win32::System::Registry::{RegCloseKey, RegEnumKeyExW, RegGetValueW, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, KEY_READ, RRF_RT_REG_DWORD, RRF_RT_REG_SZ};
use windows::Win32::System::Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION};
use windows::Win32::UI::Shell::{SHQueryUserNotificationState, QUNS_RUNNING_D3D_FULL_SCREEN};
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

/// A new game is on the list a moment after it has begun.
const ANEW: Duration = Duration::from_secs(60);
/// Windows puts what it knows to be a game there with this number; anything else is only something with a picture.
const KNOWN: u32 = 1;

#[derive(Default)]
pub struct Games {
    /// Their programs, in small letters; and when that was read.
    list: BTreeSet<String>,
    read: Option<Instant>,
}

impl Games {
    /// Whether this window, which has the whole screen, is a game.
    pub fn plays(&mut self, h: HWND) -> bool {
        // (one that has the screen for itself, without DWM)
        if h == unsafe { GetForegroundWindow() } && unsafe { SHQueryUserNotificationState() }.is_ok_and(|s| s == QUNS_RUNNING_D3D_FULL_SCREEN) {
            return true;
        }
        if self.read.is_none_or(|t| t.elapsed() >= ANEW) {
            (self.list, self.read) = (list(), Some(Instant::now()));
        }
        !self.list.is_empty() && program(h).is_some_and(|p| self.list.contains(&p))
    }
}

/// The file of the program a window belongs to, in small letters.
fn program(h: HWND) -> Option<String> {
    let (mut pid, mut path) = (0, [0u16; 1024]);
    let mut n = path.len() as u32;
    // SAFETY: `path` has room for `n` letters, and the handle is closed again.
    unsafe {
        GetWindowThreadProcessId(h, Some(&mut pid));
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let got = QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(path.as_mut_ptr()), &mut n);
        let _ = CloseHandle(p);
        got.ok()?;
    }
    Some(String::from_utf16_lossy(&path[..n as usize]).to_lowercase())
}

fn list() -> BTreeSet<String> {
    let mut all = BTreeSet::new();
    let mut key = HKEY::default();
    // SAFETY: each buffer is as large as is said, and what is opened is closed again.
    unsafe {
        if RegOpenKeyExW(HKEY_CURRENT_USER, w!(r"System\GameConfigStore\Children"), None, KEY_READ, &mut key).is_err() {
            return all;
        }
        for i in 0.. {
            let mut name = [0u16; 256];
            let mut n = name.len() as u32;
            if RegEnumKeyExW(key, i, Some(PWSTR(name.as_mut_ptr())), &mut n, None, None, None, None).is_err() {
                break;
            }
            let (mut kind, mut size) = (0u32, 4u32);
            let known = RegGetValueW(key, PCWSTR(name.as_ptr()), w!("Type"), RRF_RT_REG_DWORD, None, Some(&mut kind as *mut _ as *mut _), Some(&mut size)).is_ok();
            let mut path = [0u16; 1024];
            let mut size = size_of_val(&path) as u32;
            let there = RegGetValueW(key, PCWSTR(name.as_ptr()), w!("MatchedExeFullPath"), RRF_RT_REG_SZ, None, Some(path.as_mut_ptr() as *mut _), Some(&mut size)).is_ok();
            if known && kind == KNOWN && there {
                let end = path.iter().position(|c| *c == 0).unwrap_or(path.len());
                all.insert(String::from_utf16_lossy(&path[..end]).to_lowercase());
            }
        }
        let _ = RegCloseKey(key);
    }
    all.remove("");
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_is_on_the_list_is_a_game() {
        let mut g = Games { read: Some(Instant::now()), ..Default::default() };
        let h = unsafe { windows::Win32::UI::WindowsAndMessaging::GetDesktopWindow() };
        assert!(!g.plays(h));
        if let Some(p) = program(h) {
            assert_eq!(p, p.to_lowercase());
            g.list.insert(p);
            assert!(g.plays(h));
        }
        // (whatever is on this computer, it can be read)
        assert!(list().iter().all(|p| !p.is_empty()));
    }
}
