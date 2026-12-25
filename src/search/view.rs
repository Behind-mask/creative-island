//! What the search window shows and does: a field, the results below it, and what else can be done
//! with the chosen one. No windows here: `app/search.rs` has that.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Instant;

use winit::keyboard::{Key, ModifiersState, NamedKey};

use super::rank::Used;
use super::{answers, find, more, with_files, Act, Item, Known, Sign};
use crate::draw::{Align, Icon, Painter, TextEngine};
use crate::i18n::t;
use crate::shell::Art;
use crate::ui::textfield::{Clip, TextField, Typed};
use crate::ui::theme::Theme;
use crate::ui::{hit_at, spring, Hit, Rect, Ui};

/// Its window (points): the plate grows and shrinks in it.
pub const SIZE: (f32, f32) = (WIDE + 2.0 * AROUND, HEAD + 10.0 * LINE + FOOT + 6.0 + 2.0 * AROUND);
pub const AROUND: f32 = 12.0;
const WIDE: f32 = 660.0;
const HEAD: f32 = 60.0;
const LINE: f32 = 45.0;
const FOOT: f32 = 36.0;
const PAD: f32 = 10.0;
/// How stiff the plate's height and the mark behind the chosen line are.
const GROWS: f32 = 30.0;
const MARKS: f32 = 42.0;

static NUMBER: AtomicU64 = AtomicU64::new(1);

/// What there is besides what someone types.
pub struct Now<'a> {
    pub used: &'a Used,
    /// Unix seconds.
    pub time: f64,
    /// The own currency, and how to change an amount.
    pub own: &'a str,
    pub convert: &'a dyn Fn(f64, &str, &str) -> Option<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Out {
    Close,
    /// Do this; its key is to be remembered, unless that is empty.
    Do(Act, String),
}

/// What can be done with one of the results.
struct More {
    of: Item,
    all: Vec<(&'static str, Icon, Act)>,
    at: usize,
}

/// Moves to its place: where it is, and how fast.
#[derive(Clone, Copy, Default)]
struct Moves(f32, f32);

impl Moves {
    fn step(&mut self, to: f32, stiff: f32, dt: f32) -> bool {
        if *self == Moves(to, 0.0) {
            return false;
        }
        (self.0, self.1) = spring(self.0, self.1, to, stiff, dt);
        if (self.0 - to).abs() < 0.3 && self.1.abs() < 9.0 {
            *self = Moves(to, 0.0);
        }
        true
    }
}

impl PartialEq for Moves {
    fn eq(&self, o: &Moves) -> bool {
        (self.0, self.1) == (o.0, o.1)
    }
}

pub struct View {
    pub field: TextField,
    pub known: Known,
    /// Icons of programs and files; None: there is none.
    pub icons: HashMap<String, Option<Arc<Art>>>,
    asked: Vec<String>,
    typed: String,
    items: Vec<Item>,
    at: usize,
    more: Option<More>,
    /// Someone has chosen a line: it stays that one, whatever comes later.
    chose: bool,
    /// Counts what was typed: files that come for something older are not taken.
    number: u64,
    files: Vec<PathBuf>,
    wants_files: bool,
    high: Moves,
    mark: Moves,
    stepped: Option<Instant>,
    pointer: Option<(f32, f32)>,
    pressed: Option<Act>,
    hits: Vec<Hit<usize>>,
    pub dirty: bool,
}

impl View {
    pub fn new(known: Known, icons: HashMap<String, Option<Arc<Art>>>, now: &Now) -> View {
        let mut field = TextField::new(t("search.hint"), false);
        field.focus(true);
        let mut v = View {
            field, known, icons, asked: Vec::new(), typed: String::new(), items: Vec::new(), at: 0, more: None, chose: false, number: NUMBER.fetch_add(1, Ordering::Relaxed), files: Vec::new(), wants_files: false,
            high: Moves::default(), mark: Moves::default(), stepped: None, pointer: None, pressed: None, hits: Vec::new(), dirty: true,
        };
        v.look(now);
        (v.high.0, v.mark.0) = (v.height(), v.line(0));
        v
    }

    /// Search again. What was chosen stays so while the same is typed.
    pub fn look(&mut self, now: &Now) {
        let typed = self.field.text();
        let same = typed == self.typed;
        let was = self.items.get(self.at).map(|i| i.act.clone()).filter(|_| same && self.chose);
        if !same {
            // (from a window that was closed something may still come: never the same number)
            (self.number, self.wants_files, self.more, self.chose) = (NUMBER.fetch_add(1, Ordering::Relaxed), true, None, false);
            self.files.clear();
        }
        let answer = answers::answer(&typed, now.time, now.own, now.convert);
        self.items = find(&typed, &self.known, now.used, answer, now.time);
        if !typed.trim().is_empty() {
            with_files(&mut self.items, &self.files);
        }
        self.at = was.and_then(|w| self.items.iter().position(|i| i.act == w)).unwrap_or(0);
        (self.typed, self.dirty) = (typed, true);
    }

    #[cfg(test)]
    pub fn typed(&self) -> &str {
        &self.typed
    }

    /// The files with this in their names are to be looked for, once.
    pub fn wants_files(&mut self) -> Option<(u64, String)> {
        std::mem::take(&mut self.wants_files).then(|| (self.number, self.typed.trim().to_string())).filter(|(_, t)| !t.is_empty())
    }

    pub fn set_files(&mut self, number: u64, all: Vec<PathBuf>, now: &Now) {
        if number == self.number && all != self.files {
            self.files = all;
            self.look(now);
        }
    }

    /// The icons that are to be seen and were not asked for yet.
    pub fn wants_icons(&mut self) -> Vec<String> {
        let new: Vec<String> = self.items.iter().filter_map(|i| match &i.sign {
            Sign::Of(k) if !self.icons.contains_key(k) && !self.asked.contains(k) => Some(k.clone()),
            _ => None,
        }).collect();
        self.asked.extend(new.iter().cloned());
        new
    }

    pub fn set_icon(&mut self, key: String, icon: Option<Arc<Art>>) {
        self.icons.insert(key, icon);
        self.dirty = true;
    }

    /// Those that are worth keeping for the next time.
    pub fn into_icons(mut self, used: &Used, time: f64) -> HashMap<String, Option<Arc<Art>>> {
        let keep: Vec<&str> = used.often(time).into_iter().take(24).collect();
        self.icons.retain(|k, i| i.is_some() && keep.contains(&k.as_str()));
        self.icons
    }

    /// How many lines there are now.
    fn lines(&self) -> usize {
        self.more.as_ref().map_or(self.items.len(), |m| m.all.len())
    }

    fn chosen(&self) -> usize {
        self.more.as_ref().map_or(self.at, |m| m.at)
    }

    fn choose(&mut self, i: usize) {
        self.chose = true;
        match &mut self.more {
            Some(m) => m.at = i,
            None => self.at = i,
        }
        self.dirty = true;
    }

    fn head(&self) -> f32 {
        // (what the lines are about stands above them)
        if self.more.is_some() || self.typed.trim().is_empty() && !self.items.is_empty() { HEAD + 24.0 } else { HEAD }
    }

    fn line(&self, i: usize) -> f32 {
        self.head() + i as f32 * LINE
    }

    fn height(&self) -> f32 {
        if self.lines() == 0 { HEAD } else { self.line(self.lines()) + FOOT + 6.0 }
    }

    /// The plate as it is now.
    pub fn plate(&self) -> Rect {
        Rect::new(AROUND, AROUND, WIDE, self.high.0)
    }

    fn enter(&self, second: bool) -> Option<Out> {
        if let Some(m) = &self.more {
            return Some(Out::Do(m.all.get(m.at)?.2.clone(), m.of.key.clone()));
        }
        let i = self.items.get(self.at)?;
        let act = if second { more(i, &self.known).get(1)?.2.clone() } else { i.act.clone() };
        Some(Out::Do(act, i.key.clone()))
    }

    fn open_more(&mut self) {
        if let Some(i) = self.items.get(self.at) {
            let mut all = more(i, &self.known);
            // (one of those that are used often)
            if self.typed.trim().is_empty() {
                all.push((t("search.forget"), Icon::Close, Act::Forget(i.key.clone())));
            }
            self.more = Some(More { of: i.clone(), all, at: 0 });
            (self.dirty, self.chose) = (true, true);
        }
    }

    /// Out of the list of what can be done, and look again.
    pub fn back(&mut self, now: &Now) {
        (self.more, self.chose, self.at) = (None, false, 0);
        self.look(now);
    }

    pub fn key(&mut self, key: &Key, text: Option<&str>, m: ModifiersState, clip: &mut dyn Clip, e: &mut TextEngine, now: &Now) -> Option<Out> {
        self.dirty = true;
        let (n, at) = (self.lines(), self.chosen());
        match key {
            Key::Named(NamedKey::ArrowDown) if n > 0 => self.choose((at + 1) % n),
            Key::Named(NamedKey::ArrowUp) if n > 0 => self.choose((at + n - 1) % n),
            Key::Named(NamedKey::Tab) => match self.more.take() {
                Some(_) => {}
                None => self.open_more(),
            },
            Key::Named(NamedKey::Enter) => return self.enter(m.control_key()),
            Key::Named(NamedKey::Escape) if self.more.take().is_some() => {}
            Key::Named(NamedKey::Escape) if !self.typed.is_empty() => {
                self.field.set_text("", e);
                self.look(now);
            }
            Key::Named(NamedKey::Escape) => return Some(Out::Close),
            _ => {
                if self.field.key(key, text, m, clip, e) == Typed::Leave {
                    return Some(Out::Close);
                }
                if self.field.text() != self.typed {
                    self.look(now);
                }
            }
        }
        None
    }

    /// Text from an input method.
    pub fn insert(&mut self, text: &str, e: &mut TextEngine, now: &Now) {
        self.field.insert(text, e);
        self.look(now);
    }

    /// The pointer chooses only when it moves: what comes to lie under it does not.
    pub fn moved(&mut self, at: Option<(f32, f32)>) {
        let was = std::mem::replace(&mut self.pointer, at);
        // (and not at first: the window came to it)
        if let Some(i) = at.filter(|_| was.is_some() && was != at).and_then(|(x, y)| self.line_at(x, y)).filter(|i| *i != self.chosen()) {
            self.choose(i);
        }
    }

    fn line_at(&self, x: f32, y: f32) -> Option<usize> {
        hit_at(&self.hits, x, y).filter(|h| h.rect.contains(x, y)).map(|h| h.action(x, y))
    }

    /// The line there, and what a click on it does.
    fn act_at(&self, x: f32, y: f32) -> Option<(usize, Act)> {
        let i = self.line_at(x, y)?;
        let act = match &self.more {
            Some(m) => &m.all.get(i)?.2,
            None => &self.items.get(i)?.act,
        };
        Some((i, act.clone()))
    }

    pub fn press(&mut self) {
        self.pressed = self.pointer.and_then(|(x, y)| self.act_at(x, y)).map(|(_, a)| a);
    }

    pub fn release(&mut self) -> Option<Out> {
        let was = self.pressed.take()?;
        let (x, y) = self.pointer?;
        // (something else may have come to lie there meanwhile)
        let (i, _) = self.act_at(x, y).filter(|(_, a)| *a == was)?;
        self.choose(i);
        self.enter(false)
    }

    /// The other button: what else can be done with it.
    pub fn other(&mut self) {
        if let Some(i) = self.pointer.and_then(|(x, y)| self.line_at(x, y)).filter(|_| self.more.is_none()) {
            self.choose(i);
            self.open_more();
        }
    }

    /// True: it moves, and is to be drawn again.
    pub fn step(&mut self, now: Instant, still: bool) -> bool {
        let dt = self.stepped.map_or(1.0 / 60.0, |t| (now - t).as_secs_f32()).clamp(0.001, 0.05);
        let (high, mark) = (self.height(), self.line(self.chosen()));
        if still {
            let news = self.high.0 != high || self.mark.0 != mark;
            (self.high, self.mark) = (Moves(high, 0.0), Moves(mark, 0.0));
            return news;
        }
        let moves = self.high.step(high, GROWS, dt) | self.mark.step(mark, MARKS, dt);
        self.stepped = moves.then_some(now);
        moves
    }

    pub fn draw(&mut self, p: &mut Painter, th: &Theme, now: Instant) -> (f32, f32, f32, f32) {
        self.dirty = false;
        let m = self.plate();
        p.clear((0.0, 0.0, SIZE.0, SIZE.1));
        p.plate(m.x, m.y, m.w, m.h, 20.0, (th.bg_top, th.bg_bottom), 0.98, (th.edge, th.edge_alpha.max(0.16)));
        let mut ui = Ui::new(p, th, 1.0, self.pointer);
        ui.p.icon(Icon::Search, m.x + 20.0, m.y + 20.0, 20.0, th.dim, 1.0);
        self.field.draw(&mut ui, Rect::new(m.x + 48.0, m.y + 12.0, m.w - 62.0, 36.0), now);
        ui.hits.clear();
        if self.lines() > 0 && m.h > HEAD + 2.0 {
            // (only what the plate reaches to is to be seen)
            ui.p.push_clip(m.x, m.y + HEAD, m.w, (m.h - HEAD).max(0.0), 0.0);
            ui.p.round_rect(m.x + PAD, m.y + HEAD - 1.0, m.w - 2.0 * PAD, 1.0, 0.5, th.text, 0.10);
            if self.head() > HEAD {
                let (icon, s) = match &self.more {
                    Some(m) => (Icon::ChevronLeft, m.of.title.as_str()),
                    None => (Icon::Again, t("search.often")),
                };
                ui.p.icon(icon, m.x + 20.0, m.y + HEAD + 9.0, 11.0, th.dim, 1.0);
                ui.label(s, m.x + 37.0, m.y + HEAD + 14.5, 8.5, true, th.dim, Some(m.w - 60.0), Align::Left);
            }
            ui.p.round_rect(m.x + PAD, m.y + self.mark.0 + 1.0, m.w - 2.0 * PAD, LINE - 2.0, 12.0, th.control_hover, 0.75);
            match &self.more {
                Some(o) => {
                    for (i, (name, icon, _)) in o.all.iter().enumerate() {
                        let r = Rect::new(m.x + PAD, m.y + self.line(i), m.w - 2.0 * PAD, LINE);
                        ui.p.icon(*icon, r.x + 14.0, r.y + LINE / 2.0 - 9.0, 18.0, th.text, 0.9);
                        ui.name(name, r.x + 48.0, r.y + LINE / 2.0, 10.5, th.text, r.w - 62.0);
                        ui.click(r, name, i);
                    }
                }
                None => {
                    for (i, one) in self.items.iter().enumerate() {
                        let r = Rect::new(m.x + PAD, m.y + self.line(i), m.w - 2.0 * PAD, LINE);
                        self.draw_item(&mut ui, one, r);
                        ui.click(r, &one.title, i);
                    }
                }
            }
            self.draw_foot(&mut ui, m);
            ui.p.pop_clip();
        }
        self.hits = ui.hits;
        (0.0, 0.0, SIZE.0, SIZE.1)
    }

    fn draw_item(&self, ui: &mut Ui<usize>, i: &Item, r: Rect) {
        let (th, cy) = (*ui.theme, r.y + LINE / 2.0);
        match &i.sign {
            Sign::Of(k) => match self.icons.get(k) {
                Some(Some(a)) => ui.p.sticker(a.at(29.0 * ui.p.scale), r.x + 9.0, cy - 14.5, 29.0, 1.0),
                Some(None) => ui.p.icon(if matches!(i.act, Act::File(_)) { Icon::Clipboard } else { Icon::Computer }, r.x + 14.0, cy - 9.0, 18.0, th.dim, 1.0),
                None => ui.p.round_rect(r.x + 10.0, cy - 13.0, 26.0, 26.0, 7.0, th.control, 0.5),
            },
            Sign::Icon(s) => {
                let c = match &i.act {
                    Act::Copy(_) => th.accents.tasks,
                    Act::Ask(_) | Act::Web(_) => th.dim,
                    _ => th.accents.control,
                };
                ui.p.round_rect(r.x + 9.5, cy - 14.0, 28.0, 28.0, 8.0, c, 0.16);
                ui.p.icon(*s, r.x + 15.5, cy - 8.0, 16.0, c, 1.0);
            }
        }
        let side = ui.p.text_width(i.kind, 8.5, false);
        ui.label(i.kind, r.x + r.w - 12.0, cy, 8.5, false, th.dim, None, Align::Right);
        let (x, w) = (r.x + 48.0, r.w - 74.0 - side);
        let answer = i.kind == answers::label();
        let size = if answer { 13.0 } else { 10.5 };
        let y = if i.about.is_empty() { cy } else { cy - 8.0 };
        let size = ui.readable(&i.title, size, true, w);
        ui.label(&i.title, x, y, size, true, th.text, Some(w), Align::Left);
        if !i.about.is_empty() {
            let size = ui.readable(&i.about, 8.0, false, w);
            ui.label(&i.about, x, cy + 10.0, size, false, th.dim, Some(w), Align::Left);
        }
    }

    /// Which keys do what.
    fn draw_foot(&self, ui: &mut Ui<usize>, m: Rect) {
        let (th, cy) = (*ui.theme, m.y + self.line(self.lines()) + 6.0 + FOOT / 2.0);
        ui.p.round_rect(m.x + PAD, cy - FOOT / 2.0, m.w - 2.0 * PAD, 1.0, 0.5, th.text, 0.10);
        let first = match (&self.more, self.items.get(self.at)) {
            (Some(o), _) => o.all.get(o.at).map(|a| a.0),
            (None, Some(i)) => more(i, &self.known).first().map(|a| a.0),
            _ => None,
        };
        let mut right = m.x + m.w - 18.0;
        for (key, what) in [("Tab", if self.more.is_some() { None } else { Some(t("search.more")) }), ("Enter", first)] {
            let Some(what) = what else { continue };
            right -= ui.label(what, right, cy, 8.5, false, th.dim, None, Align::Right) + 7.0;
            let w = ui.p.text_width(key, 7.5, true) + 12.0;
            ui.p.round_rect(right - w, cy - 9.0, w, 18.0, 5.0, th.control, 0.9);
            ui.label(key, right - w / 2.0, cy, 7.5, true, th.text, None, Align::Center);
            right -= w + 16.0;
        }
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::i18n::{self, Lang};
    use crate::pages::PageId;
    use crate::search::Window;
    use crate::shell::Program;
    use crate::startmenu::Recent;

    pub fn known() -> Known {
        let app = |name: &str| Program { key: format!("file:C:\\Apps\\{}.exe", name.to_lowercase().replace(' ', "")), name: name.into(), icon: None };
        Known {
            apps: ["Visual Studio Code", "Spotify", "Paint", "Word", "Microsoft Excel", "Settings", "Notepad"].map(app).into(),
            windows: vec![Window { id: 7, program: "file:C:\\Apps\\word.exe".into(), name: "Word".into(), title: "Report for March - Word".into() }],
            recent: vec![Recent { title: "report march.docx".into(), file: "C:\\Files\\report march.docx".into() }],
            pages: vec![PageId::Music, PageId::Weather], can_sleep: true, dock: true, pins: vec!["file:C:\\Apps\\spotify.exe".into()],
        }
    }

    struct Run {
        v: View,
        used: Used,
        e: TextEngine,
    }

    struct None_;
    impl Clip for None_ {
        fn get(&mut self) -> Option<String> {
            None
        }
        fn set(&mut self, _: String) {}
    }

    const TIME: f64 = 1_798_230_600.0;

    fn with<R>(used: &Used, f: impl FnOnce(&Now) -> R) -> R {
        f(&Now { used, time: TIME, own: "EUR", convert: &|v, a, b| (a == "USD" && b == "EUR").then_some(v * 0.8) })
    }

    impl Run {
        fn new() -> Run {
            let used = Used::default();
            Run { v: with(&used, |n| View::new(known(), HashMap::new(), n)), used, e: TextEngine::new() }
        }

        fn typed(&mut self, s: &str) {
            self.v.field.set_text(s, &mut self.e);
            with(&self.used, |n| self.v.look(n));
        }

        fn press(&mut self, k: NamedKey, m: ModifiersState) -> Option<Out> {
            with(&self.used, |n| self.v.key(&Key::Named(k), None, m, &mut None_, &mut self.e, n))
        }

        fn titles(&self) -> Vec<&str> {
            self.v.items.iter().map(|i| i.title.as_str()).collect()
        }
    }

    const PLAIN: ModifiersState = ModifiersState::empty();

    #[test]
    fn finds_all_kinds_of_things() {
        let mut r = Run::new();
        for (s, want) in [
            ("vsc", Act::Open("file:C:\\Apps\\visualstudiocode.exe".into())), ("open spotify", Act::Open("file:C:\\Apps\\spotify.exe".into())), ("report f", Act::Window(7)),
            ("lock", Act::Do(crate::pages::Action::Control(crate::control::Do::Lock))), ("7*12", Act::Copy("84".into())), ("weather", Act::Do(crate::pages::Action::GoTo(PageId::Weather))),
        ] {
            r.typed(s);
            assert_eq!(r.v.items.first().map(|i| &i.act), Some(&want), "{s}: {:?}", r.titles());
            assert!(r.v.items.len() <= crate::search::MOST + 1);
        }
        #[cfg(windows)]
        for (s, page) in [("bluetooth", "bluetooth"), ("dark mode", "colors"), ("uninstall", "appsfeatures"), ("wallpap", "personalization-background")] {
            r.typed(s);
            assert!(r.v.items.iter().take(2).any(|i| i.act == Act::Settings(page)), "{s}: {:?}", r.titles());
        }
        r.typed("volume 40");
        assert!(matches!(r.v.items[0].act, Act::Order(_)));
        // whatever is typed can be asked and looked for
        r.typed("zzqqxx");
        assert_eq!(r.v.items.iter().map(|i| i.act.clone()).collect::<Vec<_>>(), [Act::Web("zzqqxx".into()), Act::Ask("zzqqxx".into())]);
        r.typed("");
        assert!(r.v.items.is_empty(), "nothing was used yet");
    }

    /// Files come later: below what is there, and only for what is typed now.
    #[test]
    fn nothing_moves_when_files_come() {
        let mut r = Run::new();
        r.typed("report");
        let (n, wanted) = r.v.wants_files().unwrap();
        assert!(wanted == "report" && r.v.wants_files().is_none());
        let before: Vec<String> = r.titles().into_iter().map(String::from).collect();
        let files: Vec<PathBuf> = ["C:\\Files\\report march.docx", "D:\\old\\report.pdf", "D:\\old\\reports"].map(PathBuf::from).into();
        with(&r.used, |now| r.v.set_files(n - 1, files.clone(), now));
        assert_eq!(r.titles(), before, "too late");
        r.v.choose(1);
        let chosen = r.v.items[1].act.clone();
        with(&r.used, |now| r.v.set_files(n, files, now));
        let after = r.titles();
        let known = before.len() - 2;
        assert_eq!(after[..known], before[..known]);
        assert!(after.contains(&"report.pdf") && after.iter().filter(|t| **t == "report march.docx").count() == 1, "{after:?}");
        assert_eq!((r.v.at, &r.v.items[1].act), (1, &chosen), "what was chosen stays so");
    }

    #[test]
    fn with_the_keys_alone() {
        let mut r = Run::new();
        r.typed("spotify");
        let open = Act::Open("file:C:\\Apps\\spotify.exe".into());
        assert_eq!(r.press(NamedKey::Enter, PLAIN), Some(Out::Do(open.clone(), "file:C:\\Apps\\spotify.exe".into())));
        // more that can be done with it
        assert_eq!(r.press(NamedKey::Tab, PLAIN), None);
        let all: Vec<Act> = r.v.more.as_ref().unwrap().all.iter().map(|a| a.2.clone()).collect();
        assert!(all[0] == open && all.contains(&Act::Pin("file:C:\\Apps\\spotify.exe".into())) && all.contains(&Act::Copy("C:\\Apps\\spotify.exe".into())));
        r.press(NamedKey::ArrowUp, PLAIN);
        assert!(matches!(r.press(NamedKey::Enter, PLAIN), Some(Out::Do(Act::Copy(_), _))), "from the first one up to the last");
        // Esc: back, then empty, then away
        assert_eq!([r.press(NamedKey::Escape, PLAIN), r.press(NamedKey::Escape, PLAIN)], [None, None]);
        assert!(r.v.more.is_none() && r.v.typed().is_empty());
        assert_eq!(r.press(NamedKey::Escape, PLAIN), Some(Out::Close));
        // the second thing at once
        r.typed("report march.docx");
        let i = r.v.items.iter().position(|i| matches!(i.act, Act::File(_))).unwrap();
        r.v.choose(i);
        assert!(matches!(r.press(NamedKey::Enter, ModifiersState::CONTROL), Some(Out::Do(Act::Folder(_), _))));
        // round and round
        let n = r.v.lines();
        r.v.choose(n - 1);
        r.press(NamedKey::ArrowDown, PLAIN);
        assert_eq!(r.v.at, 0);
    }

    #[test]
    fn what_is_used_comes_back() {
        let mut r = Run::new();
        r.typed("pa");
        assert_eq!(r.titles()[0], "Paint");
        for _ in 0..4 {
            r.used.note("file:C:\\Apps\\notepad.exe", TIME);
        }
        r.used.note("do:lock", TIME);
        r.typed("");
        assert_eq!(r.titles(), ["Notepad", "Lock"]);
        r.typed("no");
        assert_eq!(r.titles()[0], "Notepad");
    }

    #[test]
    fn the_pointer_chooses_when_it_moves() {
        let mut r = Run::new();
        r.typed("s");
        let t0 = Instant::now();
        for i in 0..60 {
            r.v.step(t0 + std::time::Duration::from_millis(16 * i), false);
        }
        assert!(!r.v.step(t0 + std::time::Duration::from_secs(2), false), "it comes to rest");
        let mut pm = tiny_skia::Pixmap::new(SIZE.0 as u32, SIZE.1 as u32).unwrap();
        r.v.draw(&mut Painter::new(pm.as_mut(), 1.0, &mut r.e), &Theme::dark(), t0);
        let at = |v: &View, i: usize| (AROUND + 100.0, AROUND + v.line(i) + 20.0);
        let p = at(&r.v, 2);
        r.v.moved(Some(p));
        assert_eq!(r.v.at, 0, "the window opened under it");
        r.v.moved(Some((p.0 + 1.0, p.1)));
        r.v.moved(Some(p));
        assert_eq!(r.v.at, 2);
        r.press(NamedKey::ArrowDown, PLAIN);
        r.v.moved(Some(p));
        assert_eq!(r.v.at, 3, "it rests there: the keys have chosen");
        r.v.press();
        let want = r.v.items[2].act.clone();
        assert!(matches!(r.v.release(), Some(Out::Do(a, _)) if a == want));
        // something else lies there when the button is let go
        r.v.press();
        r.v.items.insert(0, r.v.items[5].clone());
        assert_eq!(r.v.release(), None);
    }

    /// What is chosen, or opened with Tab, stays the same when more is found.
    #[test]
    fn late_ones_change_nothing_that_was_chosen() {
        let mut r = Run::new();
        r.v.known.windows.clear();
        r.typed("word");
        r.press(NamedKey::ArrowDown, PLAIN);
        r.press(NamedKey::ArrowUp, PLAIN);
        let first = r.v.items[0].act.clone();
        let late = |r: &mut Run, title: &str| {
            r.v.known.windows.push(Window { id: 9, program: "x".into(), name: "x".into(), title: title.into() });
            r.used.note("file:C:\\Apps\\none.exe", TIME);
            r.v.known.apps.insert(0, Program { key: "file:C:\\Apps\\none.exe".into(), name: "Word".into(), icon: None });
            with(&r.used, |n| r.v.look(n));
        };
        late(&mut r, "Word");
        assert_ne!(r.v.items[0].act, first, "a better one came");
        assert!(matches!(r.press(NamedKey::Enter, PLAIN), Some(Out::Do(a, _)) if a == first));
        r.press(NamedKey::Tab, PLAIN);
        r.v.known.apps.clear();
        with(&r.used, |n| r.v.look(n));
        assert!(matches!(r.press(NamedKey::Enter, PLAIN), Some(Out::Do(a, k)) if a == first && k == "file:C:\\Apps\\word.exe"));
    }

    /// Our own words can be read in each language; and pictures of it: UI_GALLERY=/some/folder
    #[test]
    fn nothing_is_cut_off() {
        let dir = std::env::var_os("UI_GALLERY").map(PathBuf::from);
        for l in Lang::ALL {
            i18n::choose(l.code());
            let mut r = Run::new();
            r.used.note("do:lock", TIME);
            for (n, s) in ["", "s", "bluetooth", "report", "10 usd", "tokyo", "7*12", "volume 40"].into_iter().enumerate() {
                r.typed(s);
                for deep in [false, true] {
                    if deep {
                        r.press(NamedKey::Tab, PLAIN);
                    }
                    r.v.step(Instant::now(), true);
                    let k = if dir.is_some() { 2.0 } else { 1.0 };
                    let mut pm = tiny_skia::Pixmap::new((SIZE.0 * k) as u32, (SIZE.1 * k) as u32).unwrap();
                    r.e.cut.clear();
                    r.v.draw(&mut Painter::new(pm.as_mut(), k, &mut r.e), &if n % 2 == 0 { Theme::dark() } else { Theme::light() }, Instant::now());
                    assert!(r.e.cut.is_empty(), "{} {s:?} {deep}: {:?}", l.code(), r.e.cut);
                    if let Some(d) = dir.as_ref().filter(|_| l == Lang::En) {
                        pm.save_png(d.join(format!("search-{n}-{deep}.png"))).unwrap();
                    }
                    assert!(r.v.plate().h + 2.0 * AROUND <= SIZE.1, "{s}: {}", r.v.plate().h);
                }
                r.press(NamedKey::Tab, PLAIN);
            }
        }
        i18n::choose("en");
    }

    /// While someone types there is no time to wait: with many programs, what one key takes.
    #[test]
    fn quick_enough() {
        let mut k = known();
        k.apps = (0..600).map(|i| Program { key: format!("file:{i}"), name: format!("Some Program Number {i} for Editing Photos"), icon: None }).collect();
        k.recent = (0..200).map(|i| Recent { title: format!("a longer name of a document {i}.docx"), file: format!("/{i}").into() }).collect();
        let used = Used::default();
        let t0 = Instant::now();
        for s in ["p", "ph", "pho", "phot", "photo", "photos", "photoz", "phtoos ed"] {
            with(&used, |n| find(s, &k, n.used, None, n.time));
        }
        let each = t0.elapsed() / 8;
        // (without optimising it takes many times as long)
        assert!(each.as_millis() < if cfg!(debug_assertions) { 400 } else { 8 }, "{each:?}");
        println!("a key takes {each:?}");
    }
}
