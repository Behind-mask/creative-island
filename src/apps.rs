//! The programs on this computer, by name: for "open Spotify".

#[derive(Clone, Debug, PartialEq)]
pub struct App {
    pub name: String,
    /// The file that describes how to start it (.desktop, .lnk).
    pub start: String,
}

/// The program someone means: the name itself, else the one that begins so, else the shortest one
/// with that word in it.
fn best(all: Vec<App>, wanted: &str) -> Option<App> {
    let wanted = wanted.trim().to_lowercase();
    if wanted.is_empty() {
        return None;
    }
    let rank = |a: &App| {
        let name = a.name.to_lowercase();
        if name == wanted {
            Some(0)
        } else if name.starts_with(&wanted) && name[wanted.len()..].starts_with(|c: char| !c.is_alphanumeric()) {
            Some(1)
        } else if wanted.chars().count() >= 3 && name.starts_with(&wanted) {
            Some(2)
        } else if name.split(|c: char| !c.is_alphanumeric()).any(|w| w == wanted) {
            Some(3)
        } else {
            None
        }
    };
    all.into_iter().filter_map(|a| Some((rank(&a)?, a.name.chars().count(), a))).min_by_key(|(r, n, _)| (*r, *n)).map(|(.., a)| a)
}

/// Looks through the folders with programs each time: this takes milliseconds and is rare.
pub fn find(name: &str) -> Option<App> {
    best(system::all(), name)
}

pub fn open(a: &App) -> Result<(), String> {
    system::open(a)
}

/// The program with this name in the system: its .desktop file, without the ending.
#[cfg(unix)]
pub fn by_id(id: &str) -> Option<App> {
    system::by_id(id)
}

/// What a .desktop file says about its program.
#[cfg(unix)]
pub struct Listed {
    pub app: App,
    /// The file's name, without the ending.
    pub id: String,
    /// The class of its windows, or empty.
    pub class: String,
}

/// All programs that belong in a menu.
#[cfg(unix)]
pub fn listed() -> Vec<Listed> {
    system::listed()
}

/// The file with its picture, if there is one: its own, else the one from the desktop's icon theme.
#[cfg(unix)]
pub fn icon(a: &App) -> Option<std::path::PathBuf> {
    system::icon(a)
}

/// What the shell calls the program with this "app user model" name.
#[cfg(windows)]
pub fn shell_name(id: &str) -> String {
    format!("shell:AppsFolder\\{id}")
}

/// Open the program that a notification came from; it comes to the front when it runs already.
pub fn open_id(id: &str) {
    #[cfg(windows)]
    crate::sys::open_file(std::path::Path::new(&shell_name(id)));
    #[cfg(unix)]
    if let Some(Err(e)) = by_id(id).map(|a| open(&a)) {
        eprintln!("creative-island: could not open {id}: {e}");
    }
}

/// Start a program with these words; it stays when this app ends.
#[cfg(unix)]
pub(crate) fn start(words: &[String]) -> Result<(), String> {
    system::start(words)
}

/// What stands in .desktop files. (Tested on every system.)
#[cfg(any(unix, test))]
pub(crate) mod desktop {
    /// The value of a key in the entry's main part.
    pub fn value<'a>(text: &'a str, key: &str) -> Option<&'a str> {
        value_in(text, "Desktop Entry", key)
    }

    /// The same in another part: `[part]`.
    pub fn value_in<'a>(text: &'a str, part: &str, key: &str) -> Option<&'a str> {
        let mut lines = text.lines().skip_while(|l| l.trim().strip_prefix('[').and_then(|l| l.strip_suffix(']')) != Some(part));
        lines.next()?;
        lines.take_while(|l| !l.starts_with('[')).find_map(|l| l.strip_prefix(key)?.trim_start().strip_prefix('=')).map(str::trim)
    }

    /// The words of an Exec line. `fill` has the words for a mark such as %U, by its letter: none,
    /// or as many as there are.
    pub fn exec(line: &str, fill: &dyn Fn(char) -> Vec<String>) -> Vec<String> {
        let (mut out, mut word, mut inside, mut any) = (Vec::new(), String::new(), false, false);
        // (a backslash is written twice in these files)
        let line = line.replace("\\\\", "\\");
        let mut it = line.chars();
        while let Some(c) = it.next() {
            match c {
                '"' => (inside, any) = (!inside, true),
                '\\' if inside => word.extend(it.next()),
                '%' => match it.next() {
                    Some('%') => word.push('%'),
                    Some(mark) => {
                        for (i, w) in fill(mark).into_iter().enumerate() {
                            if i > 0 {
                                out.push(std::mem::take(&mut word));
                            }
                            word.push_str(&w);
                        }
                    }
                    None => {}
                },
                ' ' | '\t' if !inside => {
                    if any || !word.is_empty() {
                        out.push(std::mem::take(&mut word));
                    }
                    any = false;
                }
                c => word.push(c),
            }
        }
        if any || !word.is_empty() {
            out.push(word);
        }
        out
    }

    #[cfg(test)]
    #[test]
    fn marks_and_parts() {
        let two = |c: char| if c == 'F' { vec!["/a b".to_string(), "/c%".into()] } else { Vec::new() };
        assert_eq!(exec("x --files %F -y %i 5%%", &two), ["x", "--files", "/a b", "/c%", "-y", "5%"]);
        let text = "[Desktop Entry]\nName=A\n\n[Desktop Action n]\nName = B\nExec=b\n[Other]\nIcon=c\n";
        assert_eq!([value(text, "Name"), value(text, "Exec")], [Some("A"), None]);
        assert_eq!([value_in(text, "Desktop Action n", "Name"), value_in(text, "Desktop Action n", "Icon"), value_in(text, "x", "Name")], [Some("B"), None, None]);
    }
}

#[cfg(unix)]
mod system {
    use std::path::{Path, PathBuf};

    use super::App;
    use super::desktop::{exec, value};

    fn folders() -> Vec<PathBuf> {
        let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
        let own = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).filter(|p| p.is_absolute()).unwrap_or(home.join(".local/share"));
        let dirs = std::env::var("XDG_DATA_DIRS").ok().filter(|v| !v.is_empty()).unwrap_or("/usr/local/share:/usr/share".into());
        let extra = [home.join(".local/share/flatpak/exports/share"), "/var/lib/flatpak/exports/share".into(), "/var/lib/snapd/desktop".into()];
        std::iter::once(own).chain(dirs.split(':').map(PathBuf::from)).chain(extra).map(|d| d.join("applications")).collect()
    }

    pub(super) fn names(text: &str, file: &str) -> Vec<App> {
        let yes = |k| value(text, k) == Some("true");
        if value(text, "Type") != Some("Application") || yes("NoDisplay") || yes("Hidden") || value(text, "Exec").is_none() {
            return Vec::new();
        }
        let local = format!("Name[{}]", crate::i18n::current().code());
        let app = |n: &str| App { name: n.into(), start: file.into() };
        value(text, "Name").into_iter().chain(value(text, &local)).map(app).collect()
    }

    pub fn all() -> Vec<App> {
        let mut out = Vec::new();
        for f in folders().iter().filter_map(|d| std::fs::read_dir(d).ok()).flatten().flatten() {
            let path = f.path();
            if path.extension().is_some_and(|e| e == "desktop") {
                if let Ok(text) = std::fs::read_to_string(&path) {
                    out.extend(names(&text, &path.to_string_lossy()));
                }
            }
        }
        out
    }

    pub fn listed() -> Vec<super::Listed> {
        // (a file in an earlier folder stands for those with the same name in later ones)
        let (mut out, mut seen) = (Vec::new(), std::collections::HashSet::new());
        for f in folders().iter().filter_map(|d| std::fs::read_dir(d).ok()).flatten().flatten() {
            let path = f.path();
            let Some(id) = path.file_name().and_then(|n| n.to_str()?.strip_suffix(".desktop")).map(String::from) else { continue };
            if !seen.insert(id.clone()) {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(&path) else { continue };
            if let Some(app) = names(&text, &path.to_string_lossy()).pop() {
                out.push(super::Listed { app, id, class: value(&text, "StartupWMClass").unwrap_or("").into() });
            }
        }
        out
    }

    pub fn icon(a: &App) -> Option<PathBuf> {
        let text = std::fs::read_to_string(&a.start).ok()?;
        let named = value(&text, "Icon").filter(|n| !n.is_empty())?;
        if named.starts_with('/') {
            return Some(PathBuf::from(named)).filter(|p| p.is_file());
        }
        let name = [".png", ".svg"].iter().find_map(|e| named.strip_suffix(e)).unwrap_or(named);
        if name.contains('/') {
            return None;
        }
        let all: Vec<PathBuf> = folders().iter().filter_map(|d| d.parent().map(Path::to_path_buf)).collect();
        own_icon(&all, name).or_else(|| {
            let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
            let themes: Vec<PathBuf> = std::iter::once(home.join(".icons")).chain(all.iter().map(|d| d.join("icons"))).collect();
            crate::icon_theme::icon(&themes, name)
        })
    }

    /// What a program brings with it lies here, whatever the theme: the first that is large enough.
    fn own_icon(all: &[PathBuf], name: &str) -> Option<PathBuf> {
        const PLACES: [&str; 12] = [
            "128x128/apps/.png", "256x256/apps/.png", "96x96/apps/.png", "512x512/apps/.png", "scalable/apps/.svg", "64x64/apps/.png", "72x72/apps/.png",
            "48x48/apps/.png", "1024x1024/apps/.png", "32x32/apps/.png", "../../pixmaps/.png", "../../pixmaps/.svg",
        ];
        PLACES.iter().filter_map(|p| p.rsplit_once('/')).flat_map(|(dir, end)| {
            all.iter().map(move |d| match dir.strip_prefix("../../") {
                Some(beside) => d.join(beside),
                None => d.join("icons/hicolor").join(dir),
            }.join(format!("{name}{end}")))
        }).find(|p| p.is_file())
    }

    #[cfg(test)]
    #[test]
    fn a_programs_own_icon() {
        let base = std::env::temp_dir().join(format!("creative-island-own-icon-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        for f in ["a/icons/hicolor/scalable/apps/draw.svg", "b/icons/hicolor/48x48/apps/draw.png", "b/icons/hicolor/256x256/apps/play.png", "a/icons/hicolor/scalable/apps/play.svg", "a/pixmaps/old.svg"] {
            std::fs::create_dir_all(base.join(f).parent().unwrap()).unwrap();
            std::fs::write(base.join(f), "").unwrap();
        }
        let of = |n: &str| own_icon(&[base.join("a"), base.join("b")], n).map(|p| p.strip_prefix(&base).unwrap().to_string_lossy().into_owned());
        assert_eq!(of("draw").as_deref(), Some("a/icons/hicolor/scalable/apps/draw.svg"), "better than a small one");
        assert_eq!(of("play").as_deref(), Some("b/icons/hicolor/256x256/apps/play.png"));
        assert_eq!((of("old").as_deref(), of("none")), (Some("a/pixmaps/old.svg"), None));
        std::fs::remove_dir_all(&base).unwrap();
    }

    pub fn by_id(id: &str) -> Option<App> {
        // (the name comes from another program: only a file in these folders)
        let id = id.trim_end_matches(".desktop");
        if id.is_empty() || id.contains('/') {
            return None;
        }
        folders().iter().map(|d| d.join(format!("{id}.desktop"))).find_map(|p| {
            names(&std::fs::read_to_string(&p).ok()?, &p.to_string_lossy()).pop()
        })
    }

    pub fn open(a: &App) -> Result<(), String> {
        let text = std::fs::read_to_string(&a.start).map_err(|e| e.to_string())?;
        // programs for a terminal, and those the desktop starts itself, are its business
        let mut words = exec(value(&text, "Exec").unwrap_or(""), &|_| Vec::new());
        if value(&text, "Terminal") == Some("true") {
            let id = Path::new(&a.start).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            words = vec!["gtk-launch".into(), id];
        }
        start(&words)
    }

    pub fn start(words: &[String]) -> Result<(), String> {
        use std::os::unix::process::CommandExt;
        let (program, args) = words.split_first().ok_or("no program")?;
        // a group of its own: it stays when this app ends
        let mut child = crate::sys::quiet(program).args(args).process_group(0).spawn().map_err(|e| e.to_string())?;
        let _ = std::thread::Builder::new().name("program".into()).spawn(move || child.wait());
        Ok(())
    }

    #[cfg(test)]
    #[test]
    fn desktop_files() {
        let text = "[Desktop Entry]\nType=Application\nName=Files\nName[id]=Berkas\nExec=\"/opt/my app/x\" --new %U \"a \\\\\"b\\\\\"\" 50%%\n[Desktop Action a]\nName=Other\nNoDisplay=true\n";
        crate::i18n::choose("id");
        let all: Vec<String> = names(text, "f").into_iter().map(|a| a.name).collect();
        crate::i18n::choose("en");
        assert_eq!(all, ["Files", "Berkas"]);
        assert_eq!(exec(value(text, "Exec").unwrap(), &|_| Vec::new()), ["/opt/my app/x", "--new", "a \"b\"", "50%"]);
        assert!(names(&text.replace("Type=Application\n", "Type=Application\nNoDisplay=true\n"), "f").is_empty());
    }
}

#[cfg(windows)]
mod system {
    use std::path::{Path, PathBuf};

    use super::App;

    fn look(dir: &Path, deep: u32, out: &mut Vec<App>) {
        for f in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let path = f.path();
            if path.is_dir() {
                if deep > 0 {
                    look(&path, deep - 1, out);
                }
            } else if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("lnk")) {
                if let Some(name) = path.file_stem() {
                    out.push(App { name: name.to_string_lossy().into_owned(), start: path.to_string_lossy().into_owned() });
                }
            }
        }
    }

    /// The Start menu's entries.
    pub fn all() -> Vec<App> {
        let mut out = Vec::new();
        for base in ["APPDATA", "ProgramData"].iter().filter_map(std::env::var_os).map(PathBuf::from) {
            look(&base.join(r"Microsoft\Windows\Start Menu\Programs"), 3, &mut out);
        }
        out
    }

    pub fn open(a: &App) -> Result<(), String> {
        crate::sys::open_file(Path::new(&a.start));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_one_that_is_meant() {
        let app = |n: &str| App { name: n.into(), start: n.into() };
        let all = || ["Visual Studio Code", "Files", "Firefox Web Browser", "File Roller", "GNU Image Editor"].map(app).to_vec();
        let find = |w: &str| best(all(), w).map(|a| a.name);
        assert_eq!(find("files").as_deref(), Some("Files"));
        assert_eq!(find("Firefox").as_deref(), Some("Firefox Web Browser"));
        assert_eq!(find("code").as_deref(), Some("Visual Studio Code"));
        assert_eq!(find("file").as_deref(), Some("File Roller"));
        assert_eq!([find("the door"), find("e"), find(" ")], [None, None, None]);
    }
}
