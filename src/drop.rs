//! Files that are dropped on a program's icon, or on the Recycle Bin.
//!
//! No shell reads the names of the files, so nothing in them can be taken for a command, and they
//! always begin at the root, so none is taken for an option. What can't go to the bin stays where
//! it is: nothing is deleted for good here.

use std::path::{Path, PathBuf};

use crate::i18n::t;
use crate::model::{AppEvent, Tx};

#[cfg(unix)]
use self::linux as imp;
#[cfg(windows)]
use self::windows as imp;

/// What to tell, in one's language.
const NO_FILES: &str = "drop.no_files";
const CANT_OPEN: &str = "drop.cant_open";
const NO_BIN: &str = "drop.no_bin";

/// How throwing files away went.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Binned {
    /// So many are in the bin now.
    pub gone: usize,
    /// These are still where they were, and why.
    pub left: Vec<(PathBuf, String)>,
}

/// Open files with the program of this key (see `shell::Program`). Waits until the program has
/// been told, which can take a moment: not for the thread that draws.
pub fn open_with(key: &str, files: &[PathBuf]) -> Result<(), String> {
    if files.is_empty() {
        return Err(t(NO_FILES).into());
    }
    let files = files.iter().map(std::path::absolute).collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())?;
    imp::open_with(key, &files)
}

/// Put files into the bin. `AppEvent::Binned` tells how it went.
pub fn to_bin(files: &[PathBuf], tx: Tx) {
    let files = files.to_vec();
    let _ = std::thread::Builder::new().name("bin".into()).spawn(move || {
        let _ = tx.send_event(AppEvent::Binned(throw_away(&files)));
    });
}

fn throw_away(files: &[PathBuf]) -> Binned {
    let mut all = Binned::default();
    imp::each_to_bin(files, &mut |file: &Path, result: Result<(), String>| match result {
        Ok(()) => all.gone += 1,
        Err(e) => all.left.push((file.to_path_buf(), e)),
    });
    all
}

/// Show what is in it.
pub fn open_bin() {
    imp::open_bin();
}

#[cfg(windows)]
pub(crate) use self::windows::{is_away, property, text, Apartment};

#[cfg(windows)]
mod windows {
    use std::ffi::c_void;
    use std::os::windows::process::CommandExt;
    use std::path::{Path, PathBuf, Prefix};
    use std::process::Command;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;

    use windows::core::{implement_decl, w, Interface, Ref, GUID, HRESULT, HSTRING, PCWSTR};
    use windows::Win32::Foundation::{E_ABORT, PROPERTYKEY};
    use windows::Win32::Storage::EnhancedStorage::{PKEY_Link_Arguments, PKEY_Link_TargetParsingPath};
    use windows::Win32::Storage::FileSystem::{GetDriveTypeW, GetVolumeNameForVolumeMountPointW, GetVolumePathNameW};
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE};
    use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
    use windows::Win32::UI::Shell::Common::ITEMIDLIST;
    use windows::Win32::UI::Shell::{
        ApplicationActivationManager, FileOperation, IApplicationActivationManager, IFileOperation, IFileOperationProgressSink,
        IFileOperationProgressSink_Impl, IShellItem, IShellItem2, SHCreateItemFromParsingName, SHCreateShellItemArrayFromIDLists, SHGetIDListFromObject,
        ShellExecuteExW, FOFX_EARLYFAILURE, FOFX_RECYCLEONDELETE, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT,
        FOF_WANTNUKEWARNING, SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW, TSF_DELETE_RECYCLE_IF_POSSIBLE,
    };
    use windows::Win32::UI::WindowsAndMessaging::{AllowSetForegroundWindow, SW_SHOWNORMAL};

    use super::{CANT_OPEN, NO_BIN};
    use crate::i18n::t;

    /// A program for the console gets a window of its own.
    const NEW_CONSOLE: u32 = 0x10;
    /// CreateProcess: only an administrator may start it.
    const NEEDS_ADMINISTRATOR: i32 = 740;
    /// Someone said no to that.
    const CANCELLED: HRESULT = HRESULT(0x8007_04C7_u32 as i32);
    /// GetDriveTypeW: there is no such drive, and: it is on another computer.
    const NO_DRIVE: u32 = 1;
    const REMOTE: u32 = 4;
    /// So many files are looked at to find out how large a folder is.
    const MOST_FILES: u32 = 200_000;

    /// The shell's objects want a thread with an "apartment"; it lasts as long as this.
    pub(crate) struct Apartment(bool);

    impl Apartment {
        pub(crate) fn new() -> Apartment {
            // (it fails on a thread that has another kind already: then that has to do)
            Apartment(unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) }.is_ok())
        }
    }

    impl Drop for Apartment {
        fn drop(&mut self) {
            if self.0 {
                unsafe { CoUninitialize() };
            }
        }
    }

    /// (the shell has errors without a text, such as for a file in use)
    pub(crate) fn text(e: windows::core::Error) -> String {
        Some(e.message()).filter(|m| !m.trim().is_empty()).unwrap_or_else(|| format!("Windows error {:#010X}", e.code().0))
    }

    pub fn open_with(key: &str, files: &[PathBuf]) -> Result<(), String> {
        let _apartment = Apartment::new();
        match key.split_once(':') {
            Some(("id", id)) => match program_of(id) {
                Some((file, args)) => start(&file, &args, files),
                None => activate(id, files),
            },
            Some(("file", file)) => start(Path::new(file), "", files),
            _ => Err(t(CANT_OPEN).into()),
        }
    }

    /// A text that the shell knows about an item.
    pub(crate) fn property(item: &IShellItem2, key: &PROPERTYKEY) -> Option<String> {
        unsafe {
            let s = item.GetString(key).ok()?;
            let text = s.to_string().ok();
            CoTaskMemFree(Some(s.0 as *const c_void));
            text.filter(|t| !t.is_empty())
        }
    }

    /// The program file behind a name of the shell, and what its shortcut starts it with. None for
    /// packaged programs, which nobody starts by their file.
    fn program_of(id: &str) -> Option<(PathBuf, String)> {
        let item: IShellItem2 = crate::shell::imp::item(&crate::apps::shell_name(id))?.cast().ok()?;
        let file = PathBuf::from(crate::shell::imp::in_full(&property(&item, &PKEY_Link_TargetParsingPath)?));
        let own = is_program(&file) && !file.components().any(|c| c.as_os_str().eq_ignore_ascii_case("WindowsApps"));
        own.then(|| (file, property(&item, &PKEY_Link_Arguments).unwrap_or_default()))
    }

    /// (what is run by another program, such as .bat by cmd.exe, would read the names its own way)
    fn is_program(file: &Path) -> bool {
        file.is_absolute() && file.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe"))
    }

    /// These take what they are given as commands: a file's name could hold one, or the file is one.
    fn runs_commands(file: &Path) -> bool {
        const SHELLS: [&str; 13] = [
            "cmd", "powershell", "pwsh", "wsl", "wslhost", "bash", "sh", "wscript", "cscript", "mshta", "rundll32", "regsvr32", "conhost",
        ];
        file.file_stem().is_some_and(|s| SHELLS.iter().any(|n| s.eq_ignore_ascii_case(n)))
    }

    fn start(program: &Path, args: &str, files: &[PathBuf]) -> Result<(), String> {
        if !is_program(program) || runs_commands(program) {
            return Err(t(CANT_OPEN).into());
        }
        let mut c = Command::new(program);
        c.creation_flags(NEW_CONSOLE);
        if !args.is_empty() {
            c.raw_arg(args);
        }
        // (put into quotes where needed by the standard library, for the program itself)
        c.args(files);
        if let Some(dir) = program.parent() {
            c.current_dir(dir);
        }
        match c.spawn() {
            Ok(child) => {
                // it may come to the front
                let _ = unsafe { AllowSetForegroundWindow(child.id()) };
                Ok(())
            }
            Err(e) if e.raw_os_error() == Some(NEEDS_ADMINISTRATOR) => ask_and_start(program, args, files),
            Err(e) => Err(e.to_string()),
        }
    }

    /// Windows asks whether it may, and starts it.
    fn ask_and_start(program: &Path, args: &str, files: &[PathBuf]) -> Result<(), String> {
        use std::os::windows::ffi::OsStrExt;
        let mut line: Vec<u16> = args.encode_utf16().collect();
        for f in files {
            if !line.is_empty() {
                line.push(b' ' as u16);
            }
            quote(&f.as_os_str().encode_wide().collect::<Vec<_>>(), &mut line);
        }
        line.push(0);
        let file = HSTRING::from(program.as_os_str());
        let mut what = SHELLEXECUTEINFOW {
            cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
            lpFile: PCWSTR(file.as_ptr()),
            lpParameters: PCWSTR(line.as_ptr()),
            nShow: SW_SHOWNORMAL.0,
            ..Default::default()
        };
        match unsafe { ShellExecuteExW(&mut what) } {
            Err(e) if e.code() == CANCELLED => Ok(()),
            r => r.map_err(text),
        }
    }

    /// One argument as programs read it: in quotes, a backslash doubled only before a quote.
    fn quote(arg: &[u16], line: &mut Vec<u16>) {
        const QUOTE: u16 = b'"' as u16;
        const BACKSLASH: u16 = b'\\' as u16;
        line.push(QUOTE);
        let mut before = 0;
        for c in arg {
            if *c == QUOTE {
                line.extend(std::iter::repeat_n(BACKSLASH, before + 1));
            }
            before = if *c == BACKSLASH { before + 1 } else { 0 };
            line.push(*c);
        }
        line.extend(std::iter::repeat_n(BACKSLASH, before));
        line.push(QUOTE);
    }

    fn item(file: &Path) -> windows::core::Result<IShellItem> {
        unsafe { SHCreateItemFromParsingName(&HSTRING::from(file.as_os_str()), None) }
    }

    /// A packaged program is handed the files, if it said that it opens such.
    fn activate(id: &str, files: &[PathBuf]) -> Result<(), String> {
        struct Lists(Vec<*const ITEMIDLIST>);
        impl Drop for Lists {
            fn drop(&mut self) {
                self.0.iter().for_each(|l| unsafe { CoTaskMemFree(Some(*l as *const c_void)) });
            }
        }
        let go = || unsafe {
            let mut lists = Lists(Vec::new());
            for f in files {
                lists.0.push(SHGetIDListFromObject(&item(f)?)?);
            }
            let all = SHCreateShellItemArrayFromIDLists(&lists.0)?;
            let manager: IApplicationActivationManager = CoCreateInstance(&ApplicationActivationManager, None, CLSCTX_ALL)?;
            let _ = windows::Win32::System::Com::CoAllowSetForegroundWindow(&manager, None);
            manager.ActivateForFile(&HSTRING::from(id), &all, w!("open"))
        };
        go().map(|_| ()).map_err(text)
    }

    /// Whether a file is on another computer, or on a drive that isn't there: it is not touched to
    /// find out.
    pub(crate) fn is_away(file: &Path) -> bool {
        let Some(std::path::Component::Prefix(p)) = file.components().next() else { return true };
        let (Prefix::Disk(d) | Prefix::VerbatimDisk(d)) = p.kind() else { return true };
        let root = HSTRING::from(format!("{}:\\", d as char));
        matches!(unsafe { GetDriveTypeW(&root) }, NO_DRIVE | REMOTE)
    }

    /// Watches a file go: when it would be deleted for good, it stays.
    struct Sink {
        refused: Arc<AtomicBool>,
        in_bin: Arc<AtomicBool>,
    }

    implement_decl! {
        impl Sink as Sink_Impl: [IFileOperationProgressSink]
    }

    type Done = windows::core::Result<()>;

    #[allow(non_snake_case)]
    impl IFileOperationProgressSink_Impl for Sink_Impl {
        fn PreDeleteItem(&self, flags: u32, _: Ref<IShellItem>) -> Done {
            if flags & TSF_DELETE_RECYCLE_IF_POSSIBLE.0 as u32 != 0 {
                return Ok(());
            }
            self.refused.store(true, Ordering::SeqCst);
            Err(E_ABORT.into())
        }
        fn PostDeleteItem(&self, _: u32, _: Ref<IShellItem>, result: HRESULT, new: Ref<IShellItem>) -> Done {
            if result.is_ok() && !new.is_null() {
                self.in_bin.store(true, Ordering::SeqCst);
            }
            Ok(())
        }
        fn StartOperations(&self) -> Done {
            Ok(())
        }
        fn FinishOperations(&self, _: HRESULT) -> Done {
            Ok(())
        }
        fn PreRenameItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> Done {
            Ok(())
        }
        fn PostRenameItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR, _: HRESULT, _: Ref<IShellItem>) -> Done {
            Ok(())
        }
        fn PreMoveItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR) -> Done {
            Ok(())
        }
        fn PostMoveItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR, _: HRESULT, _: Ref<IShellItem>) -> Done {
            Ok(())
        }
        fn PreCopyItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR) -> Done {
            Ok(())
        }
        fn PostCopyItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR, _: HRESULT, _: Ref<IShellItem>) -> Done {
            Ok(())
        }
        fn PreNewItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> Done {
            Ok(())
        }
        fn PostNewItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR, _: &PCWSTR, _: u32, _: HRESULT, _: Ref<IShellItem>) -> Done {
            Ok(())
        }
        fn UpdateProgress(&self, _: u32, _: u32) -> Done {
            Ok(())
        }
        fn ResetTimer(&self) -> Done {
            Ok(())
        }
        fn PauseTimer(&self) -> Done {
            Ok(())
        }
        fn ResumeTimer(&self) -> Done {
            Ok(())
        }
    }

    /// Whether it is something that can go to a bin at all: not a whole drive (that has no name),
    /// and nothing on another computer. Only looks at the name and the kind of drive.
    fn may_go(file: &Path) -> bool {
        file.is_absolute() && file.file_name().is_some() && !is_away(file)
    }

    /// One after the other, so that one that can't go does not keep the others.
    pub fn each_to_bin(files: &[PathBuf], tell: &mut dyn FnMut(&Path, Result<(), String>)) {
        let _apartment = Apartment::new();
        for f in files {
            tell(f, to_bin(f));
        }
    }

    fn to_bin(file: &Path) -> Result<(), String> {
        if !may_go(file) || !fits(file) {
            return Err(t(NO_BIN).into());
        }
        let (refused, in_bin) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
        let go = || unsafe {
            let sink: IFileOperationProgressSink = Sink { refused: refused.clone(), in_bin: in_bin.clone() }.into();
            let all: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)?;
            // (should Windows still want to delete it for good, it asks first)
            all.SetOperationFlags(FOFX_RECYCLEONDELETE | FOF_ALLOWUNDO | FOF_WANTNUKEWARNING | FOF_NOCONFIRMATION | FOF_SILENT | FOF_NOERRORUI | FOFX_EARLYFAILURE)?;
            all.DeleteItem(&item(file)?, &sink)?;
            all.PerformOperations()?;
            all.GetAnyOperationsAborted()
        };
        let done = go();
        if refused.load(Ordering::SeqCst) {
            return Err(t(NO_BIN).into());
        }
        match done {
            _ if in_bin.load(Ordering::SeqCst) => Ok(()),
            Err(e) => Err(text(e)),
            Ok(_) => Err(t(NO_BIN).into()),
        }
    }

    /// Whether the bin of its drive is in use and large enough: Windows deletes for good what is
    /// too large for it. (Where it writes nothing down about the bin, it has to know itself.)
    fn fits(file: &Path) -> bool {
        let Some(volume) = volume(file) else { return true };
        let key = HSTRING::from(format!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\BitBucket\Volume\{volume}"));
        let number = |name: PCWSTR| {
            let (mut v, mut bytes) = (0u32, 4u32);
            let got = unsafe { RegGetValueW(HKEY_CURRENT_USER, &key, name, RRF_RT_REG_DWORD, None, Some(&mut v as *mut _ as *mut c_void), Some(&mut bytes)) };
            got.is_ok().then_some(v)
        };
        if number(w!("NukeOnDelete")) == Some(1) {
            return false;
        }
        let Some(most) = number(w!("MaxCapacity")) else { return true };
        let (mut left, mut files) = (most as u64 * (1 << 20), MOST_FILES);
        takes(file, &mut left, &mut files)
    }

    /// The number of the drive a file is on: "{...}".
    fn volume(file: &Path) -> Option<String> {
        let (mut root, mut name) = ([0u16; 261], [0u16; 64]);
        unsafe {
            GetVolumePathNameW(&HSTRING::from(file.as_os_str()), &mut root).ok()?;
            GetVolumeNameForVolumeMountPointW(PCWSTR(root.as_ptr()), &mut name).ok()?;
        }
        let name = String::from_utf16_lossy(&name);
        let number = name.get(name.find('{')?..=name.find('}')?)?;
        GUID::try_from(number.trim_matches(['{', '}'])).ok()?;
        Some(number.to_string())
    }

    /// Takes the size of a file, or of all in a folder, from what is left; false: it was not enough.
    fn takes(file: &Path, left: &mut u64, files: &mut u32) -> bool {
        // (a link to elsewhere goes as itself)
        let Ok(m) = std::fs::symlink_metadata(file) else { return true };
        if !m.is_dir() {
            let enough = m.len() <= *left && *files > 0;
            *left = left.saturating_sub(m.len());
            *files = files.saturating_sub(1);
            return enough;
        }
        std::fs::read_dir(file).into_iter().flatten().flatten().all(|f| takes(&f.path(), left, files))
    }

    /// How many are in it. (With thousands Windows counts for half a second.)
    #[cfg(test)]
    fn bin() -> Option<u64> {
        use windows::Win32::UI::Shell::{SHQueryRecycleBinW, SHQUERYRBINFO};
        let mut b = SHQUERYRBINFO { cbSize: size_of::<SHQUERYRBINFO>() as u32, ..Default::default() };
        unsafe { SHQueryRecycleBinW(PCWSTR::null(), &mut b) }.ok()?;
        Some(b.i64NumItems.max(0) as u64)
    }

    pub fn open_bin() {
        crate::sys::open_file(Path::new("shell:RecycleBinFolder"));
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use windows::core::PWSTR;
        use windows::Win32::UI::Shell::CommandLineToArgvW;

        /// (nothing is started: they are refused by their names)
        #[test]
        fn no_commands_from_names() {
            for p in ["cmd.exe", r"WindowsPowerShell\v1.0\PowerShell.exe", "wscript.EXE", "mshta.exe"] {
                let p = format!(r"C:\Windows\System32\{p}");
                assert!(runs_commands(Path::new(&p)) && is_program(Path::new(&p)));
                assert_eq!(start(Path::new(&p), "/k x", &[PathBuf::from(r"C:\a&calc.txt")]), Err(t(CANT_OPEN).into()));
            }
            assert!(!runs_commands(Path::new(r"C:\Windows\notepad.exe")));
        }

        #[test]
        fn quotes() {
            let hard = [r"C:\a b\c.txt", r"C:\a b\", r#"C:\"x" & del "y"#, r#"C:\a\\"b"#, r"C:\%PATH%\^&|<>.txt", "-x", "", r"\\?\C:\a\\"];
            let mut line: Vec<u16> = "x.exe".encode_utf16().collect();
            for h in hard {
                line.push(32);
                quote(&h.encode_utf16().collect::<Vec<_>>(), &mut line);
            }
            line.push(0);
            let read: Vec<String> = unsafe {
                let mut n = 0;
                let all = CommandLineToArgvW(PCWSTR(line.as_ptr()), &mut n);
                (1..n as usize).map(|i| { let p: PWSTR = *all.add(i); p.to_string().unwrap() }).collect()
            };
            assert_eq!(read, hard);
        }

        #[test]
        fn what_is_refused() {
            let f = [PathBuf::from(r"C:\x.txt")];
            for key in [r"file:C:\x.bat", r"file:C:\x.cmd", r"file:x.exe", "file:", "x", ""] {
                assert_eq!(super::super::open_with(key, &f), Err(t(CANT_OPEN).into()), "{key}");
            }
            assert!(super::super::open_with(r"file:C:\no\such\program.exe", &f).is_err());
            assert!(is_away(Path::new(r"\\server\share\a.txt")) && is_away(Path::new(r"\\?\UNC\server\share\a.txt")) && is_away(Path::new("a.txt")));
            assert!(!is_away(&std::env::temp_dir()));
            // (only asked, never tried: no test may put anything but its own files at risk)
            for not in [r"\\server\share\a.txt", r"C:\", r"C:\a\..", "a.txt", ""] {
                assert!(!may_go(Path::new(not)), "{not}");
            }
            assert!(may_go(&std::env::temp_dir().join("a.txt")));
        }

        #[test]
        fn what_fits() {
            let dir = std::env::temp_dir().join(format!("creative-island-fits-{}", std::process::id()));
            std::fs::create_dir_all(dir.join("in")).unwrap();
            std::fs::write(dir.join("a"), [0; 60]).unwrap();
            std::fs::write(dir.join("in").join("b"), [0; 60]).unwrap();
            let of = |mut left: u64, mut files: u32| takes(&dir, &mut left, &mut files);
            assert_eq!([of(120, 9), of(119, 9), of(120, 1)], [true, false, false]);
            assert!(volume(&dir).is_some() && fits(&dir));
            std::fs::remove_dir_all(&dir).unwrap();
        }

        /// Writes the words it was started with into the file that comes first among them: the
        /// program for the test below.
        #[test]
        #[ignore]
        fn told() {
            let mut words = std::env::args().skip_while(|a| a != "--").skip(1);
            if let Some(to) = words.next() {
                let mut words = words.collect::<Vec<_>>().join("\n");
                words.push('.');
                std::fs::write(to, words).unwrap();
            }
        }

        #[test]
        fn a_program_gets_the_files_as_they_are() {
            let me = std::env::current_exe().unwrap();
            let dir = std::env::temp_dir().join(format!("creative-island-told-{}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            let files: Vec<PathBuf> = ["a b.txt", "-x --y.txt", "%PATH% %1 ^& (c).txt", "it's, d;e=.txt", "\u{e9}\u{65e5}.txt"].iter().map(|n| dir.join(n)).collect();
            let wanted = files.iter().map(|f| f.display().to_string()).collect::<Vec<_>>().join("\n") + ".";
            for (i, by) in [start, ask_and_start].into_iter().enumerate() {
                let to = dir.join(format!("told{i}"));
                let args = format!("--exact drop::windows::tests::told --ignored -- \"{}\"", to.display());
                let _apartment = Apartment::new();
                by(&me, &args, &files).unwrap();
                let got = (0..200).find_map(|_| {
                    std::thread::sleep(std::time::Duration::from_millis(50));
                    std::fs::read_to_string(&to).ok().filter(|t| t.ends_with('.'))
                });
                assert_eq!(got.as_deref(), Some(wanted.as_str()));
            }
            // (the program may still be ending)
            let _ = std::fs::remove_dir_all(&dir);
        }

        /// Prints how long it takes to count what is in the bin; changes nothing.
        #[test]
        #[ignore]
        fn counting_the_bin() {
            let t = std::time::Instant::now();
            println!("{:?} in {:?}", bin(), t.elapsed());
        }

        /// Leaves one tiny file of its own in the Recycle Bin.
        #[test]
        #[ignore]
        fn a_file_goes_to_the_bin() {
            let dir = std::env::temp_dir().join(format!("creative-island-bin-{}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            let (file, open) = (dir.join("creative-island test.txt"), dir.join("in use.txt"));
            std::fs::write(&file, "x").unwrap();
            std::fs::write(&open, "x").unwrap();
            // (nobody else may do anything with it)
            let held = std::os::windows::fs::OpenOptionsExt::share_mode(std::fs::OpenOptions::new().read(true), 0).open(&open).unwrap();
            let before = bin().unwrap();
            let t = std::time::Instant::now();
            let all = super::super::throw_away(&[file.clone(), dir.join("missing"), open.clone()]);
            println!("{} gone, {} left, {:?}; in the bin: {before}, then {}", all.gone, all.left.len(), t.elapsed(), bin().unwrap());
            println!("{:?}", all.left.iter().map(|(_, e)| e).collect::<Vec<_>>());
            assert_eq!((all.gone, all.left.len()), (1, 2));
            assert!(!file.exists() && open.exists() && bin().unwrap() == before + 1);
            drop(held);
            std::fs::remove_dir_all(&dir).unwrap();
        }
    }
}

/// (what reads .desktop files is tested on every system)
#[cfg(any(unix, test))]
mod linux {
    use std::path::{Path, PathBuf};

    use super::CANT_OPEN;
    use crate::i18n::t;
    use crate::apps::desktop::{exec, value};

    /// A program that takes one file at a time is started at most so often.
    const MOST: usize = 20;

    #[cfg(unix)]
    pub fn open_with(key: &str, files: &[PathBuf]) -> Result<(), String> {
        let entry = crate::shell::imp::entry(key).ok_or(t(CANT_OPEN))?;
        let text = std::fs::read_to_string(&entry.start).map_err(|e| e.to_string())?;
        commands(&text, &entry.start, files)?.iter().try_for_each(|c| crate::apps::start(c))
    }

    /// What to start so that a program opens these files.
    fn commands(text: &str, entry: &str, files: &[PathBuf]) -> Result<Vec<Vec<String>>, String> {
        let line = value(text, "Exec").ok_or(t(CANT_OPEN))?;
        let uris: Vec<String> = files.iter().map(|f| uri(f)).collect();
        if value(text, "Terminal") == Some("true") {
            // (which terminal is the desktop's business)
            let id = entry.rsplit('/').next().unwrap_or(entry);
            return Ok(vec![["gtk-launch".to_string(), id.to_string()].into_iter().chain(uris).collect()]);
        }
        let takes = std::cell::Cell::new(None);
        exec(line, &|mark| {
            if "fFuU".contains(mark) {
                takes.set(Some(mark));
            }
            Vec::new()
        });
        let paths = || files.iter().map(|f| f.to_str().map(String::from).ok_or_else(|| t(CANT_OPEN).to_string())).collect::<Result<Vec<_>, _>>();
        let all = if matches!(takes.get(), Some('u' | 'U')) { uris } else { paths()? };
        let words = |some: &[String]| {
            let mut words = exec(line, &|mark| match mark {
                'f' | 'F' | 'u' | 'U' => some.to_vec(),
                'i' => value(text, "Icon").filter(|i| !i.is_empty()).map(|i| vec!["--icon".into(), i.into()]).unwrap_or_default(),
                'c' => vec![value(text, "Name").unwrap_or("").into()],
                'k' => vec![entry.into()],
                _ => Vec::new(),
            });
            // (it does not say where: at the end)
            if takes.get().is_none() {
                words.extend_from_slice(some);
            }
            words
        };
        Ok(match takes.get() {
            Some('F' | 'U') => vec![words(&all)],
            _ => all.iter().take(MOST).map(|f| words(std::slice::from_ref(f))).collect(),
        })
    }

    fn uri(file: &Path) -> String {
        #[cfg(unix)]
        let bytes = std::os::unix::ffi::OsStrExt::as_bytes(file.as_os_str()).to_vec();
        #[cfg(windows)]
        let bytes = file.to_string_lossy().into_owned().into_bytes();
        let mut out = String::from("file://");
        for b in bytes {
            match b {
                b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'/' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
                _ => out.push_str(&format!("%{b:02X}")),
            }
        }
        out
    }

    /// (it deletes nothing where there is no bin)
    #[cfg(unix)]
    pub fn each_to_bin(files: &[PathBuf], tell: &mut dyn FnMut(&Path, Result<(), String>)) {
        for f in files {
            let run = || {
                let f = std::path::absolute(f).map_err(|e| e.to_string())?;
                let o = crate::sys::quiet("gio").args(["trash", "--"]).arg(f).stderr(std::process::Stdio::piped()).output().map_err(|e| e.to_string())?;
                let said = String::from_utf8_lossy(&o.stderr).trim().to_string();
                if o.status.success() { Ok(()) } else { Err(if said.is_empty() { t(super::NO_BIN).into() } else { said }) }
            };
            tell(f, run());
        }
    }

    #[cfg(unix)]
    pub fn open_bin() {
        crate::sys::open_file(Path::new("trash:///"));
    }

    #[cfg(test)]
    #[test]
    fn exec_lines() {
        let files: Vec<PathBuf> = vec!["/a/b c%.txt".into(), "/a/-d\".txt".into()];
        let of = |exec: &str| commands(&format!("[Desktop Entry]\nName=The App\nIcon=app\nExec={exec}\n"), "/x/app.desktop", &files).unwrap();
        assert_eq!(of("app --open %F"), [["app", "--open", "/a/b c%.txt", "/a/-d\".txt"]]);
        assert_eq!(of("app %f -y"), [["app", "/a/b c%.txt", "-y"], ["app", "/a/-d\".txt", "-y"]]);
        assert_eq!(of("app %U"), [["app", "file:///a/b%20c%25.txt", "file:///a/-d%22.txt"]]);
        assert_eq!(of("app %i %u")[1], ["app", "--icon", "app", "file:///a/-d%22.txt"]);
        assert_eq!(of("app -t %c -k %k")[0], ["app", "-t", "The App", "-k", "/x/app.desktop", "/a/b c%.txt"]);
        let all = commands("[Desktop Entry]\nTerminal=true\nExec=vi %F\n", "/x/vi.desktop", &files).unwrap();
        assert_eq!(all, [["gtk-launch", "vi.desktop", "file:///a/b%20c%25.txt", "file:///a/-d%22.txt"]]);
        assert!(commands("[Desktop Entry]\nName=x\n", "x", &files).is_err());
    }
}
