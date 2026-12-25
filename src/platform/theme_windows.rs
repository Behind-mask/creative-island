//! Whether Windows is dark, from where its settings keep that.
//!
//! winit tells it, too (`Window::theme`, `ThemeChanged`), but asks a function of Windows that still
//! gives the old answer when the news comes: so it was always one change behind, which looked as if
//! dark and light were swapped.

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0};
use windows::Win32::System::Registry::{
    RegCloseKey, RegGetValueW, RegNotifyChangeKeyValue, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, KEY_NOTIFY, REG_NOTIFY_CHANGE_LAST_SET, RRF_RT_REG_DWORD,
};
use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject, INFINITE};

use crate::model::{AppEvent, Tx};

const KEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");

/// None: it does not say (an old Windows).
pub fn is_dark() -> Option<bool> {
    let (mut v, mut n) = (0u32, 4u32);
    unsafe { RegGetValueW(HKEY_CURRENT_USER, KEY, w!("AppsUseLightTheme"), RRF_RT_REG_DWORD, None, Some(&mut v as *mut _ as *mut _), Some(&mut n)) }.is_ok().then_some(v == 0)
}

/// How it is now, and each time it changes, on a thread that sleeps in between.
pub fn watch_theme(tx: Tx) {
    let _ = std::thread::Builder::new().name("theme".into()).spawn(move || watch(|dark| tx.send_event(AppEvent::SystemTheme { dark }).is_ok()));
}

/// Until `tell` says false.
fn watch(tell: impl Fn(bool) -> bool) {
    let mut key = HKEY::default();
    unsafe {
        if RegOpenKeyExW(HKEY_CURRENT_USER, KEY, None, KEY_NOTIFY, &mut key).is_err() {
            return;
        }
        if let Ok(event) = CreateEventW(None, false, false, None) {
            wait(key, event, tell);
            let _ = CloseHandle(event);
        }
        let _ = RegCloseKey(key);
    }
}

fn wait(key: HKEY, event: HANDLE, tell: impl Fn(bool) -> bool) {
    let mut last = None;
    // (first ask to be told, then look: a change in between is not missed)
    while unsafe { RegNotifyChangeKeyValue(key, false, REG_NOTIFY_CHANGE_LAST_SET, Some(event), true) }.is_ok() {
        let now = is_dark();
        if let Some(dark) = now.filter(|_| now != last) {
            if !tell(dark) {
                return;
            }
        }
        last = now;
        if unsafe { WaitForSingleObject(event, INFINITE) } != WAIT_OBJECT_0 {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::channel;
    use std::time::Duration;

    use super::*;
    use crate::control::quick::{set, Switch};

    /// Turns Windows' dark mode over and back, twice: cargo test real_theme -- --ignored
    #[test]
    #[ignore]
    fn real_theme_is_never_behind() {
        let was = is_dark().unwrap();
        let (tx, rx) = channel();
        std::thread::spawn(move || watch(|d| tx.send(d).is_ok()));
        let next = || rx.recv_timeout(Duration::from_secs(2)).ok();
        let first = next();
        let mut told = Vec::new();
        for dark in [!was, was, !was, was] {
            set(Switch::Dark, dark).unwrap();
            told.push((dark, next()));
            std::thread::sleep(Duration::from_millis(400));
        }
        println!("{was} {first:?} {told:?}");
        assert_eq!(first, Some(was));
        assert!(told.iter().all(|(d, t)| *t == Some(*d)) && is_dark() == Some(was));
    }
}
