//! Search: one field for programs, open windows, settings, files, answers and what this app can do.
//! What is known is searched while someone types, in well under a millisecond; files come a moment
//! later, below the rest, so that nothing moves under the pointer. `app/search.rs` has the window.

pub mod answers;
pub mod files;
mod places;
pub mod rank;
pub mod view;

use std::path::{Path, PathBuf};

use crate::commands::{self, Command};
use crate::control;
use crate::control::power::End;
use crate::draw::Icon;
use crate::i18n::{t, tf, words};
use crate::pages::{Action, PageId};
use crate::settings_window::Section;
use crate::shell::Program;
use crate::startmenu::Recent;
use rank::{Used, Wanted};

/// So many are shown.
pub const MOST: usize = 8;

/// What happens with a result.
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    /// Start this program, or show its window.
    Open(String),
    /// ... with more rights.
    Admin(String),
    /// Bring this window to the front, or close it.
    Window(u64),
    CloseWindow(u64),
    File(PathBuf),
    /// Show it where it lies.
    Folder(PathBuf),
    Shelf(PathBuf),
    /// Into the Dock, or out of it.
    Pin(String),
    Copy(String),
    /// A page of Windows' settings.
    Settings(&'static str),
    /// Something the pages can do, or the whole app.
    Do(Action),
    App(crate::model::Command),
    Gallery,
    Order(Command),
    /// This ends the session: ask first; and then do it.
    Sure(End),
    End(End),
    /// Back to the results.
    Back,
    /// Do not remember this any more.
    Forget(String),
    /// Ask the assistant, or the browser's search.
    Ask(String),
    Web(String),
}

/// What stands before its name.
#[derive(Clone, Debug, PartialEq)]
pub enum Sign {
    /// The icon of this program or file.
    Of(String),
    Icon(Icon),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    /// To remember that it was opened; empty: that is not remembered.
    pub key: String,
    pub title: String,
    /// More about it, in small letters; and what kind of thing it is.
    pub about: String,
    pub kind: &'static str,
    pub sign: Sign,
    pub act: Act,
}

/// An open window: its number, its program, and what stands in its title.
#[derive(Clone, Debug, PartialEq)]
pub struct Window {
    pub id: u64,
    pub program: String,
    pub name: String,
    pub title: String,
}

/// All that is searched.
#[derive(Default)]
pub struct Known {
    pub apps: Vec<Program>,
    pub windows: Vec<Window>,
    pub recent: Vec<Recent>,
    /// The pages of the notch that are shown; whether the computer can sleep; the Dock is there.
    pub pages: Vec<PageId>,
    pub can_sleep: bool,
    pub dock: bool,
    /// It may offer to go on in the browser or with the assistant.
    pub outside: bool,
    /// The programs that are pinned to it.
    pub pins: Vec<String>,
}

fn icon(i: Icon) -> Sign {
    Sign::Icon(i)
}

/// What this app does, with more words for it.
fn own(k: &Known) -> Vec<(Item, &'static str)> {
    let item = |key: &str, title: String, i: Icon, act: Act| Item { key: format!("do:{key}"), title, about: String::new(), kind: t("search.action"), sign: icon(i), act };
    let go = |a: Action| Act::Do(a);
    let mut all = vec![
        (item("lock", t("top.lock").into(), Icon::Lock, go(Action::Control(control::Do::Lock))), ""),
        (item("capture", t("capture").into(), Icon::Crop, go(Action::Capture)), "search.words.capture"),
        (item("tasks", t("top.tasks").into(), Icon::Sliders, go(Action::TaskManager)), ""),
        (item("start", t("start").into(), Icon::Computer, go(Action::StartMenu)), ""),
        (item("pomodoro", t("pomodoro").into(), Icon::Watch, go(Action::StartPomodoro)), "page.focus"),
        (item("drink", format!("{} {}", t("page.water"), t("search.glass")), Icon::Drop, go(Action::Drink)), ""),
        (item("settings", format!("creative-island: {}", t("tray.settings")), Icon::Gear, go(Action::Settings(Section::General))), "tray.settings"),
        (item("standby", t("standby").into(), Icon::Screen, Act::App(crate::model::Command::Standby)), ""),
        (item("teleprompter", t("teleprompter").into(), Icon::Pen, Act::App(crate::model::Command::Teleprompter)), ""),
        (item("stage", t("stage").into(), Icon::Expand, Act::App(crate::model::Command::Stage)), ""),
    ];
    for (key, e, more) in [("off", End::Off, "search.words.off"), ("restart", End::Restart, "search.words.restart"), ("leave", End::Leave, "")] {
        all.push((item(key, e.label().into(), end_icon(e), Act::Sure(e)), more));
    }
    if k.can_sleep {
        all.push((item("sleep", t("top.sleep").into(), Icon::Moon, go(Action::Control(control::Do::Sleep))), ""));
    }
    if k.dock {
        all.push((item("gallery", t("widgets.gallery").into(), Icon::Plus, Act::Gallery), "widgets"));
    }
    for p in &k.pages {
        all.push((Item { kind: t("search.page"), ..item(p.key(), p.title().into(), Icon::Expand, go(Action::GoTo(*p))) }, ""));
    }
    all
}

pub fn end_icon(e: End) -> Icon {
    match e {
        End::Off => Icon::Power,
        End::Restart => Icon::Again,
        End::Leave => Icon::Expand,
    }
}

/// Which order that is, and how to say it.
fn order(s: &str) -> Option<Item> {
    let c = commands::read(s, |_| None)?;
    let (title, i) = match &c {
        Command::Volume(v) => (tf("ask.volume", &[("n", &v.round().to_string())]), Icon::speaker(*v, false)),
        Command::Mute(m) => (t(if *m { "music.mute" } else { "music.unmute" }).into(), Icon::Speaker(if *m { 0 } else { 3 })),
        Command::Timer(s) => (tf("search.timer", &[("time", &crate::i18n::duration(*s))]), Icon::Alarm),
        Command::Media(m) => (t(match m {
            crate::model::MediaCmd::Next => "music.next",
            crate::model::MediaCmd::Previous => "music.previous",
            _ => "search.play",
        }).into(), Icon::Note),
        _ => return None,
    };
    Some(Item { key: String::new(), title, about: String::new(), kind: t("search.action"), sign: icon(i), act: Act::Order(c) })
}

fn of_file(p: &Path) -> Item {
    let name = p.file_name().unwrap_or(p.as_os_str()).to_string_lossy().into_owned();
    let about = p.parent().map(|d| d.to_string_lossy().into_owned()).unwrap_or_default();
    let key = format!("file:{}", p.to_string_lossy());
    Item { title: name, about, kind: t("start.file"), sign: Sign::Of(key.clone()), key, act: Act::File(p.into()) }
}

fn of_program(p: &Program) -> Item {
    Item { key: p.key.clone(), title: p.name.clone(), about: String::new(), kind: t("start.program"), sign: Sign::Of(p.key.clone()), act: Act::Open(p.key.clone()) }
}

/// "open spotify" is about Spotify.
fn without_open(s: &str) -> &str {
    let small = s.to_lowercase();
    words("command.open").iter().find_map(|w| {
        let rest = small.strip_prefix(&w.to_lowercase())?.strip_prefix(' ')?;
        s.get(s.len() - rest.len()..)
    }).map(str::trim).filter(|r| !r.is_empty()).unwrap_or(s)
}

/// All that fits, the best first. `time`: now (Unix seconds); `answer`: what is worked out already.
pub fn find(typed: &str, k: &Known, used: &Used, answer: Option<answers::Answer>, time: f64) -> Vec<Item> {
    let typed = typed.trim();
    let Some(w) = Wanted::new(without_open(typed)) else { return lately(k, used, time) };
    let mut all: Vec<(i32, Item)> = Vec::new();
    // (what is less likely to be meant has to fit better)
    let mut add = |fits: Option<i32>, less: i32, make: &dyn Fn() -> Item| {
        if let Some(v) = fits {
            let i = make();
            all.push((v - less + used.bonus(&i.key, time), i));
        }
    };
    for p in &k.apps {
        add(w.fits(&p.name), 0, &|| of_program(p));
    }
    for o in &k.windows {
        let fits = w.fits(&o.title).max(w.fits(&o.name).map(|v| v - 15));
        add(fits, 30, &|| Item { key: String::new(), title: o.title.clone(), about: o.name.clone(), kind: t("search.window"), sign: Sign::Of(o.program.clone()), act: Act::Window(o.id) });
    }
    for (i, more) in own(k) {
        let other = (!more.is_empty()).then(|| words(more).iter().filter_map(|m| w.fits(m)).max()).flatten().map(|v| v - 40);
        add(w.fits(&i.title).max(other), 60, &|| i.clone());
    }
    if cfg!(windows) {
        for p in places::ALL {
            let title = t(p.title);
            let other = p.more.iter().filter_map(|m| w.fits(m)).max().map(|v| v - 40);
            add(w.fits(title).max(other), 70, &|| Item { key: p.page.into(), title: title.into(), about: String::new(), kind: t("search.setting"), sign: icon(Icon::Gear), act: Act::Settings(p.page) });
        }
    }
    for f in &k.recent {
        add(w.fits(&f.title), 110, &|| of_file(&f.file));
    }
    // (the same order each time, also for those that fit as well)
    all.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.title.len().cmp(&b.1.title.len())).then_with(|| a.1.title.cmp(&b.1.title)));
    // ("Phoenix" is a city, and may be a program)
    let first = answer.as_ref().is_some_and(|a| a.maybe && all.first().is_some_and(|(v, _)| *v >= 900));
    let first = first.then(|| all.remove(0).1);
    let answer = answer.map(|a| Item { key: String::new(), title: a.title, about: a.about, kind: answers::label(), sign: icon(Icon::Check), act: Act::Copy(a.copy) });
    let mut out: Vec<Item> = first.into_iter().chain(answer).chain(order(typed)).chain(all.into_iter().map(|(_, i)| i)).take(MOST - 1).collect();
    if k.outside {
        out.extend(asks(typed));
    }
    out
}

/// What can always be done with it: ask someone.
fn asks(typed: &str) -> [Item; 2] {
    let one = |title: &str, i: Icon, kind: &'static str, act: Act| Item { key: String::new(), title: tf(title, &[("q", typed)]), about: String::new(), kind, sign: icon(i), act };
    [one("search.web", Icon::Search, t("search.browser"), Act::Web(typed.into())), one("search.ask", Icon::Star(true), t("ask"), Act::Ask(typed.into()))]
}

/// Files that came later: below what is there, but above the last two; none twice.
pub fn with_files(items: &mut Vec<Item>, files: &[PathBuf]) {
    let last = items.iter().position(|i| matches!(i.act, Act::Web(_))).unwrap_or(items.len());
    let room = MOST.saturating_sub(last);
    let new: Vec<Item> = files.iter().map(|p| of_file(p)).filter(|n| !items.iter().any(|i| i.act == n.act)).take(room).collect();
    items.splice(last..last, new);
}

/// Before anything is typed: what is opened most.
fn lately(k: &Known, used: &Used, time: f64) -> Vec<Item> {
    let own = own(k);
    used.often(time).into_iter().filter_map(|key| {
        k.apps.iter().find(|a| a.key == key).map(of_program)
            .or_else(|| own.iter().find(|(i, _)| i.key == key).map(|(i, _)| i.clone()))
            .or_else(|| places::ALL.iter().find(|p| p.page == key).map(|p| Item { key: key.into(), title: t(p.title).into(), about: String::new(), kind: t("search.setting"), sign: icon(Icon::Gear), act: Act::Settings(p.page) }))
            .or_else(|| key.strip_prefix("file:").map(Path::new).filter(|f| !k.apps.is_empty() && f.exists()).map(of_file))
    }).take(6).collect()
}

/// What else can be done with it. The first one is what Enter does.
pub fn more(i: &Item, k: &Known) -> Vec<(&'static str, Icon, Act)> {
    let mut all = Vec::new();
    match &i.act {
        Act::Open(key) => {
            all.push((t("notify.open"), Icon::Expand, i.act.clone()));
            let file = key.strip_prefix("file:");
            if let Some(f) = file.filter(|_| cfg!(windows)) {
                all.push((t("search.admin"), Icon::Lock, Act::Admin(key.clone())));
                all.push((t("search.folder"), Icon::Folder, Act::Folder(f.into())));
            }
            if k.dock {
                let on = k.pins.contains(key);
                // (one in a group is taken out of that in the Dock)
                if on || !k.pins.iter().any(|p| crate::dock::members(p).contains(&key.as_str())) {
                    all.push((t(if on { "dock.unpin" } else { "dock.pin" }), Icon::Pin, Act::Pin(key.clone())));
                }
            }
            if let Some(f) = file {
                all.push((t("search.path"), Icon::Clipboard, Act::Copy(f.into())));
            }
        }
        Act::File(p) => all.extend([
            (t("notify.open"), Icon::Expand, i.act.clone()), (t("search.folder"), Icon::Folder, Act::Folder(p.clone())),
            (t("search.path"), Icon::Clipboard, Act::Copy(p.to_string_lossy().into())), (t("search.shelf"), Icon::Plus, Act::Shelf(p.clone())),
        ]),
        Act::Window(id) => all.extend([(t("search.show"), Icon::Expand, i.act.clone()), (t("search.close"), Icon::Close, Act::CloseWindow(*id))]),
        // (what does nothing comes first)
        Act::Sure(e) => all.extend([(t("timer.cancel"), Icon::ChevronLeft, Act::Back), (e.label(), end_icon(*e), Act::End(*e))]),
        Act::Copy(_) => all.push((t("start.copy"), Icon::Clipboard, i.act.clone())),
        _ => all.push((t("notify.open"), Icon::Expand, i.act.clone())),
    }
    all
}
