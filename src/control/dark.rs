//! Linux: the desktop's light and dark mode, for GNOME (and those that keep its settings) and Xfce.
//!
//! Programs ask for `color-scheme`. Older ones, and the frames of windows, only know a theme by its
//! name: so the light or dark one of the same family is chosen as well, if it is installed. Without
//! one the theme stays as it is.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Mutex;

/// Where a desktop keeps the name of a theme.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Kept {
    Gnome(&'static str),
    /// Channel and property.
    Xfce(&'static str, &'static str),
}

/// `folder`: where such themes are installed. `file`: what one of them has in it.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Part {
    kept: Kept,
    folder: &'static str,
    file: &'static str,
}

const INTERFACE: &str = "org.gnome.desktop.interface";
const SCHEME: &str = "color-scheme";

const GNOME: &[Part] = &[
    Part { kept: Kept::Gnome("gtk-theme"), folder: "themes", file: "gtk-3.0" },
    Part { kept: Kept::Gnome("icon-theme"), folder: "icons", file: "index.theme" },
];
const XFCE: &[Part] = &[
    Part { kept: Kept::Xfce("xsettings", "/Net/ThemeName"), folder: "themes", file: "gtk-3.0" },
    Part { kept: Kept::Xfce("xsettings", "/Net/IconThemeName"), folder: "icons", file: "index.theme" },
    Part { kept: Kept::Xfce("xfwm4", "/general/theme"), folder: "themes", file: "xfwm4" },
    // (xdg-desktop-portal tells programs in a sandbox these)
    Part { kept: Kept::Gnome("gtk-theme"), folder: "themes", file: "gtk-3.0" },
    Part { kept: Kept::Gnome("icon-theme"), folder: "icons", file: "index.theme" },
];

/// None: a desktop we don't know this of (as XDG_CURRENT_DESKTOP names it).
fn parts(desktop: &str) -> Option<&'static [Part]> {
    let is = |n: &str| desktop.split(':').any(|d| d.eq_ignore_ascii_case(n));
    match () {
        _ if is("XFCE") => Some(XFCE),
        _ if ["GNOME", "Unity", "Budgie"].into_iter().any(is) => Some(GNOME),
        _ => None,
    }
}

fn here() -> Option<&'static [Part]> {
    parts(&std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default())
}

/// What it prints. None: it is not there, or did not work.
fn said(program: &str, args: &[&str]) -> Option<String> {
    let out = crate::sys::quiet(program).args(args).stdout(Stdio::piped()).output().ok().filter(|o| o.status.success())?;
    Some(String::from_utf8_lossy(&out.stdout).trim().trim_matches('\'').to_string())
}

impl Kept {
    fn read(self) -> Option<String> {
        match self {
            Kept::Gnome(key) => said("gsettings", &["get", INTERFACE, key]),
            Kept::Xfce(channel, property) => said("xfconf-query", &["-c", channel, "-p", property]),
        }.filter(|s| !s.is_empty())
    }

    fn write(self, name: &str) -> bool {
        match self {
            Kept::Gnome(key) => said("gsettings", &["set", INTERFACE, key, name]),
            Kept::Xfce(channel, property) => said("xfconf-query", &["-c", channel, "-p", property, "-s", name]),
        }.is_some()
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Shade {
    Light,
    Dark,
    /// It does not say.
    Plain,
}

/// A theme's name without the words for light and dark, and which of them it had. ("Linux-Lite" and
/// "Linux-Dark" belong together.)
fn family(name: &str) -> (String, Shade) {
    let mut shade = Shade::Plain;
    let lower = name.to_lowercase();
    let rest: Vec<&str> = lower.split(['-', '_', ' ']).filter(|w| match *w {
        "dark" => {
            shade = Shade::Dark;
            false
        }
        "light" | "lite" => {
            if shade == Shade::Plain {
                shade = Shade::Light;
            }
            false
        }
        _ => true,
    }).collect();
    (rest.join("-"), shade)
}

/// The dark (or light) one that belongs to `now`. `before`: one that was in use earlier, which is
/// taken if it fits. None: `now` is right already, or there is no such theme.
fn partner(now: &str, dark: bool, installed: &[String], before: Option<&str>) -> Option<String> {
    let (own, shade) = family(now);
    if (shade == Shade::Dark) == dark {
        return None;
    }
    let fits = |name: &str| {
        let (f, s) = family(name);
        f == own && (s == Shade::Dark) == dark
    };
    if let Some(b) = before.filter(|b| fits(b) && installed.iter().any(|i| i == b)) {
        return Some(b.to_string());
    }
    // (one that says it is light rather than one that says nothing)
    installed.iter().filter(|i| fits(i)).min_by_key(|i| (family(i).1 == Shade::Plain, i.as_str())).cloned()
}

/// The folders themes are in, for "themes" or "icons".
fn bases(folder: &str) -> Vec<PathBuf> {
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    let own = std::env::var_os("XDG_DATA_HOME").filter(|v| !v.is_empty()).map_or(home.join(".local/share"), PathBuf::from);
    let all = std::env::var("XDG_DATA_DIRS").ok().filter(|v| !v.is_empty()).unwrap_or("/usr/local/share:/usr/share".into());
    let mut dirs = vec![home.join(format!(".{folder}")), own.join(folder)];
    dirs.extend(all.split(':').map(|d| Path::new(d).join(folder)));
    dirs
}

fn installed(bases: &[PathBuf], file: &str) -> Vec<String> {
    let mut all: Vec<String> = bases.iter().filter_map(|b| std::fs::read_dir(b).ok()).flat_map(|d| d.flatten())
        .filter(|e| e.path().join(file).exists())
        .filter_map(|e| e.file_name().into_string().ok()).collect();
    all.sort();
    all.dedup();
    all
}

/// None: not on this desktop.
pub fn get() -> Option<bool> {
    let parts = here()?;
    match said("gsettings", &["get", INTERFACE, SCHEME]).as_deref() {
        Some("prefer-dark") => Some(true),
        Some("prefer-light") => Some(false),
        // (it has no opinion, or is older than this setting: the theme's name tells)
        _ => parts[0].kept.read().map(|name| family(&name).1 == Shade::Dark),
    }
}

pub fn set(dark: bool) -> Result<(), String> {
    /// What was in use before we changed it, light or dark: someone's own choice comes back.
    static BEFORE: Mutex<Vec<(Part, bool, String)>> = Mutex::new(Vec::new());
    let failed = || crate::i18n::t("control.failed").to_string();
    let parts = here().ok_or_else(failed)?;
    let mut good = Kept::Gnome(SCHEME).write(if dark { "prefer-dark" } else { "prefer-light" });
    let mut before = BEFORE.lock().unwrap_or_else(|e| e.into_inner());
    for part in parts {
        let Some(now) = part.kept.read() else { continue };
        let last = before.iter().find(|(p, d, _)| p == part && *d == dark).map(|(.., name)| name.as_str());
        let Some(to) = partner(&now, dark, &installed(&bases(part.folder), part.file), last) else { continue };
        if part.kept.write(&to) {
            good = true;
            before.retain(|(p, d, _)| p != part || *d == dark);
            before.push((*part, !dark, now));
        }
    }
    if good { Ok(()) } else { Err(failed()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_other_one_of_the_family() {
        let all = ["Adwaita", "Adwaita-dark", "Greybird", "Greybird-accessibility", "Greybird-dark", "Greybird-dark-accessibility", "Linux-Dark", "Linux-Lite",
            "Papirus", "Papirus-Dark", "Papirus-Light", "Retro", "WhiteSur", "WhiteSur-dark", "WhiteSur-light"].map(String::from);
        let to = |now, dark| partner(now, dark, &all, None);
        for (light, dark) in [("Adwaita", "Adwaita-dark"), ("Greybird-accessibility", "Greybird-dark-accessibility"), ("Linux-Lite", "Linux-Dark"), ("WhiteSur-light", "WhiteSur-dark")] {
            assert_eq!((to(light, true).as_deref(), to(dark, false).as_deref()), (Some(dark), Some(light)));
            assert_eq!((to(light, false), to(dark, true)), (None, None), "it is right already");
        }
        assert_eq!(to("Retro", true), None, "there is no dark one");
        // someone's own choice comes back, but only one that belongs there
        let back = |before| partner("Papirus-Dark", false, &all, Some(before));
        assert_eq!([back("Papirus"), back("Papirus-Light"), back("Retro"), back("Papirus-Dark")].map(Option::unwrap), ["Papirus", "Papirus-Light", "Papirus-Light", "Papirus-Light"]);
        assert_eq!(partner("Papirus-Dark", false, &all[..8], Some("Papirus")), None, "it is gone");
    }

    #[test]
    fn only_desktops_we_know() {
        assert_eq!((parts("XFCE"), parts("ubuntu:GNOME")), (Some(XFCE), Some(GNOME)));
        assert_eq!((parts("KDE"), parts("")), (None, None));
    }
}
