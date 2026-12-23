//! What was copied lately. It is only in memory and only while the setting is on: never in a
//! file, never in a message. What a password manager marks as secret is not read at all.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use crate::draw::{hex_rgb, Rgb};
use crate::model::Tx;

const KEPT: usize = 40;
const LONGEST: usize = 100_000; // bytes; more is not a thing to paste twice

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Text,
    Link,
    Colour,
    Code,
}

/// The colour a text names: "#ff8800", "#f80" or "rgb(255, 136, 0)".
pub fn colour(s: &str) -> Option<Rgb> {
    let s = s.trim();
    if let Some(h) = s.strip_prefix('#') {
        let good = matches!(h.len(), 3 | 6 | 8) && h.chars().all(|c| c.is_ascii_hexdigit());
        let six: String = if h.len() == 3 { h.chars().flat_map(|c| [c, c]).collect() } else { h.chars().take(6).collect() };
        return good.then(|| hex_rgb(&six));
    }
    let small = s.to_ascii_lowercase();
    let inside = small.strip_prefix("rgba(").or(small.strip_prefix("rgb("))?.strip_suffix(')')?;
    let parts: Vec<f32> = inside.split([',', ' ', '/']).filter(|p| !p.is_empty()).map(|p| p.parse().ok()).collect::<Option<_>>()?;
    let fits = (3..=4).contains(&parts.len()) && parts[..3].iter().all(|v| (0.0..=255.0).contains(v));
    fits.then(|| (parts[0] / 255.0, parts[1] / 255.0, parts[2] / 255.0))
}

pub fn kind(text: &str) -> Kind {
    let s = text.trim();
    let small = s.to_lowercase();
    if colour(s).is_some() {
        return Kind::Colour;
    }
    let one = !s.contains(char::is_whitespace);
    if one && ["https://", "http://", "www.", "mailto:", "ftp://"].iter().any(|p| small.len() > p.len() && small.starts_with(p)) {
        return Kind::Link;
    }
    // signs that prose does not have, or a line that ends like one of a program
    let lines: Vec<&str> = s.lines().map(str::trim_end).filter(|l| !l.is_empty()).collect();
    let ends = lines.iter().filter(|l| l.ends_with([';', '{', '}', ')']) || l.ends_with("*/") || l.ends_with("/>")).count();
    let signs = ["=>", "->", "::", "();", "!=", "==", "&&", "</", "/>", "#include", "def ", "fn ", "function ", "const ", "let ", "import ", "SELECT ", "{\"", "${"];
    let found = signs.iter().filter(|w| s.contains(*w)).count();
    if ends * 2 > lines.len() && found > 0 || found >= 2 || lines.len() > 2 && ends * 2 > lines.len() {
        return Kind::Code;
    }
    Kind::Text
}

pub struct Copied {
    pub id: u64,
    pub text: String,
    pub kind: Kind,
}

#[derive(Default)]
pub struct History {
    pub on: bool,
    /// The latest first.
    pub items: VecDeque<Copied>,
    next: u64,
}

impl History {
    pub fn turn(&mut self, on: bool) {
        self.on = on;
        if !on {
            self.clear();
        }
    }

    pub fn add(&mut self, text: String) {
        if !self.on || text.trim().is_empty() || text.len() > LONGEST {
            return;
        }
        // the same once more only moves up
        self.items.retain(|c| c.text != text);
        self.next += 1;
        self.items.push_front(Copied { id: self.next, kind: kind(&text), text });
        self.items.truncate(KEPT);
    }

    pub fn get(&self, id: u64) -> Option<&Copied> {
        self.items.iter().find(|c| c.id == id)
    }

    pub fn remove(&mut self, id: u64) {
        self.items.retain(|c| c.id != id);
    }

    pub fn clear(&mut self) {
        self.items = VecDeque::new();
    }
}

/// Tells of each text that is copied, while `on`.
pub struct Watch {
    pub on: Arc<AtomicBool>,
}

impl Watch {
    pub fn start(tx: Tx) -> Watch {
        let on = Arc::new(AtomicBool::new(true));
        let mine = on.clone();
        let _ = std::thread::Builder::new().name("clipboard".into()).spawn(move || {
            if let Err(e) = system::run(&tx, &mine) {
                eprintln!("creative-island: can't follow the clipboard: {e}");
            }
        });
        Watch { on }
    }

    pub fn turn(&self, on: bool) {
        self.on.store(on, Ordering::Relaxed);
    }
}

#[cfg(unix)]
mod system {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::{Duration, Instant};

    use x11rb::connection::Connection;
    use x11rb::protocol::xfixes::{ConnectionExt as _, SelectionEventMask};
    use x11rb::protocol::xproto::{Atom, AtomEnum, ConnectionExt, CreateWindowAux, EventMask, Window, WindowClass};
    use x11rb::protocol::Event;
    use x11rb::rust_connection::RustConnection;

    use super::LONGEST;
    use crate::model::{AppEvent, Tx};

    x11rb::atom_manager! {
        Atoms: AtomsCookie {
            CLIPBOARD, TARGETS, UTF8_STRING, ISLAND_COPY,
            // what KeePassXC, KDE and others set on passwords
            HINT: b"x-kde-passwordManagerHint",
        }
    }

    struct Reader {
        conn: RustConnection,
        window: Window,
        a: Atoms,
    }

    impl Reader {
        /// The clipboard in one of its forms. None: it has no such form, or does not answer.
        fn get(&self, target: Atom) -> Option<(Vec<u8>, Vec<u32>)> {
            let c = &self.conn;
            c.convert_selection(self.window, self.a.CLIPBOARD, target, self.a.ISLAND_COPY, x11rb::CURRENT_TIME).ok()?;
            c.flush().ok()?;
            let until = Instant::now() + Duration::from_secs(1);
            loop {
                match c.poll_for_event().ok()? {
                    Some(Event::SelectionNotify(e)) if e.target == target => {
                        if e.property == x11rb::NONE {
                            return None;
                        }
                        let r = c.get_property(true, self.window, e.property, AtomEnum::ANY, 0, LONGEST as u32 / 4 + 1).ok()?.reply().ok()?;
                        // (very long ones come in parts, as INCR: those are not kept anyway)
                        let numbers = r.value32().map(Iterator::collect).unwrap_or_default();
                        return (r.type_ == target || r.type_ == u32::from(AtomEnum::ATOM)).then_some((r.value, numbers));
                    }
                    Some(_) => {}
                    None if Instant::now() > until => return None,
                    None => std::thread::sleep(Duration::from_millis(5)),
                }
            }
        }

        fn text(&self) -> Option<String> {
            let targets = self.get(self.a.TARGETS)?.1;
            if targets.contains(&self.a.HINT) || !targets.contains(&self.a.UTF8_STRING) {
                return None;
            }
            String::from_utf8(self.get(self.a.UTF8_STRING)?.0).ok()
        }
    }

    pub fn run(tx: &Tx, on: &AtomicBool) -> Result<(), Box<dyn std::error::Error>> {
        let (conn, screen) = x11rb::connect(None)?;
        let root = conn.setup().roots[screen].root;
        let a = Atoms::new(&conn)?.reply()?;
        let window = conn.generate_id()?;
        conn.create_window(0, window, root, 0, 0, 1, 1, 0, WindowClass::INPUT_ONLY, 0, &CreateWindowAux::new().event_mask(EventMask::PROPERTY_CHANGE))?;
        conn.xfixes_query_version(5, 0)?.reply()?;
        conn.xfixes_select_selection_input(window, a.CLIPBOARD, SelectionEventMask::SET_SELECTION_OWNER)?;
        conn.flush()?;
        let r = Reader { conn, window, a };
        loop {
            let e = r.conn.wait_for_event()?;
            if !matches!(e, Event::XfixesSelectionNotify(_)) || !on.load(Ordering::Relaxed) {
                continue;
            }
            if let Some(text) = r.text() {
                if tx.send_event(AppEvent::Copied(text)).is_err() {
                    return Ok(());
                }
            }
        }
    }
}

#[cfg(windows)]
mod system {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Duration;

    use windows::core::{w, PCWSTR};
    use windows::Win32::Foundation::HGLOBAL;
    use windows::Win32::System::DataExchange::{
        CloseClipboard, GetClipboardData, GetClipboardSequenceNumber, IsClipboardFormatAvailable, OpenClipboard, RegisterClipboardFormatW,
    };
    use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};

    use crate::model::{AppEvent, Tx};

    /// Asking for the number of the last copy costs nothing.
    const EVERY: Duration = Duration::from_millis(400);

    /// The marks password managers set for clipboard histories.
    fn secret() -> bool {
        let format = |name: PCWSTR| unsafe { RegisterClipboardFormatW(name) };
        let has = |f: u32| f != 0 && unsafe { IsClipboardFormatAvailable(f) }.is_ok();
        if has(format(w!("ExcludeClipboardContentFromMonitorProcessing"))) || has(format(w!("Clipboard Viewer Ignore"))) {
            return true;
        }
        let may = format(w!("CanIncludeInClipboardHistory"));
        if !has(may) {
            return false;
        }
        // its value is 0 when it may not
        // SAFETY: the memory is the clipboard's while it is open, and its size is looked at first.
        unsafe {
            if OpenClipboard(None).is_err() {
                return true;
            }
            let yes = GetClipboardData(may).ok().is_some_and(|h| {
                let h = HGLOBAL(h.0);
                let p = GlobalLock(h) as *const u32;
                let v = !p.is_null() && GlobalSize(h) >= 4 && p.read_unaligned() != 0;
                let _ = GlobalUnlock(h);
                v
            });
            let _ = CloseClipboard();
            !yes
        }
    }

    pub fn run(tx: &Tx, on: &AtomicBool) -> Result<(), Box<dyn std::error::Error>> {
        let mut last = unsafe { GetClipboardSequenceNumber() };
        loop {
            std::thread::sleep(EVERY);
            let now = unsafe { GetClipboardSequenceNumber() };
            if std::mem::replace(&mut last, now) == now || !on.load(Ordering::Relaxed) || secret() {
                continue;
            }
            let Ok(text) = arboard::Clipboard::new().and_then(|mut c| c.get_text()) else { continue };
            if tx.send_event(AppEvent::Copied(text)).is_err() {
                return Ok(());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds() {
        for (s, k) in [
            ("https://example.com/a?b=c", Kind::Link), ("www.example.com", Kind::Link), ("https://", Kind::Text), ("see https://a.b now", Kind::Text),
            ("#ff8800", Kind::Colour), ("#F80", Kind::Colour), (" #11223344 ", Kind::Colour), ("#12", Kind::Text), ("#hashtag", Kind::Text), ("rgb(255, 136, 0)", Kind::Colour),
            ("rgba(1,2,3,0.5)", Kind::Colour), ("rgb(300,0,0)", Kind::Text),
            ("fn main() {\n    println!(\"x\");\n}", Kind::Code), ("if (a != b && c) { return; }", Kind::Code), ("<div class=\"x\"></div><br />", Kind::Code), ("{\"a\": 1}", Kind::Code),
            ("Hello, how are you (today)?", Kind::Text), ("Dear all;\nlet us meet at 5.\nThanks", Kind::Text), ("日本語のテキスト", Kind::Text),
        ] {
            assert_eq!(kind(s), k, "{s}");
        }
        assert_eq!(colour("#f80"), colour("rgb(255 136 0)"));
    }

    #[test]
    fn keeps_the_latest_and_forgets() {
        let mut h = History::default();
        h.add("before it is on".into());
        assert!(h.items.is_empty());
        h.turn(true);
        for i in 0..100 {
            h.add(format!("text {i}"));
        }
        assert_eq!((h.items.len(), h.items[0].text.as_str()), (KEPT, "text 99"));
        h.add("text 90".into());
        assert_eq!((h.items.len(), h.items[0].text.as_str(), h.items[1].text.as_str()), (KEPT, "text 90", "text 99"));
        h.add("  \n".into());
        h.add("x".repeat(LONGEST + 1));
        assert_eq!(h.items[0].text, "text 90");
        h.remove(h.items[0].id);
        assert_eq!(h.items[0].text, "text 99");
        h.turn(false);
        assert!(h.items.is_empty(), "off: nothing stays");
    }
}
