//! Files by their names, and then by the words in them, from the index that Windows keeps. One thread asks it, always for what was
//! typed last; it ends with the search window.

use std::path::PathBuf;
use std::sync::mpsc::{channel, Sender};

use crate::model::{AppEvent, Tx};

/// So many at most; and so many are asked for, because some of them are of no use.
const MOST: usize = 24;
#[cfg(windows)]
const ASKED: usize = 80;

/// Someone has stopped typing for so long: then the texts are looked through, too.
const RESTS: std::time::Duration = std::time::Duration::from_millis(120);

/// What programs keep for themselves: nobody looks for a file there.
fn is_inside(p: &std::path::Path) -> bool {
    p.parent().is_some_and(|d| d.components().any(|c| {
        let c = c.as_os_str().to_string_lossy();
        c.starts_with('.') && c != "." && c != ".." || ["node_modules", "__pycache__", "AppData", "site-packages"].iter().any(|n| c.eq_ignore_ascii_case(n))
    }))
}

/// Ask for files with these words in their names; the number comes back with them.
pub struct Files(Sender<(u64, Vec<String>, bool)>);

impl Files {
    pub fn start(tx: Tx) -> Files {
        let (ask, asked) = channel::<(u64, Vec<String>, bool)>();
        let _ = std::thread::Builder::new().name("search".into()).spawn(move || {
            crate::control::prepare_thread();
            let mut index = imp::Index::default();
            let mut next = None;
            while let Some(mut now) = next.take().or_else(|| asked.recv().ok()) {
                // (someone types faster than it answers: only the last one counts)
                while let Ok(newer) = asked.try_recv() {
                    now = newer;
                }
                for inside in [false, true] {
                    // (the names come first; the texts take longer, and nobody waits for old ones)
                    if inside {
                        use std::sync::mpsc::RecvTimeoutError;
                        let waited = asked.recv_timeout(RESTS);
                        let gone = waited == Err(RecvTimeoutError::Disconnected);
                        next = waited.ok();
                        if gone || next.is_some() || !now.2 || !is_long_enough(&now.1) {
                            break;
                        }
                    }
                    let found = index.find(&now.1, inside).unwrap_or_else(|e| {
                        eprintln!("creative-island: Windows' index does not answer: {e}");
                        Vec::new()
                    });
                    let found = found.into_iter().filter(|p| !is_inside(p)).take(MOST).collect();
                    if tx.send_event(AppEvent::Files(now.0, found, inside)).is_err() {
                        return;
                    }
                }
            }
            // (what the index needed takes a few megabytes)
            drop(index);
            #[cfg(windows)]
            // SAFETY: only what nobody has used for some minutes goes.
            unsafe {
                windows::Win32::System::Com::CoFreeUnusedLibraries()
            };
        });
        Files(ask)
    }

    /// `inside`: also those with the words in their texts.
    pub fn ask(&self, number: u64, wanted: &str, inside: bool) {
        let _ = self.0.send((number, parts(wanted), inside));
    }
}

/// The words of it: letters and numbers only, so that nothing else gets into the question.
fn parts(wanted: &str) -> Vec<String> {
    let all: Vec<String> = wanted.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(|w| w.chars().take(60).collect()).take(8).collect();
    // (a single letter would find half of the disk)
    if all.iter().map(|w| w.chars().count()).max().unwrap_or(0) < 2 { Vec::new() } else { all }
}

/// (nearly every text has a word that begins with two given letters)
fn is_long_enough(parts: &[String]) -> bool {
    parts.iter().any(|w| w.chars().count() > 2)
}

#[cfg(windows)]
fn question(parts: &[String], inside: bool) -> String {
    let place = if inside { "System.Search.Contents" } else { "System.FileName" };
    let names: Vec<String> = parts.iter().map(|w| format!("CONTAINS({place}, '\"{w}*\"')")).collect();
    format!("SELECT TOP {ASKED} System.ItemPathDisplay FROM SYSTEMINDEX WHERE SCOPE='file:' AND {} ORDER BY System.DateModified DESC", names.join(" AND "))
}

#[cfg(windows)]
mod imp {
    use windows::core::{Error, Result, BSTR, GUID, HSTRING, PCWSTR};
    use windows::Win32::Foundation::E_UNEXPECTED;
    use windows::Win32::System::Com::{CLSIDFromProgID, CoCreateInstance, IDispatch, CLSCTX_INPROC_SERVER, DISPATCH_METHOD, DISPPARAMS};
    use windows::Win32::System::Variant::{VARIANT, VT_DISPATCH};

    use super::*;

    /// The connection, once there was a question.
    #[derive(Default)]
    pub struct Index(Option<IDispatch>);

    /// Call this by its name.
    fn call(d: &IDispatch, name: &str, args: &[VARIANT]) -> Result<VARIANT> {
        let (name, mut id, mut out) = (HSTRING::from(name), 0, VARIANT::default());
        // (the last one goes first)
        let mut args: Vec<VARIANT> = args.iter().rev().cloned().collect();
        let all = DISPPARAMS { rgvarg: args.as_mut_ptr(), cArgs: args.len() as u32, ..Default::default() };
        // SAFETY: `name`, `args` and `out` outlive both calls.
        unsafe {
            d.GetIDsOfNames(&GUID::zeroed(), &PCWSTR(name.as_ptr()), 1, 0x400, &mut id)?;
            d.Invoke(id, &GUID::zeroed(), 0x400, DISPATCH_METHOD, &all, Some(&mut out), None, None)?;
        }
        Ok(out)
    }

    impl Index {
        pub fn find(&mut self, parts: &[String], inside: bool) -> Result<Vec<PathBuf>> {
            if parts.is_empty() {
                return Ok(Vec::new());
            }
            if self.0.is_none() {
                // SAFETY: COM is ready on this thread, and the text outlives the call.
                let d: IDispatch = unsafe { CoCreateInstance(&CLSIDFromProgID(&HSTRING::from("ADODB.Connection"))?, None, CLSCTX_INPROC_SERVER)? };
                call(&d, "Open", &[VARIANT::from("Provider=Search.CollatorDSO;Extended Properties='Application=Windows';")])?;
                self.0 = Some(d);
            }
            let Some(d) = &self.0 else { return Err(Error::from(E_UNEXPECTED)) };
            let rows = call(d, "Execute", &[VARIANT::from(question(parts, inside).as_str())]);
            if rows.is_err() {
                self.0 = None; // (a new connection the next time)
            }
            let rows = dispatch(&rows?)?;
            // (all in one text; it fails when there are none)
            let Ok(text) = call(&rows, "GetString", &[VARIANT::from(2i32), VARIANT::from(ASKED as i32), VARIANT::from("\t"), VARIANT::from("\n"), VARIANT::from("")]) else { return Ok(Vec::new()) };
            let text = String::from_utf16_lossy(&BSTR::try_from(&text)?);
            Ok(text.lines().map(str::trim).filter(|l| !l.is_empty()).map(PathBuf::from).collect())
        }
    }

    fn dispatch(v: &VARIANT) -> Result<IDispatch> {
        // SAFETY: what is in it is what its type says.
        let d = unsafe {
            let v = &v.Anonymous.Anonymous;
            if v.vt == VT_DISPATCH { (*v.Anonymous.pdispVal).clone() } else { None }
        };
        d.ok_or_else(|| Error::from(E_UNEXPECTED))
    }
}

/// On Linux there is no such index that every desktop has: only the files used lately are found.
#[cfg(unix)]
mod imp {
    use super::*;

    #[derive(Default)]
    pub struct Index;

    impl Index {
        pub fn find(&mut self, _: &[String], _: bool) -> Result<Vec<PathBuf>, String> {
            Ok(Vec::new())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn not_what_programs_keep() {
        let inside = |s: &str| is_inside(std::path::Path::new(s));
        assert!(inside("/home/a/web/node_modules/x/report.ts") && inside("/home/a/.cache/report") && inside("/a/__pycache__/report.pyc"));
        assert!(!inside("/home/a/report.pdf") && !inside("/home/a/.report") && !inside("../report"));
    }

    #[test]
    fn only_words_get_into_the_question() {
        assert_eq!(parts("Report 2026.pdf"), ["Report", "2026", "pdf"]);
        assert!(parts("a").is_empty() && parts("' \" ;--").is_empty());
        #[cfg(windows)]
        {
            let q = question(&parts("x' OR 1=1 --\") DROP"), true);
            assert_eq!(q.matches('\'').count(), 2 + 2 * 5, "{q}");
            assert!(q.contains("Search.Contents") && !question(&parts("abc"), false).contains("Contents"));
        }
    }

    /// The real index, and how long it takes: cargo test --release real_files -- --ignored --nocapture
    #[cfg(windows)]
    #[test]
    #[ignore = "asks Windows"]
    fn real_files() {
        crate::control::prepare_thread();
        let mut i = imp::Index::default();
        for w in ["re", "report", "jpg", "zzqqxx"] {
            for inside in [false, true] {
                let t = std::time::Instant::now();
                let n = i.find(&parts(w), inside).unwrap().len();
                println!("{w} {inside}: {n} in {:?}", t.elapsed());
            }
        }
    }
}
