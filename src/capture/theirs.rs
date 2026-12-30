//! Pictures of the screen that Windows takes itself (Win+Shift+S, Win+PrtSc): the pill shows them, too. They are on
//! the clipboard, or in the folder for them, or both one after the other.
//!
//! The number of the last copy and the folder's date are looked at, which costs next to nothing. The clipboard is only
//! read when Windows' own tool for this was in front just before.

use std::collections::HashSet;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use tiny_skia::Pixmap;

use super::{open, small, Picture};
use crate::model::{AppEvent, Tx};

const GLANCE: Duration = Duration::from_millis(350);
/// Copied and saved within this time is one picture.
const PAIR: Duration = Duration::from_millis(1800);
/// So long after Windows' tool was in front what is copied is from it.
const FROM_IT: Duration = Duration::from_secs(4);
/// One that nobody has saved is kept for so long, to be dragged or edited.
const OLD: Duration = Duration::from_secs(3600);
/// Windows' tools for pictures of the screen.
const TOOLS: [&str; 3] = ["snippingtool.exe", "screenclippinghost.exe", "screensketch.exe"];

/// Those that we have saved ourselves.
static OWN: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

pub fn is_ours(path: &Path) {
    let mut all = OWN.lock().unwrap_or_else(|e| e.into_inner());
    all.push(path.into());
    if all.len() > 20 {
        all.remove(0);
    }
}

/// Looks until it is dropped.
pub struct Watch(Arc<AtomicBool>);

impl Drop for Watch {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

impl Watch {
    /// Sends `AppEvent::Captured`.
    pub fn start(tx: Tx) -> Watch {
        let over = Arc::new(AtomicBool::new(false));
        let ends = over.clone();
        let _ = std::thread::Builder::new().name("screenshots".into()).spawn(move || run(&ends, &tx));
        Watch(over)
    }
}

fn run(over: &AtomicBool, tx: &Tx) {
    crate::control::prepare_thread();
    let folder = system::folder();
    let (mut last, mut tool, mut pair) = (system::copies(), None::<Instant>, Pair::default());
    let mut files = Files::new(&folder);
    while !over.load(Ordering::Relaxed) {
        std::thread::sleep(GLANCE);
        let now = Instant::now();
        if system::in_front().is_some_and(|p| TOOLS.contains(&p.as_str())) {
            tool = Some(now);
        }
        let copies = system::copies();
        let copied = std::mem::replace(&mut last, copies) != copies;
        if copied && (tool.is_some_and(|t| now < t + FROM_IT) || system::who_copied().is_some_and(|p| TOOLS.contains(&p.as_str()))) {
            if let Some(image) = system::picture() {
                pair.copied(image, now);
            }
        }
        for path in files.new_ones(&folder) {
            if OWN.lock().unwrap_or_else(|e| e.into_inner()).contains(&path) {
                continue;
            }
            // (it may still be written)
            let read = (0..8).find_map(|i| {
                std::thread::sleep(Duration::from_millis(if i == 0 { 0 } else { 150 }));
                open(&path).ok()
            });
            if let Some(p) = read {
                pair.saved(p, now);
            }
        }
        if let Some(p) = pair.ready(Instant::now()) {
            if tx.send_event(AppEvent::Captured(Ok(p))).is_err() {
                return;
            }
        }
    }
}

/// One picture that comes in two ways.
#[derive(Default)]
struct Pair {
    copied: Option<(Pixmap, Instant)>,
    saved: Option<Picture>,
    /// The size of the last one that was told, and when it came.
    told: Option<((u32, u32), Instant)>,
}

impl Pair {
    fn was_told(&self, size: (u32, u32), now: Instant) -> bool {
        self.told.is_some_and(|(s, t)| s == size && now < t + PAIR * 2)
    }

    fn copied(&mut self, image: Pixmap, now: Instant) {
        if !self.was_told((image.width(), image.height()), now) {
            self.copied = Some((image, now));
        }
    }

    fn saved(&mut self, p: Picture, now: Instant) {
        if !self.was_told((p.image.width(), p.image.height()), now) {
            self.saved = Some(p);
        }
    }

    fn ready(&mut self, now: Instant) -> Option<Picture> {
        let size = |p: &Pixmap| (p.width(), p.height());
        let p = if let Some(p) = self.saved.take() {
            let copied = self.copied.take_if(|c| size(&c.0) == size(&p.image)).is_some();
            Picture { copied, theirs: true, ..p }
        } else {
            let (image, _) = self.copied.take_if(|c| now >= c.1 + PAIR)?;
            for_now(image)?
        };
        self.told = Some((size(&p.image), now));
        Some(p)
    }
}

/// Which files are there.
struct Files {
    known: HashSet<OsString>,
    date: Option<SystemTime>,
}

impl Files {
    fn new(folder: &Path) -> Files {
        Files { known: names(folder), date: date(folder) }
    }

    fn new_ones(&mut self, folder: &Path) -> Vec<PathBuf> {
        let now = date(folder);
        if std::mem::replace(&mut self.date, now) == now {
            return Vec::new();
        }
        let all = names(folder);
        let new = all.difference(&self.known).map(|n| folder.join(n)).filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("png"))).collect();
        self.known = all;
        new
    }
}

fn date(folder: &Path) -> Option<SystemTime> {
    std::fs::metadata(folder).ok()?.modified().ok()
}

fn names(folder: &Path) -> HashSet<OsString> {
    std::fs::read_dir(folder).into_iter().flatten().flatten().map(|f| f.file_name()).collect()
}

/// Where those are that were only copied.
fn drafts() -> PathBuf {
    std::env::temp_dir().join("creative-island screenshots")
}

/// A file of it, for as long as somebody may want to drag or edit it.
fn for_now(image: Pixmap) -> Option<Picture> {
    let folder = drafts();
    forget(OLD);
    std::fs::create_dir_all(&folder).ok()?;
    let path = super::write_png(&image, &folder).ok()?;
    Some(Picture { small: Arc::new(small(&image)), image, path, copied: true, theirs: true, draft: true })
}

/// Those that nobody has saved go: all that are so old.
pub fn forget(old: Duration) {
    for f in std::fs::read_dir(drafts()).into_iter().flatten().flatten() {
        let age = f.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok());
        if age.is_none_or(|a| a >= old) {
            let _ = std::fs::remove_file(f.path());
        }
    }
}

/// Keep one after all: where the others are. Returns its file there.
pub fn save(draft: &Path) -> Result<PathBuf, String> {
    let (folder, name) = (system::folder(), draft.file_name().ok_or("no name")?);
    std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    let to = folder.join(name);
    is_ours(&to);
    if to.exists() {
        return Err(std::io::Error::from(std::io::ErrorKind::AlreadyExists).to_string());
    }
    std::fs::copy(draft, &to).map_err(|e| e.to_string())?;
    Ok(to)
}

mod system {
    use std::path::PathBuf;

    use tiny_skia::Pixmap;
    use windows::core::PWSTR;
    use windows::Win32::Foundation::{CloseHandle, HWND};
    use windows::Win32::System::Com::CoTaskMemFree;
    use windows::Win32::System::DataExchange::{GetClipboardOwner, GetClipboardSequenceNumber};
    use windows::Win32::System::Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION};
    use windows::Win32::UI::Shell::{FOLDERID_Screenshots, SHGetKnownFolderPath, KF_FLAG_DEFAULT};
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

    pub fn copies() -> u32 {
        unsafe { GetClipboardSequenceNumber() }
    }

    /// Where Windows puts them: people may have chosen another folder.
    pub fn folder() -> PathBuf {
        let known = unsafe {
            SHGetKnownFolderPath(&FOLDERID_Screenshots, KF_FLAG_DEFAULT, None).ok().and_then(|p| {
                let s = p.to_string().ok();
                CoTaskMemFree(Some(p.0 as *const _));
                s
            })
        };
        known.map_or_else(super::super::folder, PathBuf::from)
    }

    pub fn in_front() -> Option<String> {
        program(unsafe { GetForegroundWindow() })
    }

    pub fn who_copied() -> Option<String> {
        program(unsafe { GetClipboardOwner() }.ok()?)
    }

    /// The name of its file, in small letters.
    fn program(h: HWND) -> Option<String> {
        let (mut pid, mut path) = (0, [0u16; 512]);
        let mut n = path.len() as u32;
        // SAFETY: `path` has room for `n` letters, and the handle is closed again.
        unsafe {
            GetWindowThreadProcessId(h, Some(&mut pid));
            let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
            let got = QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(path.as_mut_ptr()), &mut n);
            let _ = CloseHandle(p);
            got.ok()?;
        }
        String::from_utf16_lossy(&path[..n as usize]).rsplit('\\').next().map(str::to_lowercase)
    }

    pub fn picture() -> Option<Pixmap> {
        // (the one who copies may still have it open)
        let img = (0..6).find_map(|i| {
            std::thread::sleep(std::time::Duration::from_millis(if i == 0 { 0 } else { 60 }));
            arboard::Clipboard::new().ok()?.get_image().ok()
        })?;
        let mut data = img.bytes.into_owned();
        data.chunks_exact_mut(4).for_each(|c| c[3] = 255);
        Pixmap::from_vec(data, tiny_skia::IntSize::from_wh(img.width as u32, img.height as u32)?)
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::picture;
    use super::*;

    fn saved(w: u32, h: u32) -> Picture {
        let image = picture(w, h);
        Picture { path: "x.png".into(), small: Arc::new(small(&image)), image, copied: false, theirs: false, draft: false }
    }

    #[test]
    fn one_picture_is_told_once() {
        let (t, ms) = (Instant::now(), Duration::from_millis(1));
        // copied, and then saved
        let mut p = Pair::default();
        p.copied(picture(40, 30), t);
        assert!(p.ready(t + 300 * ms).is_none(), "it may be saved in a moment");
        p.saved(saved(40, 30), t + 700 * ms);
        let got = p.ready(t + 700 * ms).unwrap();
        assert!(got.copied && got.theirs && !got.draft);
        assert!(p.ready(t + 5000 * ms).is_none());
        // the other way round
        let mut p = Pair::default();
        p.saved(saved(40, 30), t);
        assert!(!p.ready(t).unwrap().copied);
        p.copied(picture(40, 30), t + 900 * ms);
        assert!(p.ready(t + 4000 * ms).is_none());
        // two of different sizes are two; and so are two of the same one after the other
        p.saved(saved(50, 30), t + 1000 * ms);
        assert!(p.ready(t + 1000 * ms).is_some());
        p.saved(saved(50, 30), t + 9000 * ms);
        assert!(p.ready(t + 9000 * ms).is_some());
    }

    #[test]
    fn only_new_pictures_count() {
        let d = crate::store::TestDir::new("theirs");
        std::fs::write(d.0.join("old.png"), b"x").unwrap();
        let mut f = Files::new(&d.0);
        assert!(f.new_ones(&d.0).is_empty());
        std::thread::sleep(Duration::from_millis(30));
        std::fs::write(d.0.join("new.PNG"), b"x").unwrap();
        std::fs::write(d.0.join("note.txt"), b"x").unwrap();
        assert_eq!(f.new_ones(&d.0), [d.0.join("new.PNG")]);
        assert!(f.new_ones(&d.0).is_empty());
    }
}
