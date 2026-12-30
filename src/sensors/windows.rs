//! Windows: what its privacy settings know. For each program there is when it began to use it, and when it stopped: 0
//! as long as it has not.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use windows::core::{w, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, WAIT_FAILED, WAIT_OBJECT_0};
use windows::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS};
use windows::Win32::System::Registry::{
    RegCloseKey, RegEnumKeyExW, RegGetValueW, RegNotifyChangeKeyValue, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, KEY_READ, REG_NOTIFY_CHANGE_LAST_SET,
    REG_NOTIFY_CHANGE_NAME, RRF_RT_REG_QWORD,
};
use windows::Win32::System::SystemInformation::{GetSystemTimeAsFileTime, GetTickCount64};
use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};

use super::{gather, User};

const STORE: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore");
/// Of the programs that are not from the Store.
const OTHERS: &str = "NonPackaged";
const OTHERS_KEY: PCWSTR = w!("NonPackaged");
/// Many begin with both, or try it out first: so long it has to stay as it is.
const SETTLE: Duration = Duration::from_millis(700);
/// How often to see whether it is over; and to look all the same: a program that crashed has not said that it stopped.
const GLANCE: u32 = 500;
const LOOK_ANYWAY: u32 = 20;

struct Key(HKEY);

impl Drop for Key {
    fn drop(&mut self) {
        let _ = unsafe { RegCloseKey(self.0) };
    }
}

impl Key {
    fn open(at: HKEY, name: PCWSTR) -> Option<Key> {
        let mut k = HKEY::default();
        unsafe { RegOpenKeyExW(at, name, None, KEY_READ, &mut k) }.is_ok().then_some(Key(k))
    }

    fn inside(&self) -> Vec<String> {
        let mut out = Vec::new();
        for i in 0.. {
            let mut name = [0u16; 256];
            let mut n = name.len() as u32;
            if unsafe { RegEnumKeyExW(self.0, i, Some(PWSTR(name.as_mut_ptr())), &mut n, None, None, None, None) }.is_err() {
                break;
            }
            out.push(String::from_utf16_lossy(&name[..n as usize]));
        }
        out
    }

    fn number(&self, of: &str, name: PCWSTR) -> Option<u64> {
        let (mut v, mut n) = (0u64, 8u32);
        unsafe { RegGetValueW(self.0, &HSTRING::from(of), name, RRF_RT_REG_QWORD, None, Some(&mut v as *mut _ as *mut _), Some(&mut n)) }.is_ok().then_some(v)
    }

    /// Those that use it now, by their keys.
    fn in_use(&self, since: u64) -> Vec<String> {
        let one = |k: &String| Some(is_used(self.number(k, w!("LastUsedTimeStart"))?, self.number(k, w!("LastUsedTimeStop"))?, since));
        self.inside().into_iter().filter(|k| k != OTHERS && one(k).unwrap_or(false)).collect()
    }
}

/// `since`: when the computer was started. What was in use when it lost its power never stopped.
fn is_used(start: u64, stop: u64, since: u64) -> bool {
    stop == 0 && start > since
}

fn started() -> u64 {
    let t = unsafe { GetSystemTimeAsFileTime() };
    let now = (t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64;
    now.saturating_sub(unsafe { GetTickCount64() } * 10_000)
}

/// Its file, from the key's name.
fn path(key: &str) -> String {
    key.replace('#', "\\")
}

fn look(store: &Key) -> Vec<User> {
    let since = started();
    let mut all = Vec::new();
    for (what, camera) in [(w!("webcam"), true), (w!("microphone"), false)] {
        let Some(k) = Key::open(store.0, what) else { continue };
        all.extend(k.in_use(since).into_iter().map(|id| (id, camera)));
        if let Some(k) = Key::open(k.0, OTHERS_KEY) {
            all.extend(k.in_use(since).into_iter().map(|id| (path(&id), camera)));
        }
    }
    if all.is_empty() {
        return Vec::new();
    }
    // (we ask for it ourselves: whoever talks to us knows)
    let own = std::env::current_exe().map(|p| p.to_string_lossy().to_lowercase()).unwrap_or_default();
    let running = running();
    gather(all, |id| {
        if !id.contains('\\') {
            return Some(from_store(id).unwrap_or_else(|| short(id)));
        }
        let file = id.rsplit('\\').next().unwrap_or(id).to_lowercase();
        (id.to_lowercase() != own && running.as_ref().is_none_or(|r| r.contains(&file))).then(|| crate::control::sound::called(id))
    })
}

/// The files of all programs that run, in small letters. None: nobody knows.
fn running() -> Option<Vec<String>> {
    let mut out = Vec::new();
    unsafe {
        let all = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).ok()?;
        let mut p = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut there = Process32FirstW(all, &mut p).is_ok();
        while there {
            let n = p.szExeFile.iter().position(|c| *c == 0).unwrap_or(p.szExeFile.len());
            out.push(String::from_utf16_lossy(&p.szExeFile[..n]).to_lowercase());
            there = Process32NextW(all, &mut p).is_ok();
        }
        let _ = CloseHandle(all);
    }
    (!out.is_empty()).then_some(out)
}

/// The name of an app from the Store, by its family.
fn from_store(family: &str) -> Option<String> {
    use windows::Management::Deployment::PackageManager;
    let all = PackageManager::new().ok()?.FindPackagesByUserSecurityIdPackageFamilyName(&HSTRING::new(), &HSTRING::from(family)).ok()?;
    let name = all.into_iter().next()?.DisplayName().ok()?.to_string_lossy();
    (!name.trim().is_empty() && !name.starts_with("ms-resource:")).then_some(name)
}

/// "Maker.SomeApp_8wekyb3d8bbwe": SomeApp.
fn short(family: &str) -> String {
    let name = family.split('_').next().unwrap_or(family);
    name.rsplit('.').next().unwrap_or(name).to_string()
}

pub fn watch(over: &AtomicBool, tell: &mut dyn FnMut(Vec<User>) -> bool) {
    crate::control::prepare_thread();
    if let Some(store) = Key::open(HKEY_CURRENT_USER, STORE) {
        watch_in(&store, over, tell);
    }
}

fn watch_in(store: &Key, over: &AtomicBool, tell: &mut dyn FnMut(Vec<User>) -> bool) {
    let Ok(event) = (unsafe { CreateEventW(None, false, false, None) }) else { return };
    // (first ask to be told, then look: a change in between is not missed)
    let ask = || unsafe { RegNotifyChangeKeyValue(store.0, true, REG_NOTIFY_CHANGE_LAST_SET | REG_NOTIFY_CHANGE_NAME, Some(event), true) }.is_ok();
    let (mut told, mut busy, mut rests) = (ask(), false, 0);
    let mut goes_on = true;
    let mut now = look(store);
    while goes_on && !over.load(Ordering::Relaxed) {
        busy |= !now.is_empty();
        goes_on = tell(now);
        // (nothing to do until it changes; but while it is in use, now and then)
        loop {
            let r = unsafe { WaitForSingleObject(event, GLANCE) };
            if over.load(Ordering::Relaxed) || r == WAIT_FAILED {
                goes_on = false;
                break;
            }
            rests += 1;
            if r == WAIT_OBJECT_0 {
                std::thread::sleep(SETTLE);
                told = ask();
                break;
            }
            if (busy || !told) && rests >= LOOK_ANYWAY {
                break;
            }
        }
        (rests, busy) = (0, false);
        now = if goes_on { look(store) } else { Vec::new() };
    }
    let _ = unsafe { CloseHandle(event) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn in_use_is_what_has_not_stopped() {
        assert!(is_used(200, 0, 100));
        assert!(!is_used(200, 250, 100));
        assert!(!is_used(0, 0, 100), "never used");
        assert!(!is_used(90, 0, 100), "the computer went off meanwhile");
    }

    #[test]
    fn names() {
        assert_eq!(path("C:#Programs#Talk#talk.exe"), r"C:\Programs\Talk\talk.exe");
        assert_eq!(short("Maker.SomeApp_8wekyb3d8bbwe"), "SomeApp");
        assert!(running().unwrap().iter().any(|p| p.ends_with(".exe")));
    }

    /// Windows tells when it changes: with a key of our own that looks like its own one.
    #[test]
    fn told_when_it_begins_and_ends() {
        use std::sync::mpsc::channel;
        use windows::Win32::System::Registry::{RegDeleteTreeW, RegSetKeyValueW, REG_QWORD};
        let name = format!(r"Software\creative-island test {}", std::process::id());
        let (root, own) = (HSTRING::from(&name), std::env::current_exe().unwrap().to_string_lossy().replace('\\', "#"));
        // (a program that runs, but another file than ours: it is told by its name)
        let key = HSTRING::from(format!(r"{name}\microphone\NonPackaged\C:#Somewhere#{}", own.rsplit('#').next().unwrap()));
        let set = |what: PCWSTR, v: u64| unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, &key, what, REG_QWORD.0, Some(&v as *const _ as *const _), 8) }.ok().unwrap();
        // (a second after the computer began)
        let begun = started() + 10_000_000;
        set(w!("LastUsedTimeStart"), begun);
        set(w!("LastUsedTimeStop"), begun + 1);
        let over = std::sync::Arc::new(AtomicBool::new(false));
        let (tx, rx) = channel();
        let (ends, at) = (over.clone(), root.clone());
        let watching = std::thread::spawn(move || {
            let store = Key::open(HKEY_CURRENT_USER, PCWSTR(at.as_ptr())).unwrap();
            watch_in(&store, &ends, &mut |all| tx.send(all).is_ok());
        });
        let next = || rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(next().is_empty());
        set(w!("LastUsedTimeStop"), 0);
        let all = next();
        assert_eq!((all.len(), all[0].microphone, all[0].camera), (1, true, false));
        set(w!("LastUsedTimeStop"), begun + 2);
        assert!(next().is_empty());
        over.store(true, Ordering::Relaxed);
        watching.join().unwrap();
        let _ = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, &root) };
    }

    /// Prints how many use it now, and no names: cargo test real_sensors -- --ignored --nocapture
    #[test]
    #[ignore]
    fn real_sensors() {
        crate::control::prepare_thread();
        let store = Key::open(HKEY_CURRENT_USER, STORE).unwrap();
        let t = std::time::Instant::now();
        let all = look(&store);
        println!("{} programs, microphone {}, camera {}, in {:?}", all.len(), all.iter().filter(|u| u.microphone).count(), all.iter().filter(|u| u.camera).count(), t.elapsed());
        for what in [w!("webcam"), w!("microphone")] {
            let k = Key::open(store.0, what).unwrap();
            // (each has a name that can be read)
            assert!(k.inside().iter().filter(|k| *k != OTHERS).all(|k| !from_store(k).unwrap_or_else(|| short(k)).trim().is_empty()));
        }
    }
}
