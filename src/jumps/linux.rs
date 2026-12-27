//! Linux and BSD: `Actions=` of the program's .desktop file, and its files in recently-used.xbel.

use std::path::PathBuf;

use super::MOST;
use crate::apps::desktop::{exec, value, value_in};

/// The list of recent files is not read when it is larger: it is another program's.
#[cfg(unix)]
const LARGEST: u64 = 8 << 20;

#[cfg(unix)]
#[derive(Clone, Debug, PartialEq)]
pub enum What {
    /// Start this.
    Words(Vec<String>),
    /// Open this with the program of this key.
    Document(String, PathBuf),
}

/// The desktop's list of recent files.
#[cfg(unix)]
fn list() -> String {
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    let data = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).filter(|p| p.is_absolute()).unwrap_or(home.join(".local/share"));
    let list = data.join("recently-used.xbel");
    let small = std::fs::metadata(&list).is_ok_and(|m| m.len() <= LARGEST);
    if small { std::fs::read_to_string(list).unwrap_or_default() } else { String::new() }
}

/// The files that were used lately, the latest first.
#[cfg(unix)]
pub fn files() -> Vec<crate::search::Recent> {
    let there = |p: &PathBuf| is_remote(p) || p.is_file();
    let title = |p: &PathBuf| p.file_name().unwrap_or(p.as_os_str()).to_string_lossy().into_owned();
    recent(&list(), None).into_iter().filter(there).take(super::FILES).map(|p| crate::search::Recent { title: title(&p), file: p }).collect()
}

#[cfg(unix)]
pub fn ask(key: &str) -> Vec<super::Jump> {
    use super::{Jump, Kind};
    let Some(text) = crate::shell::imp::entry(key).and_then(|a| std::fs::read_to_string(a.start).ok()) else { return Vec::new() };
    let list = list();
    // (what is reached through the network may keep us waiting: it is not looked at)
    let there = |p: &PathBuf| is_remote(p) || p.exists();
    let files = recent(&list, Some(&names(&text, key))).into_iter().filter(there).take(MOST);
    let title = |p: &PathBuf| p.file_name().unwrap_or(p.as_os_str()).to_string_lossy().into_owned();
    let documents = files.map(|p| Jump { title: title(&p), kind: Kind::Recent, what: What::Document(key.into(), p) });
    let documents = of_editor(&text).unwrap_or_else(|| documents.collect());
    let tasks = actions(&text, crate::i18n::current().code()).into_iter().map(|(title, words)| Jump { title, kind: Kind::Task, what: What::Words(words) });
    documents.into_iter().chain(tasks).collect()
}

/// The folders and files in the list of an editor that keeps its own. None: it does not.
#[cfg(unix)]
fn of_editor(text: &str) -> Option<Vec<super::Jump>> {
    let start = exec(value(text, "Exec")?, &|_| Vec::new());
    let all = super::editors::recent(start.first()?.rsplit('/').next()?)?;
    let there = |e: &super::editors::Entry| e.file.as_ref().is_none_or(|p| is_remote(p) || p.exists());
    let jump = |e: super::editors::Entry| super::Jump { title: e.title, kind: super::Kind::Recent, what: What::Words(start.iter().cloned().chain(e.words).collect()) };
    Some(all.into_iter().filter(there).take(MOST).map(jump).collect())
}

#[cfg(unix)]
fn is_remote(p: &std::path::Path) -> bool {
    let p = p.to_string_lossy();
    p.contains("/gvfs/") || p.starts_with("/net/")
}

#[cfg(unix)]
pub fn run(what: &What) -> Result<(), String> {
    match what {
        What::Words(w) => crate::apps::start(w),
        What::Document(key, file) => crate::drop::open_with(key, std::slice::from_ref(file)),
    }
}

/// What the entry can do besides starting: the title and the words of each.
fn actions(text: &str, lang: &str) -> Vec<(String, Vec<String>)> {
    let one = |id: &str| {
        let part = format!("Desktop Action {id}");
        let name = value_in(text, &part, &format!("Name[{lang}]")).or_else(|| value_in(text, &part, "Name"))?;
        let words = exec(value_in(text, &part, "Exec")?, &|_| Vec::new());
        (!name.is_empty() && !words.is_empty()).then(|| (name.to_string(), words))
    };
    value(text, "Actions").unwrap_or("").split(';').map(str::trim).filter(|a| !a.is_empty()).filter_map(one).take(MOST).collect()
}

/// By which names a program may have put itself down in the list of recent files, in small letters.
fn names(text: &str, key: &str) -> Vec<String> {
    let program = exec(value(text, "Exec").unwrap_or(""), &|_| Vec::new()).first().and_then(|p| p.rsplit('/').next().map(String::from));
    // (what starts many programs says nothing about this one)
    let own = program.filter(|p| !["env", "sh", "bash", "flatpak", "snap", "python3", "java", "wine"].contains(&p.as_str()));
    [Some(key.to_string()), value(text, "Name").map(String::from), own].into_iter().flatten().filter(|n| !n.is_empty()).map(|n| n.to_lowercase()).collect()
}

/// The files that a program with one of these names had open (None: any program), the latest first.
fn recent(list: &str, names: Option<&[String]>) -> Vec<PathBuf> {
    let mut found: Vec<(String, PathBuf)> = Vec::new();
    for part in list.split("<bookmark ").skip(1) {
        let part = part.split("</bookmark>").next().unwrap_or(part);
        let Some(file) = attribute(part, "href").and_then(|h| path(&h)) else { continue };
        // when this program had it open, not another one
        let when = part.split("<bookmark:application ").skip(1).filter_map(|a| {
            let program = attribute(a, "exec").map(|e| e.trim_matches('\'').split(' ').next().unwrap_or("").rsplit('/').next().unwrap_or("").to_lowercase());
            let its = attribute(a, "name").map(|n| n.to_lowercase());
            let mine = names.is_none_or(|names| [its, program].into_iter().flatten().any(|n| names.contains(&n)));
            mine.then(|| attribute(a, "modified").or_else(|| attribute(part, "modified")).unwrap_or_default())
        });
        // (such times are in order as text)
        if let Some(when) = when.max() {
            found.push((when, file));
        }
    }
    found.sort_by(|a, b| b.0.cmp(&a.0));
    let mut files: Vec<PathBuf> = Vec::new();
    for (_, f) in found {
        if !files.contains(&f) {
            files.push(f);
        }
    }
    files
}

/// An attribute of the first tag, whose name and beginning are cut off.
fn attribute(tag: &str, name: &str) -> Option<String> {
    let tag = tag.split('>').next()?;
    let at = tag.match_indices(name).find(|(i, _)| tag[i + name.len()..].starts_with("=\"") && (*i == 0 || tag[..*i].ends_with(char::is_whitespace)))?.0;
    let v = tag[at + name.len() + 2..].split('"').next()?;
    Some(v.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&"))
}

/// The file an address stands for; None for what is not on this computer.
pub(super) fn path(address: &str) -> Option<PathBuf> {
    let out = unquote(address.strip_prefix("file://")?);
    let ok = out.first() == Some(&b'/') && !out.contains(&0);
    #[cfg(unix)]
    let file = <std::ffi::OsString as std::os::unix::ffi::OsStringExt>::from_vec(out);
    #[cfg(windows)]
    let file = String::from_utf8_lossy(&out).into_owned();
    ok.then(|| file.into())
}

/// The bytes of a part of an address: %20 is a space.
pub(super) fn unquote(part: &str) -> Vec<u8> {
    let (rest, mut out) = (part.as_bytes(), Vec::new());
    let mut i = 0;
    while i < rest.len() {
        let hex = |b: Option<&u8>| b.and_then(|b| (*b as char).to_digit(16));
        match (rest[i], hex(rest.get(i + 1)), hex(rest.get(i + 2))) {
            (b'%', Some(a), Some(b)) => {
                out.push((a * 16 + b) as u8);
                i += 3;
            }
            (c, ..) => {
                out.push(c);
                i += 1;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_an_entry_can_do() {
        let text = "[Desktop Entry]\nName=Web\nExec=/usr/bin/web %u\nActions=new;private;none;\n\
            [Desktop Action new]\nName=New window\nName[id]=Jendela baru\nExec=web --new %u\n\
            [Desktop Action private]\nName=Private\nExec=\"/opt/the web/web\" --private\n[Desktop Action none]\nName=None\n";
        let all = actions(text, "id");
        assert_eq!(all, [("Jendela baru".into(), vec!["web".into(), "--new".into()]), ("Private".into(), vec!["/opt/the web/web".into(), "--private".into()])]);
        assert_eq!(names(text, "Web-browser"), ["web-browser", "web", "web"]);
        assert!(actions("[Desktop Entry]\nName=Web\n", "en").is_empty());
    }

    #[test]
    fn recent_files_of_one_program() {
        let entry = |href: &str, app: &str, exec: &str, when: &str| {
            format!("<bookmark href=\"{href}\" added=\"1\" modified=\"9\" visited=\"1\">\n<info><metadata><bookmark:applications>\n\
                <bookmark:application name=\"{app}\" exec=\"&apos;{exec} %u&apos;\" modified=\"{when}\" count=\"1\"/></bookmark:applications></metadata></info></bookmark>\n")
        };
        let list = format!("<?xml version=\"1.0\"?><xbel>{}{}{}{}{}</xbel>",
            entry("file:///a/old%20one%26.txt", "Editor", "ed", "2024-01-01T00:00:00Z"),
            entry("file:///a/b&amp;c%.txt", "x", "/usr/bin/ed", "2024-02-01T00:00:00Z"),
            entry("file:///a/other.txt", "Viewer", "view", "2024-03-01T00:00:00Z"),
            entry("https://example.org/", "Editor", "ed", "2024-03-01T00:00:00Z"),
            entry("file:///a/old%20one%26.txt", "Editor", "ed", "2024-04-01T00:00:00Z"));
        assert_eq!(recent(&list, Some(&["editor".into(), "ed".into()])), [PathBuf::from("/a/old one&.txt"), "/a/b&c%.txt".into()]);
        for broken in ["<bookmark ", "<bookmark href=\"", "<bookmark href=\"file://%2\"><bookmark:application name=\"editor\"", "\u{e9}<bookmark hrefé=\"x"] {
            assert!(recent(broken, Some(&["editor".into()])).is_empty());
        }
    }
}
