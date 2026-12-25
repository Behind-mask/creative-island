//! The Start menu: programs, files used lately, the Dock's groups, a search over them, and the ways
//! to end the session. No windows here: `app/startmenu.rs` has those.

use std::path::PathBuf;
use std::time::Instant;

use winit::keyboard::{Key, ModifiersState, NamedKey};

use crate::control::power::End;
use crate::draw::{Align, Icon, Painter, TextEngine};
use crate::i18n::t;
use crate::shell::Program;
use crate::ui::textfield::{Clip, TextField, Typed};
use crate::ui::theme::Theme;
use crate::ui::{hit_at, Hit, Rect, Ui};

/// Its plate (points), and what is around it for the shadow.
pub const SIZE: (f32, f32) = (580.0, 540.0);
pub const AROUND: f32 = 10.0;
const PAD: f32 = 14.0;
const COLUMNS: usize = 6;
const CELL: (f32, f32) = ((SIZE.0 - 2.0 * PAD) / COLUMNS as f32, 74.0);
/// Below the field and the tabs.
const TOP: f32 = 92.0;
/// The line at the bottom.
const FOOT: f32 = 52.0;
/// So many files are shown, two side by side; and results of a search.
const FILES: usize = 4;
const RESULTS: usize = 9;
const LINE: f32 = 44.0;

/// A file that was used lately.
#[derive(Clone, Debug, PartialEq)]
pub struct Recent {
    pub title: String,
    pub file: PathBuf,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Tab {
    #[default]
    Apps,
    Groups,
}

/// What it leads to.
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    /// Start the program with this key.
    Open(String),
    File(PathBuf),
    /// Put this on the clipboard.
    Copy(String),
    Settings,
    Lock,
    Sleep,
    End(End),
    Close,
}

#[derive(Clone, Debug, PartialEq)]
enum Pick {
    Do(Act),
    Tab(Tab),
    Ask(End),
    Cancel,
}

/// One result of a search.
#[derive(Clone, Debug, PartialEq)]
enum Found {
    Sum(String),
    /// Its place among the programs, or the files.
    App(usize),
    File(usize),
}

pub struct StartMenu {
    pub field: TextField,
    tab: Tab,
    apps: Vec<Program>,
    files: Vec<Recent>,
    groups: Vec<Vec<String>>,
    can_sleep: bool,
    /// The first row that is to be seen, and how far the wheel has turned towards the next one.
    first: usize,
    turned: f32,
    /// What was searched for, what was found, and which one Enter opens.
    asked: String,
    found: Vec<Found>,
    at: usize,
    sure: Option<End>,
    pointer: Option<(f32, f32)>,
    pressed: Option<Pick>,
    hits: Vec<Hit<Pick>>,
    pub dirty: bool,
}

/// How well a name fits what is searched for: the smaller, the better. None: not at all.
pub fn rank(name: &str, wanted: &str) -> Option<u8> {
    let (name, wanted) = (name.to_lowercase(), wanted.trim().to_lowercase());
    if wanted.is_empty() {
        return None;
    }
    let words: Vec<&str> = name.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    let first: String = words.iter().filter_map(|w| w.chars().next()).collect();
    if name == wanted {
        Some(0)
    } else if name.starts_with(&wanted) {
        Some(1)
    } else if wanted.split_whitespace().all(|w| words.iter().any(|n| n.starts_with(w))) {
        Some(2)
    } else if wanted.chars().count() > 1 && first.starts_with(&wanted) {
        Some(3)
    } else if wanted.chars().count() > 1 && name.contains(&wanted) {
        Some(4)
    } else {
        None
    }
}

/// The result, when that is a sum.
fn sum(text: &str) -> Option<String> {
    let s = text.trim().trim_end_matches('=');
    let is = s.contains(|c: char| c.is_ascii_digit()) && !s.contains(char::is_alphabetic) && s.trim_start_matches('-').contains(['+', '-', '*', '/', '×', '÷', '^', '%', '−']);
    crate::commands::work_out(s).ok().filter(|_| is)
}

fn search(wanted: &str, apps: &[Program], files: &[Recent]) -> Vec<Found> {
    let mut all: Vec<_> = apps.iter().enumerate().filter_map(|(i, a)| Some((rank(&a.name, wanted)?, 0, a.name.chars().count(), Found::App(i)))).collect();
    // (they come with the latest first, and stay in that order)
    all.extend(files.iter().enumerate().filter_map(|(i, f)| Some((rank(&f.title, wanted)?, 1, i, Found::File(i)))));
    all.sort_by_key(|(r, kind, n, _)| (*r, *kind, *n));
    sum(wanted).map(Found::Sum).into_iter().chain(all.into_iter().map(|(.., f)| f)).take(RESULTS).collect()
}

impl StartMenu {
    pub fn new(apps: Vec<Program>, groups: Vec<Vec<String>>, can_sleep: bool) -> StartMenu {
        let mut field = TextField::new(t("start.search"), false);
        field.focus(true);
        StartMenu {
            field, tab: Tab::Apps, apps, files: Vec::new(), groups, can_sleep, first: 0, turned: 0.0, asked: String::new(), found: Vec::new(), at: 0,
            sure: None, pointer: None, pressed: None, hits: Vec::new(), dirty: true,
        }
    }

    pub fn set_apps(&mut self, all: Vec<Program>) {
        self.apps = all;
        self.look_again();
    }

    pub fn set_files(&mut self, all: Vec<Recent>) {
        self.files = all;
        self.look_again();
    }

    /// Their names, for the next time: the pictures would take a few megabytes.
    pub fn into_apps(self) -> Vec<Program> {
        self.apps.into_iter().map(|a| Program { icon: None, ..a }).collect()
    }

    fn look_again(&mut self) {
        let now = self.field.text();
        if now != self.asked {
            (self.at, self.first, self.sure) = (0, 0, None);
        }
        self.found = search(&now, &self.apps, &self.files);
        self.at = self.at.min(self.found.len().saturating_sub(1));
        self.asked = now;
        self.first = self.first.min(self.last_row());
        self.dirty = true;
    }

    /// The programs in rows; a group begins a new one.
    fn rows(&self) -> Vec<Vec<&Program>> {
        match self.tab {
            Tab::Apps => self.apps.chunks(COLUMNS).map(|r| r.iter().collect()).collect(),
            Tab::Groups => self.groups.iter().flat_map(|g| {
                let all: Vec<&Program> = g.iter().filter_map(|k| self.apps.iter().find(|a| a.key.eq_ignore_ascii_case(k))).collect();
                all.chunks(COLUMNS).map(<[_]>::to_vec).collect::<Vec<_>>()
            }).collect(),
        }
    }

    /// Whether a group begins with this row.
    fn begins(&self, row: usize) -> bool {
        let mut at = 0;
        self.tab == Tab::Groups && self.groups.iter().any(|g| {
            let here = at == row;
            at += g.iter().filter(|k| self.apps.iter().any(|a| a.key.eq_ignore_ascii_case(k))).count().div_ceil(COLUMNS);
            here
        })
    }

    /// So many rows are to be seen.
    fn seen(&self) -> usize {
        if self.tab == Tab::Apps && !self.files.is_empty() { 4 } else { 5 }
    }

    fn last_row(&self) -> usize {
        self.rows().len().saturating_sub(self.seen())
    }

    /// The wheel turned by so many notches, down is positive.
    pub fn wheel(&mut self, by: f32) {
        self.turned += by;
        let rows = self.turned.trunc();
        self.turned -= rows;
        let to = (self.first as f32 + rows).clamp(0.0, self.last_row() as f32) as usize;
        self.dirty |= to != self.first;
        self.first = to;
    }

    fn act(&self, f: &Found) -> Act {
        match f {
            Found::Sum(s) => Act::Copy(s.clone()),
            Found::App(i) => Act::Open(self.apps[*i].key.clone()),
            Found::File(i) => Act::File(self.files[*i].file.clone()),
        }
    }

    pub fn key(&mut self, key: &Key, text: Option<&str>, m: ModifiersState, clip: &mut dyn Clip, e: &mut TextEngine) -> Option<Act> {
        self.dirty = true;
        match key {
            Key::Named(NamedKey::ArrowDown) if !self.found.is_empty() => self.at = (self.at + 1) % self.found.len(),
            Key::Named(NamedKey::ArrowUp) if !self.found.is_empty() => self.at = (self.at + self.found.len() - 1) % self.found.len(),
            Key::Named(NamedKey::ArrowDown | NamedKey::PageDown) => self.wheel(1.0),
            Key::Named(NamedKey::ArrowUp | NamedKey::PageUp) => self.wheel(-1.0),
            Key::Named(NamedKey::Tab) if self.asked.is_empty() => self.turn_to(if self.tab == Tab::Apps { Tab::Groups } else { Tab::Apps }),
            _ => match self.field.key(key, text, m, clip, e) {
                // (nothing that ends the session is done by a key alone)
                Typed::Submit => return self.found.get(self.at).map(|f| self.act(f)),
                Typed::Leave if self.sure.take().is_some() => {}
                Typed::Leave if !self.asked.is_empty() => {
                    self.field.set_text("", e);
                    self.look_again();
                }
                Typed::Leave => return Some(Act::Close),
                _ => self.look_again(),
            },
        }
        None
    }

    /// Text from an input method.
    pub fn insert(&mut self, text: &str, e: &mut TextEngine) {
        self.field.insert(text, e);
        self.look_again();
    }

    fn turn_to(&mut self, tab: Tab) {
        (self.tab, self.first, self.turned, self.dirty) = (tab, 0, 0.0, true);
    }

    fn pick(&self) -> Option<Pick> {
        let (x, y) = self.pointer?;
        hit_at(&self.hits, x, y).map(|h| h.action(x, y))
    }

    pub fn moved(&mut self, at: Option<(f32, f32)>) {
        let was = self.pick();
        self.pointer = at;
        self.dirty |= self.pick() != was;
    }

    pub fn press(&mut self) {
        self.pressed = self.pick();
    }

    /// It was pressed and let go at the same place.
    pub fn release(&mut self) -> Option<Act> {
        let was = self.pressed.take()?;
        self.dirty = true;
        match self.pick().filter(|p| *p == was)? {
            Pick::Do(a) => return Some(a),
            Pick::Tab(tab) => self.turn_to(tab),
            Pick::Ask(e) => self.sure = Some(e),
            Pick::Cancel => self.sure = None,
        }
        // (the pointer is where something else is now)
        self.hits.clear();
        None
    }

    pub fn draw(&mut self, p: &mut Painter, th: &Theme, now: Instant) -> (f32, f32, f32, f32) {
        self.dirty = false;
        let (w, h) = (SIZE.0 + 2.0 * AROUND, SIZE.1 + 2.0 * AROUND);
        let m = Rect::new(AROUND, AROUND, SIZE.0, SIZE.1);
        p.clear((0.0, 0.0, w, h));
        p.plate(m.x, m.y, m.w, m.h, 20.0, (th.bg_top, th.bg_bottom), 0.98, (th.edge, th.edge_alpha));
        let mut ui = Ui::new(p, th, 1.0, self.pointer);
        let (x, wide) = (m.x + PAD, m.w - 2.0 * PAD);
        ui.p.icon(Icon::Search, x + 4.0, m.y + PAD + 9.0, 16.0, th.dim, 1.0);
        self.field.draw(&mut ui, Rect::new(x + 28.0, m.y + PAD, wide - 28.0, 34.0), now);
        if self.asked.trim().is_empty() {
            self.draw_programs(&mut ui, m);
        } else {
            self.draw_found(&mut ui, m);
        }
        self.draw_foot(&mut ui, m);
        self.hits = ui.hits;
        (0.0, 0.0, w, h)
    }

    fn draw_programs(&self, ui: &mut Ui<Pick>, m: Rect) {
        let (th, x, wide) = (*ui.theme, m.x + PAD, m.w - 2.0 * PAD);
        let tabs = [Tab::Apps, Tab::Groups];
        ui.segmented(Rect::new(x, m.y + 57.0, 240.0, 26.0), &[t("dock.apps"), t("start.groups")], (self.tab == Tab::Groups) as usize, |i| Pick::Tab(tabs[i]));
        let (rows, seen) = (self.rows(), self.seen());
        if rows.is_empty() && self.tab == Tab::Groups {
            ui.p.text_block(t("start.no_groups"), x + 8.0, m.y + TOP + 14.0, wide - 16.0, 3, 10.0, false, th.dim, 1.0);
        }
        for (i, row) in rows.iter().enumerate().skip(self.first).take(seen) {
            let y = m.y + TOP + (i - self.first) as f32 * CELL.1;
            if i > self.first && self.begins(i) {
                ui.p.round_rect(x + 8.0, y - 0.5, wide - 16.0, 1.0, 0.5, th.text, 0.12);
            }
            for (c, a) in row.iter().enumerate() {
                let r = Rect::new(x + c as f32 * CELL.0, y, CELL.0, CELL.1);
                if ui.hovered(r) {
                    ui.p.round_rect(r.x + 2.0, r.y + 2.0, r.w - 4.0, r.h - 4.0, 12.0, th.control_hover, 0.7);
                }
                sign(ui, a, r.x + r.w / 2.0 - 17.0, r.y + 9.0, 34.0);
                let room = r.w - 12.0;
                let long = ui.p.text_width(&a.name, 9.0, false).min(room);
                ui.p.text(&a.name, r.x + (r.w - long) / 2.0, r.y + 50.0, 9.0, false, th.text, 1.0, Some(room), Align::Left);
                ui.click(r, &a.name, Pick::Do(Act::Open(a.key.clone())));
            }
        }
        // how far down this is
        if rows.len() > seen {
            let (y, h) = (m.y + TOP + 4.0, seen as f32 * CELL.1 - 8.0);
            let part = h * seen as f32 / rows.len() as f32;
            let at = (h - part) * self.first as f32 / (rows.len() - seen) as f32;
            ui.p.round_rect(m.x + m.w - 9.0, y + at, 4.0, part, 2.0, th.text, 0.25);
        }
        if self.tab == Tab::Apps && !self.files.is_empty() {
            let y = m.y + TOP + 4.0 * CELL.1;
            ui.label(t("start.recent"), x + 8.0, y + 13.0, 9.5, true, th.dim, Some(wide - 16.0), Align::Left);
            for (i, f) in self.files.iter().take(FILES).enumerate() {
                let r = Rect::new(x + (i % 2) as f32 * wide / 2.0, y + 26.0 + (i / 2) as f32 * 32.0, wide / 2.0, 32.0);
                if ui.hovered(r) {
                    ui.p.round_rect(r.x + 2.0, r.y + 1.0, r.w - 4.0, r.h - 2.0, 9.0, th.control_hover, 0.7);
                }
                ui.p.icon(Icon::Clipboard, r.x + 9.0, r.y + 9.0, 14.0, th.dim, 1.0);
                ui.name(&f.title, r.x + 32.0, r.y + 16.0, 9.5, th.text, r.w - 42.0);
                ui.click(r, &f.title, Pick::Do(Act::File(f.file.clone())));
            }
        }
    }

    fn draw_found(&self, ui: &mut Ui<Pick>, m: Rect) {
        let (th, x, wide) = (*ui.theme, m.x + PAD, m.w - 2.0 * PAD);
        if self.found.is_empty() {
            ui.label(t("start.none"), x + 8.0, m.y + 80.0, 10.5, false, th.dim, Some(wide - 16.0), Align::Left);
        }
        for (i, f) in self.found.iter().enumerate() {
            let r = Rect::new(x, m.y + 58.0 + i as f32 * LINE, wide, LINE);
            let cy = r.y + LINE / 2.0;
            if i == self.at || ui.hovered(r) {
                ui.p.round_rect(r.x, r.y + 1.0, r.w, r.h - 2.0, 11.0, th.control_hover, if i == self.at { 0.9 } else { 0.5 });
            }
            let (title, side) = match f {
                Found::Sum(s) => {
                    ui.p.icon(Icon::Plus, r.x + 14.0, cy - 9.0, 18.0, th.accents.control, 1.0);
                    (format!("= {s}"), t("start.copy").to_string())
                }
                Found::App(a) => {
                    let a = &self.apps[*a];
                    sign(ui, a, r.x + 9.0, cy - 14.0, 28.0);
                    (a.name.clone(), t("start.program").to_string())
                }
                Found::File(f) => {
                    let f = &self.files[*f];
                    ui.p.icon(Icon::Clipboard, r.x + 14.0, cy - 9.0, 18.0, th.dim, 1.0);
                    (f.title.clone(), t("start.file").to_string())
                }
            };
            let own = ui.p.text_width(&side, 9.0, false);
            ui.label(&side, r.x + r.w - 12.0, cy, 9.0, false, th.dim, None, Align::Right);
            ui.name(&title, r.x + 48.0, cy, 10.5, th.text, r.w - 72.0 - own);
            ui.click(r, &title, Pick::Do(self.act(f)));
        }
    }

    fn draw_foot(&self, ui: &mut Ui<Pick>, m: Rect) {
        let (th, x, wide, y) = (*ui.theme, m.x + PAD, m.w - 2.0 * PAD, m.y + m.h - FOOT);
        let cy = y + FOOT / 2.0;
        ui.p.round_rect(x, y, wide, 1.0, 0.5, th.text, 0.10);
        if let Some(e) = self.sure {
            let (no, yes) = (96.0, 136.0);
            let right = x + wide;
            let room = wide - no - yes - 24.0;
            ui.name(&format!("{}?", e.label()), x + 4.0, cy - 8.0, 10.5, th.text, room);
            ui.label(t("top.save_first"), x + 4.0, cy + 9.0, 9.0, false, th.dim, Some(room), Align::Left);
            ui.button(Rect::new(right - yes - no - 8.0, cy - 15.0, no, 30.0), t("timer.cancel"), Pick::Cancel);
            ui.filled_button(Rect::new(right - yes, cy - 15.0, yes, 30.0), e.label(), th.accents.calendar, Some(Pick::Do(Act::End(e))));
            return;
        }
        ui.icon_button(Icon::Gear, x + 16.0, cy, 32.0, None, t("tray.settings"), Some(Pick::Do(Act::Settings)));
        let mut all = vec![(Icon::Lock, t("top.lock"), Pick::Do(Act::Lock))];
        if self.can_sleep {
            all.push((Icon::Moon, t("top.sleep"), Pick::Do(Act::Sleep)));
        }
        all.extend([(Icon::Expand, End::Leave), (Icon::Again, End::Restart), (Icon::Power, End::Off)].map(|(i, e)| (i, e.label(), Pick::Ask(e))));
        let n = all.len();
        let mut told = None;
        for (i, (icon, label, pick)) in all.into_iter().enumerate() {
            let cx = x + wide - 16.0 - (n - 1 - i) as f32 * 40.0;
            if ui.hovered(Rect::new(cx - 20.0, y, 40.0, FOOT)) {
                told = Some(label);
            }
            ui.icon_button(icon, cx, cy, 32.0, None, label, Some(pick));
        }
        // (what the sign under the pointer means)
        if let Some(s) = told {
            ui.label(s, x + wide - 40.0 * n as f32 - 8.0, cy, 9.5, false, th.dim, Some(220.0), Align::Right);
        }
    }
}

/// A program's picture, or its first letter.
fn sign(ui: &mut Ui<Pick>, a: &Program, x: f32, y: f32, size: f32) {
    let th = *ui.theme;
    match &a.icon {
        Some(art) => ui.p.image(art.at(size * ui.p.scale), x, y, size, size * 0.2, 1.0),
        None => {
            ui.p.round_rect(x, y, size, size, size * 0.24, th.control, 1.0);
            let first: String = a.name.chars().next().into_iter().flat_map(char::to_uppercase).collect();
            ui.p.text(&first, x + size / 2.0, y + size * 0.22, size * 0.36, true, th.text, 1.0, None, Align::Center);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::{self, Lang};
    use tiny_skia::Pixmap;

    const NAMES: [&str; 14] = [
        "Calculator", "Calendar", "Files", "Firefox Web Browser", "GNU Image Manipulation Program", "LibreOffice Calc", "LibreOffice Writer", "Local", "Mail",
        "Text Editor", "Visual Studio Code", "VLC media player", "Web", "Zoom",
    ];

    fn apps() -> Vec<Program> {
        NAMES.map(|n| Program { key: n.to_lowercase(), name: n.into(), icon: None }).into()
    }

    fn files() -> Vec<Recent> {
        ["Letter to Ana.odt", "calendar 2026.pdf", "budget.ods", "Photo 1.jpg", "notes.txt"].map(|n| Recent { title: n.into(), file: n.into() }).into()
    }

    fn menu() -> StartMenu {
        let mut m = StartMenu::new(apps(), vec![vec!["files".into(), "WEB".into(), "gone".into()], vec!["mail".into()]], true);
        m.set_files(files());
        m
    }

    fn shot(m: &mut StartMenu, th: &Theme, scale: f32, text: &mut TextEngine) -> Pixmap {
        let mut pm = Pixmap::new(((SIZE.0 + 2.0 * AROUND) * scale) as u32, ((SIZE.1 + 2.0 * AROUND) * scale) as u32).unwrap();
        m.draw(&mut Painter::new(pm.as_mut(), scale, text), th, Instant::now());
        pm
    }

    struct None_;
    impl Clip for None_ {
        fn get(&mut self) -> Option<String> {
            None
        }
        fn set(&mut self, _: String) {}
    }

    fn press(m: &mut StartMenu, k: NamedKey, text: &mut TextEngine) -> Option<Act> {
        m.key(&Key::Named(k), None, ModifiersState::empty(), &mut None_, text)
    }

    #[test]
    fn the_best_comes_first() {
        let find = |w: &str| -> Vec<String> {
            let (a, f) = (apps(), files());
            search(w, &a, &f).into_iter().map(|x| match x {
                Found::Sum(s) => format!("={s}"),
                Found::App(i) => a[i].name.clone(),
                Found::File(i) => f[i].title.clone(),
            }).collect()
        };
        assert_eq!(find("web"), ["Web", "Firefox Web Browser"]);
        assert_eq!(find("calc"), ["Calculator", "LibreOffice Calc"], "what begins so, then a word that does");
        assert_eq!(find("CAL"), ["Calendar", "Calculator", "calendar 2026.pdf", "LibreOffice Calc", "Local"], "programs before files that fit as well");
        assert_eq!(find("code vis"), ["Visual Studio Code"], "words in any order");
        assert_eq!(find("vsc"), ["Visual Studio Code"], "first letters");
        assert_eq!(find("ditor"), ["Text Editor"]);
        assert_eq!(find("  "), Vec::<String>::new());
        assert_eq!(find("xyz"), Vec::<String>::new());
        assert_eq!(find("l").len(), 4, "one letter only begins words");
        assert_eq!(find("2*21"), ["=42"]);
        assert_eq!(find("2026"), ["calendar 2026.pdf"], "a number alone is no sum");
        assert_eq!(find("-5"), Vec::<String>::new());
    }

    #[test]
    fn keys_do_it() {
        let (mut m, mut text) = (menu(), TextEngine::new());
        assert_eq!(press(&mut m, NamedKey::Enter, &mut text), None, "nothing is chosen yet");
        m.insert("web", &mut text);
        assert_eq!(press(&mut m, NamedKey::Enter, &mut text), Some(Act::Open("web".into())));
        press(&mut m, NamedKey::ArrowDown, &mut text);
        assert_eq!(press(&mut m, NamedKey::Enter, &mut text), Some(Act::Open("firefox web browser".into())));
        press(&mut m, NamedKey::ArrowDown, &mut text);
        assert_eq!(m.at, 0, "round and round");
        m.insert("x", &mut text);
        assert_eq!(press(&mut m, NamedKey::Enter, &mut text), None);
        assert_eq!(press(&mut m, NamedKey::Escape, &mut text), None, "first the search goes");
        assert_eq!((m.field.text(), press(&mut m, NamedKey::Escape, &mut text)), (String::new(), Some(Act::Close)));
        press(&mut m, NamedKey::Tab, &mut text);
        assert_eq!(m.rows().iter().map(Vec::len).collect::<Vec<_>>(), [2, 1], "groups without what is gone");
        assert!(m.begins(0) && m.begins(1));
    }

    fn click(m: &mut StartMenu, what: &Pick, text: &mut TextEngine) -> Option<Act> {
        shot(m, &Theme::dark(), 1.0, text);
        let r = m.hits.iter().find(|h| h.action(h.rect.x, h.rect.y) == *what).unwrap_or_else(|| panic!("no {what:?}")).rect;
        m.moved(Some((r.x + r.w / 2.0, r.y + r.h / 2.0)));
        m.press();
        m.release()
    }

    /// Restarting and the like is never done with one click, nor by a key.
    #[test]
    fn power_asks_first() {
        let mut text = TextEngine::new();
        for e in [End::Restart, End::Off, End::Leave] {
            let mut m = menu();
            shot(&mut m, &Theme::dark(), 1.0, &mut text);
            assert!(!m.hits.iter().any(|h| matches!(h.action(h.rect.x, h.rect.y), Pick::Do(Act::End(_)))));
            assert_eq!(click(&mut m, &Pick::Ask(e), &mut text), None);
            assert_eq!((press(&mut m, NamedKey::Enter, &mut text), m.sure), (None, Some(e)));
            assert_eq!((press(&mut m, NamedKey::Escape, &mut text), m.sure), (None, None));
            click(&mut m, &Pick::Ask(e), &mut text);
            assert_eq!(click(&mut m, &Pick::Do(Act::End(e)), &mut text), Some(Act::End(e)));
            click(&mut m, &Pick::Cancel, &mut text);
            assert_eq!(m.sure, None);
        }
    }

    #[test]
    fn it_scrolls_to_the_last() {
        let (mut m, mut text) = (menu(), TextEngine::new());
        m.wheel(5.0);
        assert_eq!(m.first, 0, "all are to be seen");
        m.set_apps((0..80).map(|i| Program { key: i.to_string(), name: format!("Program {i}"), icon: None }).collect());
        m.wheel(0.5);
        assert_eq!(m.first, 0);
        m.wheel(0.5);
        assert_eq!(m.first, 1);
        m.wheel(99.0);
        assert_eq!(m.first, 14 - 4);
        assert_eq!(click(&mut m, &Pick::Do(Act::Open("79".into())), &mut text), Some(Act::Open("79".into())));
        m.set_apps(apps());
        assert_eq!(m.first, 0);
    }

    #[test]
    fn nothing_is_cut_off() {
        let mut text = TextEngine::new();
        for l in Lang::ALL {
            i18n::choose(l.code());
            for wanted in ["", "cal", "7/2", "qqq"] {
                for tab in [Tab::Apps, Tab::Groups] {
                    for sure in [None, Some(End::Restart), Some(End::Off), Some(End::Leave)] {
                        let mut m = menu();
                        if tab == Tab::Groups && sure.is_some() {
                            m.groups.clear();
                        }
                        m.insert(wanted, &mut text);
                        (m.tab, m.sure) = (tab, sure);
                        // (the pointer is on one of the signs at the bottom)
                        m.pointer = Some((AROUND + SIZE.0 - PAD - 60.0, AROUND + SIZE.1 - FOOT / 2.0));
                        shot(&mut m, &Theme::dark(), 1.0, &mut text);
                        assert!(m.hits.iter().all(|h| h.rect.x >= AROUND && h.rect.y >= AROUND && h.rect.x + h.rect.w <= AROUND + SIZE.0 && h.rect.y + h.rect.h <= AROUND + SIZE.1));
                    }
                }
            }
            // (a long name of a program may be)
            text.cut.retain(|c| !NAMES.contains(&c.as_str()));
            assert!(text.cut.is_empty(), "{}: {:?}", l.code(), text.cut);
        }
        i18n::choose("en");
    }

    /// Pictures to look at: UI_GALLERY=folder.
    #[test]
    #[ignore]
    fn startmenu_gallery() {
        let Some(dir) = std::env::var_os("UI_GALLERY").map(PathBuf::from) else { return };
        let mut text = TextEngine::new();
        for (name, th) in [("dark", Theme::dark()), ("light", Theme::light())] {
            for (i, (wanted, tab, sure)) in [("", Tab::Apps, None), ("cal", Tab::Apps, None), ("", Tab::Groups, Some(End::Off))].into_iter().enumerate() {
                let mut m = menu();
                m.insert(wanted, &mut text);
                (m.tab, m.sure) = (tab, sure);
                shot(&mut m, &th, 1.5, &mut text).save_png(dir.join(format!("start-{name}-{i}.png"))).unwrap();
            }
        }
    }
}
