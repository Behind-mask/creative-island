//! Uninstalling a program: packaged ones by Windows itself, others with the uninstaller they came with.
//! Looking for that changes nothing; `run` does it, and is only called after someone said yes.

#[derive(Clone, Debug, PartialEq)]
pub enum How {
    /// A packaged program, by its full name.
    #[cfg_attr(unix, allow(dead_code))]
    Package(String),
    /// Its own uninstaller, and what to tell that.
    #[cfg_attr(unix, allow(dead_code))]
    Program(String, String),
}

/// What would be uninstalled, as the system calls it.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub name: String,
    pub by: String,
    pub how: How,
}

/// One that Windows lists as installed.
#[cfg_attr(unix, allow(dead_code))]
#[derive(Clone, Debug, Default, PartialEq)]
struct Entry {
    name: String,
    by: String,
    place: String,
    icon: String,
    command: String,
}

/// The program and the rest of a command line. MSI's "change" becomes "uninstall".
#[cfg_attr(unix, allow(dead_code))]
fn parts(command: &str) -> Option<(String, String)> {
    let c = command.trim();
    let (file, rest) = match c.strip_prefix('"') {
        Some(r) => r.split_once('"')?,
        // (many write a place with spaces, and no quotes)
        None => match [".exe", ".bat", ".cmd"].iter().filter_map(|e| c.to_ascii_lowercase().find(e)).min() {
            Some(i) => c.split_at(i + 4),
            None => c.split_once(' ').unwrap_or((c, "")),
        },
    };
    let (file, rest) = (file.trim(), rest.trim());
    let msi = file.to_ascii_lowercase().trim_end_matches(".exe").ends_with("msiexec");
    let change = rest.get(..2).filter(|o| msi && o.eq_ignore_ascii_case("/i")).and_then(|_| rest.get(2..)).map(str::trim_start).filter(|r| r.starts_with('{'));
    let rest = change.map_or_else(|| rest.to_string(), |r| format!("/X{r}"));
    (!file.is_empty()).then(|| (file.into(), rest))
}

/// The entry that belongs to this program; None: none does, or it is not clear which.
#[cfg_attr(unix, allow(dead_code))]
fn choose<'a>(all: &'a [Entry], file: Option<&str>, name: &str) -> Option<&'a Entry> {
    let small = |s: &str| s.trim().trim_matches('"').replace('/', "\\").to_lowercase();
    let file = file.map(small);
    let name = small(name);
    let fits = |e: &Entry| {
        let called = small(&e.name);
        // ("Paint" is not "Paint Shop", but "Paint 5.1" and "Paint (64-bit)" are it)
        let same = called == name || called.strip_prefix(&name).and_then(|r| r.strip_prefix(' ')).is_some_and(|r| r.starts_with(|c: char| c.is_ascii_digit() || c == '(' || c == 'v'));
        let place = small(&e.place).trim_end_matches('\\').to_string();
        // (not a whole disk, nor the folder that all are in)
        let deep = place.matches('\\').count() >= 2;
        let inside = deep && file.as_ref().is_some_and(|f| f.strip_prefix(&place).is_some_and(|r| r.starts_with('\\')));
        let icon = small(e.icon.rsplit_once(',').filter(|(_, n)| n.trim().trim_start_matches('-').chars().all(|c| c.is_ascii_digit())).map_or(e.icon.as_str(), |(f, _)| f));
        let own = file.as_ref().is_some_and(|f| *f == icon);
        // (the same name in another folder is another copy, or another version)
        let elsewhere = deep && file.is_some() && !inside && !own;
        let same = same && !elsewhere;
        (inside as i32 * 4 + own as i32 * 4 + same as i32 * 3, if inside { place.len() } else { 0 })
    };
    let mut good: Vec<_> = all.iter().map(|e| (fits(e), e)).filter(|((v, _), _)| *v > 0).collect();
    good.sort_by_key(|(v, _)| std::cmp::Reverse(*v));
    match good[..] {
        [] => None,
        [(a, x), (b, y), ..] if a == b && x.command != y.command => None,
        [(_, e), ..] => Some(e),
    }
}

/// Sends `AppEvent::Removable` for the program with this key.
#[cfg(windows)]
pub fn ask(key: String, name: String, tx: crate::model::Tx) {
    let _ = std::thread::Builder::new().name("uninstall".into()).spawn(move || {
        crate::control::prepare_thread();
        let found = imp::find(&key, &name);
        let _ = tx.send_event(crate::model::AppEvent::Removable(key, found));
    });
}

/// Do it. A packaged one: `AppEvent::Removed` tells how it went; others have a window of their own.
#[cfg(windows)]
pub fn run(what: How, name: String, tx: crate::model::Tx) {
    let _ = std::thread::Builder::new().name("uninstall".into()).spawn(move || {
        crate::control::prepare_thread();
        let went = match &what {
            How::Package(full) => imp::remove(full).map(|()| true),
            How::Program(file, rest) => imp::start(file, rest).map(|()| false),
        };
        let told = match went {
            Ok(false) => return,
            Ok(true) => Ok(()),
            Err(e) => Err(e),
        };
        let _ = tx.send_event(crate::model::AppEvent::Removed(name, told));
    });
}

#[cfg(unix)]
pub fn ask(_: String, _: String, _: crate::model::Tx) {}
#[cfg(unix)]
pub fn run(_: How, _: String, _: crate::model::Tx) {}

#[cfg(windows)]
mod imp {
    use windows::core::{w, HSTRING, PCWSTR, PWSTR};
    use windows::ApplicationModel::PackageSignatureKind;
    use windows::Management::Deployment::PackageManager;
    use windows::Win32::System::Registry::{
        RegCloseKey, RegEnumKeyExW, RegGetValueW, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_32KEY, KEY_WOW64_64KEY, RRF_RT_REG_DWORD, RRF_RT_REG_SZ,
    };
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    use super::*;

    pub fn find(key: &str, name: &str) -> Option<Found> {
        if let Some((family, _)) = key.strip_prefix("id:").and_then(|i| i.split_once('!')) {
            return package(family).map_err(|e| eprintln!("creative-island: {e}")).ok().flatten();
        }
        let all = entries();
        let e = choose(&all, key.strip_prefix("file:"), name)?;
        let (file, rest) = parts(&e.command)?;
        Some(Found { name: e.name.clone(), by: e.by.clone(), how: How::Program(file, rest) })
    }

    /// None: it belongs to Windows.
    fn package(family: &str) -> windows::core::Result<Option<Found>> {
        // ("": whoever is signed in)
        for p in PackageManager::new()?.FindPackagesByUserSecurityIdPackageFamilyName(&HSTRING::new(), &HSTRING::from(family))? {
            if p.IsFramework()? || p.SignatureKind()? == PackageSignatureKind::System {
                continue;
            }
            return Ok(Some(Found { name: p.DisplayName()?.to_string_lossy(), by: p.PublisherDisplayName()?.to_string_lossy(), how: How::Package(p.Id()?.FullName()?.to_string_lossy()) }));
        }
        Ok(None)
    }

    pub fn remove(full: &str) -> Result<(), String> {
        let done = || PackageManager::new()?.RemovePackageAsync(&HSTRING::from(full))?.join();
        let r = done().map_err(|e| e.message())?;
        match r.ErrorText() {
            Ok(s) if !s.is_empty() => Err(s.to_string_lossy()),
            _ => Ok(()),
        }
    }

    /// (It asks for more rights itself, if it needs them.)
    pub fn start(file: &str, rest: &str) -> Result<(), String> {
        // SAFETY: both texts outlive the call.
        let r = unsafe { ShellExecuteW(None, w!("open"), &HSTRING::from(file), &HSTRING::from(rest), None, SW_SHOWNORMAL) };
        // (5: someone said no)
        if r.0 as usize > 32 || r.0 as usize == 5 { Ok(()) } else { Err(windows::core::Error::from_thread().message()) }
    }

    fn text(k: HKEY, name: PCWSTR) -> String {
        let (mut b, mut n) = ([0u16; 1024], 2048u32);
        // SAFETY: `n` is the size of `b` in bytes; it ends in a zero.
        let ok = unsafe { RegGetValueW(k, None, name, RRF_RT_REG_SZ, None, Some(b.as_mut_ptr() as *mut _), Some(&mut n)) }.is_ok();
        if ok { String::from_utf16_lossy(&b[..(n as usize / 2).min(b.len())]).trim_end_matches('\0').trim().into() } else { String::new() }
    }

    fn is_set(k: HKEY, name: PCWSTR) -> bool {
        let (mut v, mut n) = (0u32, 4u32);
        // SAFETY: `v` has room for the number.
        unsafe { RegGetValueW(k, None, name, RRF_RT_REG_DWORD, None, Some(&mut v as *mut _ as *mut _), Some(&mut n)) }.is_ok() && v != 0
    }

    fn entries() -> Vec<Entry> {
        let mut all = Vec::new();
        for (root, bits) in [(HKEY_LOCAL_MACHINE, KEY_WOW64_64KEY), (HKEY_LOCAL_MACHINE, KEY_WOW64_32KEY), (HKEY_CURRENT_USER, KEY_WOW64_64KEY)] {
            let mut list = HKEY::default();
            // SAFETY: each key that was opened is closed again, and the texts outlive the calls.
            unsafe {
                if RegOpenKeyExW(root, w!(r"Software\Microsoft\Windows\CurrentVersion\Uninstall"), None, KEY_READ | bits, &mut list).is_err() {
                    continue;
                }
                for i in 0.. {
                    let (mut name, mut n, mut k) = ([0u16; 256], 256u32, HKEY::default());
                    if RegEnumKeyExW(list, i, Some(PWSTR(name.as_mut_ptr())), &mut n, None, None, None, None).is_err() {
                        break;
                    }
                    if RegOpenKeyExW(list, PCWSTR(name.as_ptr()), None, KEY_READ | bits, &mut k).is_err() {
                        continue;
                    }
                    let e = Entry { name: text(k, w!("DisplayName")), by: text(k, w!("Publisher")), place: text(k, w!("InstallLocation")), icon: text(k, w!("DisplayIcon")), command: text(k, w!("UninstallString")) };
                    if !e.name.is_empty() && !e.command.is_empty() && !is_set(k, w!("SystemComponent")) && !is_set(k, w!("NoRemove")) {
                        all.push(e);
                    }
                    let _ = RegCloseKey(k);
                }
                let _ = RegCloseKey(list);
            }
        }
        all
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_lines() {
        let p = |s: &str| parts(s).unwrap();
        let of = |a: &str, b: &str| (a.to_string(), b.to_string());
        assert_eq!(p(r#""C:\Program Files\A b\un.exe" /S x"#), of(r"C:\Program Files\A b\un.exe", "/S x"));
        assert_eq!(p(r"C:\Program Files\A b\Un.EXE --all"), of(r"C:\Program Files\A b\Un.EXE", "--all"));
        assert_eq!(p("MsiExec.exe /I{12-34}"), of("MsiExec.exe", "/X{12-34}"));
        assert_eq!(p("msiexec /i {12-34} /q"), of("msiexec", "/X{12-34} /q"));
        assert_eq!(p(r"C:\Some Files\un.cmd /x"), of(r"C:\Some Files\un.cmd", "/x"));
        assert_eq!(p("MsiExec.exe /X{12-34}"), of("MsiExec.exe", "/X{12-34}"));
        assert_eq!([parts(""), parts("\"C:\\never ends")], [None, None]);
    }

    /// Never the wrong one: rather none.
    #[test]
    fn which_one_it_is() {
        let e = |name: &str, place: &str, icon: &str| Entry { name: name.into(), place: place.into(), icon: icon.into(), command: format!("un {name}"), by: String::new() };
        let all = [
            e("Paint Shop", "", ""), e("Paint 5.1", r"C:\Program Files\Paint\", ""), e("Tool", "", r#""C:\Tools\tool.exe",0"#), e("Everything", r"C:\Program Files", ""),
            e("Twice", "", ""), Entry { command: "other".into(), ..e("Twice", "", "") }, e("Disk", r"C:\", ""),
        ];
        let get = |file: Option<&str>, name: &str| choose(&all, file, name).map(|e| e.name.as_str());
        assert_eq!(get(Some(r"c:\program files\paint\bin\paint.exe"), "Paint"), Some("Paint 5.1"));
        assert_eq!(get(None, "paint"), Some("Paint 5.1"));
        assert_eq!(get(Some(r"C:\Tools\Tool.exe"), "My tool"), Some("Tool"));
        assert_eq!(get(Some(r"C:\Program Files\Other\o.exe"), "Other"), None, "a folder that all are in says nothing");
        assert_eq!(get(Some(r"C:\Program Files\Paintings\p.exe"), "Paintings"), None);
        assert_eq!(get(None, "Twice"), None, "two of them");
        // two versions: the one that it is in; and without a file neither
        let all = [e("Foo 1.0", r"C:\Apps\Foo", ""), e("Foo 2.0", r"D:\Other\Foo Two", "")];
        let get = |file: Option<&str>| choose(&all, file, "Foo").map(|e| e.name.as_str());
        assert_eq!([get(Some(r"C:\Apps\Foo\foo.exe")), get(Some(r"D:\Other\Foo Two\foo.exe")), get(Some(r"E:\Copy\foo.exe")), get(None)], [Some("Foo 1.0"), Some("Foo 2.0"), None, None]);
    }

    /// What would be uninstalled for each program here (nothing is): cargo test real_removable -- --ignored --nocapture
    #[cfg(windows)]
    #[test]
    #[ignore = "asks Windows"]
    fn real_removable() {
        crate::control::prepare_thread();
        let all = crate::shell::imp::installed();
        let t = std::time::Instant::now();
        let found = all.iter().filter_map(|p| Some((p.name.clone(), imp::find(&p.key, &p.name)?.name))).collect::<Vec<_>>();
        println!("{} of {} programs, {:?} each", found.len(), all.len(), t.elapsed() / all.len().max(1) as u32);
        for (a, b) in found.iter().filter(|(a, b)| a != b) {
            println!("differs: {a} -> {b}");
        }
    }
}
