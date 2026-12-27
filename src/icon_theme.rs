//! Icons from the desktop's icon theme (Linux, BSD), for programs that bring no picture of their own:
//! https://specifications.freedesktop.org/icon-theme-spec

use std::path::{Path, PathBuf};

use crate::apps::desktop::value_in;

/// So many themes are looked at: the one in use, and those it builds on.
const THEMES: usize = 8;
/// As large as an icon is needed (pixels); a larger one is as good.
const ENOUGH: u32 = 128;

/// The file with the icon `name`: from the theme in use, or one it builds on.
pub fn icon(bases: &[PathBuf], name: &str) -> Option<PathBuf> {
    find(bases, &in_use().unwrap_or_else(|| "Adwaita".into()), name)
}

/// `bases`: the folders with themes.
fn find(bases: &[PathBuf], theme: &str, name: &str) -> Option<PathBuf> {
    if name.is_empty() || name.contains('/') {
        return None;
    }
    let mut themes = vec![theme.to_string()];
    let mut i = 0;
    while let Some(theme) = themes.get(i).cloned() {
        i += 1;
        // (a theme may lie in several of the folders; the first index counts)
        let folders: Vec<PathBuf> = bases.iter().map(|b| b.join(&theme)).filter(|d| d.is_dir()).collect();
        let Some(index) = folders.iter().find_map(|d| std::fs::read_to_string(d.join("index.theme")).ok()) else { continue };
        if let Some(found) = best(&folders, &index, name) {
            return Some(found);
        }
        for more in list(value_in(&index, "Icon Theme", "Inherits")) {
            if themes.len() < THEMES && !more.contains('/') && !themes.iter().any(|t| t == more) {
                themes.push(more.to_string());
            }
        }
    }
    None
}

fn list(value: Option<&str>) -> impl Iterator<Item = &str> {
    value.unwrap_or_default().split(',').map(str::trim).filter(|s| !s.is_empty())
}

/// The largest one in a theme. (Small ones are often drawn with less in them, even as .svg.)
fn best(folders: &[PathBuf], index: &str, name: &str) -> Option<PathBuf> {
    let all = list(value_in(index, "Icon Theme", "Directories")).chain(list(value_in(index, "Icon Theme", "ScaledDirectories")));
    let mut best: Option<(u32, PathBuf)> = None;
    // (symbolic ones have one colour, for bars and menus)
    for dir in all.filter(|d| !d.contains("symbolic") && !d.split('/').any(|p| p == "..")) {
        let number = |key: &str| value_in(index, dir, key).and_then(|v| v.parse::<u32>().ok());
        let size = number("Size").unwrap_or(0).max(if value_in(index, dir, "Type") == Some("Scalable") { number("MaxSize").unwrap_or(0) } else { 0 });
        let size = size.saturating_mul(number("Scale").unwrap_or(1)).min(ENOUGH);
        if best.as_ref().is_some_and(|(s, _)| *s >= size) {
            continue;
        }
        let files = folders.iter().flat_map(|f| ["svg", "png"].map(|end| f.join(dir).join(format!("{name}.{end}"))));
        if let Some(file) = files.into_iter().find(|f| f.is_file()) {
            best = Some((size, file));
        }
    }
    best.map(|(_, f)| f)
}

/// The theme's name, as the desktop tells it to all programs, or as it stands in GTK's settings.
fn in_use() -> Option<String> {
    from_desktop().or_else(|| {
        let config = crate::settings::config_dir().parent().map(Path::to_path_buf)?;
        ["gtk-4.0", "gtk-3.0"].iter().find_map(|d| {
            let text = std::fs::read_to_string(config.join(d).join("settings.ini")).ok()?;
            value_in(&text, "Settings", "gtk-icon-theme-name").map(|v| v.trim_matches('"').to_string())
        })
    }).filter(|n| !n.is_empty() && !n.contains('/'))
}

/// https://specifications.freedesktop.org/xsettings-spec
fn from_desktop() -> Option<String> {
    use x11rb::connection::Connection;
    use x11rb::protocol::xproto::{AtomEnum, ConnectionExt};
    std::env::var_os("DISPLAY")?;
    let (conn, screen) = x11rb::connect(None).ok()?;
    let atom = |n: &str| Some(conn.intern_atom(false, n.as_bytes()).ok()?.reply().ok()?.atom);
    let owner = conn.get_selection_owner(atom(&format!("_XSETTINGS_S{screen}"))?).ok()?.reply().ok()?.owner;
    if owner == x11rb::NONE {
        return None;
    }
    let all = conn.get_property(false, owner, atom("_XSETTINGS_SETTINGS")?, AtomEnum::ANY, 0, 1 << 16).ok()?.reply().ok()?.value;
    let _ = conn.flush();
    text_in(&all, "Net/IconThemeName")
}

/// A text among the desktop's settings.
fn text_in(all: &[u8], wanted: &str) -> Option<String> {
    let big = *all.first()? == 1;
    let two = |at: usize| Some([*all.get(at)?, *all.get(at + 1)?]).map(|b| if big { u16::from_be_bytes(b) } else { u16::from_le_bytes(b) } as usize);
    let four = |at: usize| all.get(at..at.checked_add(4)?)?.try_into().ok().map(|b| if big { u32::from_be_bytes(b) } else { u32::from_le_bytes(b) } as usize);
    let padded = |n: usize| n.checked_next_multiple_of(4);
    let mut at = 12;
    for _ in 0..four(8)? {
        let (kind, long) = (*all.get(at)?, two(at + 2)?);
        let name = all.get(at + 4..at + 4 + long)?;
        // (after the name: when it was changed)
        at += 4 + padded(long)? + 4;
        match kind {
            0 => at += 4,
            1 => {
                let long = four(at)?;
                let text = all.get(at + 4..(at + 4).checked_add(long)?)?;
                if name == wanted.as_bytes() {
                    return String::from_utf8(text.to_vec()).ok();
                }
                at += 4 + padded(long)?;
            }
            2 => at += 8,
            _ => return None,
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_largest_and_from_what_it_builds_on() {
        let base = std::env::temp_dir().join(format!("creative-island-theme-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let put = |file: &str, text: &str| {
            let f = base.join(file);
            std::fs::create_dir_all(f.parent().unwrap()).unwrap();
            std::fs::write(f, text).unwrap();
        };
        put("own/Mine/index.theme", "[Icon Theme]\nName=x\nInherits=Other, Mine,../bad\nDirectories=apps/16,apps/scalable,apps/symbolic,../out\nScaledDirectories=apps@2x/16\n\
            [apps/16]\nSize=16\n[apps@2x/16]\nSize=16\nScale=2\n[apps/scalable]\nSize=48\nMaxSize=256\nType=Scalable\n[apps/symbolic]\nSize=512\n[../out]\nSize=512\n");
        put("all/Other/index.theme", "[Icon Theme]\nInherits=Mine\nDirectories=64/apps\n[64/apps]\nSize=64\n");
        for f in ["own/Mine/apps/16/term.svg", "own/Mine/apps@2x/16/term.svg", "own/Mine/apps/scalable/term.svg", "own/Mine/apps/symbolic/term.svg", "own/out/term.png",
            "own/Mine/apps/16/mail.png", "own/Mine/apps@2x/16/mail.png", "all/Mine/apps/scalable/clock.svg", "all/Other/64/apps/files.png"] {
            put(f, "");
        }
        let bases = [base.join("own"), base.join("all")];
        let at = |theme: &str, name: &str| find(&bases, theme, name).map(|f| f.strip_prefix(&base).unwrap().to_string_lossy().into_owned());
        assert_eq!(at("Mine", "term").as_deref(), Some("own/Mine/apps/scalable/term.svg"));
        assert_eq!(at("Mine", "mail").as_deref(), Some("own/Mine/apps@2x/16/mail.png"));
        assert_eq!(at("Mine", "clock").as_deref(), Some("all/Mine/apps/scalable/clock.svg"), "one theme in two folders");
        assert_eq!(at("Mine", "files").as_deref(), Some("all/Other/64/apps/files.png"));
        assert_eq!([at("Mine", "nothing"), at("None", "term"), at("Mine", "../16/term"), at("Mine", "")], [None, None, None, None]);
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn what_the_desktop_says() {
        for big in [false, true] {
            let two = |n: usize| if big { (n as u16).to_be_bytes() } else { (n as u16).to_le_bytes() };
            let four = |n: usize| if big { (n as u32).to_be_bytes() } else { (n as u32).to_le_bytes() };
            let mut all = vec![big as u8, 0, 0, 0];
            all.extend([four(7), four(4)].concat());
            for (kind, name, what) in [(0, "Xft/DPI", ""), (2, "Some/Colour", ""), (1, "Net/ThemeName", "Dark"), (1, "Net/IconThemeName", "Paper-dark")] {
                let pad = |v: &mut Vec<u8>| v.resize(v.len().next_multiple_of(4), 0);
                all.extend([kind, 0]);
                all.extend(two(name.len()));
                all.extend(name.as_bytes());
                pad(&mut all);
                all.extend(four(1));
                match kind {
                    0 => all.extend(four(96)),
                    2 => all.extend([0; 8]),
                    _ => {
                        all.extend(four(what.len()));
                        all.extend(what.as_bytes());
                        pad(&mut all);
                    }
                }
            }
            assert_eq!(text_in(&all, "Net/IconThemeName").as_deref(), Some("Paper-dark"));
            assert_eq!(text_in(&all, "Net/Other"), None);
            // (cut off anywhere, it finds nothing and does not fall over)
            assert!((0..all.len() - 4).all(|n| text_in(&all[..n], "Net/IconThemeName").is_none()));
        }
    }
}
