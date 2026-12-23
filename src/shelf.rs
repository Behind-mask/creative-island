//! Files put aside for a while. Only where they are is kept (shelf.json): nothing is copied,
//! and taking one off the shelf does nothing to the file.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::i18n::{decimal, tf};
use crate::store::Store;

const LOOK_EVERY: Duration = Duration::from_secs(3);
const MOST: usize = 200;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Folder,
    Picture,
    Sound,
    Film,
    Text,
    Archive,
    Other,
}

/// What kind of file it is, by its ending.
pub fn kind(path: &Path) -> Kind {
    let end = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    match end.as_str() {
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "svg" | "bmp" | "tif" | "tiff" | "heic" | "avif" | "ico" | "xcf" | "psd" => Kind::Picture,
        "mp3" | "ogg" | "oga" | "opus" | "wav" | "flac" | "m4a" | "aac" | "wma" | "mid" => Kind::Sound,
        "mp4" | "mkv" | "webm" | "mov" | "avi" | "m4v" | "wmv" | "mpg" | "mpeg" | "ogv" => Kind::Film,
        "txt" | "md" | "pdf" | "doc" | "docx" | "odt" | "rtf" | "xls" | "xlsx" | "ods" | "csv" | "ppt" | "pptx" | "odp" | "epub" | "html" | "json" | "xml" => Kind::Text,
        "zip" | "gz" | "tgz" | "xz" | "bz2" | "zst" | "7z" | "rar" | "tar" | "deb" | "rpm" | "iso" => Kind::Archive,
        _ => Kind::Other,
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub path: PathBuf,
    pub name: String,
    pub kind: Kind,
    /// Bytes; None for folders.
    pub size: Option<u64>,
    /// It was moved or deleted, or its disk is not there.
    pub missing: bool,
}

impl Item {
    fn look(path: &Path) -> Item {
        let about = std::fs::metadata(path);
        let folder = about.as_ref().is_ok_and(|m| m.is_dir());
        Item {
            name: path.file_name().map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned()),
            kind: if folder { Kind::Folder } else { kind(path) },
            size: about.as_ref().ok().filter(|m| m.is_file()).map(|m| m.len()),
            missing: about.is_err(),
            path: path.into(),
        }
    }
}

#[derive(Default)]
pub struct Shelf {
    file: Store<Vec<String>>,
    pub items: Vec<Item>,
    looked: Option<Instant>,
}

impl Shelf {
    pub fn load(&mut self, file: Store<Vec<String>>) {
        self.file = file;
        self.read(Instant::now());
    }

    pub fn file(&mut self) -> &mut Store<Vec<String>> {
        &mut self.file
    }

    /// See again which files are there. Returns whether anything is different.
    pub fn look(&mut self, now: Instant) -> bool {
        if self.looked.is_some_and(|t| now < t + LOOK_EVERY) {
            return false;
        }
        self.read(now)
    }

    fn read(&mut self, now: Instant) -> bool {
        self.looked = Some(now);
        let new: Vec<Item> = self.file.get().iter().map(|p| Item::look(Path::new(p))).collect();
        let changed = new != self.items;
        self.items = new;
        changed
    }

    /// Put a file on the shelf. False: it is there already, or can't be.
    pub fn add(&mut self, now: Instant, path: &Path) -> bool {
        let Some(p) = path.to_str().filter(|_| path.is_absolute()) else { return false };
        if self.file.get().iter().any(|o| o == p) || self.file.get().len() >= MOST {
            return false;
        }
        self.file.change(now, |all| all.push(p.into()));
        self.read(now);
        true
    }

    pub fn remove(&mut self, now: Instant, path: &Path) {
        self.file.change(now, |all| all.retain(|p| Path::new(p) != path));
        self.read(now);
    }

    pub fn clear(&mut self, now: Instant) {
        self.file.change(now, Vec::clear);
        self.read(now);
    }

    /// The files that are there, for a phone or another program.
    pub fn there(&self) -> impl Iterator<Item = &Item> {
        self.items.iter().filter(|i| !i.missing)
    }

    /// Bytes of all files (what is in folders is not counted).
    pub fn size(&self) -> u64 {
        self.items.iter().filter_map(|i| i.size).sum()
    }
}

/// "1.2 MB"
pub fn size_text(bytes: u64) -> String {
    let (mut v, mut unit) = (bytes as f64, 0);
    let units = ["size.b", "size.kb", "size.mb", "size.gb", "size.tb"];
    while v >= 999.5 && unit < units.len() - 1 {
        v /= 1000.0;
        unit += 1;
    }
    let v = if v < 10.0 && unit > 0 { (v * 10.0).round() / 10.0 } else { v.round() };
    tf(units[unit], &[("n", &decimal(v))])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::TestDir;

    #[test]
    fn kinds_and_sizes() {
        let k = |s: &str| kind(Path::new(s));
        assert_eq!([k("a.JPG"), k("b.tar.gz"), k("c.mp3"), k("d.mkv"), k("e.pdf"), k("f"), k(".png")],
                   [Kind::Picture, Kind::Archive, Kind::Sound, Kind::Film, Kind::Text, Kind::Other, Kind::Other]);
        assert_eq!([0, 999, 1000, 1234, 9_960_000, 12_345_678, 3_000_000_000].map(size_text), ["0 B", "999 B", "1 KB", "1.2 KB", "10 MB", "12 MB", "3 GB"]);
    }

    #[test]
    fn keeps_places_not_copies() {
        let d = TestDir::new("shelf");
        let now = Instant::now();
        let (a, sub) = (d.0.join("a b.txt"), d.0.join("folder"));
        std::fs::write(&a, "12345").unwrap();
        std::fs::create_dir(&sub).unwrap();
        let mut s = Shelf::default();
        assert!(s.add(now, &a) && s.add(now, &sub));
        assert!(!s.add(now, &a) && !s.add(now, Path::new("relative.txt")));
        assert_eq!((s.items.len(), s.size(), s.items[1].kind, s.items[1].size), (2, 5, Kind::Folder, None));
        // gone meanwhile: it stays on the shelf and says so
        std::fs::remove_file(&a).unwrap();
        assert!(!s.look(now), "not all the time");
        assert!(s.look(now + LOOK_EVERY));
        assert!(s.items[0].missing && s.items[0].size.is_none() && s.there().count() == 1);
        std::fs::write(&a, "123").unwrap();
        assert!(s.look(now + LOOK_EVERY * 2) && !s.items[0].missing);
        s.remove(now, &a);
        s.clear(now);
        assert!(s.items.is_empty() && a.exists() && sub.exists(), "the files are untouched");
    }
}
