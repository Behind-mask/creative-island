//! Win+A opens our Control Center instead of Windows' own.
//!
//! The Explorer has that shortcut, and gives it to nobody. So the key is taken before it gets there:
//! Windows asks us about each key first. We only look whether it is A with nothing but the Windows
//! key; no key is kept, and all others go on as they are. (In front of a program with more rights
//! than we have we are not asked: there Windows' own opens.)
//!
//! Nothing of Windows is changed: when the app ends, however that is, the shortcut is as before.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Mutex, OnceLock};

use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Threading::{GetCurrentThread, GetCurrentThreadId, SetThreadPriority, THREAD_PRIORITY_HIGHEST};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS, KEYEVENTF_KEYUP, VIRTUAL_KEY, VK_A, VK_CONTROL, VK_LWIN, VK_MENU,
    VK_RWIN, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetMessageW, PostThreadMessageW, SetTimer, SetWindowsHookExW, UnhookWindowsHookEx, KBDLLHOOKSTRUCT, LLKHF_INJECTED, LLKHF_UP, MSG, WH_KEYBOARD_LL, WM_APP, WM_QUIT, WM_TIMER,
};

use crate::model::{AppEvent, Tx};

/// The thread that is asked; 0: there is none.
static THREAD: AtomicU32 = AtomicU32::new(0);
static TX: OnceLock<Mutex<Tx>> = OnceLock::new();
/// We have taken an A that is still held; and when it last came (it repeats).
static HELD: AtomicBool = AtomicBool::new(false);
static LAST: AtomicU32 = AtomicU32::new(0);
/// A held key repeats at least this often (ms). When it was silent for longer, we have missed that it
/// was let go: another program had the keyboard.
const REPEATS: u32 = 1300;
/// Windows drops who once answers too late, and tells nobody: so often it is asked anew (ms).
const AGAIN: u32 = 300_000;

/// What to do with a key.
#[derive(Debug, PartialEq)]
enum Take {
    No,
    /// Keep it from Windows.
    Yes,
    /// ... and open the Control Center.
    Open,
}

/// `win`: that key is held and no other of its kind; `held`: we have the A already.
fn take(is_a: bool, up: bool, win: bool, held: bool) -> Take {
    match (is_a, up) {
        (true, true) if held => Take::Yes,
        // (it repeats while it is held, also when the Windows key was let go first)
        (true, false) if held => Take::Yes,
        (true, false) if win => Take::Open,
        _ => Take::No,
    }
}

unsafe extern "system" fn asked(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: with a code of 0 or more Windows hands over one of these.
    if let Some(k) = (code >= 0).then(|| unsafe { &*(l.0 as *const KBDLLHOOKSTRUCT) }).filter(|k| k.vkCode == VK_A.0 as u32 && !k.flags.contains(LLKHF_INJECTED)) {
        let down = |k: VIRTUAL_KEY| unsafe { GetAsyncKeyState(k.0 as i32) } < 0;
        let win = (down(VK_LWIN) || down(VK_RWIN)) && ![VK_CONTROL, VK_MENU, VK_SHIFT].into_iter().any(down);
        let up = k.flags.contains(LLKHF_UP);
        let held = HELD.load(Ordering::Relaxed) && k.time.wrapping_sub(LAST.swap(k.time, Ordering::Relaxed)) < REPEATS;
        HELD.store(held, Ordering::Relaxed);
        match take(true, up, win, held) {
            Take::No => {}
            t => {
                HELD.store(!up, Ordering::Relaxed);
                LAST.store(k.time, Ordering::Relaxed);
                if t == Take::Open {
                    // (Windows waits for our answer: the rest comes afterwards)
                    let _ = unsafe { PostThreadMessageW(GetCurrentThreadId(), WM_APP, WPARAM(0), LPARAM(0)) };
                }
                return LRESULT(1);
            }
        }
    }
    unsafe { CallNextHookEx(None, code, w, l) }
}

/// Windows has seen only its own key go down, and would open the Start menu when that is let go. A
/// key that means nothing keeps it from that.
fn no_start_menu() {
    const NOTHING: VIRTUAL_KEY = VIRTUAL_KEY(0xE8);
    let key = |flags| INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: NOTHING, dwFlags: flags, ..Default::default() } } };
    unsafe { SendInput(&[key(KEYBD_EVENT_FLAGS(0)), key(KEYEVENTF_KEYUP)], size_of::<INPUT>() as i32) };
}

fn listen(ready: std::sync::mpsc::Sender<u32>) {
    unsafe {
        // (every key waits for us)
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
        let hook = || SetWindowsHookExW(WH_KEYBOARD_LL, Some(asked), None, 0);
        let Ok(mut now) = hook() else { return };
        SetTimer(None, 0, AGAIN, None);
        let _ = ready.send(GetCurrentThreadId());
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).0 > 0 {
            if m.message == WM_TIMER {
                if let Ok(new) = hook() {
                    let _ = UnhookWindowsHookEx(std::mem::replace(&mut now, new));
                }
            }
            if m.message == WM_APP {
                no_start_menu();
                if let Some(Ok(tx)) = TX.get().map(|t| t.lock()) {
                    let _ = tx.send_event(AppEvent::ControlCenter);
                }
            }
        }
        let _ = UnhookWindowsHookEx(now);
        HELD.store(false, Ordering::Relaxed);
    }
}

/// From now on Win+A is ours (`AppEvent::ControlCenter`), or Windows' again.
pub fn take_win_a(on: bool, tx: &Tx) {
    let _ = TX.set(Mutex::new(tx.clone()));
    match (on, THREAD.load(Ordering::Relaxed)) {
        (true, 0) => {
            let (ready, is) = std::sync::mpsc::channel();
            if std::thread::Builder::new().name("win-a".into()).spawn(move || listen(ready)).is_ok() {
                match is.recv() {
                    Ok(id) => THREAD.store(id, Ordering::Relaxed),
                    Err(_) => eprintln!("creative-island: Win+A stays with Windows"),
                }
            }
        }
        (false, id) if id != 0 => {
            THREAD.store(0, Ordering::Relaxed);
            let _ = unsafe { PostThreadMessageW(id, WM_QUIT, WPARAM(0), LPARAM(0)) };
        }
        _ => {}
    }
}

#[cfg(test)]
#[test]
fn takes_only_what_is_ours() {
    assert_eq!(take(true, false, false, false), Take::No, "someone writes an a");
    assert_eq!(take(true, false, true, false), Take::Open);
    assert_eq!([take(true, false, true, true), take(true, false, false, true), take(true, true, false, true)], [Take::Yes, Take::Yes, Take::Yes]);
    assert_eq!([take(true, true, true, false), take(false, false, true, false), take(false, true, true, true)], [Take::No, Take::No, Take::No]);
}
