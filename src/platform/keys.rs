//! Keys that mean something to the pill, whatever program has the keyboard.
//!
//! Caps Lock, Num Lock and another keyboard language: the pill shows how they are now.
//!
//! Win+A opens our Control Center instead of Windows' own, Win+S our Search and Win+V what was copied, if that is wanted. The Explorer has these shortcuts, and gives them to nobody. So the key is taken before it gets there:
//! Windows asks us about each key first. We only look whether it is one of
//! these; no key is kept, and all others go on as they are. (In front of a program with more rights
//! than we have we are not asked: there Windows' own opens.)
//!
//! A shortcut with the Windows key that somebody has chosen, and Windows does not give away (Win+Q), is
//! taken the same way.
//!
//! Nothing of Windows is changed: when the app ends, however that is, the shortcut is as before.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::Globalization::{GetLocaleInfoW, LOCALE_SNATIVEDISPLAYNAME};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetKeyState, GetKeyboardLayout, GetKeyboardLayoutList, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, VIRTUAL_KEY, VK_A, VK_CAPITAL, VK_CONTROL, VK_DOWN,
    VK_LBUTTON, VK_LCONTROL, VK_LMENU, VK_LSHIFT, VK_LWIN, VK_MBUTTON, VK_MENU, VK_N, VK_NUMLOCK, VK_RBUTTON, VK_RCONTROL, VK_RMENU, VK_RSHIFT, VK_RWIN, VK_S, VK_SHIFT, VK_V,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetForegroundWindow, GetMessageW, GetWindowThreadProcessId, KillTimer, PeekMessageW, PostThreadMessageW, SetTimer, SetWindowsHookExW, UnhookWindowsHookEx, KBDLLHOOKSTRUCT, LLKHF_ALTDOWN, LLKHF_INJECTED, LLKHF_UP, MSG, PM_REMOVE, WH_KEYBOARD_LL, WM_APP, WM_QUIT, WM_TIMER,
};

use super::maker_popup;
use crate::model::{AppEvent, Keyboard, Tx};

/// What is wanted of it.
static WIN_A: Ours = Ours::new(VK_A, OPEN);
static WIN_S: Ours = Ours::new(VK_S, SEARCH);
static WIN_V: Ours = Ours::new(VK_V, CLIPS);
static WIN_N: Ours = Ours::new(VK_N, NOTES);
static LOCKS: AtomicBool = AtomicBool::new(false);
/// Windows fly: `asked` tells `genie` of keys that move them.
static FLIES: AtomicBool = AtomicBool::new(false);
/// Alt is held, and Tab was pressed with it: when it is let go, another window comes to the front.
static TABBED: AtomicBool = AtomicBool::new(false);
/// More than one keyboard language is set up.
static SEVERAL: AtomicBool = AtomicBool::new(false);
/// What the thread tells itself, to be done after Windows got its answer.
const OPEN: u32 = WM_APP;
const SEARCH: u32 = WM_APP + 6;
const QUIET: u32 = WM_APP + 7;
/// The Windows key was alone, and is let go; a chosen shortcut; one that is to be chosen.
const LIFT: u32 = WM_APP + 8;
const CHOSEN: u32 = WM_APP + 9;
const CAUGHT: u32 = WM_APP + 10;
const CLIPS: u32 = WM_APP + 11;
const NOTES: u32 = WM_APP + 12;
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

/// The Windows key alone is ours. How it stands: not down, down alone, or with something else; and
/// when it last went down or repeated (ms).
static WIN: AtomicBool = AtomicBool::new(false);
static WIN_IS: AtomicU32 = AtomicU32::new(UP);
static WIN_AT: AtomicU32 = AtomicU32::new(0);
const UP: u32 = 0;
const ALONE: u32 = 1;
const WITH: u32 = 2;
/// A key that means nothing, to anyone.
const NOTHING: VIRTUAL_KEY = VIRTUAL_KEY(0xE8);
/// It is from us: others use the same key.
pub const MARK: usize = 0x4943_5331;
/// Down and up so soon after each other (ms) it was no finger, but another program: that would be too
/// quick for us, and Windows' own opens.
const NO_FINGER: u32 = 12;

/// How the Windows key stands after this one, and what is to happen. `is`: how it stood; `win`: it is
/// that key; `other`: Ctrl, Alt, Shift or a mouse button is, or was, held with it.
fn win_after(is: u32, win: bool, up: bool, other: bool) -> (u32, Option<u32>) {
    match (win, up, is) {
        // (Windows is told of another key at once: then its Start menu stays closed)
        (true, false, ALONE) if other => (WITH, None),
        (true, false, UP) => (if other { WITH } else { ALONE }, Some(QUIET)),
        (true, true, ALONE) if !other => (UP, Some(LIFT)),
        (true, true, _) => (UP, None),
        (false, false, ALONE) => (WITH, None),
        _ => (is, None),
    }
}

/// Ctrl, Alt and Shift, as bits.
pub const CTRL: u32 = 1;
pub const ALT: u32 = 2;
pub const SHIFT: u32 = 4;
/// Shortcuts with the Windows key that somebody has chosen, and what `AppEvent::Hotkey` calls them.
struct Chosen {
    ours: Ours,
    with: AtomicU32,
    id: AtomicU32,
}
static CHOSEN_ONES: [Chosen; 12] = [const { Chosen { ours: Ours::new(VIRTUAL_KEY(0), CHOSEN), with: AtomicU32::new(0), id: AtomicU32::new(0) } }; 12];
/// Our Settings wait for a new shortcut: what is pressed with the Windows key is told there.
static CATCH: AtomicBool = AtomicBool::new(false);
/// Another computer's window was in front when the Windows key went down.
static ELSEWHERE: AtomicBool = AtomicBool::new(false);

/// A key that is ours together with the Windows key.
struct Ours {
    key: AtomicU32,
    /// What the thread tells itself then.
    then: u32,
    wanted: AtomicBool,
    /// We have taken one that is still held; and when it last came (it repeats).
    held: AtomicBool,
    last: AtomicU32,
}

impl Ours {
    const fn new(key: VIRTUAL_KEY, then: u32) -> Ours {
        Ours { key: AtomicU32::new(key.0 as u32), then, wanted: AtomicBool::new(false), held: AtomicBool::new(false), last: AtomicU32::new(0) }
    }
}

impl Ours {
    /// Whether this key is kept from Windows. `win`: what belongs to it is held, and nothing else.
    fn takes(&self, k: &KBDLLHOOKSTRUCT, win: bool, tells: usize) -> bool {
        let up = k.flags.contains(LLKHF_UP);
        let held = self.held.load(Ordering::Relaxed) && k.time.wrapping_sub(self.last.swap(k.time, Ordering::Relaxed)) < REPEATS;
        self.held.store(held, Ordering::Relaxed);
        let t = take(up, win, held);
        if t == Take::No {
            return false;
        }
        self.held.store(!up, Ordering::Relaxed);
        self.last.store(k.time, Ordering::Relaxed);
        if t == Take::Open {
            // (Windows waits for our answer: the rest comes afterwards)
            let _ = unsafe { PostThreadMessageW(GetCurrentThreadId(), self.then, WPARAM(tells), LPARAM(0)) };
        }
        true
    }
}

/// The one that is being caught.
static NEW_ONE: Ours = Ours::new(VIRTUAL_KEY(0), CAUGHT);

/// Whether the key is part of a chosen shortcut, or of one that is to be chosen.
fn chosen(k: &KBDLLHOOKSTRUCT) -> bool {
    let catch = CATCH.load(Ordering::Relaxed);
    if !catch && !CHOSEN_ONES.iter().any(|c| c.ours.wanted.load(Ordering::Relaxed) && c.ours.key.load(Ordering::Relaxed) == k.vkCode) && !NEW_ONE.held.load(Ordering::Relaxed) {
        return false;
    }
    let down = |k: VIRTUAL_KEY| unsafe { GetAsyncKeyState(k.0 as i32) } < 0;
    let win = down(VK_LWIN) || down(VK_RWIN);
    let with = [(VK_CONTROL, CTRL), (VK_MENU, ALT), (VK_SHIFT, SHIFT)].into_iter().filter(|(k, _)| down(*k)).fold(0, |n, (_, b)| n | b);
    // (what is caught is let go again as the same one)
    let same = NEW_ONE.key.load(Ordering::Relaxed) == k.vkCode;
    let new = catch && win && !k.flags.contains(LLKHF_UP) && name_of(k.vkCode).is_some() && ours_in_front();
    if new && !same {
        NEW_ONE.held.store(false, Ordering::Relaxed);
        NEW_ONE.key.store(k.vkCode, Ordering::Relaxed);
    }
    if (new || same) && NEW_ONE.takes(k, new, (k.vkCode | with << 16) as usize) {
        return true;
    }
    // (one that Windows knows to be down already only repeats: it began as something else. And the one
    // that is held goes first: it has the key until that is let go)
    let win = win && !down(VIRTUAL_KEY(k.vkCode as u16));
    let these = |held| CHOSEN_ONES.iter().filter(move |c| c.ours.wanted.load(Ordering::Relaxed) && c.ours.key.load(Ordering::Relaxed) == k.vkCode && c.ours.held.load(Ordering::Relaxed) == held);
    these(true).chain(these(false))
        .any(|c| c.ours.takes(k, win && with == c.with.load(Ordering::Relaxed), c.id.load(Ordering::Relaxed) as usize))
}

fn ours_in_front() -> bool {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut pid)) };
    pid == std::process::id()
}

/// Windows' numbers for keys that go with the Windows key, and their names in the settings. Not L: with
/// it Windows locks the computer, whatever anyone says.
const NAMES: [(u32, &str); 27] = [
    (0x20, "Space"), (0x09, "Tab"), (0x0D, "Enter"), (0x08, "Backspace"), (0x2D, "Insert"), (0x2E, "Delete"), (0x24, "Home"), (0x23, "End"), (0x21, "PageUp"),
    (0x22, "PageDown"), (0x25, "ArrowLeft"), (0x26, "ArrowUp"), (0x27, "ArrowRight"), (0x28, "ArrowDown"), (0xBC, "Comma"), (0xBE, "Period"), (0xBD, "Minus"),
    (0xBB, "Equal"), (0xBA, "Semicolon"), (0xBF, "Slash"), (0xC0, "Backquote"), (0xDB, "BracketLeft"), (0xDC, "Backslash"), (0xDD, "BracketRight"), (0xDE, "Quote"),
    (0x13, "Pause"), (0x2C, "PrintScreen"),
];

fn name_of(vk: u32) -> Option<String> {
    match vk {
        0x4C => None,
        0x30..=0x39 | 0x41..=0x5A => char::from_u32(vk).map(String::from),
        0x70..=0x87 => Some(format!("F{}", vk - 0x6F)),
        _ => NAMES.iter().find(|n| n.0 == vk).map(|n| n.1.into()),
    }
}

/// `name`: as in the standard for keyboards ("KeyQ", "Digit1", "Space").
fn number_of(name: &str) -> Option<u32> {
    let name = name.strip_prefix("Key").or(name.strip_prefix("Digit")).unwrap_or(name);
    (0x08..=0xDE).find(|vk| name_of(*vk).as_deref() == Some(name))
}

/// Take this shortcut with the Windows key, which Windows has for itself: `AppEvent::Hotkey` tells of it.
/// Returns whether that is possible.
pub fn take_over(id: u32, key: &str, with: u32, tx: &Tx) -> bool {
    let Some((vk, c)) = number_of(key).zip(CHOSEN_ONES.iter().find(|c| !c.ours.wanted.load(Ordering::Relaxed))) else { return false };
    c.ours.held.store(false, Ordering::Relaxed);
    c.ours.key.store(vk, Ordering::Relaxed);
    c.with.store(with, Ordering::Relaxed);
    c.id.store(id, Ordering::Relaxed);
    c.ours.wanted.store(true, Ordering::Relaxed);
    let _ = TX.set(Mutex::new(tx.clone()));
    run();
    let there = THREAD.load(Ordering::Relaxed) != 0;
    if !there {
        c.ours.wanted.store(false, Ordering::Relaxed);
    }
    there
}

/// Windows has it again. Returns whether it was ours.
pub fn give_back(id: u32) -> bool {
    let c = CHOSEN_ONES.iter().find(|c| c.ours.wanted.load(Ordering::Relaxed) && c.id.load(Ordering::Relaxed) == id);
    c.is_some_and(|c| {
        c.ours.wanted.store(false, Ordering::Relaxed);
        run();
        true
    })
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
    // (Win+D and Win+M put all windows away, and back: the genie wants to know before that)
    // (not with another one: Win+Ctrl+D is something else)
    let held = |k: VIRTUAL_KEY| unsafe { GetAsyncKeyState(k.0 as i32) } < 0;
    if k.is_some_and(|k| [0x44, 0x4D].contains(&k.vkCode) && !k.flags.contains(LLKHF_UP)) && (held(VK_LWIN) || held(VK_RWIN)) && ![VK_CONTROL, VK_MENU, VK_SHIFT].into_iter().any(held) {
        super::genie::soon();
    }
    // (Win and the arrow down may put away the one in front)
    if k.is_some_and(|k| k.vkCode == VK_DOWN.0 as u32 && !k.flags.contains(LLKHF_UP)) && FLIES.load(Ordering::Relaxed) && (held(VK_LWIN) || held(VK_RWIN)) {
        super::genie::lowers();
    }
    // (and Alt+Tab brings one to the front once Alt is let go; Esc: none)
    if let Some(k) = k.filter(|_| FLIES.load(Ordering::Relaxed)) {
        match (k.vkCode, k.flags.contains(LLKHF_UP)) {
            (0x09, false) if k.flags.contains(LLKHF_ALTDOWN) => {
                if !TABBED.swap(!held(VK_CONTROL), Ordering::Relaxed) {
                    super::genie::settle();
                }
            }
            (0x1B, false) => TABBED.store(false, Ordering::Relaxed),
            (0x12 | 0xA4 | 0xA5, true) if TABBED.swap(false, Ordering::Relaxed) => super::genie::switches(),
            _ => {}
        }
    }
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
    if let Some(k) = k.filter(|k| WIN.load(Ordering::Relaxed) && k.dwExtraInfo != MARK) {
        let (win, up) = ([VK_LWIN, VK_RWIN].iter().any(|w| w.0 as u32 == k.vkCode), k.flags.contains(LLKHF_UP));
        let mut is = WIN_IS.load(Ordering::Relaxed);
        if win && !up {
            let ago = k.time.wrapping_sub(WIN_AT.swap(k.time, Ordering::Relaxed));
            if ago > REPEATS {
                is = UP; // (it was let go where we could not see it: the screen was locked)
            }
        }
        if win && up && is == ALONE && k.flags.contains(LLKHF_INJECTED) && k.time.wrapping_sub(WIN_AT.load(Ordering::Relaxed)) < NO_FINGER {
            is = WITH;
        }
        // (1: it went down since somebody asked the last time)
        let other = win && [VK_CONTROL, VK_MENU, VK_SHIFT].into_iter().any(|k| unsafe { GetAsyncKeyState(k.0 as i32) } < 0)
            | [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON].into_iter().fold(false, |o, b| o | { let s = unsafe { GetAsyncKeyState(b.0 as i32) }; s < 0 || is != UP && s & 1 != 0 });
        let (new, what) = win_after(is, win, up, other);
        WIN_IS.store(new, Ordering::Relaxed);
        let post = |what| unsafe { PostThreadMessageW(GetCurrentThreadId(), what, WPARAM(k.vkCode as usize), LPARAM(0)) }.is_ok();
        match what {
            // (what we send now can overtake this very key, and then Windows opens its Start menu all the
            // same. So this one is kept, and sent again behind the key that means nothing)
            // (not for another computer: that one is to see the key itself)
            Some(LIFT) if ELSEWHERE.load(Ordering::Relaxed) => {}
            Some(LIFT) if post(LIFT) => return LRESULT(1),
            Some(what) => _ = post(what),
            None => {}
        }
    }
    if let Some(k) = k.filter(|k| k.dwExtraInfo != MARK) {
        if chosen(k) {
            return LRESULT(1);
        }
    }
    let ours = k.filter(|k| !k.flags.contains(LLKHF_INJECTED)).and_then(|k| Some((k, [&WIN_A, &WIN_S, &WIN_V, &WIN_N].into_iter().find(|o| o.key.load(Ordering::Relaxed) == k.vkCode && o.wanted.load(Ordering::Relaxed))?)));
    if let Some((k, o)) = ours {
        let down = |k: VIRTUAL_KEY| unsafe { GetAsyncKeyState(k.0 as i32) } < 0;
        let win = (down(VK_LWIN) || down(VK_RWIN)) && ![VK_CONTROL, VK_MENU, VK_SHIFT].into_iter().any(down);
        if o.takes(k, win, 0) {
            return LRESULT(1);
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
    let key = |flags| INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: NOTHING, dwFlags: flags, dwExtraInfo: MARK, ..Default::default() } } };
    unsafe { SendInput(&[key(KEYBD_EVENT_FLAGS(0)), key(KEYEVENTF_KEYUP)], size_of::<INPUT>() as i32) };
}

/// The Windows key is let go, behind one that means nothing: in one go, so that nothing comes between.
fn let_go(win: u16) {
    // (some look at the key's place only)
    let key = |vk: VIRTUAL_KEY, flags| INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, wScan: if vk == NOTHING { 0 } else { vk.0 }, dwFlags: flags, dwExtraInfo: MARK, ..Default::default() } } };
    let all = [key(NOTHING, KEYBD_EVENT_FLAGS(0)), key(NOTHING, KEYEVENTF_KEYUP), key(VIRTUAL_KEY(win), KEYEVENTF_KEYUP | KEYEVENTF_EXTENDEDKEY)];
    // (it must not stay down)
    if unsafe { SendInput(&all, size_of::<INPUT>() as i32) } < 3 {
        unsafe { SendInput(&all[2..], size_of::<INPUT>() as i32) };
    }
}

/// Ctrl+V, as if somebody pressed it: into the window in front. False: Windows did not take it.
pub fn paste() -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::{MapVirtualKeyW, MAPVK_VK_TO_VSC};
    // (some look at the key's place only)
    let key = |vk: VIRTUAL_KEY, flags| INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, wScan: unsafe { MapVirtualKeyW(vk.0 as u32, MAPVK_VK_TO_VSC) } as u16, dwFlags: flags, dwExtraInfo: MARK, ..Default::default() } } };
    let all = [key(VK_LCONTROL, KEYBD_EVENT_FLAGS(0)), key(VK_V, KEYBD_EVENT_FLAGS(0)), key(VK_V, KEYEVENTF_KEYUP), key(VK_LCONTROL, KEYEVENTF_KEYUP)];
    let n = unsafe { SendInput(&all, size_of::<INPUT>() as i32) } as usize;
    if n > 0 && n < all.len() {
        // (nothing must stay down)
        unsafe { SendInput(&all[2..], size_of::<INPUT>() as i32) };
    }
    n == all.len()
}

/// Ctrl, Alt, Shift or the Windows key is down: with it Ctrl+V would mean something else.
pub fn holds_modifier() -> bool {
    [VK_CONTROL, VK_MENU, VK_SHIFT, VK_LWIN, VK_RWIN].into_iter().any(|k| unsafe { GetAsyncKeyState(k.0 as i32) } < 0)
}

/// Whether the window in front shows another computer, which gets the Windows key itself.
pub fn elsewhere() -> bool {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION};
    let mut pid = 0;
    let mut path = [0u16; 512];
    let mut n = path.len() as u32;
    // SAFETY: `path` has room for `n` letters, and the handle is closed again.
    unsafe {
        GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut pid));
        let Ok(p) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return false };
        let got = QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, windows::core::PWSTR(path.as_mut_ptr()), &mut n);
        let _ = CloseHandle(p);
        got.is_ok() && shows_another(&String::from_utf16_lossy(&path[..n as usize]))
    }
}

fn shows_another(file: &str) -> bool {
    let name = file.rsplit('\\').next().unwrap_or_default().to_lowercase();
    ["mstsc.exe", "msrdc.exe", "vmconnect.exe", "vmware.exe", "vmplayer.exe", "virtualboxvm.exe"].contains(&name.as_str())
}

fn listen(ready: std::sync::mpsc::Sender<u32>) {
    unsafe {
        // (every key waits for us)
        super::urgent();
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
                QUIET => {
                    no_start_menu();
                    ELSEWHERE.store(elsewhere(), Ordering::Relaxed);
                }
                LIFT => {
                    let_go(m.wParam.0 as u16);
                    if CATCH.load(Ordering::Relaxed) && ours_in_front() {
                        tell(AppEvent::Caught("Super".into()));
                    } else if !elsewhere() {
                        // (there it is for the other computer)
                        tell(AppEvent::Command(crate::model::Command::Search));
                    }
                }
                CHOSEN => {
                    no_start_menu();
                    tell(AppEvent::Hotkey(m.wParam.0 as u32));
                }
                CAUGHT => {
                    no_start_menu();
                    let (vk, with) = (m.wParam.0 as u32 & 0xFFFF, m.wParam.0 as u32 >> 16);
                    if let Some(name) = name_of(vk) {
                        let held: String = [(CTRL, "Ctrl+"), (ALT, "Alt+"), (SHIFT, "Shift+")].into_iter().filter(|(b, _)| with & b != 0).map(|(_, n)| n).collect();
                        tell(AppEvent::Caught(format!("{held}Super+{name}")));
                    }
                }
                SEARCH => {
                    // (also so that our window may come to the front: that is for whom the last key is from)
                    no_start_menu();
                    tell(AppEvent::Command(crate::model::Command::Search));
                }
                CLIPS => {
                    no_start_menu();
                    tell(AppEvent::Command(crate::model::Command::Clipboard));
                }
                NOTES => {
                    no_start_menu();
                    tell(AppEvent::Command(crate::model::Command::Notifications));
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
        // (one that we have kept is not to stay down)
        while PeekMessageW(&mut m, None, LIFT, LIFT, PM_REMOVE).as_bool() {
            let_go(m.wParam.0 as u16);
        }
        [&WIN_A, &WIN_S, &WIN_V, &WIN_N, &NEW_ONE].into_iter().chain(CHOSEN_ONES.iter().map(|c| &c.ours)).for_each(|o| o.held.store(false, Ordering::Relaxed));
    }
}

/// Whether the pill can show a notice now.
/// Whether windows fly: then the keys that move them are of interest.
pub fn tell_genie(on: bool) {
    FLIES.store(on, Ordering::Relaxed);
    run();
}

pub fn pill_tells(on: bool) {
    TELLS.store(on, Ordering::Relaxed);
}

/// Which keys are wanted.
#[derive(Clone, Copy, Debug, Default)]
pub struct Keys {
    pub win_a: bool,
    pub win_s: bool,
    pub win_v: bool,
    pub win_n: bool,
    /// The Windows key alone.
    pub win: bool,
    pub locks: bool,
    /// Our Settings wait for a shortcut: `AppEvent::Caught` tells which was pressed with the Windows key.
    pub catch: bool,
}

/// From now on Win+A is ours (`AppEvent::ControlCenter`) and Win+S or the Windows key alone (`Command::Search`), Win+V (`Command::Clipboard`), Win+N (`Command::Notifications`), or Windows' again; and `AppEvent::Keyboard`
/// tells of Caps Lock, Num Lock and the language, or not.
pub fn watch_keys(Keys { win_a, win_s, win_v, win_n, win, locks, catch }: Keys, tx: &Tx) {
    let _ = TX.set(Mutex::new(tx.clone()));
    WIN_A.wanted.store(win_a, Ordering::Relaxed);
    WIN_S.wanted.store(win_s, Ordering::Relaxed);
    WIN_V.wanted.store(win_v, Ordering::Relaxed);
    WIN_N.wanted.store(win_n, Ordering::Relaxed);
    WIN.store(win || catch, Ordering::Relaxed);
    CATCH.store(catch, Ordering::Relaxed);
    SEVERAL.store(unsafe { GetKeyboardLayoutList(None) } > 1, Ordering::Relaxed);
    match (LOCKS.swap(locks, Ordering::Relaxed), locks, THREAD.load(Ordering::Relaxed)) {
        (true, false, _) => maker_popup::give_back(),
        // (they may have changed while nobody listened)
        (false, true, id) if id != 0 => _ = unsafe { PostThreadMessageW(id, SAMPLE, WPARAM(0), LPARAM(0)) },
        _ => {}
    }
    run();
}

/// Keys are looked at only while somebody wants one.
fn run() {
    // (several threads want that)
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let wanted = [&WIN_A.wanted, &WIN_S.wanted, &WIN_V.wanted, &WIN_N.wanted, &WIN, &LOCKS, &FLIES].into_iter().chain(CHOSEN_ONES.iter().map(|c| &c.ours.wanted)).chain([&NEW_ONE.held]).any(|w| w.load(Ordering::Relaxed));
    match (wanted, THREAD.load(Ordering::Relaxed)) {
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
fn the_windows_key_alone() {
    // what comes of these keys, one after the other: W/w is the Windows key down and up, others d and u
    let go = |keys: &str, other: bool| {
        let (mut is, mut all) = (UP, Vec::new());
        for c in keys.chars() {
            let (new, what) = win_after(is, matches!(c, 'W' | 'w'), matches!(c, 'w' | 'u'), other);
            is = new;
            all.extend(what);
        }
        (is, all)
    };
    assert_eq!(go("Ww", false), (UP, vec![QUIET, LIFT]));
    assert_eq!(go("WWWw", false), (UP, vec![QUIET, LIFT]), "it repeats while it is held");
    // Win+D, let go in either order; and Win+D+D
    assert_eq!([go("Wduw", false).1, go("Wdwu", false).1, go("Wduduw", false).1], [vec![QUIET], vec![QUIET], vec![QUIET]]);
    assert_eq!(go("Ww", true).1, [QUIET], "Ctrl+Win, or a click meanwhile");
    // someone types, and then presses it twice
    assert_eq!(go("duduWwWw", false).1, [QUIET, LIFT, QUIET, LIFT]);
    // a click while it is held for long: seen when it repeats
    assert_eq!([win_after(ALONE, true, false, true), win_after(WITH, true, true, false)], [(WITH, None), (UP, None)]);
    assert!(shows_another("C:\\Windows\\System32\\mstsc.exe") && !shows_another("C:\\mstsc\\word.exe") && !shows_another(""));
    // a key that was held before and is let go meanwhile is no second one
    assert_eq!(go("dWuw", false).1, [QUIET, LIFT]);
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

#[cfg(test)]
#[test]
fn keys_have_names_and_numbers() {
    use global_hotkey::hotkey::HotKey;
    for vk in (0u32..256).filter(|vk| name_of(*vk).is_some()) {
        let key: HotKey = format!("Super+{}", name_of(vk).unwrap()).parse().unwrap();
        assert_eq!(number_of(&key.key.to_string()), Some(vk), "{key:?}");
    }
    assert_eq!([number_of("KeyL"), number_of("KeyQ"), number_of("CapsLock")], [None, Some(0x51), None]);
}
