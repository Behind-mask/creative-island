//! VS Code and the editors made from it keep their recent folders in a list of their own, an
//! SQLite file, and not in the desktop's list of recent files.

use serde_json::Value;

use super::linux::{path, unquote};

/// One line of an editor's list.
#[derive(Debug, PartialEq)]
pub struct Entry {
    pub title: String,
    /// What the editor is started with to open it.
    pub words: [String; 2],
    /// Where it is, if it is on this computer.
    pub file: Option<std::path::PathBuf>,
}

/// The entries of `history.recentlyOpenedPathsList`, the latest first.
fn entries(json: &str) -> Vec<Entry> {
    let v: Value = serde_json::from_str(json).unwrap_or_default();
    let one = |e: &Value| {
        let (address, flag) = match (e["folderUri"].as_str(), e["workspace"]["configPath"].as_str(), e["fileUri"].as_str()) {
            (Some(a), ..) => (a, "--folder-uri"),
            (_, Some(a), _) | (_, _, Some(a)) => (a, "--file-uri"),
            _ => return None,
        };
        let (kind, rest) = address.split_once("://")?;
        let (host, place) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
        let words = |s: &str| String::from_utf8_lossy(&unquote(s)).into_owned();
        let place = words(place);
        let name = place.trim_end_matches('/').rsplit('/').next().filter(|n| !n.is_empty()).unwrap_or("/");
        let title = if kind == "vscode-remote" {
            // such as ssh-remote+10.0.0.1: the same folder may be on several computers
            let host = words(host);
            let (by, host) = host.split_once('+').unwrap_or((&host, ""));
            let by = if by == "ssh-remote" { "SSH" } else { by };
            if host.is_empty() { format!("{name} [{by}]") } else { format!("{name} [{by}: {host}]") }
        } else {
            name.to_string()
        };
        Some(Entry { title, words: [flag.into(), address.into()], file: path(address) })
    };
    v["entries"].as_array().into_iter().flatten().filter_map(one).collect()
}

/// Where the editor with this program may keep its list, below the home folder: the first that has
/// one counts. None: it is not such an editor.
#[cfg(unix)]
fn places(program: &str) -> Option<&'static [&'static str]> {
    Some(match program {
        // (newer ones share the list between their profiles)
        "code" => &[".vscode-shared/sharedStorage/state.vscdb", ".config/Code/User/globalStorage/state.vscdb"],
        "code-insiders" => &[".config/Code - Insiders/User/globalStorage/state.vscdb"],
        "code-oss" => &[".config/Code - OSS/User/globalStorage/state.vscdb"],
        "codium" => &[".config/VSCodium/User/globalStorage/state.vscdb"],
        "cursor" => &[".config/Cursor/User/globalStorage/state.vscdb"],
        _ => return None,
    })
}

/// What this program had open lately. None: it keeps no list that we know.
#[cfg(unix)]
pub fn recent(program: &str) -> Option<Vec<Entry>> {
    let home = std::path::PathBuf::from(std::env::var_os("HOME")?);
    places(program)?.iter().map(|p| home.join(p)).filter(|p| p.is_file()).find_map(|p| sqlite::history(&p)).map(|t| entries(&t))
}

/// The system's own libsqlite3, loaded only when it is needed: without it there is no list.
#[cfg(unix)]
mod sqlite {
    use std::ffi::{c_char, c_int, c_void, CStr, CString};
    use std::os::unix::ffi::OsStrExt;
    use std::ptr::null_mut;

    const READ_ONLY: c_int = 1;
    const ROW: c_int = 100;

    /// The value of the list in this file, which is only read.
    pub fn history(file: &std::path::Path) -> Option<String> {
        let file = CString::new(file.as_os_str().as_bytes()).ok()?;
        // SAFETY: the types are those of sqlite3.h; the value is copied before its statement ends,
        // and the statement ends before its database does. The library stays loaded.
        unsafe {
            let lib = libc::dlopen(c"libsqlite3.so.0".as_ptr(), libc::RTLD_NOW);
            if lib.is_null() {
                return None;
            }
            let find = |name: &CStr| Some(libc::dlsym(lib, name.as_ptr())).filter(|p| !p.is_null());
            macro_rules! function {
                ($name:literal, $t:ty) => { std::mem::transmute::<*mut c_void, $t>(find($name)?) };
            }
            let open = function!(c"sqlite3_open_v2", unsafe extern "C" fn(*const c_char, *mut *mut c_void, c_int, *const c_char) -> c_int);
            let wait = function!(c"sqlite3_busy_timeout", unsafe extern "C" fn(*mut c_void, c_int) -> c_int);
            let prepare = function!(c"sqlite3_prepare_v2", unsafe extern "C" fn(*mut c_void, *const c_char, c_int, *mut *mut c_void, *mut *const c_char) -> c_int);
            let step = function!(c"sqlite3_step", unsafe extern "C" fn(*mut c_void) -> c_int);
            let blob = function!(c"sqlite3_column_blob", unsafe extern "C" fn(*mut c_void, c_int) -> *const u8);
            let bytes = function!(c"sqlite3_column_bytes", unsafe extern "C" fn(*mut c_void, c_int) -> c_int);
            let finalize = function!(c"sqlite3_finalize", unsafe extern "C" fn(*mut c_void) -> c_int);
            let close = function!(c"sqlite3_close", unsafe extern "C" fn(*mut c_void) -> c_int);

            let (mut db, mut query, mut found) = (null_mut(), null_mut(), None);
            if open(file.as_ptr(), &mut db, READ_ONLY, std::ptr::null()) == 0 {
                wait(db, 300); // (the editor may be writing)
                let text = c"select value from ItemTable where key='history.recentlyOpenedPathsList'";
                if prepare(db, text.as_ptr(), -1, &mut query, null_mut()) == 0 && step(query) == ROW {
                    let (at, long) = (blob(query, 0), bytes(query, 0));
                    if !at.is_null() && long > 0 {
                        found = Some(String::from_utf8_lossy(std::slice::from_raw_parts(at, long as usize)).into_owned());
                    }
                }
                finalize(query);
            }
            close(db);
            found
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_of_an_editor() {
        let json = r#"{"entries":[
            {"folderUri":"vscode-remote://ssh-remote%2B10.0.0.1/home/me/web%20site","label":"x"},
            {"folderUri":"file:///home/me/my%20app/"},
            {"workspace":{"id":"1","configPath":"file:///home/me/all.code-workspace"}},
            {"fileUri":"file:///home/me/notes.txt"},
            {"folderUri":"vscode-remote://wsl/"},
            {"folderUri":7},{"other":1},3]}"#;
        let all: Vec<(String, String)> = entries(json).into_iter().map(|e| (e.title, e.words.join(" "))).collect();
        let want = [
            ("web site [SSH: 10.0.0.1]", "--folder-uri vscode-remote://ssh-remote%2B10.0.0.1/home/me/web%20site"),
            ("my app", "--folder-uri file:///home/me/my%20app/"),
            ("all.code-workspace", "--file-uri file:///home/me/all.code-workspace"),
            ("notes.txt", "--file-uri file:///home/me/notes.txt"),
            ("/ [wsl]", "--folder-uri vscode-remote://wsl/"),
        ];
        assert_eq!(all, want.map(|(a, b)| (a.to_string(), b.to_string())));
        let files: Vec<_> = entries(json).into_iter().map(|e| e.file).collect();
        assert_eq!(files[..2], [None, Some("/home/me/my app/".into())]);
        for broken in ["", "[]", "{\"entries\":{}}", "{\"entries\":[{\"folderUri\":\"x\"}]}"] {
            assert!(entries(broken).is_empty());
        }
    }

    /// `cargo test -- --ignored --nocapture what_code_had_open`
    #[cfg(unix)]
    #[test]
    #[ignore = "shows the list of the VS Code on this computer"]
    fn what_code_had_open() {
        for e in recent("code").expect("no list") {
            println!("{}   {}", e.title, e.words.join(" "));
        }
    }
}
