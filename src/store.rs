//! Data the pages keep (tasks, water, starred cities...): one small JSON file each, in
//!   Linux   ~/.local/share/creative-island
//!   Windows %LOCALAPPDATA%\creative-island
//! A file is replaced in one step, so a crash or a power cut leaves the old or the new one.

use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

const EVERY: Duration = Duration::from_secs(1); // between two writes of one file
const RETRY: Duration = Duration::from_secs(10); // after a write that failed

pub fn data_dir() -> PathBuf {
    let var = |n: &str| std::env::var_os(n).map(PathBuf::from).filter(|p| p.is_absolute());
    let home = || var("HOME").unwrap_or_else(|| PathBuf::from("."));
    if cfg!(target_os = "windows") {
        var("LOCALAPPDATA").unwrap_or_else(home).join("creative-island")
    } else {
        var("XDG_DATA_HOME").unwrap_or_else(|| home().join(".local/share")).join("creative-island")
    }
}

/// Replace a file in one step. `private`: a new file can only be read by its owner; one
/// that exists keeps its permissions.
pub fn write_atomic(path: &Path, bytes: &[u8], private: bool) -> std::io::Result<()> {
    // a link (settings kept in a dotfiles folder, say) stays one: replace what it points to
    let path = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let dir = path.parent().ok_or(ErrorKind::InvalidInput)?;
    std::fs::create_dir_all(dir)?;
    let name = path.file_name().ok_or(ErrorKind::InvalidInput)?.to_string_lossy();
    let tmp = dir.join(format!(".{name}.{}.tmp", std::process::id()));
    let write = || {
        let mut o = std::fs::OpenOptions::new();
        o.write(true).create(true).truncate(true);
        #[cfg(unix)]
        if private {
            use std::os::unix::fs::OpenOptionsExt;
            o.mode(0o600);
        }
        #[cfg(not(unix))]
        let _ = private; // the folder is the user's own already
        let mut f = o.open(&tmp)?;
        #[cfg(unix)]
        if let Ok(m) = std::fs::metadata(&path) {
            f.set_permissions(m.permissions())?;
        }
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        std::fs::rename(&tmp, &path)
    };
    let r = write();
    if r.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    r
}

#[derive(Serialize)]
struct FileOut<'a, T> {
    version: u32,
    data: &'a T,
}

#[derive(Deserialize)]
struct FileIn {
    version: u32,
    data: serde_json::Value,
}

/// One kind of data and its file. `T` should have `#[serde(default)]`, so that fields added
/// later get their defaults; raise the version only when older builds would misread the file.
pub struct Store<T: Serialize> {
    path: PathBuf,
    version: u32,
    data: T,
    /// When the change that is not in the file yet may be written.
    due: Option<Instant>,
    written: Option<Instant>,
    /// Why the file must not be touched.
    locked: Option<String>,
}

/// Kept nowhere: for tests, and until the file is loaded.
impl<T: Serialize + Default> Default for Store<T> {
    fn default() -> Self {
        Store { path: PathBuf::new(), version: 0, data: T::default(), due: None, written: None, locked: Some(String::new()) }
    }
}

impl<T: Serialize + DeserializeOwned + Default> Store<T> {
    /// The data in `name`.json, or the defaults. The text, if any, is for the user.
    pub fn load(name: &str, version: u32) -> (Store<T>, Option<String>) {
        Self::load_in(&data_dir(), name, version, |_, v| v)
    }

    /// The same; `migrate` turns the data of an older version (given) into this one's.
    pub fn load_in(dir: &Path, name: &str, version: u32,
                   migrate: impl Fn(u32, serde_json::Value) -> serde_json::Value) -> (Store<T>, Option<String>) {
        let path = dir.join(format!("{name}.json"));
        let mut st = Store { path, version, data: T::default(), due: None, written: None, locked: None };
        let bytes = match std::fs::read(&st.path) {
            Ok(b) => b,
            Err(e) if e.kind() == ErrorKind::NotFound => return (st, None),
            Err(e) => {
                let msg = format!("{name}.json can't be read ({e}); changes won't be saved");
                st.locked = Some(msg.clone());
                return (st, Some(msg));
            }
        };
        let read = serde_json::from_slice::<FileIn>(&bytes).and_then(|f| {
            if f.version > version {
                return Ok(None);
            }
            let v = if f.version < version { migrate(f.version, f.data) } else { f.data };
            serde_json::from_value(v).map(Some)
        });
        let warning = match read {
            Ok(Some(d)) => {
                st.data = d;
                None
            }
            Ok(None) => {
                let msg = format!("{name}.json is from a newer creative-island; changes won't be saved");
                st.locked = Some(msg.clone());
                Some(msg)
            }
            Err(_) => {
                let t = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
                let aside = (0..100)
                    .map(|n| dir.join(if n == 0 { format!("{name}.json.damaged-{t}") } else { format!("{name}.json.damaged-{t}-{n}") }))
                    .find(|p| !p.exists());
                match aside.map(|p| std::fs::rename(&st.path, &p).map(|_| p)) {
                    Some(Ok(p)) => {
                        let kept = p.file_name().unwrap_or_default().to_string_lossy().into_owned();
                        Some(format!("{name}.json was damaged; it is kept as {kept}"))
                    }
                    _ => {
                        let msg = format!("{name}.json is damaged; changes won't be saved");
                        st.locked = Some(msg.clone());
                        Some(msg)
                    }
                }
            }
        };
        (st, warning)
    }
}

impl<T: Serialize> Store<T> {
    pub fn get(&self) -> &T {
        &self.data
    }

    /// Change the data. It is written by `flush`, at most once a second.
    pub fn change<R>(&mut self, now: Instant, f: impl FnOnce(&mut T) -> R) -> R {
        let r = f(&mut self.data);
        if self.due.is_none() {
            self.due = Some(self.written.map_or(now, |w| (w + EVERY).max(now)));
        }
        r
    }

    /// Change something that is not written: it alone is no reason to touch the file.
    pub fn note(&mut self, f: impl FnOnce(&mut T)) {
        f(&mut self.data);
    }

    /// Write a change that is due. Returns when to call again, if there is still one.
    pub fn flush(&mut self, now: Instant) -> Result<Option<Instant>, String> {
        match self.due {
            Some(d) if d <= now => {
                if let Err(e) = self.save() {
                    self.due = Some(now + RETRY);
                    return Err(e);
                }
                self.written = Some(now);
                Ok(None)
            }
            d => Ok(d),
        }
    }

    /// Write now if anything changed; call it before the app ends.
    pub fn save(&mut self) -> Result<(), String> {
        if self.due.is_none() {
            return Ok(());
        }
        if self.locked.is_some() {
            self.due = None; // said when it was loaded
            return Ok(());
        }
        let name = self.path.file_name().unwrap_or_default().to_string_lossy();
        let mut text = serde_json::to_vec_pretty(&FileOut { version: self.version, data: &self.data })
            .map_err(|e| format!("{name}: {e}"))?;
        text.push(b'\n');
        write_atomic(&self.path, &text, true).map_err(|e| format!("Could not save {name}: {e}"))?;
        self.due = None;
        Ok(())
    }
}

impl<T: Serialize> Drop for Store<T> {
    fn drop(&mut self) {
        if let Err(e) = self.save() {
            eprintln!("creative-island: {e}");
        }
    }
}

/// An empty folder for one test, removed afterwards.
#[cfg(test)]
pub struct TestDir(pub PathBuf);

#[cfg(test)]
impl TestDir {
    pub fn new(name: &str) -> TestDir {
        let d = std::env::temp_dir().join(format!("creative-island-test-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        TestDir(d)
    }
}

#[cfg(test)]
impl Drop for TestDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Serialize, Deserialize, Default, Debug, PartialEq, Clone)]
    #[serde(default)]
    struct Water {
        goal: u32,
        note: String,
    }

    fn open(d: &TestDir, version: u32) -> (Store<Water>, Option<String>) {
        Store::load_in(&d.0, "water", version, |_, v| v)
    }

    fn files(d: &TestDir) -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(&d.0).unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        v.sort();
        v
    }

    #[test]
    fn round_trip() {
        let d = TestDir::new("round");
        let (mut s, w) = open(&d, 1);
        assert!(w.is_none() && *s.get() == Water::default());
        s.change(Instant::now(), |x| *x = Water { goal: 2000, note: "é😀\n\"".into() });
        s.save().unwrap();
        assert_eq!(files(&d), ["water.json"], "no temporary file left");
        let (again, w) = open(&d, 1);
        assert!(w.is_none());
        assert_eq!(again.get(), s.get());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(d.0.join("water.json")).unwrap().permissions().mode() & 0o777, 0o600);
        }
    }

    #[test]
    fn writes_at_most_once_a_second_and_on_the_way_out() {
        let d = TestDir::new("rate");
        let t = Instant::now();
        let read = || open(&d, 1).0.get().goal;
        let (mut s, _) = open(&d, 1);
        s.change(t, |x| x.goal = 1);
        assert_eq!(s.flush(t).unwrap(), None);
        assert_eq!(read(), 1, "the first change at once");
        s.change(t + Duration::from_millis(100), |x| x.goal = 2);
        s.change(t + Duration::from_millis(900), |x| x.goal = 3);
        assert_eq!(s.flush(t + Duration::from_millis(900)).unwrap(), Some(t + EVERY));
        assert_eq!(read(), 1);
        s.flush(t + EVERY).unwrap();
        assert_eq!(read(), 3);
        s.change(t + EVERY, |x| x.goal = 4);
        drop(s);
        assert_eq!(read(), 4);
    }

    #[test]
    fn a_damaged_file_is_kept() {
        for (i, bad) in ["{\"version\":1,\"data\":{\"goal\":", "", "{\"version\":1,\"data\":{\"goal\":\"x\"}}"].iter().enumerate() {
            let d = TestDir::new(&format!("damaged{i}"));
            std::fs::write(d.0.join("water.json"), bad).unwrap();
            let (mut s, w) = open(&d, 1);
            assert!(w.unwrap().contains("damaged"));
            s.change(Instant::now(), |x| x.goal = 5);
            s.save().unwrap();
            let f = files(&d);
            assert_eq!(f.len(), 2, "{f:?}");
            assert_eq!(std::fs::read_to_string(d.0.join(&f[1])).unwrap(), *bad);
            assert_eq!(open(&d, 1).0.get().goal, 5);
        }
    }

    #[test]
    fn a_newer_file_is_left_alone() {
        let d = TestDir::new("newer");
        let text = "{\"version\":2,\"data\":{\"goal\":[1]}}";
        std::fs::write(d.0.join("water.json"), text).unwrap();
        let (mut s, w) = open(&d, 1);
        assert!(w.unwrap().contains("newer"));
        s.change(Instant::now(), |x| x.goal = 5);
        s.flush(Instant::now()).unwrap();
        drop(s);
        assert_eq!(std::fs::read_to_string(d.0.join("water.json")).unwrap(), text);
        assert_eq!(files(&d), ["water.json"]);
    }

    #[test]
    fn an_older_file_is_brought_up_to_date() {
        let d = TestDir::new("older");
        std::fs::write(d.0.join("water.json"), "{\"version\":1,\"data\":{\"litres\":2}}").unwrap();
        let (s, w) = Store::<Water>::load_in(&d.0, "water", 2, |from, v| {
            assert_eq!(from, 1);
            serde_json::json!({ "goal": v["litres"].as_u64().unwrap() * 1000 })
        });
        assert!(w.is_none());
        assert_eq!(s.get().goal, 2000);
    }

    #[cfg(unix)]
    #[test]
    fn links_and_permissions_stay() {
        use std::os::unix::fs::PermissionsExt;
        let d = TestDir::new("link");
        let (real, link) = (d.0.join("real.json"), d.0.join("settings.json"));
        std::fs::write(&real, "old").unwrap();
        std::fs::set_permissions(&real, std::fs::Permissions::from_mode(0o644)).unwrap();
        std::os::unix::fs::symlink(&real, &link).unwrap();
        write_atomic(&link, b"new", true).unwrap();
        assert!(std::fs::symlink_metadata(&link).unwrap().is_symlink());
        assert_eq!(std::fs::read_to_string(&real).unwrap(), "new");
        assert_eq!(std::fs::metadata(&real).unwrap().permissions().mode() & 0o777, 0o644);
    }

    #[test]
    fn a_failed_write_says_so_and_tries_again() {
        let d = TestDir::new("fail");
        std::fs::write(d.0.join("blocked"), "a file, not a folder").unwrap();
        let t = Instant::now();
        let mut s = Store { path: d.0.join("blocked/water.json"), version: 1, data: Water::default(), due: None, written: None, locked: None };
        s.change(t, |x| x.goal = 1);
        assert!(s.flush(t).unwrap_err().contains("water.json"));
        assert_eq!(s.flush(t).unwrap(), Some(t + RETRY));
    }
}
