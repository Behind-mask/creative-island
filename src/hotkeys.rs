//! Shortcuts that work in any program, from the settings: an action's name and its keys,
//! such as "toggle_pin": "Ctrl+Alt+N".
//!
//! The `global-hotkey` crate reads them and serves Windows. On X11 it would look
//! for keys twenty times a second; there a thread of our own sleeps until one is pressed.

use std::collections::BTreeMap;

use global_hotkey::hotkey::{HotKey, Modifiers};

use crate::i18n::{t, tf};
use crate::model::Tx;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shortcut {
    TogglePin,
    OpenNotch,
    Ask,
    Capture,
    Standby,
    Teleprompter,
    Stage,
    Search,
    Clipboard,
    /// Give the Dock or the widgets the keyboard, or take it back.
    Dock,
    Widgets,
}

/// Name in the settings, action, keys when the settings don't say.
const ALL: [(&str, Shortcut, &str); 11] = [
    ("toggle_pin", Shortcut::TogglePin, "Ctrl+Alt+N"), ("open_notch", Shortcut::OpenNotch, ""), ("ask", Shortcut::Ask, ""),
    ("capture", Shortcut::Capture, "Ctrl+Alt+P"), ("standby", Shortcut::Standby, ""), ("teleprompter", Shortcut::Teleprompter, ""),
    ("stage", Shortcut::Stage, ""), ("search", Shortcut::Search, "Alt+Space"), ("clipboard", Shortcut::Clipboard, ""),
    ("dock", Shortcut::Dock, ""), ("widgets", Shortcut::Widgets, ""),
];

/// All of them off.
pub fn none() -> BTreeMap<String, String> {
    names().map(|n| (n.to_string(), String::new())).collect()
}

/// The names, in the order to list them.
pub fn names() -> impl Iterator<Item = &'static str> {
    ALL.iter().map(|(name, ..)| *name)
}

/// What is wrong with the shortcut `name` in `map`.
pub fn fault(map: &BTreeMap<String, String>, name: &str) -> Option<String> {
    read(map).1.into_iter().find(|(n, _)| *n == name).map(|(_, why)| why)
}

/// The keys in use for `name`; "" when it is off.
pub fn keys<'a>(map: &'a BTreeMap<String, String>, name: &str) -> &'a str {
    match map.get(name) {
        Some(k) => k.trim(),
        None => ALL.iter().find(|(n, ..)| *n == name).map_or("", |(.., usual)| usual),
    }
}

pub fn defaults() -> BTreeMap<String, String> {
    ALL.iter().map(|(name, _, keys)| (name.to_string(), keys.to_string())).collect()
}

/// A shortcut's name in the settings, and what is wrong with it.
pub type Fault = (&'static str, String);

fn about(key: &str, keys: &str) -> String {
    let s = tf(key, &[("keys", keys)]);
    // (as the key is called there)
    if cfg!(windows) { s.replace("Super", "Win") } else { s }
}

struct Wanted {
    name: &'static str,
    what: Shortcut,
    key: HotKey,
    text: String,
}

/// The shortcuts in `map`, and what is wrong with the others. Names it does not know belong
/// to a newer version; empty keys turn one off.
fn read(map: &BTreeMap<String, String>) -> (Vec<Wanted>, Vec<Fault>) {
    let (mut good, mut bad) = (Vec::<Wanted>::new(), Vec::new());
    for (name, what, usual) in ALL {
        let text = map.get(name).map_or(usual, String::as_str).trim();
        if text.is_empty() {
            continue;
        }
        let Ok(key) = text.parse::<HotKey>() else {
            bad.push((name, about("key.invalid", text)));
            continue;
        };
        let alone = !key.mods.intersects(Modifiers::CONTROL | Modifiers::ALT | Modifiers::META);
        if alone && !stands_alone(&key.key.to_string()) {
            bad.push((name, about("key.needs_modifier", text)));
        } else if good.iter().any(|w| w.key == key) {
            bad.push((name, about("key.twice", text)));
        } else {
            good.push(Wanted { name, what, key, text: text.into() });
        }
    }
    (good, bad)
}

/// Whether a key can be a shortcut by itself: nobody writes with it, so nobody misses it.
fn stands_alone(key: &str) -> bool {
    key.strip_prefix('F').is_some_and(|n| n.parse::<u32>().is_ok()) || key.starts_with("Media") || key.starts_with("AudioVolume")
        || ["Insert", "Pause", "ScrollLock", "PrintScreen", "Home", "End", "PageUp", "PageDown"].contains(&key)
}

pub struct Hotkeys {
    system: Option<system::Keys>,
    set: Vec<Wanted>,
}

impl Hotkeys {
    /// On the window's thread. Key presses arrive as `AppEvent::Hotkey`.
    pub fn new(tx: Tx) -> Hotkeys {
        Hotkeys { system: system::Keys::new(tx), set: Vec::new() }
    }

    /// Use these shortcuts from now on. Returns what went wrong; the others work.
    pub fn apply(&mut self, map: &BTreeMap<String, String>) -> Vec<Fault> {
        let (wanted, mut bad) = read(map);
        let Some(sys) = &mut self.system else {
            if let Some(w) = wanted.first() {
                bad.push((w.name, t("key.unsupported").into()));
            }
            return bad;
        };
        for w in self.set.drain(..) {
            sys.remove(w.key);
        }
        for w in wanted {
            match sys.add(w.key) {
                Ok(()) => self.set.push(w),
                Err(No::Taken) => bad.push((w.name, about("key.taken", &w.text))),
                Err(No::Missing) => bad.push((w.name, about("key.missing", &w.text))),
                #[cfg(windows)]
                Err(No::Other(e)) => bad.push((w.name, tf("key.fails", &[("keys", &w.text), ("error", &e)]))),
            }
        }
        bad
    }

    pub fn what(&self, id: u32) -> Option<Shortcut> {
        self.set.iter().find(|w| w.key.id() == id).map(|w| w.what)
    }
}

/// Why the system does not give us a key.
enum No {
    Taken,
    #[cfg_attr(windows, allow(dead_code))]
    Missing,
    #[cfg(windows)]
    Other(String),
}

#[cfg(windows)]
mod system {
    use global_hotkey::{hotkey::{HotKey, Modifiers}, Error, GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};

    use super::No;
    use crate::model::{AppEvent, Tx};
    use crate::platform;

    pub struct Keys(GlobalHotKeyManager, Tx);

    impl Keys {
        pub fn new(tx: Tx) -> Option<Keys> {
            let m = GlobalHotKeyManager::new().ok()?;
            let ours = tx.clone();
            GlobalHotKeyEvent::set_event_handler(Some(move |e: GlobalHotKeyEvent| {
                if e.state == HotKeyState::Pressed {
                    let _ = tx.send_event(AppEvent::Hotkey(e.id));
                }
            }));
            Some(Keys(m, ours))
        }

        pub fn add(&mut self, key: HotKey) -> Result<(), No> {
            self.0.register(key).map_err(|e| match e {
                Error::AlreadyRegistered(_) => No::Taken,
                e => No::Other(e.to_string()),
            }).or_else(|no| {
                // (Windows has many with its own key, and gives them to nobody)
                let with = [(Modifiers::CONTROL, platform::CTRL), (Modifiers::ALT, platform::ALT), (Modifiers::SHIFT, platform::SHIFT)]
                    .into_iter().filter(|(m, _)| key.mods.contains(*m)).fold(0, |n, (_, b)| n | b);
                let ours = key.mods.contains(Modifiers::META) && platform::take_over(key.id(), &key.key.to_string(), with, &self.1);
                if ours { Ok(()) } else { Err(no) }
            })
        }

        pub fn remove(&mut self, key: HotKey) {
            if !platform::give_back(key.id()) {
                let _ = self.0.unregister(key);
            }
        }
    }
}

#[cfg(unix)]
mod system {
    use std::sync::{Arc, Mutex};

    use global_hotkey::hotkey::{Code, HotKey, Modifiers};
    use x11rb::connection::Connection;
    use x11rb::protocol::xproto::{ConnectionExt, GrabMode, ModMask};
    use x11rb::protocol::Event;
    use x11rb::rust_connection::RustConnection;

    use super::No;
    use crate::model::{AppEvent, Tx};

    struct Grab {
        code: u8,
        mods: u16,
        id: u32,
    }

    /// Asks for keys on the window's thread; a thread waits for them.
    pub struct Keys {
        conn: Arc<RustConnection>,
        root: u32,
        grabs: Arc<Mutex<Vec<Grab>>>,
    }

    /// Num Lock and Caps Lock count as held keys: ask for all their combinations.
    fn locks() -> [u16; 4] {
        let (num, caps) = (u16::from(ModMask::M2), u16::from(ModMask::LOCK));
        [0, num, caps, num | caps]
    }

    impl Keys {
        pub fn new(tx: Tx) -> Option<Keys> {
            std::env::var_os("DISPLAY")?;
            let (conn, screen) = x11rb::connect(None).ok()?;
            let root = conn.setup().roots.get(screen)?.root;
            let conn = Arc::new(conn);
            let grabs = Arc::new(Mutex::new(Vec::<Grab>::new()));
            let (c, g) = (conn.clone(), grabs.clone());
            std::thread::Builder::new().name("hotkeys".into()).spawn(move || {
                let held = u16::from(ModMask::SHIFT | ModMask::CONTROL | ModMask::M1 | ModMask::M4);
                let mut released = (0u8, 0u32);
                while let Ok(e) = c.wait_for_event() {
                    match e {
                        // a held key repeats as release and press at the same moment
                        Event::KeyRelease(k) => released = (k.detail, k.time),
                        Event::KeyPress(k) if released != (k.detail, k.time) => {
                            let mods = u16::from(k.state) & held;
                            let id = g.lock().ok().and_then(|g| g.iter().find(|g| (g.code, g.mods) == (k.detail, mods)).map(|g| g.id));
                            if id.is_some_and(|id| tx.send_event(AppEvent::Hotkey(id)).is_err()) {
                                return;
                            }
                        }
                        _ => {}
                    }
                }
            }).ok()?;
            Some(Keys { conn, root, grabs })
        }

        pub fn add(&mut self, key: HotKey) -> Result<(), No> {
            let code = keysym(key.key).and_then(|s| self.code(s)).ok_or(No::Missing)?;
            let mut mods = 0;
            for (m, x) in [(Modifiers::SHIFT, ModMask::SHIFT), (Modifiers::CONTROL, ModMask::CONTROL),
                           (Modifiers::ALT, ModMask::M1), (Modifiers::META, ModMask::M4)] {
                if key.mods.contains(m) {
                    mods |= u16::from(x);
                }
            }
            for l in locks() {
                let ok = self.conn.grab_key(false, self.root, ModMask::from(mods | l), code, GrabMode::ASYNC, GrabMode::ASYNC)
                    .is_ok_and(|c| c.check().is_ok());
                if !ok {
                    self.ungrab(code, mods);
                    return Err(No::Taken);
                }
            }
            if let Ok(mut g) = self.grabs.lock() {
                g.push(Grab { code, mods, id: key.id() });
            }
            Ok(())
        }

        pub fn remove(&mut self, key: HotKey) {
            let Ok(mut g) = self.grabs.lock() else { return };
            let Some(i) = g.iter().position(|g| g.id == key.id()) else { return };
            let old = g.remove(i);
            drop(g);
            self.ungrab(old.code, old.mods);
        }

        fn ungrab(&self, code: u8, mods: u16) {
            for l in locks() {
                if let Ok(c) = self.conn.ungrab_key(code, self.root, ModMask::from(mods | l)) {
                    c.ignore_error();
                }
            }
            let _ = self.conn.flush();
        }

        fn code(&self, keysym: u32) -> Option<u8> {
            let s = self.conn.setup();
            let map = self.conn.get_keyboard_mapping(s.min_keycode, s.max_keycode - s.min_keycode + 1).ok()?.reply().ok()?;
            let i = map.keysyms.chunks(map.keysyms_per_keycode.max(1) as usize).position(|k| k.contains(&keysym))?;
            Some(s.min_keycode + i as u8)
        }
    }

    /// X11's number for a key.
    pub(super) fn keysym(key: Code) -> Option<u32> {
        let name = key.to_string();
        if let Some(c) = name.strip_prefix("Key").or(name.strip_prefix("Digit")).and_then(|c| c.bytes().next()) {
            return Some(c.to_ascii_lowercase() as u32); // the same numbers as ASCII
        }
        if let Some(n) = name.strip_prefix('F').and_then(|n| n.parse::<u32>().ok()) {
            return (1..=24).contains(&n).then_some(0xffbd + n);
        }
        Some(match key {
            Code::Space => 0x20,
            Code::Quote => 0x27,
            Code::Comma => 0x2c,
            Code::Minus => 0x2d,
            Code::Period => 0x2e,
            Code::Slash => 0x2f,
            Code::Semicolon => 0x3b,
            Code::Equal => 0x3d,
            Code::BracketLeft => 0x5b,
            Code::Backslash => 0x5c,
            Code::BracketRight => 0x5d,
            Code::Backquote => 0x60,
            Code::Backspace => 0xff08,
            Code::Tab => 0xff09,
            Code::Enter => 0xff0d,
            Code::Escape => 0xff1b,
            Code::Home => 0xff50,
            Code::ArrowLeft => 0xff51,
            Code::ArrowUp => 0xff52,
            Code::ArrowRight => 0xff53,
            Code::ArrowDown => 0xff54,
            Code::PageUp => 0xff55,
            Code::PageDown => 0xff56,
            Code::End => 0xff57,
            Code::Insert => 0xff63,
            Code::Delete => 0xffff,
            Code::Pause => 0xff13,
            Code::ScrollLock => 0xff14,
            Code::PrintScreen => 0xff61,
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map(v: &[(&str, &str)]) -> BTreeMap<String, String> {
        v.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect()
    }

    #[test]
    fn reads_and_round_trips() {
        for s in ["Ctrl+Alt+N", "ctrl + shift + space", "Super+F5", "F9", "Alt+1", "Insert", "Pause", "Super+Q", "Shift+PrintScreen"] {
            let (good, bad) = read(&map(&[("toggle_pin", s)]));
            assert!(bad.is_empty(), "{s}: {bad:?}");
            assert_eq!(good[0].key.to_string().parse::<HotKey>().unwrap(), good[0].key, "{s}");
        }
        assert_eq!(read(&map(&[])).0[0].text, "Ctrl+Alt+N", "the usual one when the file has none");
        assert!(read(&map(&[("toggle_pin", ""), ("capture", ""), ("search", "")])).0.is_empty(), "off");
    }

    #[test]
    fn a_bad_one_leaves_the_others() {
        for s in ["Ctrl+Nonsense", "Ctrl+", "N", "Shift+A", "Space", "Shift+Enter", "Find", "Ctrl+Alt+N"] {
            let (good, bad) = read(&map(&[("toggle_pin", "Ctrl+Alt+N"), ("open_notch", s), ("capture", ""), ("search", ""), ("open_moon", "?")]));
            assert_eq!((good.len(), bad.len()), (1, 1), "{s}: {bad:?}");
            assert_eq!(good[0].what, Shortcut::TogglePin);
        }
    }

    #[cfg(unix)]
    #[test]
    fn x11_numbers() {
        use global_hotkey::hotkey::Code;
        assert_eq!([Code::KeyN, Code::Digit7, Code::F1, Code::F12, Code::Fn].map(system::keysym),
                   [Some(0x6e), Some(0x37), Some(0xffbe), Some(0xffc9), None]);
    }
}
