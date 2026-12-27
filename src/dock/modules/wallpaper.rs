//! Wallpapers: the pictures of a folder, small; a click puts one on the desktop. Choosing a picture
//! of another folder shows that one's.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tiny_skia::Pixmap;

use super::tools::{self, Ask, Tools};
use crate::draw::{Icon, Rgb};
use crate::i18n::t;
use crate::pages::{Action, Cx};
use crate::ui::theme::Theme;
use crate::ui::{Rect, Ui};
use crate::widgets::{look, Size, Widget};

/// On one page of the card.
const COLUMNS: usize = 3;
const ROWS: usize = 3;
const PAGE: usize = COLUMNS * ROWS;
/// The size of the small ones (pixels).
pub const THUMB: (u32, u32) = (190, 134);
/// No more than this are looked for, and so deep.
const MOST: usize = 500;
const DEEP: usize = 4;
/// So many small pictures are kept.
const KEPT: usize = 5 * PAGE;
const PAD: f32 = 18.0;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Saved {
    /// None: the pictures that came with the system.
    pub folder: Option<PathBuf>,
    /// The one that was put there last.
    pub now: Option<PathBuf>,
}

#[derive(Default)]
pub struct State {
    /// None: nobody has looked yet.
    pub all: Option<Vec<PathBuf>>,
    page: usize,
    /// None: it can't be read. Those that are missing are on their way.
    pub thumbs: HashMap<PathBuf, Option<Arc<Pixmap>>>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Do {
    Set(PathBuf),
    Turn(i32),
    /// The next one, or the first.
    Next,
}

impl State {
    fn pages(&self) -> usize {
        self.all.as_ref().map_or(1, |a| a.len().div_ceil(PAGE)).max(1)
    }

    fn shown(&self) -> impl Iterator<Item = &PathBuf> {
        self.all.iter().flatten().skip(self.page * PAGE).take(PAGE)
    }

    /// These are in the folder now.
    pub fn found(&mut self, all: Vec<PathBuf>, now: Option<&PathBuf>) {
        // (begin where the one is that is on the desktop)
        self.page = now.and_then(|n| all.iter().position(|p| p == n)).unwrap_or(0) / PAGE;
        self.all = Some(all);
    }
}

pub fn act(tools: &mut Tools, d: &Do) {
    let w = &mut tools.wallpaper;
    match d {
        Do::Set(p) => tools.asks.push(Ask::SetPaper(p.clone())),
        Do::Turn(by) => w.page = (w.page as i32 + by).rem_euclid(w.pages() as i32) as usize,
        Do::Next => {
            let now = tools.saved().wallpaper.now.clone();
            let all = tools.wallpaper.all.iter().flatten();
            let mut after = all.clone().skip_while(|p| Some(*p) != now.as_ref()).skip(1);
            if let Some(p) = after.next().or(all.clone().next()).cloned() {
                tools.asks.push(Ask::SetPaper(p));
            }
        }
    }
    want(tools);
}

/// Ask for what the page needs and is not there.
pub fn want(tools: &mut Tools) {
    if tools.wallpaper.all.is_none() {
        let ask = Ask::Papers(tools.saved().wallpaper.folder.clone());
        if !tools.asks.contains(&ask) {
            tools.asks.push(ask);
        }
        return;
    }
    let w = &mut tools.wallpaper;
    let shown: Vec<PathBuf> = w.shown().cloned().collect();
    if w.thumbs.len() > KEPT {
        w.thumbs.retain(|p, _| shown.contains(p));
    }
    let new: Vec<PathBuf> = shown.into_iter().filter(|p| !w.thumbs.contains_key(p)).collect();
    if !new.is_empty() && !tools.asks.iter().any(|a| matches!(a, Ask::Thumbs(t) if *t == new)) {
        tools.asks.push(Ask::Thumbs(new));
    }
}

/// The pictures in this folder, or those that came with the system, by name.
pub fn list(folder: Option<&Path>) -> Vec<PathBuf> {
    let mut all = Vec::new();
    match folder {
        Some(f) => gather(f, 0, &mut all),
        None => own_folders().iter().for_each(|f| gather(f, DEEP, &mut all)),
    }
    all.sort();
    all.dedup();
    all
}

fn gather(folder: &Path, deep: usize, all: &mut Vec<PathBuf>) {
    let Ok(here) = std::fs::read_dir(folder) else { return };
    for e in here.flatten() {
        let (path, Ok(kind)) = (e.path(), e.file_type()) else { continue };
        if all.len() >= MOST {
            return;
        }
        // (a link to a folder may lead in a circle)
        if kind.is_dir() {
            if deep > 0 {
                gather(&path, deep - 1, all);
            }
        } else if path.extension().is_some_and(|e| ["png", "jpg", "jpeg", "webp"].iter().any(|k| e.eq_ignore_ascii_case(k))) {
            all.push(path);
        }
    }
}

fn own_folders() -> Vec<PathBuf> {
    if cfg!(windows) {
        let root = std::env::var_os("SystemRoot").map_or(PathBuf::from(r"C:\Windows"), PathBuf::from).join("Web");
        return ["Wallpaper", "4K"].map(|f| root.join(f)).into();
    }
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    let mut all: Vec<PathBuf> = ["/usr/share/backgrounds", "/usr/share/wallpapers", "/usr/share/xfce4/backdrops"].map(PathBuf::from).into();
    all.push(home.join(".local/share/backgrounds"));
    all
}

/// What to run for this desktop (as XDG_CURRENT_DESKTOP names it), one after the other. Xfce has a
/// setting for each screen: `xfce` are their names.
#[cfg_attr(windows, allow(dead_code))]
fn commands(desktop: &str, xfce: &[String], path: &str, uri: &str) -> Vec<Vec<String>> {
    let is = |n: &str| desktop.split(':').any(|d| d.eq_ignore_ascii_case(n));
    let line = |all: &[&str]| all.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    if is("XFCE") {
        return xfce.iter().map(|p| line(&["xfconf-query", "-c", "xfce4-desktop", "-p", p, "-n", "-t", "string", "-s", path])).collect();
    }
    if is("KDE") {
        return vec![line(&["plasma-apply-wallpaperimage", path])];
    }
    if is("MATE") {
        return vec![line(&["gsettings", "set", "org.mate.background", "picture-filename", path])];
    }
    if is("X-Cinnamon") || is("Cinnamon") {
        return vec![line(&["gsettings", "set", "org.cinnamon.desktop.background", "picture-uri", uri])];
    }
    if is("LXQt") {
        return vec![line(&["pcmanfm-qt", "--set-wallpaper", path])];
    }
    if is("LXDE") {
        return vec![line(&["pcmanfm", "--set-wallpaper", path])];
    }
    if ["GNOME", "Unity", "Budgie", "Pantheon"].into_iter().any(is) {
        return ["picture-uri", "picture-uri-dark"].map(|k| line(&["gsettings", "set", "org.gnome.desktop.background", k, uri])).into();
    }
    vec![line(&["feh", "--no-fehbg", "--bg-fill", path])]
}

/// Those of Xfce's settings that name a picture, in what `xfconf-query -l` lists. A screen (in what
/// `xrandr --listmonitors` lists) has none until someone chose a picture for it: that is to be made.
#[cfg_attr(windows, allow(dead_code))]
fn xfce_settings(list: &str, screens: &str) -> Vec<String> {
    let mut all: Vec<String> = list.lines().map(str::trim).filter(|l| l.starts_with("/backdrop/") && l.ends_with("/last-image")).map(String::from).collect();
    for name in screens.lines().skip(1).filter_map(|l| l.split_whitespace().last()) {
        let of = format!("/backdrop/screen0/monitor{name}/");
        if !all.iter().any(|p| p.starts_with(&of)) {
            all.push(format!("{of}workspace0/last-image"));
        }
    }
    all
}

/// Put it on the desktop, on all screens.
#[cfg(unix)]
pub fn set(path: &Path) -> Result<(), String> {
    use std::process::Stdio;
    let text = path.to_str().ok_or(t("wallpaper.failed"))?;
    let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    let said = |program: &str, args: &[&str]| {
        let out = crate::sys::quiet(program).args(args).stdout(Stdio::piped()).output();
        out.map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default()
    };
    let xfce = match desktop.to_ascii_uppercase().contains("XFCE") {
        true => xfce_settings(&said("xfconf-query", &["-c", "xfce4-desktop", "-l"]), &said("xrandr", &["--listmonitors"])),
        false => Vec::new(),
    };
    let mut good = false;
    for line in commands(&desktop, &xfce, text, &crate::platform::file_uri(path)) {
        // (GNOME before 42 has no dark one: one that works is enough)
        good |= crate::sys::quiet(&line[0]).args(&line[1..]).status().is_ok_and(|s| s.success());
    }
    if good { Ok(()) } else { Err(t("wallpaper.failed").into()) }
}

#[cfg(windows)]
pub fn set(path: &Path) -> Result<(), String> {
    use windows::core::{HSTRING, PCWSTR};
    use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};
    use windows::Win32::UI::Shell::{DesktopWallpaper, IDesktopWallpaper};
    crate::control::prepare_thread();
    // SAFETY: the path ends in a zero and outlives the call; no screen's name means all of them.
    unsafe {
        let desktop: IDesktopWallpaper = CoCreateInstance(&DesktopWallpaper, None, CLSCTX_ALL).map_err(|e| e.message())?;
        desktop.SetWallpaper(PCWSTR::null(), &HSTRING::from(path)).map_err(|e| e.message())
    }
}

fn act_of(d: Do) -> Action {
    Action::Tool(tools::Do::Wallpaper(d))
}

pub struct Card;

impl Widget for Card {
    fn draw(&mut self, ui: &mut Ui<Action>, cx: &Cx, r: Rect, _: Size) {
        let (th, accent, w) = (*ui.theme, ui.theme.accents.control, &cx.tools.wallpaper);
        let (x, y, wide, foot) = (r.x + PAD, r.y + PAD, r.w - 2.0 * PAD, r.y + r.h - PAD - 14.0);
        look::card(ui, look::whole(r), accent, 0.4);
        let gap = 8.0;
        let cw = (wide - gap * (COLUMNS - 1) as f32) / COLUMNS as f32;
        let ch = (foot - 24.0 - y - gap * (ROWS - 1) as f32) / ROWS as f32;
        if w.all.as_ref().is_some_and(Vec::is_empty) {
            crate::widgets::nothing_in(ui, Rect::new(r.x, r.y, r.w, r.h - 40.0), Icon::Picture, t("wallpaper.none"));
        }
        for (i, path) in w.shown().enumerate() {
            let at = Rect::new(x + (cw + gap) * (i % COLUMNS) as f32, y + (ch + gap) * (i / COLUMNS) as f32, cw, ch);
            match w.thumbs.get(path) {
                Some(Some(p)) => ui.p.picture(p, at.x, at.y, at.w, at.h, 9.0, ui.a),
                other => {
                    ui.p.round_rect(at.x, at.y, at.w, at.h, 9.0, th.control, ui.a);
                    if other.is_some() {
                        ui.p.icon(Icon::Close, at.x + at.w / 2.0 - 7.0, at.y + at.h / 2.0 - 7.0, 14.0, th.dim, ui.a);
                    }
                }
            }
            if cx.tools.saved().wallpaper.now.as_ref() == Some(path) {
                ui.p.frame(at.x - 1.0, at.y - 1.0, at.w + 2.0, at.h + 2.0, 10.0, 2.4, accent, ui.a);
            } else if ui.hovered(at) {
                ui.p.frame(at.x, at.y, at.w, at.h, 9.0, 1.6, th.text, 0.7 * ui.a);
            }
            let name = path.file_stem().unwrap_or_default().to_string_lossy();
            ui.click(at, &name, act_of(Do::Set(path.clone())));
        }
        let pages = w.pages();
        let turns = if pages > 1 { 112.0 } else { 0.0 };
        if pages > 1 {
            ui.stepper(x, foot, turns - 8.0, &format!("{} / {pages}", w.page + 1), (t("notes.before"), Some(act_of(Do::Turn(-1)))), (t("notes.next"), Some(act_of(Do::Turn(1)))));
        }
        ui.button(Rect::new(x + turns, foot - 14.0, wide - turns, 28.0), t("wallpaper.other"), Action::Pick(crate::pick::What::Wallpaper));
    }

    fn glow(&self, _: &Cx, th: &Theme) -> Option<Rgb> {
        Some(th.accents.control)
    }

    fn looks(&self, cx: &Cx, _: Size) -> String {
        let w = &cx.tools.wallpaper;
        format!("{} {:?} {:?} {:?}", w.page, w.all.as_ref().map(Vec::len), w.shown().map(|p| (p, w.thumbs.contains_key(p))).collect::<Vec<_>>(), cx.tools.saved().wallpaper)
    }

    fn refresh(&mut self, cx: &mut Cx) {
        want(&mut cx.tools);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn found_and_turned() {
        let dir = crate::store::TestDir::new("papers");
        std::fs::create_dir_all(dir.0.join("more/deep")).unwrap();
        for f in ["b.jpg", "a.PNG", "x.xml", "more/c.webp", "more/deep/d.jpeg"] {
            std::fs::write(dir.0.join(f), "").unwrap();
        }
        let names = |all: Vec<PathBuf>| all.iter().map(|p| p.file_name().unwrap().to_string_lossy().into_owned()).collect::<Vec<_>>();
        assert_eq!(names(list(Some(&dir.0))), ["a.PNG", "b.jpg"], "a chosen folder without those in it");
        let mut all = Vec::new();
        gather(&dir.0, DEEP, &mut all);
        assert_eq!(all.len(), 4);
        assert!(list(Some(Path::new("/nonexistent"))).is_empty());
    }

    #[test]
    fn asks_for_what_it_shows() {
        let mut t = Tools::default();
        want(&mut t);
        want(&mut t);
        assert_eq!(std::mem::take(&mut t.asks), [Ask::Papers(None)]);
        let all: Vec<PathBuf> = (0..20).map(|i| PathBuf::from(format!("/p/{i:02}.jpg"))).collect();
        t.wallpaper.found(all.clone(), Some(&all[10]));
        assert_eq!((t.wallpaper.page, t.wallpaper.pages()), (1, 3));
        want(&mut t);
        want(&mut t);
        assert_eq!(std::mem::take(&mut t.asks), [Ask::Thumbs(all[9..18].to_vec())]);
        t.wallpaper.thumbs.extend(all[9..18].iter().map(|p| (p.clone(), None)));
        act(&mut t, &Do::Turn(1));
        assert_eq!(std::mem::take(&mut t.asks), [Ask::Thumbs(all[18..].to_vec())]);
        act(&mut t, &Do::Turn(1));
        assert_eq!((t.wallpaper.page, std::mem::take(&mut t.asks).len()), (0, 1), "round and round");
        t.wallpaper.thumbs.extend(all.iter().map(|p| (p.clone(), None)));
        for (now, next) in [(None, 0), (Some(4), 5), (Some(19), 0)] {
            t.change(std::time::Instant::now(), |s| s.wallpaper.now = now.map(|i: usize| all[i].clone()));
            act(&mut t, &Do::Next);
            assert_eq!(std::mem::take(&mut t.asks), [Ask::SetPaper(all[next].clone())]);
        }
    }

    #[test]
    fn each_desktop_its_way() {
        let list = "/backdrop/screen0/monitoreDP-1/workspace0/last-image\n/backdrop/screen0/monitoreDP-1/workspace0/image-style\n/backdrop/screen0/monitorHDMI-1/workspace0/last-image\n/last-image\n";
        let screens = "Monitors: 3\n 0: +*eDP-1 1920/344x1080/194+0+0  eDP-1\n 1: +HDMI-1 1920/1x1080/1+1920+0  HDMI-1\n 2: +DP-2 1920/1x1080/1+3840+0  DP-2\n";
        let xfce = xfce_settings(list, screens);
        assert_eq!((xfce.len(), xfce[2].as_str()), (3, "/backdrop/screen0/monitorDP-2/workspace0/last-image"), "it had none");
        let of = |d: &str| commands(d, &xfce, "/a b.jpg", "file:///a%20b.jpg").iter().map(|l| l.join("|")).collect::<Vec<_>>();
        assert_eq!(of("XFCE")[1], "xfconf-query|-c|xfce4-desktop|-p|/backdrop/screen0/monitorHDMI-1/workspace0/last-image|-n|-t|string|-s|/a b.jpg");
        assert_eq!(of("ubuntu:GNOME")[1], "gsettings|set|org.gnome.desktop.background|picture-uri-dark|file:///a%20b.jpg");
        assert_eq!((of("KDE"), of("X-Cinnamon").len(), of("MATE").len()), (vec!["plasma-apply-wallpaperimage|/a b.jpg".to_string()], 1, 1));
        assert!(of("i3")[0].starts_with("feh|"));
    }
}
