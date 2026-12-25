//! Keys that mean something to the pill, whatever program has the keyboard.
//!
//! Caps Lock, Num Lock and another keyboard language: the pill shows how they are now.
//!
//! Win+A opens our Control Center instead of Windows' own, and Win+S our Search, if that is wanted. The Explorer has these shortcuts, and gives them to nobody. So the key is taken before it gets there:
//! Windows asks us about each key first. We only look whether it is one of
//! these; no key is kept, and all others go on as they are. (In front of a program with more rights
//! than we have we are not asked: there Windows' own opens.)
//!
//! Nothing of Windows is changed: when the app ends, however that is, the shortcut is as before.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::Globalization::{GetLocaleInfoW, LOCALE_SNATIVEDISPLAYNAME};
use windows::Win32::System::Threading::{GetCurrentThread, GetCurrentThreadId, SetThreadPriority, THREAD_PRIORITY_HIGHEST};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetKeyState, GetKeyboardLayout, GetKeyboardLayoutList, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS, KEYEVENTF_KEYUP, VIRTUAL_KEY, VK_A, VK_CAPITAL, VK_CONTROL,
    VK_LCONTROL, VK_LMENU, VK_LSHIFT, VK_LWIN, VK_MENU, VK_NUMLOCK, VK_RCONTROL, VK_RMENU, VK_RSHIFT, VK_RWIN, VK_S, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetForegroundWindow, GetMessageW, GetWindowThreadProcessId, KillTimer, PostThreadMessageW, SetTimer, SetWindowsHookExW, UnhookWindowsHookEx, KBDLLHOOKSTRUCT, LLKHF_INJECTED, LLKHF_UP, MSG, WH_KEYBOARD_LL, WM_APP, WM_QUIT, WM_TIMER,
};

use super::maker_popup;
use crate::model::{AppEvent, Keyboard, Tx};

/// What is wanted of it.
static WIN_A: Ours = Ours::new(VK_A, OPEN);
static WIN_S: Ours = Ours::new(VK_S, SEARCH);
static LOCKS: AtomicBool = AtomicBool::new(false);
/// More than one keyboard language is set up.
static SEVERAL: AtomicBool = AtomicBool::new(false);
/// What the thread tells itself, to be done after Windows got its answer.
const OPEN: u32 = WM_APP;
const SEARCH: u32 = WM_APP + 6;
const LOCK_DOWN: u32 = WM_APP + 1;
const LOCK_UP: u32 = WM_APP + 2;
const LANGUAGE: u32 = WM_APP + 3;
const BEFORE: u32 = WM_APP + 4;
const SAMPLE: u32 = WM_APP + 5;
/// The pill can show a notice now. (Otherwise the maker's popup is to.)
static TELLS: AtomicBool = AtomicBool::new(true);
/// So long after the keys another language is in use (ms).
const CHANGES: u32 = 150;
/// Keys that were let go where we could not see it.
const FORGETS: Duration = Duration::from_secs(5);
/// The thread that is asked; 0: there is none.
static THREAD: AtomicU32 = AtomicU32::new(0);
static TX: OnceLock<Mutex<Tx>> = OnceLock::new();
/// The lock key that is held down (0: none), and when it went down or repeated.
static LOCK: AtomicU32 = AtomicU32::new(0);
static LOCK_AT: AtomicU32 = AtomicU32::new(0);
/// A held key repeats at least this often (ms). When it was silent for longer, we have missed that it
/// was let go: another program had the keyboard.
const REPEATS: u32 = 1300;
/// Windows drops who once answers too late, and tells nobody: so often it is asked anew (ms).
const AGAIN: u32 = 300_000;

/// A key that is ours together with the Windows key.
struct Ours {
    key: VIRTUAL_KEY,
    /// What the thread tells itself then.
    then: u32,
    wanted: AtomicBool,
    /// We have taken one that is still held; and when it last came (it repeats).
    held: AtomicBool,
    last: AtomicU32,
}

impl Ours {
    const fn new(key: VIRTUAL_KEY, then: u32) -> Ours {
        Ours { key, then, wanted: AtomicBool::new(false), held: AtomicBool::new(false), last: AtomicU32::new(0) }
    }
}

/// What to do with a key.
#[derive(Debug, PartialEq)]
enum Take {
    No,
    /// Keep it from Windows.
    Yes,
    /// ... and do what it is for.
    Open,
}

/// `win`: that key is held and no other of its kind; `held`: we have this one already.
fn take(up: bool, win: bool, held: bool) -> Take {
    match up {
        // (it repeats while it is held, also when the Windows key was let go first)
        _ if held => Take::Yes,
        false if win => Take::Open,
        _ => Take::No,
    }
}

unsafe extern "system" fn asked(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: with a code of 0 or more Windows hands over one of these.
    let k = (code >= 0).then(|| unsafe { &*(l.0 as *const KBDLLHOOKSTRUCT) });
    if let Some(k) = k.filter(|_| LOCKS.load(Ordering::Relaxed)) {
        let (key, up) = (VIRTUAL_KEY(k.vkCode as u16), k.flags.contains(LLKHF_UP));
        if let Some(what) = lock_or_language(key, up, SEVERAL.load(Ordering::Relaxed)) {
            let mut with = 0;
            let repeats = what == LOCK_DOWN && {
                // (how they are before this key: they may have changed where we see nothing)
                with = locks().map(|on| on as isize).into_iter().fold(0, |n, on| n << 1 | on);
                LOCK.swap(key.0 as u32, Ordering::Relaxed) == key.0 as u32 && k.time.wrapping_sub(LOCK_AT.swap(k.time, Ordering::Relaxed)) < REPEATS
            };
            if what == LOCK_UP {
                LOCK.store(0, Ordering::Relaxed);
            }
            if !repeats {
                let _ = unsafe { PostThreadMessageW(GetCurrentThreadId(), what, WPARAM(key.0 as usize), LPARAM(with)) };
            }
        }
    }
    let ours = k.filter(|k| !k.flags.contains(LLKHF_INJECTED)).and_then(|k| Some((k, [&WIN_A, &WIN_S].into_iter().find(|o| o.key.0 as u32 == k.vkCode && o.wanted.load(Ordering::Relaxed))?)));
    if let Some((k, o)) = ours {
        let down = |k: VIRTUAL_KEY| unsafe { GetAsyncKeyState(k.0 as i32) } < 0;
        let win = (down(VK_LWIN) || down(VK_RWIN)) && ![VK_CONTROL, VK_MENU, VK_SHIFT].into_iter().any(down);
        let up = k.flags.contains(LLKHF_UP);
        let held = o.held.load(Ordering::Relaxed) && k.time.wrapping_sub(o.last.swap(k.time, Ordering::Relaxed)) < REPEATS;
        o.held.store(held, Ordering::Relaxed);
        match take(up, win, held) {
            Take::No => {}
            t => {
                o.held.store(!up, Ordering::Relaxed);
                o.last.store(k.time, Ordering::Relaxed);
                if t == Take::Open {
                    // (Windows waits for our answer: the rest comes afterwards)
                    let _ = unsafe { PostThreadMessageW(GetCurrentThreadId(), o.then, WPARAM(0), LPARAM(0)) };
                }
                return LRESULT(1);
            }
        }
    }
    unsafe { CallNextHookEx(None, code, w, l) }
}

/// What another key is about. The keys for the language are not the same for everyone; whether it is
/// another one is looked up. (With Win+Space Windows shows a list to choose from: that is enough.)
fn lock_or_language(key: VIRTUAL_KEY, up: bool, several: bool) -> Option<u32> {
    match (key, up) {
        (VK_CAPITAL | VK_NUMLOCK, false) => Some(LOCK_DOWN),
        (VK_CAPITAL | VK_NUMLOCK, true) => Some(LOCK_UP),
        (VK_LSHIFT | VK_RSHIFT | VK_LCONTROL | VK_RCONTROL | VK_LMENU | VK_RMENU, _) if several => Some(if up { LANGUAGE } else { BEFORE }),
        _ => None,
    }
}

/// The window in front and the keyboard's layout there. None: some programs don't say.
fn layout() -> Option<(usize, usize)> {
    let h = unsafe { GetForegroundWindow() };
    let thread = if h.is_invalid() { 0 } else { unsafe { GetWindowThreadProcessId(h, None) } };
    let l = if thread == 0 { 0 } else { unsafe { GetKeyboardLayout(thread) }.0 as usize };
    (l != 0).then_some((h.0 as usize, l))
}

/// A layout's language, by its own name and with the country: "English (United Kingdom)".
fn language(layout: usize) -> Option<String> {
    let mut name = [0u16; 128];
    let n = unsafe { GetLocaleInfoW(layout as u16 as u32, LOCALE_SNATIVEDISPLAYNAME, Some(&mut name)) };
    (n > 1).then(|| String::from_utf16_lossy(&name[..n as usize - 1]))
}

/// How Caps Lock and Num Lock are.
fn locks() -> [bool; 2] {
    [VK_CAPITAL, VK_NUMLOCK].map(|k| unsafe { GetKeyState(k.0 as i32) } & 1 != 0)
}

fn tell_language(layout: usize) {
    if let Some(name) = language(layout) {
        tell(AppEvent::Keyboard(Keyboard::Language(name)));
    }
}

fn tell(e: AppEvent) {
    if let Some(Ok(tx)) = TX.get().map(|t| t.lock()) {
        let _ = tx.send_event(e);
    }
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
        let anew = SetTimer(None, 0, AGAIN, None);
        // (when the maker's popup may show again; when to look at the language)
        let (mut popup, mut look) = (0, 0);
        // (how it was before the keys went down, and how the locks were told last)
        let (mut before, mut told) = (None::<(Instant, (usize, usize))>, locks());
        maker_popup::prepare();
        let _ = ready.send(GetCurrentThreadId());
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).0 > 0 {
            match m.message {
                WM_TIMER if m.wParam.0 == anew => {
                    SEVERAL.store(GetKeyboardLayoutList(None) > 1, Ordering::Relaxed);
                    if let Ok(new) = hook() {
                        let _ = UnhookWindowsHookEx(std::mem::replace(&mut now, new));
                    }
                }
                WM_TIMER if m.wParam.0 == popup => {
                    let _ = KillTimer(None, std::mem::take(&mut popup));
                    maker_popup::give_back();
                }
                WM_TIMER if m.wParam.0 == look => {
                    let _ = KillTimer(None, std::mem::take(&mut look));
                    // (another window may have another one: that is no change)
                    let (was, now) = (before.take().map(|b| b.1), layout());
                    if let (Some((h, a)), Some((g, b))) = (was, now) {
                        if h == g && a != b {
                            tell_language(b);
                        }
                    }
                }
                OPEN => {
                    no_start_menu();
                    tell(AppEvent::ControlCenter);
                }
                SEARCH => {
                    no_start_menu();
                    tell(AppEvent::Command(crate::model::Command::Search));
                }
                LOCK_DOWN => {
                    told = [m.lParam.0 & 2 != 0, m.lParam.0 & 1 != 0];
                    if TELLS.load(Ordering::Relaxed) {
                        maker_popup::veil();
                        popup = SetTimer(None, popup, maker_popup::SHOWS, None);
                    } else {
                        maker_popup::give_back();
                    }
                }
                SAMPLE => told = locks(),
                BEFORE => {
                    if look != 0 {
                        // (the next one already: it is told once they are let go)
                        let _ = KillTimer(None, std::mem::take(&mut look));
                    } else if before.is_none_or(|(t, _)| t.elapsed() > FORGETS) {
                        before = layout().map(|l| (Instant::now(), l));
                    }
                }
                LOCK_UP => {
                    // (only what has changed: some programs take these keys for something else)
                    let now = locks();
                    if now[0] != told[0] {
                        tell(AppEvent::Keyboard(Keyboard::Caps(now[0])));
                    }
                    if now[1] != told[1] {
                        tell(AppEvent::Keyboard(Keyboard::Num(now[1])));
                    }
                    told = now;
                }
                LANGUAGE => look = SetTimer(None, look, CHANGES, None),
                _ => {}
            }
        }
        maker_popup::give_back();
        let _ = UnhookWindowsHookEx(now);
        [&WIN_A, &WIN_S].into_iter().for_each(|o| o.held.store(false, Ordering::Relaxed));
    }
}

/// Whether the pill can show a notice now.
pub fn pill_tells(on: bool) {
    TELLS.store(on, Ordering::Relaxed);
}

/// From now on Win+A is ours (`AppEvent::ControlCenter`) and Win+S (`Command::Search`), or Windows' again; and `AppEvent::Keyboard`
/// tells of Caps Lock, Num Lock and the language, or not.
pub fn watch_keys(win_a: bool, win_s: bool, locks: bool, tx: &Tx) {
    let _ = TX.set(Mutex::new(tx.clone()));
    WIN_A.wanted.store(win_a, Ordering::Relaxed);
    WIN_S.wanted.store(win_s, Ordering::Relaxed);
    SEVERAL.store(unsafe { GetKeyboardLayoutList(None) } > 1, Ordering::Relaxed);
    match (LOCKS.swap(locks, Ordering::Relaxed), locks, THREAD.load(Ordering::Relaxed)) {
        (true, false, _) => maker_popup::give_back(),
        // (they may have changed while nobody listened)
        (false, true, id) if id != 0 => _ = unsafe { PostThreadMessageW(id, SAMPLE, WPARAM(0), LPARAM(0)) },
        _ => {}
    }
    match (win_a || win_s || locks, THREAD.load(Ordering::Relaxed)) {
        (true, 0) => {
            let (ready, is) = std::sync::mpsc::channel();
            if std::thread::Builder::new().name("keys".into()).spawn(move || listen(ready)).is_ok() {
                match is.recv() {
                    Ok(id) => THREAD.store(id, Ordering::Relaxed),
                    Err(_) => eprintln!("creative-island: no keys for the pill"),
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
    assert_eq!(take(false, false, false), Take::No, "someone writes an a");
    assert_eq!(take(false, true, false), Take::Open);
    assert_eq!([take(false, true, true), take(false, false, true), take(true, false, true)], [Take::Yes, Take::Yes, Take::Yes]);
    assert_eq!([lock_or_language(VK_CAPITAL, false, false), lock_or_language(VK_NUMLOCK, true, false)], [Some(LOCK_DOWN), Some(LOCK_UP)]);
    assert_eq!([lock_or_language(VK_LSHIFT, true, true), lock_or_language(VK_LSHIFT, true, false), lock_or_language(VK_LSHIFT, false, true), lock_or_language(VK_A, true, true)], [Some(LANGUAGE), None, Some(BEFORE), None]);
    assert_eq!([language(0x0409_0409), language(0x0809_0809)].map(|l| l.unwrap().contains('(')), [true, true], "with the country");
    assert_ne!(language(0x0409_0409), language(0x0809_0809));
    assert_eq!([take(true, true, false), take(true, false, false)], [Take::No, Take::No]);
}
