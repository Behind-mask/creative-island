//! A look into a file without opening it: a picture of it, or how its text begins.

use std::io::Read;
use std::path::{Path, PathBuf};

use tiny_skia::Pixmap;

use crate::model::{AppEvent, Tx};

/// So much of a text is read; so many lines of it, and letters of each, are shown.
const READS: u64 = 32 * 1024;
const LINES: usize = 40;
const LONG: usize = 160;
/// The picture's sides at most (pixels).
const SIDES: (u32, u32) = (960, 720);

#[derive(Default)]
pub struct Peek {
    pub picture: Option<Pixmap>,
    /// Line by line.
    pub text: Vec<String>,
    /// How large it is, and from when.
    pub about: String,
}

impl std::fmt::Debug for Peek {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "Peek({} lines, {})", self.text.len(), self.picture.is_some())
    }
}

/// Sends `AppEvent::Peek`.
pub fn ask(file: PathBuf, tx: Tx) {
    let _ = std::thread::Builder::new().name("preview".into()).spawn(move || {
        crate::control::prepare_thread();
        let p = look(&file);
        let _ = tx.send_event(AppEvent::Peek(file, Box::new(p)));
    });
}

/// What is only in the cloud stays there: to read it would fetch it.
#[cfg(windows)]
fn is_here(m: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    // OFFLINE, RECALL_ON_OPEN, RECALL_ON_DATA_ACCESS
    m.file_attributes() & (0x1000 | 0x4_0000 | 0x40_0000) == 0
}
#[cfg(unix)]
fn is_here(_: &std::fs::Metadata) -> bool {
    true
}

pub fn look(file: &Path) -> Peek {
    let Ok(m) = std::fs::metadata(file) else { return Peek::default() };
    let day = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|t| crate::i18n::date(&crate::days::date(t.as_secs_f64())));
    let size = m.is_file().then(|| crate::shelf::size_text(m.len()));
    let about = size.into_iter().chain(day).collect::<Vec<_>>().join(" · ");
    let here = is_here(&m);
    if m.is_dir() {
        let mut text: Vec<String> = std::fs::read_dir(file).into_iter().flatten().flatten().take(400).map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| !n.starts_with('.') && n != "desktop.ini").collect();
        text.sort_by_key(|n| n.to_lowercase());
        text.truncate(LINES);
        return Peek { text, about, picture: None };
    }
    // (others may never end)
    if !m.is_file() {
        return Peek { about, ..Peek::default() };
    }
    let text = if here { begins(file) } else { Vec::new() };
    Peek { picture: if text.is_empty() { picture(file, here) } else { None }, text, about }
}

/// The first lines, if it is a text.
fn begins(file: &Path) -> Vec<String> {
    let mut b = Vec::new();
    if std::fs::File::open(file).and_then(|f| f.take(READS).read_to_end(&mut b)).is_err() || b.contains(&0) || b.starts_with(b"%PDF") || b.starts_with(b"{\\rtf") {
        return Vec::new();
    }
    let s = match std::str::from_utf8(&b) {
        Ok(s) => s,
        // (cut within a letter)
        Err(e) if e.error_len().is_none() => std::str::from_utf8(&b[..e.valid_up_to()]).unwrap_or(""),
        Err(_) => return Vec::new(),
    };
    let s = s.trim_start_matches('\u{feff}');
    if s.trim().is_empty() {
        return Vec::new();
    }
    s.lines().take(LINES).map(|l| l.replace('\t', "    ").chars().filter(|c| !c.is_control()).take(LONG).collect()).collect()
}

/// What the Explorer shows for it, or its icon.
#[cfg(windows)]
fn picture(file: &Path, here: bool) -> Option<Pixmap> {
    let item = crate::shell::imp::item(&file.to_string_lossy())?;
    crate::notify::thumbnail_of(&item, SIDES, here).or_else(|| crate::notify::icon_of(&item, 256))
}

#[cfg(unix)]
fn picture(file: &Path, _: bool) -> Option<Pixmap> {
    let img = image::ImageReader::open(file).ok()?.with_guessed_format().ok()?.decode().ok()?;
    let img = if img.width() > SIDES.0 || img.height() > SIDES.1 { img.thumbnail(SIDES.0, SIDES.1) } else { img }.to_rgba8();
    crate::model::picture_of(&img, img.width(), img.height())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texts_and_others() {
        crate::control::prepare_thread();
        let dir = std::env::temp_dir().join(format!("creative-island-peek-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("inner")).unwrap();
        let file = |name: &str, b: &[u8]| {
            std::fs::write(dir.join(name), b).unwrap();
            look(&dir.join(name))
        };
        assert_eq!(file("a.txt", "\u{feff}one\r\n\ttwo\n".as_bytes()).text, ["one", "    two"]);
        assert_eq!(file("long.txt", &"é".repeat(READS as usize)[1 - 1..].as_bytes()[..READS as usize + 1]).text.len(), 1, "cut within a letter");
        assert_eq!(file("many.txt", "x\n".repeat(500).as_bytes()).text.len(), LINES);
        for (name, b) in [("b.bin", &b"a\0b"[..]), ("c.pdf", b"%PDF-1.7 text"), ("d.dat", b"\xff\xfe\xfd"), ("e.txt", b" \n ")] {
            assert!(file(name, b).text.is_empty(), "{name}");
        }
        assert_eq!(look(&dir).text, ["a.txt", "b.bin", "c.pdf", "d.dat", "e.txt", "inner", "long.txt", "many.txt"]);
        let mut pm = Pixmap::new(40, 20).unwrap();
        pm.fill(tiny_skia::Color::from_rgba8(200, 30, 30, 255));
        let p = file("p.png", &pm.encode_png().unwrap()).picture.unwrap();
        // (the Explorer may give it larger)
        assert!((p.width() as f32 / p.height() as f32 - 2.0).abs() < 0.2 || p.width() == p.height(), "{}x{}", p.width(), p.height());
        assert!(look(&dir.join("none")).about.is_empty());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
