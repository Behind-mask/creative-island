//! What was copied lately. It is only in memory and only while the setting is on: never in a
//! message, and never in a file but for favourites, which somebody has asked us to keep. What a
//! password manager marks as secret is not read at all.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Instant;

use serde::{Deserialize, Serialize};
use tiny_skia::Pixmap;

use crate::draw::{hex_rgb, Rgb};
use crate::model::{picture_of, AppEvent, Tx};
use crate::store::Store;

const KEPT: usize = 40;
const LONGEST: usize = 100_000; // bytes; more is not a thing to paste twice
/// All pictures together (bytes). The latest is kept in any case.
const ROOM: usize = 64 << 20;
/// So many favourites, so that they stay a list one can look through.
const FAVOURITES: usize = 60;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Text,
    Link,
    Colour,
    Code,
    Picture,
}

/// A picture that was copied.
#[derive(Debug, PartialEq)]
pub struct Picture {
    pub png: Vec<u8>,
    /// To be shown in the list.
    pub small: Pixmap,
    pub size: (u32, u32),
    /// Of its pixels: the same picture is not always the same PNG.
    mark: u64,
}

impl Picture {
    pub fn of(png: Vec<u8>) -> Option<Picture> {
        let img = pixels(&png)?;
        Picture::from(&img, png)
    }

    /// As it comes from a system that has no PNG of it.
    #[cfg(windows)]
    pub fn of_pixels(img: &image::RgbaImage) -> Option<Picture> {
        let mut png = std::io::Cursor::new(Vec::new());
        img.write_to(&mut png, image::ImageFormat::Png).ok()?;
        Picture::from(img, png.into_inner())
    }

    fn same(&self, o: &Picture) -> bool {
        (self.mark, self.size) == (o.mark, o.size)
    }

    fn about(&self) -> String {
        format!("{} × {}", self.size.0, self.size.1)
    }

    fn from(img: &image::RgbaImage, png: Vec<u8>) -> Option<Picture> {
        let (w, h) = img.dimensions();
        let part = (192.0 / w as f32).min(128.0 / h as f32).min(1.0);
        let side = |all: u32| ((all as f32 * part).round() as u32).max(1);
        // (a favourite's file is called by it, so it is to stay the same in every version)
        let mark = img.as_raw().chunks(8).fold(0xcbf2_9ce4_8422_2325_u64, |h, c| {
            let mut eight = [0; 8];
            eight[..c.len()].copy_from_slice(c);
            (h ^ u64::from_le_bytes(eight)).wrapping_mul(0x9e37_79b9_7f4a_7c15).rotate_left(29)
        });
        Some(Picture { small: picture_of(img, side(w), side(h))?, png, size: (w, h), mark })
    }
}

/// What a PNG shows. One that would take far too much memory is left alone.
pub fn pixels(png: &[u8]) -> Option<image::RgbaImage> {
    let mut r = image::ImageReader::with_format(std::io::Cursor::new(png), image::ImageFormat::Png);
    let mut most = image::Limits::default();
    (most.max_image_width, most.max_image_height, most.max_alloc) = (Some(16384), Some(16384), Some(256 << 20));
    r.limits(most);
    Some(r.decode().ok()?.to_rgba8())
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
    pub picture: Option<Arc<Picture>>,
    /// A favourite: it stays, also when the program ends.
    pub kept: bool,
}

/// Which ones to show.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Only {
    #[default]
    All,
    Of(Kind),
    Kept,
}

impl Only {
    /// All of them, and what they are called.
    pub const EACH: [(Only, &'static str); 7] = [
        (Only::All, "clip.all"), (Only::Kept, "clip.kept"), (Only::Of(Kind::Text), "clip.text"), (Only::Of(Kind::Link), "clip.links"),
        (Only::Of(Kind::Picture), "clip.pictures"), (Only::Of(Kind::Colour), "clip.colours"), (Only::Of(Kind::Code), "clip.code"),
    ];

    pub fn fits(self, c: &Copied) -> bool {
        match self {
            Only::All => true,
            Only::Of(k) => c.kind == k,
            Only::Kept => c.kept,
        }
    }
}

/// A favourite as it is saved.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Favourite {
    pub text: String,
    /// The file beside `clips.json` that has the picture.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub picture: String,
}

#[derive(Default)]
pub struct History {
    pub on: bool,
    /// The latest first.
    pub items: VecDeque<Copied>,
    next: u64,
    file: Store<Vec<Favourite>>,
    /// Where the pictures among them are. None: nowhere, in tests.
    folder: Option<PathBuf>,
    /// Those that are still to be read, by `read_kept`: `picture_is` takes them.
    pub to_read: Vec<PathBuf>,
}

fn name_of(p: &Picture) -> String {
    format!("{:016x}-{}x{}.png", p.mark, p.size.0, p.size.1)
}

impl History {
    pub fn load(&mut self, file: Store<Vec<Favourite>>, folder: PathBuf) {
        (self.file, self.folder) = (file, Some(folder));
        // (at the start it is on before the files are there)
        if self.on {
            self.bring_back();
        }
    }

    pub fn file(&mut self) -> &mut Store<Vec<Favourite>> {
        &mut self.file
    }

    pub fn turn(&mut self, on: bool) {
        if std::mem::replace(&mut self.on, on) != on {
            (self.items, self.to_read) = Default::default();
            if on {
                self.bring_back();
            }
        }
    }

    /// The favourites from the file, behind what was copied since.
    fn bring_back(&mut self) {
        for f in self.file.get().clone() {
            // (a name alone, never a way to somewhere else)
            let own = !f.picture.contains(['/', '\\', ':']) && f.picture.ends_with(".png");
            match &self.folder {
                _ if f.picture.is_empty() => match self.items.iter_mut().find(|c| c.picture.is_none() && c.text == f.text) {
                    Some(c) => c.kept = true,
                    None => {
                        self.next += 1;
                        self.items.push_back(Copied { id: self.next, kind: kind(&f.text), text: f.text, picture: None, kept: true });
                    }
                },
                Some(d) if own => self.to_read.push(d.join(&f.picture)),
                _ => {}
            }
        }
    }

    /// A favourite from an earlier time. It goes behind what was copied since.
    pub fn picture_is(&mut self, p: Arc<Picture>) {
        if !self.on {
            return;
        }
        if let Some(c) = self.items.iter_mut().find(|c| c.picture.as_ref().is_some_and(|o| o.same(&p))) {
            c.kept = true;
            return;
        }
        self.next += 1;
        self.items.push_back(Copied { id: self.next, kind: Kind::Picture, text: p.about(), picture: Some(p), kept: true });
    }

    /// Make it a favourite, or no longer one. False: there are too many, or it can't be written.
    pub fn keep(&mut self, id: u64, on: bool) -> bool {
        let many = self.items.iter().filter(|c| c.kept).count();
        let Some(c) = self.items.iter_mut().find(|c| c.id == id) else { return true };
        if c.kept == on {
            return true;
        }
        if on && many >= FAVOURITES {
            return false;
        }
        c.kept = on;
        let picture = c.picture.clone();
        let one = Favourite { text: if picture.is_some() { String::new() } else { c.text.clone() }, picture: picture.as_ref().map(|p| name_of(p)).unwrap_or_default() };
        if let (Some(p), Some(d)) = (&picture, &self.folder) {
            let path = d.join(name_of(p));
            if on {
                if let Err(e) = crate::store::write_atomic(&path, &p.png, true) {
                    eprintln!("creative-island: {}: {e}", path.display());
                    c.kept = false;
                    return false;
                }
            } else {
                let _ = std::fs::remove_file(path);
            }
        }
        self.file.change(Instant::now(), |all| {
            all.retain(|f| *f != one);
            if on {
                all.insert(0, one);
            }
        });
        self.make_room();
        true
    }

    pub fn add(&mut self, text: String) {
        if !self.on || text.trim().is_empty() || text.len() > LONGEST {
            return;
        }
        // the same once more only moves up
        if !self.moves_up(|c| c.picture.is_none() && c.text == text) {
            self.put(kind(&text), text, None);
        }
    }

    fn moves_up(&mut self, is: impl Fn(&Copied) -> bool) -> bool {
        let one = self.items.iter().position(is).and_then(|i| self.items.remove(i));
        one.map(|c| self.items.push_front(c)).is_some()
    }

    pub fn add_picture(&mut self, p: Arc<Picture>) {
        if !self.on {
            return;
        }
        if !self.moves_up(|c| c.picture.as_ref().is_some_and(|o| o.same(&p))) {
            self.put(Kind::Picture, p.about(), Some(p));
        }
    }

    fn put(&mut self, kind: Kind, text: String, picture: Option<Arc<Picture>>) {
        self.next += 1;
        self.items.push_front(Copied { id: self.next, kind, text, picture, kept: false });
        self.make_room();
    }

    /// The oldest ones go, but no favourites.
    fn make_room(&mut self) {
        let (mut n, mut all) = (0, 0);
        self.items.retain(|c| {
            if c.kept {
                return true;
            }
            n += 1;
            let size = c.picture.as_ref().map_or(0, |p| p.png.len());
            let first = all == 0;
            all += size;
            n <= KEPT && (size == 0 || first || all <= ROOM)
        });
    }

    /// Those with all of these words in them, the latest first.
    pub fn find(&self, words: &str, only: Only) -> impl Iterator<Item = &Copied> {
        let words: Vec<String> = words.to_lowercase().split_whitespace().map(String::from).collect();
        self.items.iter().filter(move |c| only.fits(c)).filter(move |c| {
            if words.is_empty() {
                return true;
            }
            // (a picture is found by what it is called in the list)
            let text = if c.picture.is_some() { format!("{} {}", crate::i18n::t("clip.picture"), c.text) } else { c.text.clone() }.to_lowercase();
            words.iter().all(|w| text.contains(w.as_str()))
        })
    }

    pub fn get(&self, id: u64) -> Option<&Copied> {
        self.items.iter().find(|c| c.id == id)
    }

    pub fn remove(&mut self, id: u64) {
        self.keep(id, false);
        self.items.retain(|c| c.id != id);
    }

    /// All but the favourites.
    pub fn clear(&mut self) {
        self.items.retain(|c| c.kept);
    }

    /// There is something that `clear` would take away.
    pub fn can_clear(&self) -> bool {
        self.items.iter().any(|c| !c.kept)
    }
}

/// Read these beside the app, the latest first.
pub fn read_kept(all: Vec<PathBuf>, tx: Tx) {
    if all.is_empty() {
        return;
    }
    let _ = std::thread::Builder::new().name("clips".into()).spawn(move || {
        for p in all {
            if let Some(p) = std::fs::read(p).ok().and_then(Picture::of) {
                let _ = tx.send_event(AppEvent::KeptPicture(Arc::new(p)));
            }
        }
    });
}

/// Tells of each text and picture that is copied, while `on`.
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
    use std::cell::Cell;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use x11rb::connection::Connection;
    use x11rb::protocol::xfixes::{ConnectionExt as _, SelectionEventMask};
    use x11rb::protocol::xproto::{Atom, AtomEnum, ConnectionExt, CreateWindowAux, EventMask, Property, Window, WindowClass};
    use x11rb::protocol::Event;
    use x11rb::rust_connection::RustConnection;

    use super::{Picture, LONGEST};
    use crate::model::{AppEvent, Tx};

    x11rb::atom_manager! {
        Atoms: AtomsCookie {
            CLIPBOARD, TARGETS, UTF8_STRING, INCR, ISLAND_COPY,
            PLAIN: b"text/plain;charset=utf-8",
            PNG: b"image/png",
            // what KeePassXC, KDE and others set on passwords
            HINT: b"x-kde-passwordManagerHint",
        }
    }

    /// A picture may be this large (bytes, as PNG).
    const LARGEST: usize = 32 << 20;
    /// So long a program may take to say anything.
    const PATIENCE: Duration = Duration::from_secs(1);
    /// And so long for all of a large one.
    const AT_MOST: Duration = Duration::from_secs(10);

    struct Reader {
        conn: RustConnection,
        root: Window,
        a: Atoms,
        /// Something else was copied while this was being read.
        again: Cell<bool>,
    }

    impl Reader {
        /// The clipboard in one of its forms. None: it has no such form, is longer than `most`, or
        /// the program does not answer.
        fn get(&self, target: Atom, most: usize) -> Option<(Vec<u8>, Vec<u32>)> {
            // (a window for each, so that late answers to an earlier question can't get into this one)
            let window = self.conn.generate_id().ok()?;
            self.conn.create_window(0, window, self.root, 0, 0, 1, 1, 0, WindowClass::INPUT_ONLY, 0, &CreateWindowAux::new().event_mask(EventMask::PROPERTY_CHANGE)).ok()?;
            let got = self.ask(window, target, most);
            let _ = self.conn.destroy_window(window);
            let _ = self.conn.flush();
            got
        }

        fn ask(&self, window: Window, target: Atom, most: usize) -> Option<(Vec<u8>, Vec<u32>)> {
            let (c, a) = (&self.conn, &self.a);
            let part = || c.get_property(true, window, a.ISLAND_COPY, AtomEnum::ANY, 0, most as u32 / 4 + 1).ok()?.reply().ok();
            c.convert_selection(window, a.CLIPBOARD, target, a.ISLAND_COPY, x11rb::CURRENT_TIME).ok()?;
            c.flush().ok()?;
            let start = Instant::now();
            let mut heard = start;
            // a large one comes in parts, each when the one before it is taken away; an empty one is the end
            let mut parts: Option<Vec<u8>> = None;
            loop {
                match c.poll_for_event().ok()? {
                    Some(Event::SelectionNotify(e)) if e.requestor == window => {
                        if e.property == x11rb::NONE {
                            return None;
                        }
                        let r = part()?;
                        if r.type_ != a.INCR {
                            let numbers = r.value32().map(Iterator::collect).unwrap_or_default();
                            return (r.bytes_after == 0 && r.value.len() <= most).then_some((r.value, numbers));
                        }
                        (parts, heard) = (Some(Vec::new()), Instant::now());
                    }
                    Some(Event::PropertyNotify(e)) if e.window == window && e.atom == a.ISLAND_COPY && e.state == Property::NEW_VALUE => {
                        // (before the answer: it is read when that comes)
                        let Some(all) = &mut parts else { continue };
                        let r = part()?;
                        if r.value.is_empty() {
                            return Some((parts?, Vec::new()));
                        }
                        if r.bytes_after > 0 || all.len() + r.value.len() > most {
                            return None;
                        }
                        all.extend(r.value);
                        heard = Instant::now();
                    }
                    Some(Event::XfixesSelectionNotify(_)) => self.again.set(true),
                    Some(_) => {}
                    None if heard.elapsed() > PATIENCE || start.elapsed() > AT_MOST => return None,
                    None => std::thread::sleep(Duration::from_millis(5)),
                }
            }
        }

        fn read(&self) -> Option<AppEvent> {
            let a = &self.a;
            let targets = self.get(a.TARGETS, LONGEST)?.1;
            if targets.contains(&a.HINT) {
                return None;
            }
            // (a table's cells are there as a picture, too: then the text is what is meant)
            if let Some(form) = [a.UTF8_STRING, a.PLAIN].into_iter().find(|f| targets.contains(f)) {
                let text = String::from_utf8(self.get(form, LONGEST)?.0).ok()?;
                if !text.trim().is_empty() {
                    return Some(AppEvent::Copied(text));
                }
            }
            if !targets.contains(&a.PNG) || self.again.get() {
                return None;
            }
            let png = self.get(a.PNG, LARGEST)?.0;
            // (not worth the work when there is something newer already)
            (!self.again.get()).then(|| Picture::of(png)).flatten().map(|p| AppEvent::CopiedPicture(Arc::new(p)))
        }
    }

    pub fn run(tx: &Tx, on: &AtomicBool) -> Result<(), Box<dyn std::error::Error>> {
        let (conn, screen) = x11rb::connect(None)?;
        let root = conn.setup().roots[screen].root;
        let a = Atoms::new(&conn)?.reply()?;
        conn.xfixes_query_version(5, 0)?.reply()?;
        conn.xfixes_select_selection_input(root, a.CLIPBOARD, SelectionEventMask::SET_SELECTION_OWNER)?;
        conn.flush()?;
        let r = Reader { conn, root, a, again: Cell::new(false) };
        // first what is there already
        loop {
            if on.load(Ordering::Relaxed) {
                let got = r.read();
                if r.again.take() {
                    // it may be of either program, and only the first was asked whether it is a secret
                    continue;
                }
                if got.is_some_and(|e| tx.send_event(e).is_err()) {
                    return Ok(());
                }
            }
            while !matches!(r.conn.wait_for_event()?, Event::XfixesSelectionNotify(_)) {}
        }
    }
}

#[cfg(windows)]
mod system {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;
    use std::time::Duration;

    use windows::core::{w, PCWSTR};
    use windows::Win32::Foundation::HGLOBAL;
    use windows::Win32::System::DataExchange::{
        CloseClipboard, GetClipboardData, GetClipboardSequenceNumber, IsClipboardFormatAvailable, OpenClipboard, RegisterClipboardFormatW,
    };
    use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};

    use super::Picture;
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

    fn read() -> Option<AppEvent> {
        let mut c = arboard::Clipboard::new().ok()?;
        if let Some(text) = c.get_text().ok().filter(|t| !t.trim().is_empty()) {
            return Some(AppEvent::Copied(text));
        }
        let img = c.get_image().ok()?;
        let img = image::RgbaImage::from_raw(img.width as u32, img.height as u32, img.bytes.into_owned())?;
        Picture::of_pixels(&img).map(|p| AppEvent::CopiedPicture(Arc::new(p)))
    }

    pub fn run(tx: &Tx, on: &AtomicBool) -> Result<(), Box<dyn std::error::Error>> {
        // (no copy has this number: what is there already is read, too)
        let mut last = 0;
        loop {
            let now = unsafe { GetClipboardSequenceNumber() };
            if std::mem::replace(&mut last, now) == now || !on.load(Ordering::Relaxed) || secret() {
                std::thread::sleep(EVERY);
                continue;
            }
            let Some(e) = read() else { continue };
            if tx.send_event(e).is_err() {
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

    fn png(w: u32, h: u32, c: u8) -> Vec<u8> {
        let mut out = std::io::Cursor::new(Vec::new());
        image::RgbaImage::from_pixel(w, h, image::Rgba([c, 90, 30, 255])).write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    #[test]
    fn pictures_beside_texts() {
        let mut h = History::default();
        let one = |c| Arc::new(Picture::of(png(400, 100, c)).unwrap());
        h.add_picture(one(1));
        assert!(h.items.is_empty(), "off");
        h.turn(true);
        h.add_picture(one(1));
        h.add("400 × 100".into());
        h.add_picture(one(2));
        h.add_picture(one(1));
        let kinds: Vec<_> = h.items.iter().map(|c| c.kind).collect();
        assert_eq!(kinds, [Kind::Picture, Kind::Picture, Kind::Text], "the same once more moves up");
        let p = h.items[0].picture.clone().unwrap();
        assert_eq!((p.size, p.small.width(), p.small.height()), ((400, 100), 192, 48));
        assert_eq!(pixels(&p.png).unwrap().get_pixel(0, 0).0, [1, 90, 30, 255]);
        assert!(Picture::of(b"no picture".to_vec()).is_none());

        // so many large ones do not fit
        for c in 10..14 {
            let p = Picture::of(png(4, 4, c)).unwrap();
            h.add_picture(Arc::new(Picture { png: vec![0; ROOM / 2], ..p }));
        }
        assert_eq!(h.items.iter().filter(|c| c.picture.is_some()).count(), 2);
        assert_eq!(h.items.len(), 3, "the text stays");
        let p = Picture::of(png(4, 4, 99)).unwrap();
        h.add_picture(Arc::new(Picture { png: vec![0; ROOM + 1], ..p }));
        assert_eq!((h.items.len(), h.items[0].kind), (2, Kind::Picture), "the latest is kept in any case");
    }

    /// Only favourites are ever in a file, and they are there after the next start.
    #[test]
    fn favourites_are_kept() {
        let d = crate::store::TestDir::new("clips");
        let new = |on: bool| {
            let mut h = History::default();
            h.load(Store::load_in(&d.0, "clips", 1, |_, v| v).0, d.0.join("clips"));
            h.turn(on);
            let pictures = std::mem::take(&mut h.to_read);
            (h, pictures)
        };
        let (mut h, none) = new(true);
        assert!(none.is_empty());
        h.add("a secret plan".into());
        h.add("my address".into());
        h.add_picture(Arc::new(Picture::of(png(40, 30, 7)).unwrap()));
        h.add("https://example.com".into());
        for i in [0, 1, 2] {
            let id = h.items[i].id;
            assert!(h.keep(id, true));
        }
        h.file().save().unwrap();
        let file = std::fs::read_to_string(d.0.join("clips.json")).unwrap();
        assert!(file.contains("my address") && !file.contains("secret"), "{file}");
        drop(h);

        let (mut h, pictures) = new(true);
        assert_eq!(h.items.iter().map(|c| (c.text.as_str(), c.kept)).collect::<Vec<_>>(), [("my address", true), ("https://example.com", true)]);
        assert_eq!(h.items[1].kind, Kind::Link);
        assert_eq!(pictures.len(), 1);
        let p = Arc::new(Picture::of(std::fs::read(&pictures[0]).unwrap()).unwrap());
        h.picture_is(p.clone());
        h.picture_is(p);
        assert_eq!((h.items.len(), h.items[2].kind, h.items[2].kept), (3, Kind::Picture, true));
        let back = h;
        // when the app starts it is on first, and the file comes after that; something may be copied already
        let mut h = History::default();
        h.turn(true);
        for s in ["just now", "my address"] {
            h.add(s.into());
        }
        h.load(Store::load_in(&d.0, "clips", 1, |_, v| v).0, d.0.join("clips"));
        assert_eq!(h.items.iter().map(|c| (c.text.as_str(), c.kept)).collect::<Vec<_>>(), [("my address", true), ("just now", false), ("https://example.com", true)]);
        assert_eq!(h.to_read, pictures);
        drop(h);
        let mut h = back;
        // off: nothing is shown, but what was to stay does; and it is gone when somebody says so
        h.turn(false);
        assert!(h.items.is_empty());
        h.turn(true);
        assert_eq!(h.to_read.len(), 1);
        h.picture_is(Arc::new(Picture::of(std::fs::read(&pictures[0]).unwrap()).unwrap()));
        let ids: Vec<u64> = h.items.iter().map(|c| c.id).collect();
        h.remove(ids[0]);
        h.keep(ids[1], false);
        h.remove(ids[2]);
        assert!(!pictures[0].exists());
        h.file().save().unwrap();
        drop(h);
        let (h, pictures) = new(true);
        assert!(h.items.is_empty() && pictures.is_empty());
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
        // a favourite stays, whatever comes
        let id = h.items[1].id;
        assert!(h.keep(id, true));
        for i in 0..100 {
            h.add(format!("later {i}"));
        }
        assert_eq!((h.items.len(), h.get(id).unwrap().text.as_str()), (KEPT + 1, "text 98"));
        h.add("text 98".into());
        assert!(h.items[0].id == id && h.items[0].kept, "copied again it is still one");
        assert_eq!(h.find("98 TEXT", Only::All).count(), 1);
        h.clear();
        assert_eq!(h.items.iter().map(|c| c.id).collect::<Vec<_>>(), [id]);
        h.turn(false);
        assert!(h.items.is_empty(), "off: nothing stays");
    }
}
