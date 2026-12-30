//! Newer versions, from the releases on GitHub. Looking for one happens at most once a day and can
//! be turned off; nothing is downloaded before someone clicks. Then:
//!   1. the file is downloaded, and has to have the checksum that GitHub names;
//!   2. the program in it has to run here and be the version it should be;
//!   3. it takes the place of this one, which is kept beside it as "….old";
//!   4. the app ends, and a sleeping copy of the old one starts the new one. When that has not said
//!      within a while that it runs, the old one comes back.
//! What is known about it is in update.json.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::i18n::{t, tf};
use crate::model::{AppEvent, Tx};
use crate::net::Request;
use crate::store::Store;

const LATEST: &str = "https://api.github.com/repos/Behind-mask/creative-island/releases/latest";
/// Where the files of a release are.
const FILES: &str = "https://github.com/Behind-mask/creative-island/releases/";
const DAY: f64 = 86_400.0;
/// After it could not be found out.
const AGAIN: f64 = 3600.0;
const LARGEST: u64 = 100_000_000;
/// So long a new version has to say that it runs.
const STARTS: Duration = Duration::from_secs(45);

/// The sleeping copy is started with one of these: the version, the program and the one before it
/// follow; or only the program to start.
pub const FINISH: &str = "--finish-update";
pub const START: &str = "--start-after";
/// Set for the new version: it is to say that it runs.
const TELL: &str = "CREATIVE_ISLAND_UPDATED";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Release {
    pub version: String,
    /// Its page, with what is new.
    pub page: String,
    /// None: there is nothing for this system in it, or this program can't put it in its own place.
    pub file: Option<File>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct File {
    pub url: String,
    pub size: u64,
    /// SHA-256, in small letters.
    pub sum: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Saved {
    /// When GitHub answered last (Unix time).
    looked: f64,
    found: Option<Release>,
    /// The version someone was told of.
    told: String,
    /// The version that did not start, and whether that was said.
    failed: String,
    failed_told: bool,
    /// Files of the last update that are not needed any more.
    left: Vec<PathBuf>,
}

/// How it stands, for the Settings window.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum State {
    #[default]
    Unknown,
    Looking,
    Newest,
    Found(Release),
    Loading(String),
    Failed(String),
}

#[derive(Debug)]
pub enum News {
    Looked(Result<Release, String>),
    /// It is in the place of this one: this is where the old one is.
    Installed(Release, Result<PathBuf, String>),
}

/// "1.2.3" or "v1.2.3". None: something else, such as a trial version.
fn numbers(v: &str) -> Option<[u64; 3]> {
    let mut all = v.strip_prefix('v').unwrap_or(v).split('.').map(|n| n.parse().ok());
    let out = [all.next()??, all.next()??, all.next()??];
    all.next().is_none().then_some(out)
}

/// Is version `a` newer than `b`?
pub fn newer(a: &str, b: &str) -> bool {
    matches!((numbers(a), numbers(b)), (Some(a), Some(b)) if a > b)
}

/// The end of the name of the file for this system.
fn ending() -> Option<&'static str> {
    if cfg!(all(windows, target_arch = "x86_64")) {
        Some("-windows-x86_64.zip")
    } else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        Some("-linux-x86_64.tar.gz")
    } else {
        None
    }
}

/// What GitHub tells of a release.
fn parse(body: &[u8], files: &str, ending: Option<&str>) -> Option<Release> {
    let v: serde_json::Value = serde_json::from_slice(body).ok()?;
    let version = v["tag_name"].as_str()?.trim_start_matches('v').to_string();
    numbers(&version)?;
    let page = v["html_url"].as_str().filter(|u| u.starts_with("https://github.com/"))?.to_string();
    let file = v["assets"].as_array().into_iter().flatten().find_map(|a| {
        let name = a["name"].as_str()?;
        (name.starts_with("creative-island-") && name.ends_with(ending?)).then_some(())?;
        let url = a["browser_download_url"].as_str().filter(|u| u.starts_with(files))?.to_string();
        let sum = a["digest"].as_str()?.strip_prefix("sha256:")?.to_ascii_lowercase();
        let good = sum.len() == 64 && sum.bytes().all(|b| b.is_ascii_hexdigit());
        good.then_some(File { url, size: a["size"].as_u64()?, sum })
    });
    Some(Release { version, page, file })
}

fn ask(url: &str, files: &str) -> Result<Release, String> {
    let r = Request::get(url).header("Accept", "application/vnd.github+json").header("User-Agent", "creative-island").send()?;
    if !r.ok() {
        return Err(tf("net.status", &[("status", &r.status.to_string())]));
    }
    parse(&r.body, files, ending()).ok_or_else(|| t("net.nonsense").into())
}

/// Look for a newer version, on a thread of its own.
pub fn look(tx: Tx) {
    let _ = std::thread::Builder::new().name("update".into()).spawn(move || {
        let _ = tx.send_event(AppEvent::Update(News::Looked(ask(LATEST, FILES))));
    });
}

/// Download a version and put it in the place of the program `exe`.
pub fn install(r: Release, exe: PathBuf, tx: Tx) {
    let _ = std::thread::Builder::new().name("update".into()).spawn(move || {
        let done = fetch_and_swap(&r, &exe, &crate::store::data_dir().join("update"));
        let _ = tx.send_event(AppEvent::Update(News::Installed(r, done)));
    });
}

fn fetch_and_swap(r: &Release, exe: &Path, dir: &Path) -> Result<PathBuf, String> {
    let file = r.file.as_ref().ok_or_else(|| t("update.no_file").to_string())?;
    let new = fetch(file, dir).and_then(|bytes| unpack(&bytes, dir)).and_then(|new| {
        runs_as(&new, &r.version)?;
        swap(&new, exe).map_err(|e| tf("update.folder", &[("why", &e.to_string())]))
    });
    let _ = std::fs::remove_dir_all(dir);
    new
}

fn fetch(f: &File, dir: &Path) -> Result<Vec<u8>, String> {
    if f.size > LARGEST {
        return Err(t("net.large").into());
    }
    let r = Request::get(&f.url).header("User-Agent", "creative-island").limit(f.size as usize + 1).timeout(Duration::from_secs(600)).send()?;
    if !r.ok() {
        return Err(tf("net.status", &[("status", &r.status.to_string())]));
    }
    let sum: String = Sha256::digest(&r.body).iter().map(|b| format!("{b:02x}")).collect();
    if r.body.len() as u64 != f.size || sum != f.sum {
        return Err(t("update.damaged").into());
    }
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    Ok(r.body)
}

/// Take the program, and nothing else, out of the archive.
fn unpack(bytes: &[u8], dir: &Path) -> Result<PathBuf, String> {
    let archive = dir.join("download");
    std::fs::write(&archive, bytes).map_err(|e| e.to_string())?;
    let (tar, member) = if cfg!(windows) {
        // (Windows' own reads .zip files, too; another one on the path may not)
        let root = std::env::var_os("SystemRoot").map_or(PathBuf::from(r"C:\Windows"), PathBuf::from);
        (root.join(r"System32\tar.exe"), "creative-island.exe")
    } else {
        (PathBuf::from("tar"), "creative-island/creative-island")
    };
    let done = crate::sys::quiet(&tar.to_string_lossy()).arg("-xf").arg(&archive).arg("-C").arg(dir).arg(member).status();
    let new = dir.join(member);
    match done {
        Ok(s) if s.success() && std::fs::symlink_metadata(&new).is_ok_and(|m| m.is_file()) => Ok(new),
        Ok(_) => Err(t("update.damaged").into()),
        Err(e) => Err(format!("tar: {e}")),
    }
}

/// It can be started here, and is what it should be.
fn runs_as(program: &Path, version: &str) -> Result<(), String> {
    let out = crate::sys::quiet(&program.to_string_lossy()).arg("--version").stdout(Stdio::piped()).output();
    let said = out.ok().filter(|o| o.status.success()).map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string());
    if said.as_deref() == Some(&format!("creative-island {version}")) { Ok(()) } else { Err(t("update.wrong").into()) }
}

/// `exe` with something after its name.
fn beside(exe: &Path, what: &str) -> PathBuf {
    let mut name = exe.file_name().unwrap_or_default().to_os_string();
    name.push(what);
    exe.with_file_name(name)
}

/// Put `new` in the place of `exe`. Returns where that is now.
fn swap(new: &Path, exe: &Path) -> std::io::Result<PathBuf> {
    // (first to the same disk: from there it is one step)
    let (near, old) = (beside(exe, ".new"), beside(exe, ".old"));
    let done = std::fs::copy(new, &near).and_then(|_| {
        // a program that runs can be renamed on Windows, but not replaced
        #[cfg(windows)]
        {
            let _ = std::fs::remove_file(&old);
            std::fs::rename(exe, &old)?;
            std::fs::rename(&near, exe).inspect_err(|_| _ = std::fs::rename(&old, exe))
        }
        // (so there is always one)
        #[cfg(unix)]
        {
            std::fs::set_permissions(&near, std::fs::metadata(exe)?.permissions())?;
            std::fs::copy(exe, &old)?;
            std::fs::rename(&near, exe)
        }
    });
    if done.is_err() {
        let _ = std::fs::remove_file(&near);
    }
    done.map(|_| old)
}

/// The other way round: `old` comes back.
fn swap_back(old: &Path, exe: &Path) -> std::io::Result<()> {
    if cfg!(windows) {
        let bad = beside(exe, ".bad");
        let _ = std::fs::remove_file(&bad);
        // (a guard of the new version may still run from it)
        if exe.exists() {
            std::fs::rename(exe, &bad)?;
        }
        std::fs::rename(old, exe).inspect_err(|_| _ = std::fs::rename(&bad, exe))?;
        let _ = std::fs::remove_file(&bad);
        return Ok(());
    }
    std::fs::rename(old, exe)
}

// -- the sleeping copy -------------------------------------------------------

/// Start `program` to do the rest when this one has ended: only then nobody holds the other end of
/// its input any more.
fn sleeper(program: &Path, args: &[&std::ffi::OsStr]) -> Result<(), String> {
    let mut c = crate::sys::quiet(&program.to_string_lossy());
    let mut child = c.args(args).stdin(Stdio::piped()).spawn().map_err(|e| e.to_string())?;
    // open until the very end of this process, when our port is free as well
    std::mem::forget(child.stdin.take());
    Ok(())
}

/// The new version is in place: start it when this one has ended.
pub fn finish(r: &Release, exe: &Path, old: &Path) -> Result<(), String> {
    sleeper(old, &[FINISH.as_ref(), r.version.as_ref(), exe.as_ref(), old.as_ref()]).inspect_err(|_| _ = swap_back(old, exe))
}

/// Start another copy when this one has ended.
pub fn start_after(me: &Path, other: &Path) -> Result<(), String> {
    sleeper(me, &[START.as_ref(), other.as_ref()])
}

fn started_file(dir: &Path) -> PathBuf {
    dir.join("update-started")
}

/// In the sleeping copy, when the arguments are for it: true, and it is all done.
pub fn sleeping(args: &[std::ffi::OsString]) -> bool {
    let is = |a: &std::ffi::OsString, what: &str| a.to_str() == Some(what);
    match args {
        [a, version, exe, old] if is(a, FINISH) => {
            wait_for_the_end();
            let dir = crate::store::data_dir();
            watch(&version.to_string_lossy(), exe.as_ref(), old.as_ref(), &dir, STARTS);
        }
        [a, other] if is(a, START) => {
            wait_for_the_end();
            if let Err(e) = own_life(Path::new(other)).spawn() {
                eprintln!("creative-island: {e}");
            }
        }
        _ => return false,
    }
    true
}

fn wait_for_the_end() {
    // (what ends the app from a terminal, Ctrl+C, is not meant for this one)
    #[cfg(unix)]
    unsafe {
        libc::setsid();
    }
    let _ = std::io::stdin().read_to_end(&mut Vec::new());
}

fn own_life(program: &Path) -> Command {
    crate::sys::quiet(&program.to_string_lossy())
}

/// Start the new version. Did it say that it runs? Otherwise the old one takes its place again.
fn watch(version: &str, exe: &Path, old: &Path, dir: &Path, patience: Duration) -> bool {
    let told = started_file(dir);
    let _ = std::fs::remove_file(&told);
    let mut new = own_life(exe).env(TELL, "1").spawn();
    let until = Instant::now() + patience;
    let runs = |new: &mut Child| loop {
        if std::fs::read_to_string(&told).is_ok_and(|v| v.trim() == version) {
            break true;
        }
        if !matches!(new.try_wait(), Ok(None)) || Instant::now() >= until {
            break false;
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    let good = new.as_mut().is_ok_and(runs);
    let _ = std::fs::remove_file(&told);
    if good {
        return true;
    }
    if let Ok(c) = &mut new {
        let _ = c.kill();
        let _ = c.wait();
    }
    let mut file = load(dir);
    file.change(Instant::now(), |s| (s.failed, s.failed_told) = (version.into(), false));
    let _ = file.save();
    if let Err(e) = swap_back(old, exe) {
        // (then from where it is)
        eprintln!("creative-island: {}: {e}", exe.display());
        let _ = own_life(old).spawn();
        return false;
    }
    let _ = own_life(exe).spawn();
    false
}

/// Windows' list of installed apps goes on naming the version of the setup otherwise. Only for the copy
/// that the setup installed.
#[cfg(windows)]
fn name_the_version(exe: &Path) {
    const KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\{7C1F0B52-6A0E-4D0B-9C57-2E3B8B1D4A90}_is1";
    let Some(folder) = exe.parent() else { return };
    let out = crate::sys::quiet("reg").args(["query", KEY, "/v", "InstallLocation"]).stdout(Stdio::piped()).output();
    let said = out.map(|o| String::from_utf8_lossy(&o.stdout).to_lowercase()).unwrap_or_default();
    if said.contains(&folder.display().to_string().to_lowercase()) {
        let _ = crate::sys::quiet("reg").args(["add", KEY, "/v", "DisplayVersion", "/t", "REG_SZ", "/d", crate::copies::VERSION, "/f"]).status();
    }
}

// -- what the app keeps of it ------------------------------------------------

fn load(dir: &Path) -> Store<Saved> {
    Store::load_in(dir, "update", 1, |_, v| v).0
}

/// Whether this is the first start of a new version. Call it before there are other threads.
pub fn is_new() -> bool {
    let new = std::env::var_os(TELL).is_some();
    if new {
        // SAFETY: nothing else runs yet. (Programs that we start are not to have it.)
        unsafe { std::env::remove_var(TELL) };
    }
    new
}

pub struct Updates {
    file: Store<Saved>,
    dir: PathBuf,
    pub state: State,
    /// This program, as long as its file has not been moved away.
    pub exe: Option<PathBuf>,
    /// It has just been updated, and nobody has heard of that yet.
    new: bool,
    /// After a look that failed: not before.
    again: f64,
    /// Whether the program can be replaced: not where a package has put it.
    ours: bool,
}

/// Whether files can be made beside the program.
fn replaceable(exe: &Path) -> bool {
    let probe = beside(exe, ".try");
    let good = std::fs::write(&probe, "").is_ok();
    let _ = std::fs::remove_file(&probe);
    good
}

impl Updates {
    pub fn new(new: bool) -> Updates {
        Updates::in_dir(&crate::store::data_dir(), std::env::current_exe().ok(), new)
    }

    fn in_dir(dir: &Path, exe: Option<PathBuf>, new: bool) -> Updates {
        let file = load(dir);
        let ours = exe.as_deref().is_some_and(replaceable);
        let state = match &file.get().found {
            // (another copy may have found it, one that can be replaced)
            Some(r) if newer(&r.version, crate::copies::VERSION) => State::Found(Release { file: r.file.clone().filter(|_| ours), ..r.clone() }),
            _ => State::Unknown,
        };
        Updates { file, dir: dir.into(), state, exe, new, again: 0.0, ours }
    }

    /// Whether to look for a new version now by itself.
    pub fn is_time(&self, now: f64) -> bool {
        let last = self.file.get().looked;
        // (a clock that was wrong and in the future must not stop it for good)
        !self.busy() && now >= self.again && !(last..last + DAY).contains(&now)
    }

    pub fn busy(&self) -> bool {
        matches!(self.state, State::Looking | State::Loading(_))
    }

    /// The answer. Some: a version that nobody was told of yet.
    pub fn looked(&mut self, now: f64, r: Result<Release, String>) -> Option<Release> {
        let r = match r {
            Ok(r) => Release { file: r.file.filter(|_| self.ours), ..r },
            Err(e) => {
                self.again = now + AGAIN;
                self.state = State::Failed(e);
                return None;
            }
        };
        let good = newer(&r.version, crate::copies::VERSION);
        self.state = if good { State::Found(r.clone()) } else { State::Newest };
        let fresh = good && ![&self.file.get().told, &self.file.get().failed].contains(&&r.version);
        self.file.change(Instant::now(), |s| {
            s.looked = now;
            s.found = good.then(|| r.clone());
            if fresh {
                s.told = r.version.clone();
            }
        });
        self.save();
        fresh.then_some(r)
    }

    /// These files can go when the new version runs.
    pub fn leaves(&mut self, old: &Path) {
        self.file.change(Instant::now(), |s| s.left = vec![old.into(), old.with_extension("bad")]);
        self.save();
    }

    /// The app runs: the sleeping copy waits for this. True once, after an update.
    pub fn say_it_runs(&mut self) -> bool {
        if !std::mem::take(&mut self.new) {
            return false;
        }
        if let Err(e) = crate::store::write_atomic(&started_file(&self.dir), crate::copies::VERSION.as_bytes(), true) {
            eprintln!("creative-island: {e}");
        }
        #[cfg(windows)]
        if let Some(exe) = &self.exe {
            name_the_version(exe);
        }
        true
    }

    /// The version that did not start, once.
    pub fn failed(&mut self) -> Option<String> {
        let s = self.file.get();
        if s.failed.is_empty() || s.failed_told {
            return None;
        }
        let v = s.failed.clone();
        self.file.change(Instant::now(), |s| s.failed_told = true);
        self.save();
        Some(v)
    }

    /// Delete what the last update left. (On Windows that has to wait until nothing runs from it.)
    pub fn tidy(&mut self) {
        if self.file.get().left.is_empty() || self.busy() {
            return;
        }
        let left: Vec<PathBuf> = self.file.get().left.iter().filter(|p| std::fs::remove_file(p).is_err() && p.exists()).cloned().collect();
        if left != self.file.get().left {
            self.file.change(Instant::now(), |s| s.left = left);
            self.save();
        }
    }

    fn save(&mut self) {
        if let Err(e) = self.file.save() {
            eprintln!("creative-island: {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::TestDir;

    #[test]
    fn which_is_newer() {
        for (a, b, is) in [
            ("0.2.0", "0.1.9", true), ("v0.10.0", "0.9.0", true), ("1.0.0", "1.0.0", false), ("0.1.0", "0.2.0", false),
            ("2.0.0-beta", "1.0.0", false), ("2.0", "1.0.0", false), ("", "1.0.0", false), ("1.0.0.1", "1.0.0", false),
        ] {
            assert_eq!(newer(a, b), is, "{a} {b}");
        }
    }

    fn answer(tag: &str, url: &str, digest: &str, size: usize) -> String {
        serde_json::json!({
            "tag_name": tag, "html_url": "https://github.com/Behind-mask/creative-island/releases/tag/v9.0.0",
            "assets": [
                {"name": "creative-island-9.0.0-macos-universal.zip", "size": 1, "digest": digest, "browser_download_url": url},
                {"name": "creative-island-9.0.0-test.zip", "size": size, "digest": digest, "browser_download_url": url},
            ]
        }).to_string()
    }

    #[test]
    fn reads_what_github_says() {
        let sum = "AB".repeat(32);
        let url = format!("{FILES}download/v9.0.0/x.zip");
        let read = |tag: &str, url: &str, digest: &str| parse(answer(tag, url, digest, 7).as_bytes(), FILES, Some("-test.zip"));
        let r = read("v9.0.0", &url, &format!("sha256:{sum}")).unwrap();
        assert_eq!(r.version, "9.0.0");
        assert_eq!(r.file, Some(File { url: url.clone(), size: 7, sum: sum.to_lowercase() }));
        // no checksum, half of one, or a file from somewhere else: there is nothing to install
        for (url, digest) in [(url.as_str(), ""), (&url, "sha256:abcd"), (&url, "md5:00"), ("https://evil.example/x.zip", &format!("sha256:{sum}"))] {
            assert_eq!(read("v9.0.0", url, digest).unwrap().file, None, "{url} {digest}");
        }
        assert_eq!(read("nightly", &url, ""), None);
        assert_eq!(parse(b"<html>", FILES, None), None);
    }

    fn release(v: &str) -> Release {
        Release { version: v.into(), page: "https://github.com/".into(), file: None }
    }

    #[test]
    fn looks_once_a_day_and_tells_once() {
        let d = TestDir::new("updates");
        let mut u = Updates::in_dir(&d.0, None, false);
        let now = 1_000_000.0;
        assert!(u.is_time(now));
        // no connection: later, not at once
        assert_eq!(u.looked(now, Err("no".into())), None);
        assert!(!u.is_time(now + 60.0) && u.is_time(now + AGAIN));
        assert!(u.looked(now, Ok(release("999.0.0"))).is_some());
        drop(u);
        let mut u = Updates::in_dir(&d.0, None, false);
        assert_eq!(u.state, State::Found(release("999.0.0")));
        assert!(!u.is_time(now + DAY - 1.0) && u.is_time(now + DAY));
        assert!(u.is_time(now - 10.0 * DAY), "a clock that was wrong");
        assert_eq!(u.looked(now + DAY, Ok(release("999.0.0"))), None);
        assert_eq!(u.looked(now + DAY, Ok(release("0.0.1"))), None);
        assert_eq!(u.state, State::Newest);
        u.state = State::Loading(String::new());
        assert!(!u.is_time(now + 9.0 * DAY));
    }

    #[test]
    fn is_not_offered_where_a_package_put_it() {
        let d = TestDir::new("updates-package");
        let with = Release { file: Some(File { url: String::new(), size: 1, sum: String::new() }), ..release("999.0.0") };
        let mut u = Updates::in_dir(&d.0, Some(d.0.join("app")), false);
        assert_eq!(u.looked(1.0, Ok(with.clone())), Some(with.clone()));
        assert!(!d.0.join("app.try").exists());
        // the same file read by a copy that can't be replaced: news, but nothing to install
        let mut u = Updates::in_dir(&d.0, Some(d.0.join("missing/app")), false);
        assert_eq!(u.state, State::Found(release("999.0.0")));
        u.looked(2.0, Ok(with));
        assert_eq!(u.state, State::Found(release("999.0.0")));
    }

    #[test]
    fn takes_the_place_and_gives_it_back() {
        let d = TestDir::new("swap");
        let (exe, new) = (d.0.join("app.exe"), d.0.join("new"));
        std::fs::write(&exe, "old").unwrap();
        std::fs::write(&new, "new").unwrap();
        let read = |p: &Path| std::fs::read_to_string(p).unwrap();
        let old = swap(&new, &exe).unwrap();
        assert_eq!((read(&exe), read(&old)), ("new".into(), "old".into()));
        swap_back(&old, &exe).unwrap();
        assert_eq!(read(&exe), "old");
        assert!(!old.exists() && !beside(&exe, ".new").exists());
        // nothing to put there: all stays as it is
        assert!(swap(&d.0.join("missing"), &exe).is_err());
        assert_eq!(read(&exe), "old");
    }

    /// Programs of a few lines stand in for the app.
    #[cfg(unix)]
    mod whole {
        use super::*;
        use std::io::Write;
        use std::os::unix::fs::PermissionsExt;

        fn program(at: &Path, version: &str, does: &str) {
            std::fs::create_dir_all(at.parent().unwrap()).unwrap();
            std::fs::write(at, format!("#!/bin/sh\n[ \"$1\" = --version ] && echo 'creative-island {version}' && exit\n{does}\n")).unwrap();
            std::fs::set_permissions(at, std::fs::Permissions::from_mode(0o755)).unwrap();
            // (another test that starts a program just now has this file open for a moment)
            std::thread::sleep(Duration::from_millis(300));
        }

        /// A release with such a program in it, from a server of its own; `spoil` changes the file on its way.
        fn offer(d: &Path, says: &str, spoil: fn(&mut Vec<u8>)) -> Release {
            program(&d.join("pkg/creative-island/creative-island"), says, "exit 1");
            let tar = d.join("a.tar.gz");
            assert!(Command::new("tar").arg("-czf").arg(&tar).arg("-C").arg(d.join("pkg")).arg("creative-island").status().unwrap().success());
            let bytes = std::fs::read(tar).unwrap();
            let sum = Sha256::digest(&bytes).iter().map(|b| format!("{b:02x}")).collect();
            let mut sent = bytes.clone();
            spoil(&mut sent);
            let (url, _) = crate::net::tests::server(move |_, s| {
                let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", sent.len());
                let _ = s.write_all(&sent);
            });
            Release { version: "9.0.0".into(), page: String::new(), file: Some(File { url, size: bytes.len() as u64, sum }) }
        }

        #[test]
        fn only_a_whole_download_of_the_right_version_is_installed() {
            for (name, says, spoil, good) in [
                ("whole", "9.0.0", (|_| {}) as fn(&mut Vec<u8>), true),
                ("one-bit", "9.0.0", |b| b[40] ^= 1, false),
                ("cut-off", "9.0.0", |b| b.truncate(b.len() / 2), false),
                ("longer", "9.0.0", |b| b.push(0), false),
                ("other-version", "8.0.0", |_| {}, false),
            ] {
                let d = TestDir::new(&format!("install-{name}"));
                let (exe, work) = (d.0.join("bin/creative-island"), d.0.join("update"));
                program(&exe, "1.0.0", "");
                let before = std::fs::read(&exe).unwrap();
                let r = fetch_and_swap(&offer(&d.0, says, spoil), &exe, &work);
                assert_eq!(r.is_ok(), good, "{name}: {r:?}");
                assert_eq!(std::fs::read(&exe).unwrap() == before, !good, "{name}");
                assert_eq!(std::fs::read_dir(exe.parent().unwrap()).unwrap().count(), 1 + good as usize, "{name}");
                assert!(!work.exists());
            }
        }

        /// (what the new one does, whether it stays, and whether the old one was started again)
        fn try_new(name: &str, does: &str, patience: f64) -> (bool, bool, Updates, TestDir) {
            let d = TestDir::new(&format!("watch-{name}"));
            let (exe, old, back) = (d.0.join("app"), d.0.join("app.old"), d.0.join("old-runs"));
            program(&old, "1.0.0", &format!("echo > '{}'", back.display()));
            program(&exe, "9.0.0", &does.replace("TELL", &format!("echo 9.0.0 > '{}'", started_file(&d.0).display())));
            let good = watch("9.0.0", &exe, &old, &d.0, Duration::from_secs_f64(patience));
            let until = Instant::now() + Duration::from_secs(if good { 0 } else { 10 });
            while !back.exists() && Instant::now() < until {
                std::thread::sleep(Duration::from_millis(20));
            }
            let is_old = std::fs::read_to_string(&exe).unwrap().contains("1.0.0");
            assert_eq!(is_old, back.exists(), "{name}");
            let u = Updates::in_dir(&d.0, None, false);
            (good, is_old, u, d)
        }

        #[test]
        fn a_new_version_that_fails_brings_the_old_one_back() {
            // it says that it runs
            let (good, is_old, mut u, _d) = try_new("good", "[ -n \"$CREATIVE_ISLAND_UPDATED\" ] || exit 1\nTELL\nsleep 1", 10.0);
            assert!(good && !is_old && u.failed().is_none());
            for (name, does, patience) in [("ends", "exit 0", 10.0), ("crashes", "kill -SEGV $$", 10.0), ("hangs", "exec sleep 30", 1.0)] {
                let (good, is_old, mut u, _d) = try_new(name, does, patience);
                assert!(!good && is_old, "{name}");
                assert_eq!(u.failed().as_deref(), Some("9.0.0"));
                assert_eq!(u.failed(), None, "said once");
            }
        }
    }
}
