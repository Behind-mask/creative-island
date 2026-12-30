//! The Settings window: a list of sections at the left, the options of one of them at the
//! right. It keeps no settings of its own: it draws the ones in use and says what a click
//! asks for, so a file changed by hand shows here at once.

use std::time::{Duration, Instant};

use winit::keyboard::{Key, KeyCode, ModifiersState, NamedKey, PhysicalKey};

use tiny_skia::Pixmap;

use crate::draw::{Align, Icon, Painter, Rgb, TextEngine, WHITE};
use crate::hotkeys;
use crate::i18n::{self, duration, minutes, t, tf, tn, Lang};
use crate::pages::{arrange, PageId};
use crate::settings::Settings;
use crate::ui::access::{self, Field, Is, Said, Scene, What, Wish};
use crate::ui::textfield::{Clip, TextField, Typed};
use crate::ui::theme::{self, Block, Style, Theme};
use crate::ui::{hit_at, Hit, Rect, Ui};

/// Points.
pub const SIZE: (f64, f64) = (780.0, 580.0);
pub const MIN_SIZE: (f64, f64) = (640.0, 480.0);

const SIDE: f32 = 206.0;
const EDGE: f32 = 24.0; // around the options
const PAD: f32 = 14.0; // inside a row
const GAP: f32 = 6.0;
/// Below options that belong together.
const BELOW: f32 = 16.0;
const PAGE_ROW: f32 = 42.0;
/// The corners of a row.
const ROUND: f32 = 12.0;
const WEBSITE: &str = env!("CARGO_PKG_REPOSITORY");
/// What people may want to read before they trust the app, and the file each is in.
const LEGAL: [(&str, &str); 4] = [
    ("about.privacy", "PRIVACY.md"), ("about.terms", "TERMS.md"), ("about.accessibility", "ACCESSIBILITY.md"), ("about.credits", "CREDITS.md"),
];

const LONG: [f64; 10] = [15.0, 30.0, 60.0, 120.0, 300.0, 600.0, 900.0, 1800.0, 3600.0, 7200.0];
const SHORT: [f64; 8] = [2.0, 3.0, 4.0, 5.0, 8.0, 10.0, 15.0, 30.0];
const MINUTES: [f64; 12] = [1.0, 2.0, 3.0, 5.0, 10.0, 15.0, 20.0, 25.0, 30.0, 45.0, 60.0, 90.0];
const ROUNDS: [f64; 8] = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 8.0, 10.0];
const PERCENT: [f64; 9] = [0.0, 5.0, 10.0, 15.0, 20.0, 25.0, 30.0, 40.0, 50.0];
const GOALS: [f64; 11] = [1000.0, 1250.0, 1500.0, 1750.0, 2000.0, 2250.0, 2500.0, 3000.0, 3500.0, 4000.0, 5000.0];
const GLASSES: [f64; 9] = [100.0, 150.0, 200.0, 250.0, 300.0, 330.0, 400.0, 500.0, 750.0];
const BEFORE: [f64; 6] = [0.0, 5.0, 10.0, 15.0, 20.0, 30.0];
const EVERY: [f64; 8] = [15.0, 20.0, 30.0, 45.0, 60.0, 90.0, 120.0, 180.0];
/// In minutes, between two times that the running task is seen.
const PINGS: [f64; 13] = [1.0, 2.0, 3.0, 5.0, 10.0, 15.0, 20.0, 30.0, 45.0, 60.0, 90.0, 120.0, 180.0];
const DOCK_SIZES: [f64; 9] = [32.0, 36.0, 40.0, 46.0, 52.0, 58.0, 64.0, 72.0, 80.0];
/// In percent.
const NOTCH_SIZES: [f64; 9] = [80.0, 90.0, 100.0, 110.0, 120.0, 130.0, 140.0, 150.0, 160.0];
const GAPS: [f64; 13] = [0.0, 1.0, 2.0, 3.0, 4.0, 6.0, 8.0, 12.0, 16.0, 24.0, 32.0, 48.0, 60.0];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Section {
    General,
    Appearance,
    Dock,
    Widgets,
    Desktop,
    Pages,
    Search,
    Shortcuts,
    Music,
    Timer,
    Reminders,
    Prayer,
    Calendar,
    Ask,
    Shelf,
    About,
}

impl Section {
    const ALL: [Section; 16] = [
        Section::General, Section::Appearance, Section::Dock, Section::Widgets, Section::Desktop, Section::Pages, Section::Search, Section::Shortcuts, Section::Music, Section::Timer,
        Section::Reminders, Section::Prayer, Section::Calendar, Section::Ask, Section::Shelf, Section::About,
    ];

    fn look(self) -> (&'static str, Icon) {
        match self {
            Section::General => ("settings.general", Icon::Gear),
            Section::Appearance => ("settings.appearance", Icon::Sun),
            Section::Dock => ("dock", Icon::Computer),
            Section::Widgets => ("widgets", Icon::Alarm),
            Section::Desktop => ("settings.desktop", Icon::Screen),
            Section::Pages => ("settings.pages", Icon::Folder),
            Section::Search => ("search", Icon::Search),
            Section::Shortcuts => ("settings.shortcuts", Icon::Sliders),
            Section::Music => ("settings.music", Icon::Note),
            Section::Timer => ("timer", Icon::Alarm),
            Section::Reminders => ("settings.reminders", Icon::Bell),
            Section::Prayer => ("page.prayer", Icon::Moon),
            Section::Calendar => ("settings.calendar", Icon::Calendar),
            Section::Ask => ("ask", Icon::Star(true)),
            Section::Shelf => ("settings.shelf", Icon::Clipboard),
            Section::About => ("settings.about", Icon::Info),
        }
    }

    /// Its sign on glass, in a line so high: how large, on which colour (each is found again by it), and what.
    fn badge(self, high: f32, icon: Icon) -> (f32, Rgb, Icon) {
        let icon = match self {
            Section::Widgets => Icon::Picture,
            Section::Timer => Icon::Stopwatch,
            _ => icon,
        };
        let colour = theme::rgb(match self {
            Section::General | Section::About => 0x757A86,
            Section::Appearance => 0x2A78F0,
            Section::Dock => 0x444B5A,
            Section::Widgets => 0xD26A0C,
            Section::Desktop => 0x0C8A8F,
            Section::Pages => 0x1E88C9,
            Section::Search => 0x5C6473,
            Section::Shortcuts => 0x5A57D6,
            Section::Music => 0xE3365E,
            Section::Timer => 0xC97A08,
            Section::Reminders => 0xDE4437,
            Section::Prayer => 0x3E4BB0,
            Section::Calendar => 0xD63A3A,
            Section::Ask => 0x9449DB,
            Section::Shelf => 0x2B8F57,
        });
        ((high - 7.0).clamp(18.0, 21.0), colour, icon)
    }
}

/// What the window shows besides its own state.
pub struct Shown<'a> {
    pub settings: &'a Settings,
    /// The add-on's pages (place, name), and those of them on which something can be saved.
    pub add_on: (Vec<(String, String)>, Vec<(String, String)>),
    pub theme: Theme,
    /// The pages that exist.
    pub pages: Vec<PageId>,
    pub autostart: bool,
    pub pinned: bool,
    /// Those that are on the desktop.
    pub widgets: Vec<crate::widgets::Row>,
    /// A prayer sound is playing.
    pub sounding: bool,
    /// How reading the calendars went.
    pub calendars: String,
    pub key_faults: &'a [hotkeys::Fault],
    pub file: String,
    /// Whether there is a key for Ask's service; None: nobody knows yet.
    pub key: Option<crate::ask::Kept>,
    pub update: crate::update::State,
}

/// What it asks of the app.
#[derive(Clone, Debug, PartialEq)]
pub enum Ask {
    Save(Box<Settings>),
    Autostart(bool),
    TogglePin,
    AddCalendar(String),
    ImportCalendar,
    /// Icons come from someone's own folder: show it.
    IconFolder,
    ReadCalendars,
    Widget(crate::widgets::Ask),
    /// Standby or the teleprompter.
    Open(crate::model::Command),
    /// Nothing is used often any more, for Search.
    ForgetSearches,
    ChooseSound,
    /// Play the prayer sound, or stop it.
    TrySound,
    OpenFile,
    OpenUrl(String),
    LookForUpdate,
    /// Install the one that was found.
    Update,
    /// The clipboard has the key for Ask's service.
    PasteKey,
    RemoveKey,
    /// The clipboard has the link to an add-on.
    PasteAddOn,
    RemoveAddOn,
}

/// An option that is on or off.
type Flag = fn(&mut Settings) -> &mut bool;
/// An option that is a number, from a list of them.
type Number = fn(&mut Settings) -> &mut f64;

#[derive(Clone)]
enum Act {
    Go(Section),
    Change(fn(&mut Settings)),
    Flip(Flag),
    Set(Number, f64),
    TopGap(f32),
    Rounds(u32),
    BatteryLow(u8),
    Language(&'static str),
    Provider(&'static str),
    Currency(&'static str),
    HidePage(PageId, bool),
    Grab(PageId),
    Record(&'static str),
    NoKeys(&'static str),
    RemoveCalendar(usize),
    /// What an agent may do without a question.
    AskAgain(usize),
    /// A short word of Search's.
    RemoveWord(String),
    /// This page of the add-on saves by itself, or no longer; and on this one new tasks are made.
    AddOnSaves(String),
    AddOnTasks(String),
    AddLink,
    Ask(Ask),
}

/// A page on its way to another place in the list.
struct Dragged {
    page: PageId,
    /// Where in its row it was taken.
    grip: f32,
    order: Vec<PageId>,
}

pub struct SettingsWindow {
    section: Section,
    scroll: f32,
    size: (f32, f32),
    tall: f32, // the options, all of them
    pointer: Option<(f32, f32)>,
    pressed: Option<Rect>,
    hits: Vec<Hit<Act>>,
    fields: Vec<Field>,
    /// The control the keyboard is on, where it was drawn.
    at: Option<Rect>,
    link: TextField,
    /// In the section of the pages it is the add-on's name; it has what is in the settings.
    named: bool,
    /// There is a second field: this one, where it is; and the two have changed places. (`link` is the one that is written in.)
    spare: TextField,
    spare_at: Option<Rect>,
    swapped: bool,
    link_at: Option<Rect>,
    typing: bool, // the pointer was pressed in the field
    recording: Option<&'static str>,
    key_fault: Option<hotkeys::Fault>,
    dragged: Option<Dragged>,
    list_top: f32,
    /// How each theme looks, and for what that was drawn.
    previews: Option<(PreviewKey, [Pixmap; 4])>,
    shines: bool, // drawn as glass
    /// The colour of its title bar on glass, and whether that is dark; the one that was asked for last.
    caption: Option<([u8; 3], bool)>,
    captioned: Option<([u8; 3], bool)>,
    /// What is behind the window, in the glass theme, and the pixel of the window where its corner is.
    pub glass: Option<(std::sync::Arc<crate::glass::Sheet>, (i32, i32))>,
    pub dirty: bool,
    /// Not drawn yet.
    pub fresh: bool,
}

impl SettingsWindow {
    pub fn new() -> SettingsWindow {
        SettingsWindow {
            section: Section::General,
            scroll: 0.0,
            size: (SIZE.0 as f32, SIZE.1 as f32),
            tall: 0.0,
            pointer: None,
            pressed: None,
            hits: Vec::new(),
            fields: Vec::new(),
            at: None,
            link: TextField::new("", false),
            named: false,
            spare: TextField::new("", false),
            spare_at: None,
            swapped: false,
            link_at: None,
            typing: false,
            recording: None,
            key_fault: None,
            dragged: None,
            list_top: 0.0,
            previews: None,
            shines: false,
            caption: None,
            captioned: None,
            glass: None,
            dirty: true,
            fresh: true,
        }
    }

    pub fn pointer(&self) -> Option<(f32, f32)> {
        self.pointer
    }

    /// It waits for a new shortcut: the ones in use must not act meanwhile.
    pub fn recording(&self) -> bool {
        self.recording.is_some()
    }

    pub fn frame_every(&self) -> Option<Duration> {
        self.link.frame_every()
    }

    /// The caret, while there is something to type in.
    pub fn caret(&self) -> Option<Rect> {
        self.link.focused.then(|| self.link.caret())
    }

    // -- the pointer and the keyboard -------------------------------------

    fn under(&self, at: Option<(f32, f32)>) -> Option<Rect> {
        at.and_then(|(x, y)| hit_at(&self.hits, x, y)).map(|h| h.rect)
    }

    pub fn moved(&mut self, at: Option<(f32, f32)>, e: &mut TextEngine) {
        let (now, was) = (self.under(at), self.under(self.pointer));
        // (on glass a light follows the pointer)
        self.dirty |= now != was || self.dragged.is_some() || self.typing || self.shines && now.is_some() && at != self.pointer;
        self.pointer = at;
        let Some((x, y)) = at else { return };
        if self.typing {
            self.link.drag(x, y, e);
        }
        let step = self.page_step();
        if let Some(d) = &mut self.dragged {
            let row = ((y - d.grip - self.list_top) / step).round().max(0.0) as usize;
            d.order.retain(|p| *p != d.page);
            d.order.insert(row.min(d.order.len()), d.page);
        }
    }

    pub fn press(&mut self, x: f32, y: f32, shift: bool, now: Instant, shown: &Shown, e: &mut TextEngine) {
        self.dirty = true;
        self.pointer = Some((x, y));
        (self.recording, self.at) = (None, None);
        if self.has_field() && self.spare_at.is_some_and(|r| r.contains(x, y)) {
            self.swap();
        }
        let in_field = self.has_field() && self.link.contains(x, y);
        if in_field != self.link.focused {
            self.link.focus(in_field);
        }
        self.typing = in_field;
        if in_field {
            self.link.press(x, y, shift, now, e);
            return;
        }
        let Some(h) = hit_at(&self.hits, x, y) else { return };
        if let Act::Grab(page) = h.action(x, y) {
            let order = arrange(&shown.pages, &shown.settings.page_order, &[]);
            self.dragged = Some(Dragged { page, grip: y - h.rect.y, order });
        } else {
            self.pressed = Some(h.rect);
        }
    }

    /// There is something to write in now.
    fn has_field(&self) -> bool {
        self.section == Section::Calendar || self.section == Section::Pages && self.named
    }

    /// The other field is the one that is written in now.
    fn swap(&mut self) {
        if let Some(at) = self.spare_at {
            self.link.focus(false);
            std::mem::swap(&mut self.link, &mut self.spare);
            (self.spare_at, self.link_at, self.swapped) = (self.link_at, Some(at), !self.swapped);
        }
    }

    /// The add-on's name and its repository, if one was changed: they are saved as they are written.
    fn new_name(&self, shown: &Shown) -> Option<Ask> {
        if self.section != Section::Pages || !self.named {
            return None;
        }
        let (name, repo) = if self.swapped { (self.spare.text(), self.link.text()) } else { (self.link.text(), self.spare.text()) };
        let s = shown.settings;
        ((&name, &repo) != (&s.add_on_name, &s.add_on_repo)).then(|| save(shown, |s| (s.add_on_name, s.add_on_repo) = (name, repo))).flatten()
    }

    pub fn release(&mut self, shown: &Shown) -> Option<Ask> {
        self.dirty = true;
        self.typing = false;
        if let name @ Some(_) = self.new_name(shown) {
            return name;
        }
        if let Some(d) = self.dragged.take() {
            if d.order == arrange(&shown.pages, &shown.settings.page_order, &[]) {
                return None;
            }
            return reorder(shown, &d.order);
        }
        let (was, (x, y)) = (self.pressed.take()?, self.pointer?);
        let act = hit_at(&self.hits, x, y).filter(|h| h.rect == was)?.action(x, y);
        self.act(act, shown)
    }

    fn act(&mut self, a: Act, shown: &Shown) -> Option<Ask> {
        match a {
            Act::Go(s) => {
                if s != self.section {
                    self.show(s);
                }
                None
            }
            Act::Change(f) => save(shown, f),
            Act::Flip(f) => save(shown, |s| *f(s) = !*f(s)),
            Act::Set(f, v) => save(shown, |s| *f(s) = v),
            Act::TopGap(v) => save(shown, |s| s.top_gap = v),
            Act::Rounds(n) => save(shown, |s| s.pomodoro_rounds = n),
            Act::BatteryLow(n) => save(shown, |s| s.battery_low = n),
            Act::Language(code) => save(shown, |s| s.language = code.into()),
            Act::Provider(key) => save(shown, |s| s.ask_provider = key.into()),
            Act::Currency(code) => save(shown, |s| s.currency = code.into()),
            Act::HidePage(p, hide) => save(shown, |s| {
                s.hidden_pages.retain(|k| k != p.key());
                if hide {
                    s.hidden_pages.push(p.key().into());
                }
            }),
            Act::Grab(_) => None, // it began when the button went down
            Act::Record(name) => {
                (self.recording, self.key_fault) = (Some(name), None);
                None
            }
            Act::NoKeys(name) => {
                self.key_fault = None;
                save(shown, |s| _ = s.shortcuts.insert(name.into(), String::new()))
            }
            Act::RemoveWord(w) => save(shown, |s| _ = s.search_words.remove(&w)),
            Act::RemoveCalendar(i) => save(shown, |s| {
                if i < s.calendars.len() {
                    s.calendars.remove(i);
                }
            }),
            Act::AskAgain(i) => save(shown, |s| {
                if i < s.agent_always.len() {
                    s.agent_always.remove(i);
                }
            }),
            Act::AddOnSaves(at) => save(shown, |s| match s.add_on_saves.iter().position(|p| *p == at) {
                Some(i) => _ = s.add_on_saves.remove(i),
                None => s.add_on_saves.push(at),
            }),
            Act::AddOnTasks(at) => save(shown, |s| s.add_on_tasks = at),
            Act::AddLink => Some(Ask::AddCalendar(self.link.text())),
            Act::Ask(a) => Some(a),
        }
    }

    pub fn section(&self) -> Section {
        self.section
    }

    pub fn show(&mut self, s: Section) {
        (self.section, self.scroll, self.key_fault, self.at) = (s, 0.0, None, None);
        self.named &= s != Section::Pages; // (what is in the settings is written there anew)
        self.link.focus(false);
        self.dirty = true;
    }

    /// Everything the keyboard can go to, in reading order: the options, then the sections.
    fn stops(&self) -> Vec<Rect> {
        access::stops(&self.hits, &self.fields, 0).into_iter().map(|s| s.rect).collect()
    }

    /// The window for a screen reader; `said` are the texts on it.
    pub fn tree(&self, said: &[Said], scale: f32) -> accesskit::TreeUpdate {
        let at = access::stops(&self.hits, &self.fields, 0).into_iter().find(|s| Some(s.rect) == self.at).map(|s| s.id);
        access::tree(&Scene {
            window: t("settings.title"), title: t(self.section.look().0), news: false, hits: &self.hits, fields: &self.fields, head: 0, said, scale,
            size: (self.size.0 * scale, self.size.1 * scale), at,
        })
    }

    /// A screen reader asks for something.
    pub fn wish(&mut self, id: u64, wish: Wish, shown: &Shown, e: &mut TextEngine) -> Option<Ask> {
        let stop = access::stops(&self.hits, &self.fields, 0).into_iter().find(|s| s.id == id)?;
        self.go(stop.rect);
        match (wish, stop.what) {
            (Wish::Press, What::Hit(_)) => return self.use_it(shown),
            (Wish::Write(text), What::Field(_)) => self.link.set_text(&text, e),
            _ => {}
        }
        self.new_name(shown)
    }

    /// The keyboard goes to the next control, or the one before.
    fn step(&mut self, back: bool) {
        let all = self.stops();
        let n = all.len();
        let was = self.at.and_then(|r| all.iter().position(|a| *a == r));
        let Some(r) = all.get(match was {
            Some(i) if back => (i + n - 1) % n,
            Some(i) => (i + 1) % n,
            None if back => n.saturating_sub(1),
            None => 0,
        }).copied() else { return };
        self.go(r);
    }

    /// The keyboard goes to this control, and it comes into view.
    fn go(&mut self, r: Rect) {
        self.at = Some(r);
        if self.has_field() && self.spare_at == Some(r) {
            self.swap();
        }
        self.link.focus(self.link_at == Some(r));
        if r.x >= SIDE {
            let (above, below) = (r.y - EDGE, r.y + r.h + EDGE - self.size.1);
            self.wheel(if above < 0.0 { above } else { below.max(0.0) });
        }
        self.dirty = true;
    }

    /// Press the control the keyboard is on.
    fn use_it(&mut self, shown: &Shown) -> Option<Ask> {
        let r = self.at?;
        let act = self.hits.iter().find(|h| h.rect == r)?.action(r.x + r.w / 2.0, r.y + r.h / 2.0);
        self.act(act, shown)
    }

    /// The page the keyboard is on goes up or down in the list. None: it is on something else.
    fn move_page(&mut self, up: bool, shown: &Shown) -> Option<Option<Ask>> {
        let r = self.at?;
        let Act::Grab(page) = self.hits.iter().find(|h| h.rect == r)?.action(r.x, r.y) else { return None };
        let mut order = arrange(&shown.pages, &shown.settings.page_order, &[]);
        let i = order.iter().position(|p| *p == page)?;
        let to = if up { i.checked_sub(1) } else { Some(i + 1).filter(|to| *to < order.len()) };
        let Some(to) = to else { return Some(None) };
        order.swap(i, to);
        self.at = Some(Rect::new(r.x, r.y + self.page_step() * (to as f32 - i as f32), r.w, r.h));
        Some(reorder(shown, &order))
    }

    /// The link was good: make room for another one.
    pub fn link_added(&mut self, e: &mut TextEngine) {
        self.link.set_text("", e);
        self.link.focus(false);
        self.dirty = true;
    }

    /// Down is forward.
    pub fn wheel(&mut self, points: f32) {
        let to = (self.scroll + points).clamp(0.0, (self.tall - self.size.1).max(0.0));
        if let Some(r) = self.at.as_mut().filter(|r| r.x >= SIDE) {
            r.y -= to - self.scroll;
        }
        self.dirty |= to != self.scroll;
        self.scroll = to;
    }

    #[allow(clippy::too_many_arguments)]
    pub fn key(&mut self, key: &Key, at: PhysicalKey, text: Option<&str>, m: ModifiersState, shown: &Shown, clip: &mut dyn Clip, e: &mut TextEngine) -> Option<Ask> {
        self.dirty = true;
        if let Some(name) = self.recording {
            if *key == Key::Named(NamedKey::Escape) {
                self.recording = None;
                return None;
            }
            return self.chosen(name, keys_text(key, at, m)?, shown);
        }
        if *key == Key::Named(NamedKey::Tab) {
            if m.control_key() {
                let n = Section::ALL.len();
                let i = Section::ALL.iter().position(|s| *s == self.section).unwrap_or(0);
                self.show(Section::ALL[(if m.shift_key() { i + n - 1 } else { i + 1 }) % n]);
            } else {
                if self.link.focused {
                    self.at = self.link_at;
                }
                self.step(m.shift_key());
            }
            return None;
        }
        if self.link.focused {
            match self.link.key(key, text, m, clip, e) {
                Typed::Submit if self.section == Section::Pages => self.link.focus(false),
                Typed::Submit => return Some(Ask::AddCalendar(self.link.text())),
                Typed::Leave => self.link.focus(false),
                Typed::Yes | Typed::No => {}
            }
            return self.new_name(shown);
        }
        let page = self.size.1 - 60.0;
        match key {
            Key::Named(k @ (NamedKey::ArrowDown | NamedKey::ArrowUp)) if m.alt_key() => {
                return self.move_page(*k == NamedKey::ArrowUp, shown).flatten();
            }
            Key::Named(NamedKey::Enter | NamedKey::Space) => return self.use_it(shown),
            Key::Named(NamedKey::Escape) => self.at = None,
            Key::Named(NamedKey::ArrowDown) => self.wheel(40.0),
            Key::Named(NamedKey::ArrowUp) => self.wheel(-40.0),
            Key::Named(NamedKey::PageDown) => self.wheel(page),
            Key::Named(NamedKey::PageUp) => self.wheel(-page),
            _ => {}
        }
        None
    }

    /// These keys are for `name` from now on, if they can be.
    fn chosen(&mut self, name: &'static str, keys: String, shown: &Shown) -> Option<Ask> {
        self.recording = None;
        let mut s = shown.settings.clone();
        // (it cannot be for both)
        s.control_win_a &= keys != "Super+A";
        s.search_win_s &= keys != "Super+S";
        s.clipboard_win_v &= keys != "Super+V";
        s.notifications_win_n &= keys != "Super+N";
        s.shortcuts.insert(name.into(), keys);
        self.key_fault = hotkeys::fault(&s.shortcuts, name).map(|why| (name, why));
        (self.key_fault.is_none() && s != *shown.settings).then(|| Ask::Save(Box::new(s)))
    }

    /// Something was pressed with the Windows key, or that one alone ("Super"): only Search has that.
    pub fn caught(&mut self, keys: &str, shown: &Shown) -> Option<Ask> {
        let name = self.recording?;
        self.dirty = true;
        if keys != "Super" {
            return self.chosen(name, keys.into(), shown);
        }
        if name != "search" {
            return None;
        }
        self.recording = None;
        (!shown.settings.search_win).then(|| save(shown, |s| s.search_win = true)).flatten()
    }

    pub fn input_method(&mut self, text: &str, finished: bool, e: &mut TextEngine) {
        if self.link.focused {
            if finished { self.link.insert(text, e) } else { self.link.compose(text) }
            self.dirty = true;
        }
    }

    /// Another window has the keyboard now.
    pub fn lost_keyboard(&mut self) {
        self.recording = None;
        self.link.focus(false);
        self.dirty = true;
    }

    // -- the picture --------------------------------------------------------

    /// What its title bar is to look like (None: as usual), if that is something else now.
    pub fn new_caption(&mut self) -> Option<Option<([u8; 3], bool)>> {
        (self.caption != self.captioned).then(|| {
            self.captioned = self.caption;
            self.caption
        })
    }

    /// From one page in the list to the next.
    fn page_step(&self) -> f32 {
        if self.shines { PAGE_ROW } else { PAGE_ROW + GAP }
    }

    pub fn draw(&mut self, p: &mut Painter, size: (f32, f32), shown: &Shown, now: Instant) {
        self.dirty = false;
        self.size = size;
        self.scroll = self.scroll.clamp(0.0, (self.tall - size.1).max(0.0));
        let th = look(&shown.theme);
        let clear = th.style.is_clear();
        self.shines = clear;
        p.round_rect(0.0, 0.0, size.0, size.1, 0.0, th.bg_bottom, 1.0);
        if let Some((sheet, at)) = self.glass.as_ref().filter(|_| clear) {
            // (the window's own frame is round it: only what lies on it has an edge)
            p.plate_with(0.0, 0.0, size.0, size.1, 0.0, (&sheet.soft, *at), (th.edge, 0.0));
            // (the options lie on something calm: only the left side is clear)
            let ((page, k), (side, much)) = grounds(&th);
            p.round_rect(0.0, 0.0, SIDE, size.1, 0.0, side, much);
            p.round_rect(SIDE, 0.0, size.0 - SIDE, size.1, 0.0, page, k);
            p.behind = Some(crate::draw::Back { sheet: sheet.clone(), at: *at, own: (0.0, 0.0, 0.0), much: 1.0 });
        }
        let back = |k: usize| {
            let c = [th.bg_bottom.0, th.bg_bottom.1, th.bg_bottom.2][k];
            let Some((sheet, at)) = self.glass.as_ref().filter(|_| clear) else { return c };
            let (of, page) = (&sheet.soft, grounds(&th).0);
            let y = (-at.1).clamp(0, of.height() as i32 - 1) as u32;
            let line: Vec<f32> = (0..of.width()).step_by(9).filter_map(|x| of.pixel(x, y)).map(|c| [c.red(), c.green(), c.blue()][k] as f32 / 255.0).collect();
            let seen = line.iter().sum::<f32>() / line.len().max(1) as f32;
            [page.0.0, page.0.1, page.0.2][k] * page.1 + seen * (1.0 - page.1)
        };
        self.caption = clear.then(|| ([0, 1, 2].map(|k| (back(k) * 255.0 + 0.5) as u8), th.text.1 > 0.5));
        self.link_at = None;
        let pointer = self.pointer.filter(|_| self.dragged.is_none());
        // (once without a picture: which options lie on one card is only known at its end)
        let cards = if !clear { Vec::new() } else {
            let mut none = Pixmap::new(1, 1).expect("larger than nothing");
            let (scale, said) = (p.scale, p.text.said.take());
            let cards = {
                let mut p = Painter::new(none.as_mut(), scale, &mut *p.text);
                let mut ui = Ui::new(&mut p, &th, 1.0, None);
                ui.flat = true;
                self.options(&mut ui, size, shown, now).1
            };
            p.text.said = said;
            cards
        };
        let mut ui = Ui::new(p, &th, 1.0, pointer);
        ui.flat = clear;
        for (y, end) in cards {
            card(&mut ui, Rect::new(SIDE + EDGE, y, size.0 - SIDE - 2.0 * EDGE, end - y), Tone::Still);
        }
        self.tall = self.options(&mut ui, size, shown, now).0;
        if self.tall > size.1 {
            let h = (size.1 * size.1 / self.tall).max(30.0);
            let y = (size.1 - h) * self.scroll / (self.tall - size.1);
            ui.p.round_rect(size.0 - 8.0, y + 3.0, 4.0, h - 6.0, 2.0, th.faint, 1.0);
        }

        if !clear {
            ui.p.round_rect(0.0, 0.0, SIDE, size.1, 0.0, th.bg_top, 1.0);
        }
        ui.p.round_rect(SIDE - 1.0, 0.0, 1.0, size.1, 0.0, th.text, 0.08);
        (ui.of, ui.about) = (t("settings.title").into(), String::new());
        // (closer together where the window is low)
        let line = ((size.1 - 2.0 * (EDGE - 8.0)) / Section::ALL.len() as f32).clamp(28.0, 38.0);
        for (i, s) in Section::ALL.into_iter().enumerate() {
            let r = Rect::new(10.0, EDGE - 8.0 + line * i as f32, SIDE - 21.0, line - if clear { 3.0 } else { 4.0 });
            let on = s == self.section;
            if on || ui.pointer.is_some_and(|(x, y)| r.contains(x, y)) {
                match block(&th).filter(|_| on) {
                    Some(b) => ui.p.round_rect(r.x, r.y, r.w, r.h, 9.0, b.fill, 1.0),
                    None if clear => ui.p.round_rect(r.x, r.y, r.w, r.h, 8.0, th.text, if on { 0.10 } else { 0.045 }),
                    None => ui.p.round_rect(r.x, r.y, r.w, r.h, 9.0, th.control, if on { 1.0 } else { 0.5 }),
                }
            }
            let ((name, icon), cy) = (s.look(), r.y + r.h / 2.0);
            if clear {
                let (d, colour, icon) = s.badge(r.h, icon);
                ui.p.round_rect(r.x + 9.0, cy - d / 2.0, d, d, d * 0.28, colour, 1.0);
                ui.p.icon(icon, r.x + 9.0 + (d - 13.0) / 2.0, cy - 6.5, 13.0, WHITE, 1.0);
                name_in(&mut ui, t(name), r.x + 39.0, cy, 10.0, on, th.text, r.w - 44.0);
            } else {
                let (text, sign) = match block(&th).filter(|_| on) {
                    Some(b) => (b.text, b.text),
                    None => (th.text, if on { th.accents.control } else { th.dim }),
                };
                ui.p.icon(icon, r.x + 11.0, cy - 8.0, 16.0, sign, 1.0);
                name_in(&mut ui, t(name), r.x + 37.0, cy, 10.0, on, text, r.w - 42.0);
            }
            ui.click_is(r, t(name), Is::Tab(on), Act::Go(s));
        }
        (self.hits, self.fields) = (std::mem::take(&mut ui.hits), std::mem::take(&mut ui.fields));
        if let Some(r) = self.at {
            // what was used may be gone now, as "less" is at the least: then the nearest one
            let (x, y) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
            let same = |a: &Rect| (a.x < SIDE) == (r.x < SIDE);
            self.at = self.stops().into_iter().filter(same).min_by(|a, b| {
                let far = |r: &Rect| (r.x + r.w / 2.0 - x).powi(2) + (r.y + r.h / 2.0 - y).powi(2);
                far(a).total_cmp(&far(b))
            });
        }
        if let Some(r) = self.at.filter(|r| Some(*r) != self.link_at) {
            p.frame(r.x - 2.0, r.y - 2.0, r.w + 4.0, r.h + 4.0, 11.0_f32.min(r.h / 2.0 + 2.0), 2.0, th.text, 1.0);
        }
    }

    /// The options of the chosen section. Returns how high they are, and where their cards begin and end.
    fn options(&mut self, ui: &mut Ui<Act>, size: (f32, f32), shown: &Shown, now: Instant) -> (f32, Vec<(f32, f32)>) {
        let mut rows = Rows { ui, x: SIDE + EDGE, w: size.0 - SIDE - 2.0 * EDGE, y: EDGE - self.scroll, cards: Vec::new(), open: false, joined: shown.theme.style.is_clear() };
        rows.title(t(self.section.look().0));
        match self.section {
            Section::General => general(&mut rows, shown),
            Section::Appearance => appearance(&mut rows, shown, &mut self.previews),
            Section::Dock => dock(&mut rows, shown),
            Section::Widgets => widgets(&mut rows, shown),
            Section::Pages => self.pages(&mut rows, shown, now),
            Section::Search => self.search(&mut rows, shown),
            Section::Shortcuts => self.shortcuts(&mut rows, shown),
            Section::Music => {
                rows.switch("option.show_media", None, shown.settings.show_media, Act::Flip(|s| &mut s.show_media));
                rows.choice("music_look", &[
                    ("music_look.vinyl", Act::Change(|s| s.music_look = "vinyl".into())),
                    ("music_look.cover", Act::Change(|s| s.music_look = "cover".into())),
                    ("music_look.cassette", Act::Change(|s| s.music_look = "cassette".into())),
                ], match shown.settings.music_look.as_str() { "cover" => 1, "cassette" => 2, _ => 0 });
                rows.switch("option.lyrics", Some("option.lyrics_hint"), shown.settings.lyrics, Act::Flip(|s| &mut s.lyrics));
                // (one click is enough, also when there were none at all)
                let pill = shown.settings.lyrics && shown.settings.pill_lyrics;
                rows.switch("option.pill_lyrics", Some("option.pill_lyrics_hint"), pill, Act::Change(if pill { |s| s.pill_lyrics = false } else { |s| (s.lyrics, s.pill_lyrics) = (true, true) }));
                rows.switch("option.show_volume", None, shown.settings.show_volume, Act::Flip(|s| &mut s.show_volume));
                rows.switch("option.show_brightness", None, shown.settings.show_brightness, Act::Flip(|s| &mut s.show_brightness));
                if cfg!(windows) {
                    rows.switch("option.show_keys", Some("option.show_keys_hint"), shown.settings.show_keys, Act::Flip(|s| &mut s.show_keys));
                }
                rows.switch("option.show_battery", None, shown.settings.show_battery, Act::Flip(|s| &mut s.show_battery));
                let low = shown.settings.battery_low;
                let text = if low == 0 { t("never").into() } else { tf("percent", &[("n", &low.to_string())]) };
                rows.number("option.battery_low", low as f64, text, &PERCENT, |v| Act::BatteryLow(v as u8));
            }
            Section::Desktop => desktop(&mut rows, shown),
            Section::Timer => timer(&mut rows, shown),
            Section::Reminders => reminders(&mut rows, shown),
            Section::Prayer => prayer(&mut rows, shown),
            Section::Calendar => self.calendar(&mut rows, shown, now),
            Section::Ask => ask(&mut rows, shown),
            Section::Shelf => self.shelf(&mut rows, shown),
            Section::About => about(&mut rows, shown),
        }
        rows.clear();
        (rows.y + self.scroll + EDGE - if rows.joined { BELOW } else { GAP }, rows.cards)
    }

    fn pages(&mut self, rows: &mut Rows, shown: &Shown, now: Instant) {
        let s = shown.settings;
        rows.choice("pages.arrows", &[
            ("pages.arrows.sides", Act::Change(|s| s.page_arrows = "sides".into())),
            ("pages.arrows.bottom", Act::Change(|s| s.page_arrows = "bottom".into())),
            ("pages.arrows.hidden", Act::Change(|s| s.page_arrows = "hidden".into())),
        ], ["sides", "bottom", "hidden"].iter().position(|a| *a == s.page_arrows).unwrap_or(0));
        rows.switch("pages.dots", None, s.page_dots, Act::Flip(|s| &mut s.page_dots));
        rows.note(t("pages.hint"));
        let order = match &self.dragged {
            Some(d) => d.order.clone(),
            None => arrange(&shown.pages, &s.page_order, &[]),
        };
        let on = arrange(&shown.pages, &s.page_order, &s.hidden_pages);
        self.list_top = rows.y;
        if rows.joined {
            rows.cards.push((rows.y, rows.y + PAGE_ROW * order.len() as f32));
        }
        let held = self.dragged.as_ref().zip(self.pointer).map(|(d, (_, y))| (d.page, y - d.grip));
        let (top, step, joined) = (self.list_top, self.page_step(), rows.joined);
        // the one being moved comes last, above the others
        let at = |i: usize| top + step * i as f32;
        let places = order.iter().enumerate().map(|(i, p)| (*p, at(i)));
        let (moving, still): (Vec<_>, Vec<_>) = places.partition(|(p, _)| held.is_some_and(|(h, _)| h == *p));
        let last = at(order.len().saturating_sub(1));
        for (p, y) in still.into_iter().chain(moving) {
            let y = match held {
                Some((h, y)) if h == p => y.clamp(self.list_top, last),
                _ => y,
            };
            let shows = on.contains(&p);
            let r = Rect::new(rows.x, y, rows.w, PAGE_ROW);
            let th = *rows.ui.theme;
            let lifted = held.is_some_and(|(h, _)| h == p);
            if lifted && th.style.is_clear() {
                // (the rows it is over must not be seen through it)
                rows.ui.p.round_rect(r.x, r.y, r.w, r.h, ROUND, th.bg_top, 0.9);
            }
            if lifted || !joined {
                card(rows.ui, r, if lifted { Tone::Chosen } else { Tone::Still });
            } else if y > self.list_top + 1.0 {
                rows.line(y);
            }
            let cy = y + PAGE_ROW / 2.0;
            for i in 0..6 {
                let (dx, dy) = ((i % 2) as f32 * 5.0, (i / 2) as f32 * 5.0);
                rows.ui.p.circle(r.x + 15.0 + dx, cy - 5.0 + dy, 1.4, th.dim, 1.0);
            }
            rows.ui.label(p.title(), r.x + 34.0, cy, 10.0, !joined, if shows { th.text } else { th.dim }, Some(r.w - 100.0), Align::Left);
            rows.ui.click(r, &tf("pages.move", &[("name", p.title())]), Act::Grab(p));
            let only = shows && on.len() == 1;
            rows.ui.switch(r.x + r.w - PAD, cy, shows, p.title(), (!only).then_some(Act::HidePage(p, shows)));
        }
        rows.y = at(order.len()) + if joined { BELOW } else { GAP };
        rows.switch("pages.last", Some("pages.last_hint"), s.open_last_page, Act::Flip(|s| &mut s.open_last_page));
        rows.choice("home_layout", &[
            ("home.daily", Act::Change(|s| s.home_layout = "daily".into())),
            ("home.work", Act::Change(|s| s.home_layout = "work".into())),
        ], (s.home_layout == "work") as usize);
        rows.heading(t("page.addon"));
        let here = !s.add_on.is_empty();
        let buttons: Vec<(&str, Ask)> = [(t("addon.paste"), Ask::PasteAddOn)].into_iter().chain(here.then(|| (t("calendar.remove"), Ask::RemoveAddOn))).collect();
        let widths: Vec<f32> = buttons.iter().map(|(l, _)| rows.ui.p.text_width(l, 9.5, true) + 28.0).collect();
        let hint = if here { crate::addon::place(&s.add_on) } else { t("addon.none") };
        let (mut x, cy) = rows.row(t("addon.link"), Some(hint), None, widths.iter().sum::<f32>() + 8.0 * (widths.len() - 1) as f32);
        for ((label, ask), w) in buttons.into_iter().zip(widths).rev() {
            rows.ui.button(Rect::new(x - w, cy - 14.0, w, 28.0), label, Act::Ask(ask));
            x -= w + 8.0;
        }
        if here {
            if !std::mem::replace(&mut self.named, true) {
                self.swapped = false;
                self.link.set_text(&s.add_on_name, rows.ui.p.text);
                self.spare.set_text(&s.add_on_repo, rows.ui.p.text);
            }
            let w = (rows.w * 0.45).min(280.0);
            // (empty: the name it has itself)
            for (i, (title, hint, empty)) in [("addon.name", None, crate::addon::called()), ("addon.repo", Some("addon.repo_hint"), "owner/name")].into_iter().enumerate() {
                let (right, cy) = rows.row(t(title), hint.map(t), None, w);
                let r = Rect::new(right - w, cy - 15.0, w, 30.0);
                let (field, at) = if (i == 0) != self.swapped { (&mut self.link, &mut self.link_at) } else { (&mut self.spare, &mut self.spare_at) };
                field.placeholder = empty.into();
                rows.ui.of(t(title), |ui| field.draw(ui, r, now));
                *at = Some(r);
            }
            let (tabs, forms) = &shown.add_on;
            if !tabs.is_empty() {
                let names: Vec<(&str, Act)> = tabs.iter().map(|(at, name)| (name.as_str(), Act::AddOnTasks(at.clone()))).collect();
                rows.choice_of("addon.tasks", &names, tabs.iter().position(|t| t.0 == s.add_on_tasks).unwrap_or(usize::MAX));
            }
            let on = match s.add_on_task_shown.as_str() {
                "always" => 0,
                "never" => 2,
                _ => 1,
            };
            rows.choice("addon.shown", &[
                ("addon.shown.always", Act::Change(|s| s.add_on_task_shown = "always".into())),
                ("addon.shown.every", Act::Change(|s| s.add_on_task_shown = "every".into())),
                ("never", Act::Change(|s| s.add_on_task_shown = "never".into())),
            ], on);
            if on == 1 {
                let every = duration(s.add_on_task_every * 60.0);
                rows.number("addon.shown_every", s.add_on_task_every, every, &PINGS, |v| Act::Set(|s| &mut s.add_on_task_every, v));
            }
            // (one after the other, as each page is another matter)
            if !forms.is_empty() {
                rows.heading(t("addon.auto"));
                for (at, name) in forms {
                    let (right, cy) = rows.row(name, None, None, 40.0);
                    rows.ui.switch(right, cy, s.add_on_saves.contains(at), name, Some(Act::AddOnSaves(at.clone())));
                }
                rows.note(t("addon.auto_hint"));
            }
        } else {
            (self.named, self.spare_at) = (false, None);
        }
        rows.note(t("addon.privacy"));
    }

    fn shortcuts(&mut self, rows: &mut Rows, shown: &Shown) {
        if cfg!(windows) {
            rows.switch("option.win_a", Some("option.win_a_hint"), shown.settings.control_win_a, Act::Flip(|s| &mut s.control_win_a));
        }
        rows.note(t("shortcut.hint"));
        for name in hotkeys::names() {
            self.shortcut(rows, shown, name);
        }
    }

    fn shelf(&mut self, rows: &mut Rows, shown: &Shown) {
        let s = shown.settings;
        rows.switch("option.clipboard_history", Some("clip.off_hint"), s.clipboard_history, Act::Flip(|s| &mut s.clipboard_history));
        if s.clipboard_history {
            if cfg!(windows) {
                rows.switch("option.win_v", Some("option.win_v_hint"), s.clipboard_win_v, Act::Flip(|s| &mut s.clipboard_win_v));
            }
            self.shortcut(rows, shown, "clipboard");
            rows.note(t("clip.kept_hint"));
        }
        currency(rows, shown);
    }

    fn search(&mut self, rows: &mut Rows, shown: &Shown) {
        let s = shown.settings;
        rows.switch("search", Some("search.on_hint"), s.search, Act::Flip(|s| &mut s.search));
        if !s.search {
            return;
        }
        rows.heading(t("search.opens"));
        self.shortcut(rows, shown, "search");
        rows.note(t("search.keys_hint"));
        if cfg!(windows) {
            rows.switch("search.win", Some("search.win_hint"), s.search_win, Act::Flip(|s| &mut s.search_win));
            rows.switch("search.win_s", Some("search.win_s_hint"), s.search_win_s, Act::Flip(|s| &mut s.search_win_s));
        }
        rows.heading(t("search.finds"));
        rows.switch("search.files", Some("search.files_hint"), s.search_files, Act::Flip(|s| &mut s.search_files));
        if s.search_files && cfg!(windows) {
            rows.switch("search.contents", Some("search.contents_hint"), s.search_contents, Act::Flip(|s| &mut s.search_contents));
        }
        rows.switch("search.outside", Some("search.outside_hint"), s.search_outside, Act::Flip(|s| &mut s.search_outside));
        rows.switch("search.learns", Some("search.learns_hint"), s.search_learns, Act::Flip(|s| &mut s.search_learns));
        let label = t("search.clear");
        let w = rows.ui.p.text_width(label, 9.5, true) + 28.0;
        let (right, cy) = rows.row(t("search.often"), None, None, w);
        rows.ui.button(Rect::new(right - w, cy - 14.0, w, 28.0), label, Act::Ask(Ask::ForgetSearches));
        rows.heading(t("search.words"));
        rows.note(t("search.words_hint"));
        for (word, to) in &s.search_words {
            let (right, cy) = rows.row(word, Some(&crate::search::short::told(to)), None, 24.0);
            rows.ui.icon_button(Icon::Close, right - 13.0, cy, 24.0, None, t("search.unlearn"), Some(Act::RemoveWord(word.clone())));
        }
    }

    fn shortcut(&mut self, rows: &mut Rows, shown: &Shown, name: &'static str) {
        {
            let title = if name == "capture" { t("capture") } else { t(&format!("shortcut.{name}")) };
            // (as the key is called there)
            let keys = hotkeys::keys(&shown.settings.shortcuts, name);
            let keys = if cfg!(windows) { &keys.replace("Super+", "Win+") } else { keys };
            let fault = self.key_fault.iter().chain(shown.key_faults).find(|(n, _)| *n == name).map(|(_, why)| why.as_str());
            let waits = self.recording == Some(name);
            let label = match keys {
                _ if waits => t("shortcut.press"),
                "" => t("shortcut.none"),
                k => k,
            };
            let w = (rows.ui.p.text_width(label, 9.5, true) + 28.0).max(120.0);
            let bad = rows.ui.theme.accents.calendar;
            let (right, cy) = rows.row(title, fault, Some(bad), w + 34.0);
            let r = Rect::new(right - w - 34.0, cy - 15.0, w, 30.0);
            rows.ui.button(r, label, Act::Record(name));
            if waits {
                let c = rows.ui.theme.accents.control;
                rows.ui.p.round_rect(r.x + 8.0, r.y + r.h - 3.0, r.w - 16.0, 2.0, 1.0, c, 1.0);
            }
            let off = (!keys.is_empty()).then_some(Act::NoKeys(name));
            rows.ui.icon_button(Icon::Close, right - 13.0, cy, 24.0, None, t("shortcut.off"), off);
        }
    }

    fn calendar(&mut self, rows: &mut Rows, shown: &Shown, now: Instant) {
        let s = shown.settings;
        rows.switch("option.show_meetings", None, s.show_meetings, Act::Flip(|s| &mut s.show_meetings));
        for (i, url) in s.calendars.iter().enumerate() {
            // only where it is: the whole link is as good as a password
            let host = crate::calendar::file_name(url)
                .unwrap_or_else(|| url.split_once("://").map_or(url.as_str(), |(_, rest)| rest).split(['/', '?']).next().unwrap_or(""));
            let label = t("calendar.remove");
            let w = rows.ui.p.text_width(label, 9.5, true) + 28.0;
            let (right, cy) = rows.row(&format!("{}. {host}", i + 1), None, None, w);
            rows.ui.button(Rect::new(right - w, cy - 14.0, w, 28.0), label, Act::RemoveCalendar(i));
        }
        let add = t("calendar.add");
        let w = rows.ui.p.text_width(add, 9.5, true) + 28.0;
        rows.clear();
        if std::mem::take(&mut self.named) {
            self.link.set_text("", rows.ui.p.text);
            self.spare_at = None;
        }
        self.link.placeholder = t("calendar.link").into();
        let field = Rect::new(rows.x, rows.y + 4.0, rows.w - w - 8.0, 34.0);
        self.link.draw(rows.ui, field, now);
        self.link_at = Some(field);
        let accent = rows.ui.theme.accents.control;
        rows.ui.pill_button(rows.x + rows.w - w, rows.y + 4.0, 34.0, None, add, accent, Act::AddLink);
        rows.y += 34.0 + 12.0;
        rows.note(t("calendar.link_hint"));
        let label = t("calendar.choose");
        let w = rows.ui.p.text_width(label, 9.5, true) + 28.0;
        let (right, cy) = rows.row(t("calendar.import"), Some(t("calendar.import_hint")), None, w);
        rows.ui.button(Rect::new(right - w, cy - 14.0, w, 28.0), label, Act::Ask(Ask::ImportCalendar));
        rows.note(&shown.calendars);
        if !s.calendars.is_empty() {
            let label = t("calendar.refresh");
            let w = rows.ui.p.text_width(label, 9.5, true) + 28.0;
            rows.ui.button(Rect::new(rows.x, rows.y, w, 32.0), label, Act::Ask(Ask::ReadCalendars));
            rows.y += 32.0 + GAP;
        }
    }
}

fn reorder(shown: &Shown, pages: &[PageId]) -> Option<Ask> {
    // (pages of a newer version keep their place at the end)
    let mut order: Vec<String> = pages.iter().map(|p| p.key().to_string()).collect();
    let others: Vec<String> = shown.settings.page_order.iter().filter(|k| !order.contains(k)).cloned().collect();
    order.extend(others);
    save(shown, |s| s.page_order = order)
}

fn save(shown: &Shown, f: impl FnOnce(&mut Settings)) -> Option<Ask> {
    let mut s = shown.settings.clone();
    f(&mut s);
    (s != *shown.settings).then(|| Ask::Save(Box::new(s)))
}

/// How a row looks: as it is, under the pointer, or as the one that was chosen.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Tone {
    Still,
    Over,
    Chosen,
}

/// What a row is filled with, and how strongly.
fn fill(th: &Theme, how: Tone) -> (Rgb, f32) {
    match how {
        // (on a calm ground: see `grounds`)
        Tone::Still if th.style.is_clear() => (WHITE, if th.text.1 > 0.5 { 0.06 } else { 0.80 }),
        _ if th.style.is_clear() => (th.text, crate::ui::widgets::ink(th, how == Tone::Chosen)),
        Tone::Still => (th.control, 0.55),
        Tone::Over => (th.control_hover, 0.55),
        Tone::Chosen => (th.control_hover, 1.0),
    }
}

/// The theme here: on glass one blue tells what is on, as nothing else has a colour.
fn look(th: &Theme) -> Theme {
    let mut own = *th;
    if th.style.is_clear() {
        // (the light gradient theme is a mid grey: a strong blue is hardly seen on it)
        (own.accents.control, own.on_accent) = match (th.style, th.text.1 > 0.5) {
            (Style::Gradient, _) => (theme::rgb(0x7AB6FF), theme::rgb(0x0B0C0F)),
            (_, true) => (theme::rgb(0x2B74E6), WHITE),
            _ => (theme::rgb(0x1466DC), WHITE),
        };
    }
    own
}

/// On glass: what lies over it, and how much of that, below the options and at the left.
fn grounds(th: &Theme) -> ((Rgb, f32), (Rgb, f32)) {
    match (th.style, th.is_dark()) {
        (Style::Glass, false) => ((theme::rgb(0xF3F4F7), 0.90), (theme::rgb(0xE6E9EF), 0.66)),
        (Style::Glass, true) => ((theme::rgb(0x16181D), 0.86), (theme::rgb(0x0C0D11), 0.45)),
        _ => ((th.bg_bottom, 0.80), (th.bg_top, 0.40)),
    }
}

/// The surface below options that belong together, or of one that is chosen.
fn card(ui: &mut Ui<Act>, r: Rect, how: Tone) {
    let (rgb, a) = fill(ui.theme, how);
    ui.p.round_rect(r.x, r.y, r.w, r.h, ROUND, rgb, a);
}

/// What is chosen stands on this, in the colour theme.
fn block(th: &Theme) -> Option<Block> {
    th.blocks.map(|b| b.control)
}

const STYLES: [(&str, Style, Act); 4] = [
    ("style.glass", Style::Glass, Act::Change(|s| s.style = "glass".into())),
    ("style.gradient", Style::Gradient, Act::Change(|s| s.style = "gradient".into())),
    ("style.matte", Style::Matte, Act::Change(|s| s.style = "matte".into())),
    ("style.colour", Style::Colour, Act::Change(|s| s.style = "colour".into())),
];
/// Between two of the pictures, and below each for its name.
const APART: f32 = 14.0;
const NAME: f32 = 30.0;

/// Size in pixels, dark, and what is written there.
type PreviewKey = ((u32, u32), bool, String);

/// The four themes, each as a small picture of itself.
fn themes(rows: &mut Rows, shown: &Shown, kept: &mut Option<(PreviewKey, [Pixmap; 4])>) {
    let th = *rows.ui.theme;
    rows.heading(t("style"));
    rows.ui.of = t("style").into();
    let (w, s) = ((rows.w - 3.0 * APART) / 4.0, rows.ui.p.scale);
    let h = (w * 0.64).round();
    let (high, top) = (h + NAME, rows.y + 2.0);
    let key = (((w * s).round() as u32, (h * s).round() as u32), th.night, t("home.battery").to_string());
    if kept.as_ref().is_none_or(|k| k.0 != key) {
        // (what is written there is part of a picture: nobody is to be told of it)
        let said = rows.ui.p.text.said.take();
        *kept = Some((key, STYLES.map(|(_, style, _)| preview(rows.ui.p.text, &Theme::of(style, th.night), (w, h), s))));
        rows.ui.p.text.said = said;
    }
    let now = Style::of(&shown.settings.style);
    for (i, (name, style, act)) in STYLES.into_iter().enumerate() {
        // (on whole pixels, or it would be blurred)
        let whole = |v: f32| (v * s).round() / s;
        let r = Rect::new(whole(rows.x + (w + APART) * i as f32), whole(top), w, h);
        let (all, on) = (Rect { h: high, ..r }, style == now);
        if let Some((_, k)) = kept.as_ref() {
            rows.ui.p.picture(&k[i], r.x, r.y, k[i].width() as f32 / s, k[i].height() as f32 / s, 14.0, 1.0);
        }
        if on {
            rows.ui.p.frame(r.x - 3.0, r.y - 3.0, r.w + 6.0, r.h + 6.0, 17.0, 2.0, th.accents.control, 1.0);
        } else {
            let a = if rows.ui.hovered(all) { 0.34 } else { 0.10 };
            rows.ui.p.frame(r.x + 0.5, r.y + 0.5, r.w - 1.0, r.h - 1.0, 13.5, 1.0, th.text, a);
        }
        let (label, cy) = (t(name), r.y + r.h + 19.0);
        let size = rows.ui.fitting(label, 9.5, true, w - 26.0);
        let wide = rows.ui.p.text_width(label, size, on);
        let x = r.x + (w - wide - if on { 20.0 } else { 0.0 }) / 2.0;
        if on {
            rows.ui.p.circle(x + 7.0, cy, 7.0, th.accents.control, 1.0);
            rows.ui.p.icon(Icon::Check, x + 2.5, cy - 4.5, 9.0, th.on_accent, 1.0);
        }
        rows.ui.label(label, x + if on { 20.0 } else { 0.0 }, cy, size, on, if on || rows.ui.hovered(all) { th.text } else { th.dim }, Some(w - 20.0), Align::Left);
        rows.ui.click_is(all, label, Is::Choice(on), act);
    }
    rows.y = top + high + 8.0;
    rows.note(t("style.hint"));
    rows.y += 4.0;
}

/// A wallpaper of our own: hills in the haze, in the evening or by day.
pub fn paper(text: &mut TextEngine, w: u32, h: u32, dark: bool) -> Pixmap {
    let mut pm = Pixmap::new(w.max(1), h.max(1)).expect("larger than nothing");
    let c = |hex| theme::rgb(hex);
    let (sky, sun, hills) = if dark {
        ([c(0x3E4F6E), c(0xC98F86)], c(0xF6D2B0), [c(0x7C6E8C), c(0x4A5878), c(0x25364F)])
    } else {
        ([c(0x9CC3E0), c(0xF7DCCB)], c(0xFFF6E4), [c(0xB9B4CC), c(0x86A5B4), c(0x4F8079)])
    };
    let mut p = Painter::new(pm.as_mut(), 1.0, text);
    let (w, h) = (w as f32, h as f32);
    p.gradient_rect(0.0, 0.0, w, h, 0.0, sky[0], sky[1], 1.0);
    p.circle(w * 0.74, h * 0.34, h * 0.13, sun, 1.0);
    for (i, rgb) in hills.into_iter().enumerate() {
        let (base, rise, turns, from) = [(0.62, 0.15, 1.3, 0.5), (0.74, 0.11, 1.0, 2.9), (0.90, 0.09, 0.8, 5.0)][i];
        let mut line: Vec<(f32, f32)> = (0..=48).map(|n| {
            let u = n as f32 / 48.0;
            let a = from + u * turns * std::f32::consts::TAU;
            (w * u, h * (base - rise * (a.sin() * 0.7 + (a * 1.9).sin() * 0.3)))
        }).collect();
        line.extend([(w, h), (0.0, h)]);
        p.polygon(&line, rgb, 1.0);
    }
    pm
}

/// A theme as it is on a widget, `w` by `h` points at this scale, on a wallpaper.
fn preview(text: &mut TextEngine, th: &Theme, (w, h): (f32, f32), scale: f32) -> Pixmap {
    let px = |v: f32| (v * scale).round();
    // (by day also in the dark look: glass has something to show there)
    let mut all = paper(text, px(w) as u32, px(h) as u32, false);
    if th.style == Style::Gradient {
        // (more colours: they are what this one is about)
        let (w, h) = (all.width() as f32, all.height() as f32);
        let mut p = Painter::new(all.as_mut(), 1.0, text);
        p.gradient_rect(0.0, 0.0, w, h, 0.0, theme::rgb(0x4B4AA0), theme::rgb(0xE07FA6), 1.0);
        p.polygon(&[(w * 0.18, h), (w * 0.46, 0.0), (w * 0.66, 0.0), (w * 0.72, h)], theme::rgb(0xF08A3C), 1.0);
    }
    let Some(mut pm) = Pixmap::new(all.width(), all.height()) else { return all };
    // on whole pixels
    let edge = px(h * 0.15) / scale;
    let r = Rect::new(edge, edge, w - 2.0 * edge, h - 2.0 * edge);
    let part = crate::capture::Area { x: px(r.x) as i32, y: px(r.y) as i32, w: px(r.w) as i32, h: px(r.h) as i32 };
    let behind = crate::capture::select::frosted(&all, part, th).filter(|_| th.style.is_clear());
    let mut p = Painter::new(pm.as_mut(), scale, text);
    let round = r.h * 0.22;
    theme::plate(&mut p, th, (r.x, r.y, r.w, r.h), round, behind.as_ref().map(|b| (b, (part.x, part.y))));
    let mut ui = Ui::<Act>::new(&mut p, th, 1.0, None);
    let (pad, left) = (r.h * 0.17, r.w * 0.5);
    let (mut c, mut dim) = (th.text, th.dim);
    if let Some(b) = th.blocks {
        // the block has the plate's own corners
        ui.p.round_rect(r.x, r.y, left, r.h, round, b.tasks.fill, 1.0);
        (c, dim) = (b.tasks.text, b.tasks.dim);
    }
    let name = t("home.battery");
    let small = ui.fitting(name, r.h * 0.095, false, left - pad * 1.5);
    ui.label(name, r.x + pad, r.y + pad + r.h * 0.05, small, false, dim, None, Align::Left);
    crate::standby::thin(ui.p, "82", r.x + pad - 1.0, r.y + r.h - pad - r.h * 0.15, r.h * 0.35, c, 1.0, left, Align::Left);
    // at the right what is typical: a ring, ticks, or a list beside its block
    let (from, to, mid) = (r.x + left + pad * 0.6, r.x + r.w - pad, r.y + r.h / 2.0);
    match th.style {
        Style::Glass | Style::Gradient => {
            let (cx, radius) = (to - r.h * 0.26, r.h * 0.26);
            ui.p.arc(cx, mid, radius, 0.0, 360.0, 2.6, th.text, 0.16);
            ui.p.arc(cx, mid, radius, 0.0, 360.0 * 0.82, 2.6, th.text, 1.0);
        }
        Style::Matte => {
            const N: usize = 14;
            let (step, high) = ((to - from) / N as f32, r.h * 0.2);
            for i in 0..N {
                let (rgb, a) = if i < 11 { (th.good, 1.0) } else { (th.faint, 0.8) };
                ui.p.round_rect(from + step * i as f32 + step * 0.25, r.y + r.h - pad - high, step * 0.5, high, step * 0.2, rgb, a);
            }
        }
        Style::Colour => {
            let list = [th.accents.calendar, th.accents.control, th.accents.focus];
            for (i, rgb) in list.into_iter().enumerate() {
                let (cy, high) = (mid + r.h * 0.24 * (i as f32 - 1.0), r.h * 0.14);
                ui.p.round_rect(from, cy - high / 2.0, 2.0, high, 1.0, rgb, 1.0);
                ui.p.round_rect(from + 6.0, cy - 1.5, (to - from - 6.0) * [0.9, 0.62, 0.78][i], 3.0, 1.5, th.text, 0.32);
            }
        }
    }
    all.draw_pixmap(0, 0, pm.as_ref(), &tiny_skia::PixmapPaint::default(), tiny_skia::Transform::identity(), None);
    all
}

/// Options one below the other.
struct Rows<'r, 'a, 'b> {
    ui: &'r mut Ui<'a, 'b, Act>,
    x: f32,
    w: f32,
    y: f32,
    /// Where the cards begin and end, one for options that follow each other; and whether the last can go on.
    cards: Vec<(f32, f32)>,
    open: bool,
    /// Whether they lie on one card at all: on glass.
    joined: bool,
}

impl Rows<'_, '_, '_> {
    /// Room for an option `h` high, on glass on the card of the one before it. Returns where that is.
    fn place(&mut self, h: f32) -> f32 {
        let y = self.y;
        if !self.joined {
            card(self.ui, Rect::new(self.x, y, self.w, h), Tone::Still);
            self.y += h + GAP;
            return y;
        }
        if std::mem::replace(&mut self.open, true) {
            self.line(y);
            self.cards.last_mut().expect("it is open").1 = y + h;
        } else {
            self.cards.push((y, y + h));
        }
        self.y += h;
        y
    }

    /// Between two options.
    fn line(&mut self, y: f32) {
        let c = self.ui.theme.text;
        self.ui.p.round_rect(self.x + PAD, y - 0.5, self.w - PAD, 1.0, 0.0, c, 0.075);
    }

    /// What comes now does not belong to the last option.
    fn clear(&mut self) {
        if std::mem::take(&mut self.open) {
            self.y += BELOW;
        }
        self.ui.of.clear();
        self.ui.about.clear();
    }

    fn title(&mut self, text: &str) {
        self.clear();
        let c = self.ui.theme.text;
        // (large and thin, as the numbers of the themes are; on glass as the names of windows there)
        let (size, bold, x) = if self.joined { (17.0, true, self.x + 2.0) } else { (20.0, false, self.x) };
        let size = self.ui.fitting(text, size, bold, self.w * 0.9);
        self.ui.label(text, x, self.y + 12.0, size, bold, c, Some(self.w), Align::Left);
        self.y += 44.0;
    }

    fn heading(&mut self, text: &str) {
        self.clear();
        let c = self.ui.theme.dim;
        self.ui.label(text, self.x + 2.0, self.y + 18.0, 9.5, true, c, Some(self.w), Align::Left);
        self.y += 32.0;
    }

    /// Some lines of plain text.
    fn note(&mut self, text: &str) {
        if std::mem::take(&mut self.open) {
            self.y += 9.0; // (it is about the options above it)
        }
        self.clear();
        let c = self.ui.theme.dim;
        self.y += self.ui.p.text_block(text, self.x + 2.0, self.y, self.w - 4.0, 6, 9.0, false, c, 1.0) + 10.0;
    }

    /// The box of an option with its name; a control `control` wide goes at the right.
    /// Returns its right end and its middle.
    fn row(&mut self, title: &str, hint: Option<&str>, hint_rgb: Option<Rgb>, control: f32) -> (f32, f32) {
        let th = *self.ui.theme;
        (self.ui.of, self.ui.about) = (title.into(), hint.unwrap_or_default().into());
        let (x, w) = (self.x + PAD, self.w - 2.0 * PAD - control - 12.0);
        let bold = !self.joined;
        let p = &mut self.ui.p;
        let high = p.text_block(title, x, 0.0, w, 3, 10.0, bold, th.text, 0.0);
        let more = hint.map_or(0.0, |h| p.text_block(h, x, 0.0, w, 4, 9.0, false, th.dim, 0.0) + 2.0);
        let h = if self.joined { (high + more + 20.0).max(46.0) } else { (high + more + 18.0).max(44.0) };
        let top = self.place(h);
        let y = top + (h - high - more) / 2.0;
        let p = &mut self.ui.p;
        p.text_block(title, x, y, w, 3, 10.0, bold, th.text, 1.0);
        if let Some(s) = hint {
            p.text_block(s, x, y + high + 2.0, w, 4, 9.0, false, hint_rgb.unwrap_or(th.dim), 1.0);
        }
        (self.x + self.w - PAD, top + h / 2.0)
    }

    fn switch(&mut self, title: &str, hint: Option<&str>, on: bool, act: Act) {
        let (right, cy) = self.row(t(title), hint.map(t), None, 40.0);
        self.ui.switch(right, cy, on, t(title), Some(act));
    }

    /// Several choices; below the name when there is no room beside it.
    fn choice(&mut self, title: &str, options: &[(&str, Act)], chosen: usize) {
        let named: Vec<(&str, Act)> = options.iter().map(|(l, a)| (t(l), a.clone())).collect();
        self.choice_of(title, &named, chosen);
    }

    /// ... with names that are the same in every language.
    fn choice_of(&mut self, title: &str, options: &[(&str, Act)], chosen: usize) {
        let labels: Vec<&str> = options.iter().map(|(l, _)| *l).collect();
        let widest = labels.iter().map(|l| self.ui.p.text_width(l, 9.0, true)).fold(40.0, f32::max);
        let w = (widest + 26.0) * labels.len() as f32;
        let name = self.ui.p.text_width(t(title), 10.0, true);
        let r = if w + name + 2.0 * PAD + 16.0 <= self.w {
            let (right, cy) = self.row(t(title), None, None, w);
            Rect::new(right - w, cy - 15.0, w, 30.0)
        } else {
            let th = *self.ui.theme;
            (self.ui.of, self.ui.about) = (t(title).into(), String::new());
            let (x, y) = (self.x, self.place(if self.joined { 82.0 } else { 78.0 }));
            self.ui.label(t(title), x + PAD, y + 20.0, 10.0, !self.joined, th.text, Some(self.w - 2.0 * PAD), Align::Left);
            Rect::new(x + PAD, y + 38.0, w.min(self.w - 2.0 * PAD), 30.0)
        };
        self.ui.segmented(r, &labels, chosen, |i| options[i].1.clone());
    }

    /// A number with a button for less and one for more.
    fn number(&mut self, title: &str, value: f64, text: String, steps: &[f64], act: impl Fn(f64) -> Act) {
        const VALUE: f32 = 104.0;
        let (right, cy) = self.row(t(title), None, None, VALUE + 56.0);
        let less = steps.iter().rev().find(|s| **s < value - 0.01).map(|s| act(*s));
        let more = steps.iter().find(|s| **s > value + 0.01).map(|s| act(*s));
        self.ui.of = format!("{}, {text}", t(title));
        self.ui.icon_button(Icon::ChevronLeft, right - VALUE - 43.0, cy, 26.0, None, t("less"), less);
        self.ui.icon_button(Icon::ChevronRight, right - 13.0, cy, 26.0, None, t("more"), more);
        let c = self.ui.theme.text;
        self.ui.label(&text, right - 28.0 - VALUE / 2.0, cy, 9.5, false, c, Some(VALUE), Align::Center);
    }

    fn minutes(&mut self, title: &str, s: &Settings, get: Number) {
        let v = *get(&mut s.clone());
        self.number(title, v, minutes(v), &MINUTES, |v| Act::Set(get, v));
    }

    fn time(&mut self, title: &str, s: &Settings, get: Number, steps: &[f64]) {
        let v = *get(&mut s.clone());
        self.number(title, v, duration(v), steps, |v| Act::Set(get, v));
    }
}

/// A name in a place of fixed width: a little smaller where the system's font is a wide one.
/// It is measured in bold, so that choosing it does not change its size.
#[allow(clippy::too_many_arguments)]
fn name_in(ui: &mut Ui<Act>, name: &str, x: f32, cy: f32, size: f32, bold: bool, rgb: Rgb, w: f32) {
    let fits = size * (w - 1.0) / ui.p.text_width(name, size, true).max(1.0);
    ui.label(name, x, cy, fits.clamp(8.0, size), bold, rgb, Some(w), Align::Left);
}

fn general(rows: &mut Rows, shown: &Shown) {
    let s = shown.settings;
    rows.heading(t("language"));
    rows.ui.of = t("language").into();
    let chosen = Lang::from_tag(&s.language);
    let system = format!("{} · {}", t("language.system"), i18n::system().name());
    let all = std::iter::once((None, system.as_str(), "system")).chain(Lang::ALL.map(|l| (Some(l), l.name(), l.code())));
    // (on glass all on one card, without room between them)
    let (high, inside, gap) = if rows.joined { (38.0, 5.0, 0.0) } else { (36.0, 0.0, GAP) };
    let half = (rows.w - 2.0 * inside - gap) / 2.0;
    if rows.joined {
        rows.cards.push((rows.y, rows.y + high * 5.0 + 2.0 * inside));
    }
    for (i, (lang, name, code)) in all.enumerate() {
        // the system's has the first line to itself
        let (column, line, w) = if i == 0 { (0, 0, 2.0 * half + gap) } else { ((i - 1) % 2, i.div_ceil(2), half) };
        let r = Rect::new(rows.x + inside + (half + gap) * column as f32, rows.y + inside + (high + gap) * line as f32, w, high);
        let (th, cy) = (*rows.ui.theme, r.y + r.h / 2.0);
        let on = lang == chosen;
        let over = rows.ui.pointer.is_some_and(|(x, y)| r.contains(x, y));
        if on || over || !rows.joined {
            card(rows.ui, r, if on { Tone::Chosen } else if over { Tone::Over } else { Tone::Still });
        }
        let (text, sign) = match block(&th).filter(|_| on) {
            Some(b) => {
                rows.ui.p.round_rect(r.x, r.y, r.w, r.h, ROUND, b.fill, 1.0);
                (b.text, b.text)
            }
            None => (th.text, th.accents.control),
        };
        match lang {
            Some(l) => flag(rows.ui.p, l, r.x + 12.0, cy - 8.0),
            None => rows.ui.p.icon(Icon::Translate, r.x + 16.0, cy - 8.0, 16.0, if on { text } else { th.dim }, 1.0),
        }
        name_in(rows.ui, name, r.x + 46.0, cy, 9.5, on, text, r.w - 76.0);
        if on {
            rows.ui.p.icon(Icon::Check, r.x + r.w - 26.0, cy - 7.0, 14.0, sign, 1.0);
        }
        rows.ui.click_is(r, name, Is::Choice(on), Act::Language(code));
    }
    rows.y += (high + gap) * 5.0 + 2.0 * inside + if rows.joined { BELOW } else { 8.0 };
    rows.switch("option.autostart", None, shown.autostart, Act::Ask(Ask::Autostart(!shown.autostart)));
    rows.switch("option.hide_in_fullscreen", None, s.hide_in_fullscreen, Act::Flip(|s| &mut s.hide_in_fullscreen));
    rows.switch("option.glances", Some("option.glances_hint"), s.glances, Act::Flip(|s| &mut s.glances));
}

fn appearance(rows: &mut Rows, shown: &Shown, previews: &mut Option<(PreviewKey, [Pixmap; 4])>) {
    let s = shown.settings;
    let theme = match s.theme.as_str() {
        "light" => 1,
        "system" => 2,
        _ => 0,
    };
    themes(rows, shown, previews);
    rows.choice("theme", &[
        ("theme.dark", Act::Change(|s| s.theme = "dark".into())),
        ("theme.light", Act::Change(|s| s.theme = "light".into())),
        ("theme.system", Act::Change(|s| s.theme = "system".into())),
    ], theme);
    // (only where it does something)
    if cfg!(windows) && Style::of(&s.style).is_clear() {
        rows.switch("option.glass_in_saver", Some("option.glass_in_saver_hint"), s.glass_in_saver, Act::Flip(|s| &mut s.glass_in_saver));
    }
    rows.choice("open_on", &[
        ("open_on.hover", Act::Change(|s| s.open_on = "hover".into())),
        ("open_on.click", Act::Change(|s| s.open_on = "click".into())),
    ], (s.open_on == "click") as usize);
    rows.switch("pin", None, shown.pinned, Act::Ask(Ask::TogglePin));
    let gap = s.top_gap as f64;
    rows.number("notch_size", s.notch_size, tf("percent", &[("n", &s.notch_size.round().to_string())]), &NOTCH_SIZES, |v| Act::Set(|s| &mut s.notch_size, v));
    rows.number("top_gap", gap, tn("points", gap.round().max(0.0) as u64), &GAPS, |v| Act::TopGap(v as f32));
    rows.heading(t("idle"));
    let clock = if s.shows_clock() { Act::Change(|s| s.idle_style = "hidden".into()) } else { Act::Change(|s| s.idle_style = "clock".into()) };
    rows.switch("option.clock", Some("option.clock_hint"), s.shows_clock(), clock);
    rows.time("idle.eyes_after", s, |s| &mut s.idle.eyes_after, &LONG);
    rows.time("idle.slim_after", s, |s| &mut s.idle.slim_after, &LONG);
    rows.time("idle.peek_every", s, |s| &mut s.idle.peek_every, &LONG);
    rows.time("idle.peek_for", s, |s| &mut s.idle.peek_for, &SHORT);
    rows.time("idle.glance_every", s, |s| &mut s.idle.glance_every, &LONG);
    rows.time("idle.glance_for", s, |s| &mut s.idle.glance_for, &SHORT);
}

fn dock(rows: &mut Rows, shown: &Shown) {
    let s = shown.settings;
    rows.switch("dock", Some("option.dock_hint"), s.dock, Act::Flip(|s| &mut s.dock));
    rows.number("dock.size", s.dock_size, tn("points", s.dock_size.round().max(0.0) as u64), &DOCK_SIZES, |v| Act::Set(|s| &mut s.dock_size, v));
    let one = |all: &[&str], now: &str| all.iter().position(|v| *v == now).unwrap_or(0);
    rows.choice("dock.edge", &[
        ("dock.edge.left", Act::Change(|s| s.dock_edge = "left".into())),
        ("dock.edge.bottom", Act::Change(|s| s.dock_edge = "bottom".into())),
        ("dock.edge.right", Act::Change(|s| s.dock_edge = "right".into())),
    ], if s.dock_edge == "left" { 0 } else if s.dock_edge == "right" { 2 } else { 1 });
    rows.choice("dock.hide", &[
        ("dock.hide.smart", Act::Change(|s| s.dock_hide = "smart".into())),
        ("dock.hide.auto", Act::Change(|s| s.dock_hide = "auto".into())),
        ("dock.hide.never", Act::Change(|s| s.dock_hide = "never".into())),
    ], one(&["smart", "auto", "never"], &s.dock_hide));
    rows.note(t("dock.hide_hint"));
    rows.choice("dock.screens", &[
        ("dock.screens.all", Act::Change(|s| s.dock_screens = "all".into())),
        ("dock.screens.main", Act::Change(|s| s.dock_screens = "main".into())),
        ("dock.screens.pointer", Act::Change(|s| s.dock_screens = "pointer".into())),
    ], one(&["all", "main", "pointer"], &s.dock_screens));
    rows.switch("dock.glass", Some("option.dock_glass_hint"), s.dock_glass, Act::Flip(|s| &mut s.dock_glass));
    rows.choice("dock.icons", &[
        ("dock.icons.own", Act::Change(|s| s.dock_icons = "own".into())),
        ("dock.icons.even", Act::Change(|s| s.dock_icons = "even".into())),
        ("dock.icons.folder", Act::Ask(Ask::IconFolder)),
    ], one(&["own", "even", "folder"], &s.dock_icons));
    if s.dock_icons == "folder" {
        rows.note(t("dock.icons_hint"));
    }
    rows.switch("dock.previews", Some("option.dock_previews_hint"), s.dock_previews, Act::Flip(|s| &mut s.dock_previews));
    rows.switch("dock.bin", Some("option.dock_bin_hint"), s.dock_bin, Act::Flip(|s| &mut s.dock_bin));
    if cfg!(windows) {
        rows.choice("dock.genie", &[
            ("dock.look.card", Act::Change(|s| (s.dock_genie, s.dock_look) = (true, "card".into()))),
            ("dock.look.genie", Act::Change(|s| (s.dock_genie, s.dock_look) = (true, "genie".into()))),
            ("control.off", Act::Change(|s| s.dock_genie = false)),
        ], if !s.dock_genie { 2 } else { (s.dock_look == "genie") as usize });
        rows.note(t("option.dock_genie_hint"));
        rows.switch("dock.background", Some("option.dock_background_hint"), s.dock_background, Act::Flip(|s| &mut s.dock_background));
    }
}

fn widgets(rows: &mut Rows, shown: &Shown) {
    use crate::widgets::{Ask as Do, KINDS};
    rows.switch("widgets", Some("widgets.hint"), shown.settings.widgets, Act::Flip(|s| &mut s.widgets));
    rows.switch("dock.glass", Some("option.widgets_glass_hint"), shown.settings.widgets_glass, Act::Flip(|s| &mut s.widgets_glass));
    let small = |rows: &mut Rows, title: &str, hint: Option<&str>, buttons: &[(&str, Do)]| {
        let wide: Vec<f32> = buttons.iter().map(|(l, _)| rows.ui.p.text_width(t(l), 9.5, true) + 28.0).collect();
        let all = wide.iter().sum::<f32>() + 8.0 * (wide.len() - 1) as f32;
        let (right, cy) = rows.row(title, hint, None, all);
        let mut x = right - all;
        for ((label, what), w) in buttons.iter().zip(wide) {
            rows.ui.button(Rect::new(x, cy - 14.0, w, 28.0), t(label), Act::Ask(Ask::Widget(*what)));
            x += w + 8.0;
        }
    };
    rows.heading(t("widgets.new"));
    for k in KINDS {
        small(rows, t(k.title), None, &[("calendar.add", Do::Add(k.key))]);
    }
    if shown.widgets.is_empty() {
        return;
    }
    rows.heading(t("widgets.there"));
    for w in &shown.widgets {
        let mut hint = t(w.size.label()).to_string();
        if let Some(n) = w.screen {
            hint = format!("{hint} · {}", tf("widgets.screen", &[("n", &n.to_string())]));
        }
        let remove = ("calendar.remove", Do::Remove(w.id));
        if w.gone {
            small(rows, t(w.title), Some(t("widgets.gone")), &[("widgets.bring", Do::Bring(w.id)), remove]);
        } else {
            small(rows, t(w.title), Some(&hint), &[remove]);
        }
    }
}

fn desktop(rows: &mut Rows, shown: &Shown) {
    use crate::model::Command;
    let s = shown.settings;
    rows.switch("top", Some("top.hint"), s.topbar, Act::Flip(|s| &mut s.topbar));
    rows.switch("top.load", Some("top.load_hint"), s.topbar_load, Act::Flip(|s| &mut s.topbar_load));
    rows.switch("stage", Some("stage.hint"), s.stage, Act::Flip(|s| &mut s.stage));
    let open = |rows: &mut Rows, title: &str, hint: &str, what: Command| {
        let w = rows.ui.p.text_width(t("notify.open"), 9.5, true) + 28.0;
        let (right, cy) = rows.row(t(title), Some(t(hint)), None, w);
        rows.ui.button(Rect::new(right - w, cy - 14.0, w, 28.0), t("notify.open"), Act::Ask(Ask::Open(what)));
    };
    rows.heading(t("standby"));
    open(rows, "standby", "standby.hint", Command::Standby);
    let style = crate::standby::Style::KEYS.iter().position(|k| *k == s.standby_lyrics).unwrap_or(0);
    rows.choice("standby.lyrics", &[
        ("standby.kinetic", Act::Change(|s| s.standby_lyrics = "kinetic".into())),
        ("standby.poster", Act::Change(|s| s.standby_lyrics = "poster".into())),
        ("standby.stacked", Act::Change(|s| s.standby_lyrics = "stacked".into())),
    ], style);
    rows.heading(t("teleprompter"));
    open(rows, "teleprompter", "teleprompter.about", Command::Teleprompter);
}

fn timer(rows: &mut Rows, shown: &Shown) {
    let s = shown.settings;
    rows.switch("option.timer_sound", None, s.timer_sound, Act::Flip(|s| &mut s.timer_sound));
    rows.heading(t("pomodoro"));
    rows.minutes("phase.focus", s, |s| &mut s.pomodoro_focus);
    rows.minutes("phase.break", s, |s| &mut s.pomodoro_break);
    rows.minutes("phase.long_break", s, |s| &mut s.pomodoro_long_break);
    let n = s.pomodoro_rounds;
    rows.number("pomodoro.rounds", n as f64, n.to_string(), &ROUNDS, |v| Act::Rounds(v as u32));
}

fn reminders(rows: &mut Rows, shown: &Shown) {
    let s = shown.settings;
    rows.heading(t("page.water"));
    let ml = |v: f64| tf("water.ml", &[("n", &v.to_string())]);
    rows.number("option.water_goal", s.water_goal, ml(s.water_goal), &GOALS, |v| Act::Set(|s| &mut s.water_goal, v));
    rows.number("option.water_glass", s.water_glass, ml(s.water_glass), &GLASSES, |v| Act::Set(|s| &mut s.water_glass, v));
    rows.switch("option.water_reminders", Some("option.water_reminders_hint"), s.water_reminders, Act::Flip(|s| &mut s.water_reminders));
    let every = duration(s.water_every * 60.0);
    rows.number("reminder.every", s.water_every, every, &EVERY, |v| Act::Set(|s| &mut s.water_every, v));
    rows.heading(t("settings.reminders_when"));
    let hours: Vec<f64> = (0..48).map(|i| i as f64 / 2.0).collect();
    let clock = |h: f64| crate::clock::show((h * 60.0).round().max(0.0) as u32);
    rows.number("option.active_from", s.active_from, clock(s.active_from), &hours, |v| Act::Set(|s| &mut s.active_from, v));
    rows.number("option.active_to", s.active_to, clock(s.active_to), &hours, |v| Act::Set(|s| &mut s.active_to, v));
    rows.note(t("option.active_hint"));
    rows.switch("option.reminder_sound", None, s.reminder_sound, Act::Flip(|s| &mut s.reminder_sound));
    rows.heading(t("control.notifications"));
    rows.switch("option.show_sensors", Some("option.show_sensors_hint"), s.show_sensors, Act::Flip(|s| &mut s.show_sensors));
    if cfg!(windows) {
        rows.switch("option.show_screenshots", Some("option.show_screenshots_hint"), s.show_screenshots, Act::Flip(|s| &mut s.show_screenshots));
    }
    rows.switch("option.show_notifications", None, s.show_notifications, Act::Flip(|s| &mut s.show_notifications));
    if cfg!(windows) && s.show_notifications {
        rows.switch("option.win_n", Some("option.win_v_hint"), s.notifications_win_n, Act::Flip(|s| &mut s.notifications_win_n));
    }
    rows.switch("option.notification_text", None, s.notification_text, Act::Flip(|s| &mut s.notification_text));
    rows.note(t(if cfg!(windows) { "notify.windows_hidden" } else { "notify.desktop_too" }));
}

fn prayer(rows: &mut Rows, shown: &Shown) {
    let s = shown.settings;
    rows.switch("option.prayer_reminders", None, s.prayer_reminders, Act::Flip(|s| &mut s.prayer_reminders));
    let before = if s.prayer_before > 0.0 { duration(s.prayer_before * 60.0) } else { t("prayer.not_before").into() };
    rows.number("option.prayer_before", s.prayer_before, before, &BEFORE, |v| Act::Set(|s| &mut s.prayer_before, v));
    let file = s.prayer_file();
    rows.choice("prayer.sound", &[
        ("prayer.tone", Act::Change(|s| s.prayer_sound = "tone".into())),
        ("prayer.own", Act::Ask(Ask::ChooseSound)),
        ("prayer.silent", Act::Change(|s| s.prayer_sound = "none".into())),
    ], if file.is_some() { 1 } else if s.prayer_sound == "none" { 2 } else { 0 });
    if let Some(f) = file {
        let label = if shown.sounding { t("prayer.stop") } else { t("prayer.try") };
        let w = rows.ui.p.text_width(label, 9.5, true) + 28.0;
        let name = std::path::Path::new(f).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let (right, cy) = rows.row(&name, None, None, w);
        rows.ui.button(Rect::new(right - w, cy - 14.0, w, 28.0), label, Act::Ask(Ask::TrySound));
    }
    rows.note(t("prayer.sound_hint"));
    rows.note(t("prayer.sources"));
}

fn ask(rows: &mut Rows, shown: &Shown) {
    use crate::ask::{provider, ALL};
    let p = provider(&shown.settings.ask_provider);
    let all: Vec<(&str, Act)> = ALL.iter().map(|p| (p.name(), Act::Provider(p.key()))).collect();
    rows.choice_of("ask.provider", &all, ALL.iter().position(|o| o.key() == p.key()).unwrap_or(0));
    let saved = matches!(shown.key, Some(Ok(true)));
    let hint = match &shown.key {
        None => "…",
        Some(Ok(true)) => t("ask.key_saved"),
        Some(Ok(false)) => t("ask.key_none"),
        Some(Err(e)) => e,
    };
    let buttons: Vec<(&str, Ask)> = [(t("ask.key_paste"), Ask::PasteKey)].into_iter()
        .chain(saved.then(|| (t("calendar.remove"), Ask::RemoveKey))).collect();
    let widths: Vec<f32> = buttons.iter().map(|(l, _)| rows.ui.p.text_width(l, 9.5, true) + 28.0).collect();
    let rgb = matches!(shown.key, Some(Err(_))).then_some(rows.ui.theme.accents.calendar);
    let (right, cy) = rows.row(&tf("ask.key", &[("name", p.name())]), Some(hint), rgb, widths.iter().sum::<f32>() + 8.0 * (widths.len() - 1) as f32);
    let mut x = right;
    for ((label, ask), w) in buttons.into_iter().zip(widths).rev() {
        rows.ui.button(Rect::new(x - w, cy - 14.0, w, 28.0), label, Act::Ask(ask));
        x -= w + 8.0;
    }
    let label = t("about.open");
    let w = rows.ui.p.text_width(label, 9.5, true) + 28.0;
    let (right, cy) = rows.row(t("ask.key_page"), Some(p.page().trim_start_matches("https://")), None, w);
    rows.ui.button(Rect::new(right - w, cy - 14.0, w, 28.0), label, Act::Ask(Ask::OpenUrl(p.page().into())));
    rows.note(t("ask.privacy"));

    let s = shown.settings;
    rows.heading(t("page.agents"));
    use crate::agents::Tool;
    for (tool, on, flag) in [(Tool::Claude, s.agent_claude, Act::Flip(|s| &mut s.agent_claude)), (Tool::Codex, s.agent_codex, Act::Flip(|s| &mut s.agent_codex))] {
        let hint = if tool == Tool::Codex { t("agents.codex_hint") } else { t("agents.claude_hint") };
        let (right, cy) = rows.row(tool.name(), Some(hint), None, 40.0);
        rows.ui.switch(right, cy, on, tool.name(), Some(flag));
    }
    rows.switch("option.agent_sound", None, s.agent_sound, Act::Flip(|s| &mut s.agent_sound));
    rows.note(t("agents.privacy"));
    if s.agent_always.is_empty() {
        return;
    }
    rows.heading(t("agents.always_list"));
    for (i, a) in s.agent_always.iter().enumerate() {
        let label = t("calendar.remove");
        let w = rows.ui.p.text_width(label, 9.5, true) + 28.0;
        let who = Tool::from_key(&a.agent).map_or("?", Tool::name);
        let (right, cy) = rows.row(&crate::agents::brief(&a.command), Some(&format!("{who} · {}", crate::agents::brief(&a.folder))), None, w);
        rows.ui.button(Rect::new(right - w, cy - 14.0, w, 28.0), label, Act::AskAgain(i));
    }
    rows.note(t("agents.always_note"));
}

fn currency(rows: &mut Rows, shown: &Shown) {
    use crate::finance::{Currency, CURRENCIES};
    let s = shown.settings;
    // 0: by the language
    let code = |i: usize| if i == 0 { "auto" } else { CURRENCIES[i - 1].code };
    let chosen = CURRENCIES.iter().position(|c| c.code.eq_ignore_ascii_case(&s.currency)).map_or(0, |i| i + 1);
    let text = if chosen == 0 { tf("currency.auto", &[("code", Currency::choose("auto").code)]) } else { code(chosen).into() };
    let steps: Vec<f64> = (0..=CURRENCIES.len()).map(|i| i as f64).collect();
    rows.number("currency", chosen as f64, text, &steps, |v| Act::Currency(code(v as usize)));
    rows.note(t("currency.hint"));
}

fn about(rows: &mut Rows, shown: &Shown) {
    let th = *rows.ui.theme;
    rows.ui.label("creative-island", rows.x + 2.0, rows.y + 8.0, 12.0, true, th.text, None, Align::Left);
    rows.y += 26.0;
    rows.note(t("about.text"));
    rows.note(&tf("about.version", &[("version", env!("CARGO_PKG_VERSION"))]));
    let label = t("about.open");
    let w = rows.ui.p.text_width(label, 9.5, true) + 28.0;
    for (title, hint, ask) in [
        ("about.file", shown.file.as_str(), Ask::OpenFile),
        ("about.website", WEBSITE.trim_start_matches("https://"), Ask::OpenUrl(WEBSITE.into())),
    ] {
        let (right, cy) = rows.row(t(title), Some(hint), None, w);
        rows.ui.button(Rect::new(right - w, cy - 14.0, w, 28.0), label, Act::Ask(ask));
    }
    updates(rows, shown);
    rows.heading(t("about.legal"));
    for (title, file) in LEGAL {
        let (right, cy) = rows.row(t(title), None, None, w);
        rows.ui.button(Rect::new(right - w, cy - 14.0, w, 28.0), label, Act::Ask(Ask::OpenUrl(format!("{WEBSITE}/blob/main/{file}"))));
    }
}

fn updates(rows: &mut Rows, shown: &Shown) {
    use crate::update::State;
    let named = |key, v: &str| tf(key, &[("version", v)]);
    let look = (t("update.check"), Ask::LookForUpdate);
    let (hint, buttons) = match &shown.update {
        State::Unknown => (None, vec![look]),
        State::Looking => (Some(t("update.looking").to_string()), vec![]),
        State::Newest => (Some(t("update.newest").to_string()), vec![look]),
        State::Found(r) => {
            let page = (t(if r.file.is_some() { "update.news" } else { "update.get" }), Ask::OpenUrl(r.page.clone()));
            let install = r.file.is_some().then(|| (t("update.install"), Ask::Update));
            (Some(named("update.found", &r.version)), [Some(page), install].into_iter().flatten().collect())
        }
        State::Loading(v) => (Some(named("update.loading", v)), vec![]),
        State::Failed(e) => (Some(e.clone()), vec![look]),
    };
    let rgb = matches!(shown.update, State::Failed(_)).then_some(rows.ui.theme.accents.calendar);
    let widths: Vec<f32> = buttons.iter().map(|(l, _)| rows.ui.p.text_width(l, 9.5, true) + 28.0).collect();
    let (right, cy) = rows.row(t("update"), hint.as_deref(), rgb, widths.iter().map(|w| w + 8.0).sum());
    let mut x = right;
    for ((label, ask), w) in buttons.into_iter().zip(widths).rev() {
        rows.ui.button(Rect::new(x - w, cy - 14.0, w, 28.0), label, Act::Ask(ask));
        x -= w + 8.0;
    }
    rows.switch("option.update_check", None, shown.settings.update_check, Act::Flip(|s| &mut s.update_check));
    rows.note(t("update.hint"));
}

/// A key press the way the settings file has it, such as "Ctrl+Alt+N". None: only Ctrl and
/// the like so far, or a key without a name.
fn keys_text(key: &Key, at: PhysicalKey, m: ModifiersState) -> Option<String> {
    let PhysicalKey::Code(code) = at else { return None };
    let held = [KeyCode::ControlLeft, KeyCode::ControlRight, KeyCode::AltLeft, KeyCode::AltRight, KeyCode::ShiftLeft,
                KeyCode::ShiftRight, KeyCode::SuperLeft, KeyCode::SuperRight, KeyCode::Fn, KeyCode::CapsLock, KeyCode::NumLock];
    if held.contains(&code) {
        return None;
    }
    let name = format!("{code:?}");
    let place = name.strip_prefix("Key").or(name.strip_prefix("Digit")).unwrap_or(&name).to_string();
    let last = match key {
        // the letter on the key (the shortcut looks for that)
        Key::Character(c) if c.len() == 1 && c.chars().all(|c| c.is_ascii_alphanumeric()) => c.to_uppercase(),
        _ => place,
    };
    let mut out = String::new();
    for (on, name) in [(m.control_key(), "Ctrl+"), (m.alt_key(), "Alt+"), (m.shift_key(), "Shift+"), (m.super_key(), "Super+")] {
        if on {
            out += name;
        }
    }
    Some(out + &last)
}

/// A flag, 24 by 16 points. Languages have none of their own: these are of a country where
/// each is spoken (English: the United Kingdom, Arabic: the Emirates, whose flag has no
/// writing that would be unreadable this small).
fn flag(p: &mut Painter, l: Lang, x: f32, y: f32) {
    const W: f32 = 24.0;
    const H: f32 = 16.0;
    const WHITE: Rgb = (1.0, 1.0, 1.0);
    const RED: Rgb = (0.80, 0.07, 0.15);
    const YELLOW: Rgb = (1.0, 0.80, 0.0);
    p.round_rect(x - 0.75, y - 0.75, W + 1.5, H + 1.5, 3.5, (0.5, 0.5, 0.5), 0.6);
    p.push_clip(x, y, W, H, 3.0);
    let bar = |p: &mut Painter, rx: f32, ry: f32, w: f32, h: f32, c: Rgb| p.round_rect(x + rx, y + ry, w, h, 0.0, c, 1.0);
    match l {
        Lang::En => {
            bar(p, 0.0, 0.0, W, H, (0.0, 0.14, 0.42));
            for (width, c) in [(3.6, WHITE), (1.3, RED)] {
                p.polyline(&[(x, y), (x + W, y + H)], width, c, 1.0);
                p.polyline(&[(x + W, y), (x, y + H)], width, c, 1.0);
            }
            for (width, c) in [(5.4, WHITE), (3.0, RED)] {
                bar(p, (W - width) / 2.0, 0.0, width, H, c);
                bar(p, 0.0, (H - width) / 2.0, W, width, c);
            }
        }
        Lang::Id => {
            bar(p, 0.0, 0.0, W, H / 2.0, RED);
            bar(p, 0.0, H / 2.0, W, H / 2.0, WHITE);
        }
        Lang::Ms => {
            let blue = (0.0, 0.0, 0.40);
            bar(p, 0.0, 0.0, W, H, WHITE);
            for i in 0..7 {
                bar(p, 0.0, H / 7.0 * i as f32, W, H / 14.0, RED);
            }
            bar(p, 0.0, 0.0, W / 2.0, H * 8.0 / 14.0, blue);
            p.circle(x + 4.6, y + 4.6, 3.1, YELLOW, 1.0);
            p.circle(x + 5.6, y + 4.6, 2.6, blue, 1.0);
            p.circle(x + 7.6, y + 4.6, 1.6, YELLOW, 1.0);
        }
        Lang::Ar => {
            bar(p, 0.0, 0.0, W, H / 3.0, (0.0, 0.45, 0.18));
            bar(p, 0.0, H / 3.0, W, H / 3.0, WHITE);
            bar(p, 0.0, H * 2.0 / 3.0, W, H / 3.0, (0.0, 0.0, 0.0));
            bar(p, 0.0, 0.0, W / 4.0, H, RED);
        }
        Lang::Ru => {
            bar(p, 0.0, 0.0, W, H / 3.0, WHITE);
            bar(p, 0.0, H / 3.0, W, H / 3.0, (0.0, 0.22, 0.65));
            bar(p, 0.0, H * 2.0 / 3.0, W, H / 3.0, RED);
        }
        Lang::Es => {
            bar(p, 0.0, 0.0, W, H, RED);
            bar(p, 0.0, H / 4.0, W, H / 2.0, YELLOW);
        }
        Lang::Pt => {
            bar(p, 0.0, 0.0, W, H, RED);
            bar(p, 0.0, 0.0, W * 0.4, H, (0.0, 0.4, 0.0));
            p.circle(x + W * 0.4, y + H / 2.0, 3.6, YELLOW, 1.0);
            p.circle(x + W * 0.4, y + H / 2.0, 2.3, RED, 1.0);
            p.circle(x + W * 0.4, y + H / 2.0, 1.4, WHITE, 1.0);
        }
    }
    p.pop_clip();
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use tiny_skia::Pixmap;

    use super::*;

    struct NoClip;
    impl Clip for NoClip {
        fn get(&mut self) -> Option<String> {
            None
        }
        fn set(&mut self, _: String) {}
    }

    struct T {
        w: SettingsWindow,
        s: Settings,
        e: TextEngine,
        size: (f32, f32),
    }

    fn shown(s: &Settings) -> Shown<'_> {
        let pages: Vec<_> = [("day", "Day"), ("new", "New job")].into_iter().filter(|_| !s.add_on.is_empty()).map(|(a, n)| (a.to_string(), n.to_string())).collect();
        Shown {
            add_on: (pages.clone(), pages),
            sounding: false,
            settings: s,
            theme: theme::choose(&s.style, &s.theme, None),
            pages: vec![PageId::Music, PageId::Focus, PageId::Calendar],
            autostart: false,
            pinned: false,
            widgets: [(1, None, false), (2, Some(2), false), (3, None, true)]
                .map(|(id, screen, gone)| crate::widgets::Row { id, title: "widget.clock", size: crate::widgets::Size::Medium, screen, gone }).into(),
            calendars: "2 calendars".into(),
            key_faults: &[],
            file: "/home/someone/.config/creative-island/settings.json".into(),
            key: Some(Ok(true)),
            update: Default::default(),
        }
    }

    impl T {
        fn new() -> T {
            T { w: SettingsWindow::new(), s: Settings::default(), e: TextEngine::new(), size: (780.0, 1000.0) }
        }

        fn draw(&mut self) -> Pixmap {
            let mut pm = Pixmap::new(self.size.0 as u32, self.size.1 as u32).unwrap();
            let mut p = Painter::new(pm.as_mut(), 1.0, &mut self.e);
            self.w.draw(&mut p, self.size, &shown(&self.s), Instant::now());
            pm
        }

        fn go(&mut self, s: Section) {
            self.w.act(Act::Go(s), &shown(&self.s));
            self.draw();
        }

        fn press(&mut self, x: f32, y: f32) {
            self.w.press(x, y, false, Instant::now(), &shown(&self.s), &mut self.e);
        }

        fn release(&mut self) -> Option<Ask> {
            let ask = self.w.release(&shown(&self.s));
            if let Some(Ask::Save(s)) = &ask {
                self.s = (**s).clone();
            }
            self.draw();
            ask
        }

        fn key(&mut self, c: &str, code: KeyCode, m: ModifiersState) -> Option<Ask> {
            self.w.key(&Key::Character(c.into()), PhysicalKey::Code(code), Some(c), m, &shown(&self.s), &mut NoClip, &mut self.e)
        }
    }

    /// Names of the options, those inside others as "idle.eyes_after".
    fn names(v: &serde_json::Value, before: &str, out: &mut Vec<(String, serde_json::Value)>) {
        for (k, v) in v.as_object().unwrap() {
            if k == "idle" { names(v, "idle.", out) } else { out.push((format!("{before}{k}"), v.clone())) }
        }
    }

    #[test]
    fn every_option_is_there() {
        let mut t = T::new();
        t.s.calendars = vec!["https://a.b/c.ics".into()];
        t.s.clipboard_history = true;
        t.s.style = "glass".into(); // (one switch is there only then)
        t.s.agent_always = vec![crate::agents::Always { agent: "claude".into(), folder: "/home/me/garden".into(), command: "npm test".into() }];
        let all = |s: &Settings| {
            let mut v = Vec::new();
            names(&serde_json::to_value(s).unwrap(), "", &mut v);
            v
        };
        let (base, before) = (t.s.clone(), all(&t.s));
        let mut changed = BTreeSet::new();
        for section in Section::ALL {
            t.go(section);
            for i in 0..t.w.hits.len() {
                let r = t.w.hits[i].rect;
                let act = t.w.hits[i].action(r.x, r.y);
                if matches!(act, Act::Go(_)) {
                    continue;
                }
                if let Some(Ask::Save(s)) = t.w.act(act, &shown(&base)) {
                    let differs = all(&s).into_iter().zip(&before).filter(|(a, b)| a != *b).map(|(a, _)| a.0);
                    changed.extend(differs);
                }
            }
        }
        // with a link, by the app (`Ask::PasteAddOn`), and on its page; by dragging: see below, and the search window; by itself, when a page is left; in the file only; in the Dock's menu; on the page itself
        changed.extend(["add_on", "add_on_name", "add_on_front", "add_on_saves", "add_on_repo", "add_on_tasks", "add_on_task_shown", "add_on_task_every", "add_on_keeps", "page_order", "last_page", "ask_models", "dock_pins", "dock_still", "dock_order", "control_tiles", "home_daily", "home_work", "search_at", "search_words", "notifications_quiet"].map(String::from));
        // there is no such list of programs there, and no genie
        if cfg!(unix) {
            changed.extend(["glass_in_saver", "dock_background", "dock_genie", "dock_look", "control_win_a", "clipboard_win_v", "notifications_win_n", "show_screenshots", "search_win", "search_win_s", "search_contents", "show_keys"].map(String::from));
        }
        let wanted: BTreeSet<String> = before.into_iter().map(|(k, _)| k).collect();
        assert_eq!(changed, wanted);
    }

    #[test]
    fn widgets_are_added_and_taken_away() {
        use crate::widgets::Ask as Do;
        let mut t = T::new();
        t.go(Section::Widgets);
        let asks: Vec<Ask> = (0..t.w.hits.len()).filter_map(|i| {
            let r = t.w.hits[i].rect;
            match t.w.hits[i].action(r.x, r.y) {
                Act::Ask(a) => Some(a),
                _ => None,
            }
        }).collect();
        // (the last one's screen is not there)
        let add = crate::widgets::KINDS.iter().map(|k| Do::Add(k.key));
        let all: Vec<Ask> = add.chain([Do::Remove(1), Do::Remove(2), Do::Bring(3), Do::Remove(3)]).map(Ask::Widget).collect();
        assert_eq!(asks, all);
    }

    /// On glass options that follow each other lie on one card, with nothing between them.
    #[test]
    fn options_share_a_card_on_glass() {
        let mut t = T::new();
        for (style, one) in [("glass", true), ("gradient", true), ("matte", false), ("colour", false)] {
            t.s.style = style.into();
            t.go(Section::Music);
            let mut e = TextEngine::new();
            let mut pm = Pixmap::new(1, 1).unwrap();
            let mut p = Painter::new(pm.as_mut(), 1.0, &mut e);
            let th = shown(&t.s).theme;
            let (_, cards) = t.w.options(&mut Ui::new(&mut p, &th, 1.0, None), t.size, &shown(&t.s), Instant::now());
            assert_eq!(cards.len(), one as usize, "{style}: {cards:?}");
        }
    }

    #[test]
    fn nothing_is_cut_off_in_any_language() {
        let mut wrong = Vec::new();
        for size in [MIN_SIZE, SIZE] {
            let mut t = T::new();
            t.size = (size.0 as f32, 1100.0);
            t.s.calendars = vec!["https://calendar.google.com/calendar/ical/x/basic.ics".into()];
            t.s.agent_always = vec![crate::agents::Always { agent: "claude".into(), folder: "/home/me/garden".into(), command: "npm test".into() }];
            for l in Lang::ALL {
                t.s.language = l.code().into();
                i18n::choose(l.code());
                for section in Section::ALL {
                    t.e.cut.clear();
                    t.go(section);
                    // (the field's hint may be cut: it scrolls away with the first letter)
                    t.e.cut.retain(|c| c != i18n::t("calendar.link"));
                    if !t.e.cut.is_empty() {
                        wrong.push(format!("{} {section:?} {}: {:?}", l.code(), size.0, t.e.cut));
                    }
                    for h in &t.w.hits {
                        assert!(h.rect.x >= 0.0 && h.rect.x + h.rect.w <= t.size.0, "{} {section:?}: {}", l.code(), h.label);
                    }
                }
            }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    #[test]
    fn updates_fit_in_every_language() {
        use crate::update::{File, Release, State};
        let found = |file| State::Found(Release { version: "10.20.30".into(), page: "https://github.com/x".into(), file });
        let file = File { url: String::new(), size: 1, sum: String::new() };
        let all = [
            (State::Unknown, vec![Ask::LookForUpdate]), (State::Looking, vec![]), (State::Newest, vec![Ask::LookForUpdate]),
            (found(Some(file)), vec![Ask::OpenUrl("https://github.com/x".into()), Ask::Update]),
            (found(None), vec![Ask::OpenUrl("https://github.com/x".into())]),
            (State::Loading("10.20.30".into()), vec![]), (State::Failed("no".into()), vec![Ask::LookForUpdate]),
        ];
        let mut t = T::new();
        t.w.act(Act::Go(Section::About), &shown(&t.s));
        for l in Lang::ALL {
            i18n::choose(l.code());
            for (update, wanted) in &all {
                t.e.cut.clear();
                let size = (MIN_SIZE.0 as f32, 1100.0);
                let mut pm = Pixmap::new(size.0 as u32, size.1 as u32).unwrap();
                t.w.draw(&mut Painter::new(pm.as_mut(), 1.0, &mut t.e), size, &Shown { update: update.clone(), ..shown(&t.s) }, Instant::now());
                assert!(t.e.cut.is_empty(), "{} {update:?}: {:?}", l.code(), t.e.cut);
                let mut asks: Vec<Ask> = t.w.hits.iter().filter_map(|h| match h.action(h.rect.x, h.rect.y) {
                    Act::Ask(a @ (Ask::LookForUpdate | Ask::Update | Ask::OpenUrl(_))) => Some(a),
                    _ => None,
                }).filter(|a| !matches!(a, Ask::OpenUrl(u) if u.starts_with(WEBSITE))).collect();
                asks.sort_by_key(|a| *a == Ask::Update);
                assert_eq!(&asks, wanted, "{}", l.code());
            }
        }
    }

    /// The add-on's part, as a picture: CREATIVE_ISLAND_PICTURES=/some/folder cargo test picture_of_the_add_on -- --ignored
    #[test]
    #[ignore]
    fn picture_of_the_add_on() {
        let Some(dir) = std::env::var_os("CREATIVE_ISLAND_PICTURES").map(std::path::PathBuf::from) else { return };
        let mut t = T::new();
        (t.s.add_on, t.s.add_on_repo, t.s.add_on_tasks, t.s.add_on_saves) = ("https://example.org/x".into(), "garden-club/shed".into(), "new".into(), vec!["day".into()]);
        t.size = (820.0, 1000.0);
        t.go(Section::Pages);
        t.w.wheel(5000.0);
        t.draw();
        let mut pm = Pixmap::new(1640, 2000).unwrap();
        t.w.dirty = true;
        t.w.draw(&mut Painter::new(pm.as_mut(), 2.0, &mut t.e), t.size, &shown(&t.s), Instant::now());
        image::save_buffer(dir.join("settings-add-on.png"), pm.data(), 1640, 2000, image::ColorType::Rgba8).unwrap();
    }

    #[test]
    fn an_add_on_is_renamed() {
        let mut t = T::new();
        t.s.add_on = "https://example.org/x".into();
        t.s.add_on_name = "Garden".into();
        t.go(Section::Pages);
        assert_eq!(t.w.link.text(), "Garden");
        let r = t.w.link_at.unwrap();
        t.w.go(r);
        t.w.link.insert("!", &mut t.e);
        let Some(Ask::Save(s)) = t.w.new_name(&shown(&t.s)) else { panic!("not saved") };
        assert_eq!(s.add_on_name, "Garden!");
        t.s = *s;
        assert_eq!(t.w.new_name(&shown(&t.s)), None);
        // the field below is for its repository
        let r = t.w.spare_at.unwrap();
        t.press(r.x + 20.0, r.y + 10.0);
        t.w.link.insert("me/garden", &mut t.e);
        let Some(Ask::Save(s)) = t.w.new_name(&shown(&t.s)) else { panic!("not saved") };
        assert_eq!((s.add_on_name.as_str(), s.add_on_repo.as_str()), ("Garden!", "me/garden"));
        t.s = *s;
        // its pages: which save by themselves, and where new tasks go
        t.draw();
        let act = |t: &T, label: &str, of: &str| t.w.hits.iter().find(|h| h.label == label && h.of == of).unwrap_or_else(|| panic!("no {label} of {of}")).action(0.0, 0.0);
        let a = act(&t, "Day", "Day");
        let Some(Ask::Save(s)) = t.w.act(a, &shown(&t.s)) else { panic!("not saved") };
        assert_eq!(s.add_on_saves, ["day"]);
        let a = act(&t, "New job", super::t("addon.tasks"));
        let Some(Ask::Save(s)) = t.w.act(a, &shown(&t.s)) else { panic!("not saved") };
        assert_eq!(s.add_on_tasks, "new");
        // its running task: now and then, and how often is asked only then
        let a = act(&t, super::t("more"), &format!("{}, {}", super::t("addon.shown_every"), duration(900.0)));
        let Some(Ask::Save(s)) = t.w.act(a, &shown(&t.s)) else { panic!("not saved") };
        assert_eq!((s.add_on_task_shown.as_str(), s.add_on_task_every), ("every", 20.0));
        for (label, name) in [("never", "never"), ("addon.shown.always", "always")] {
            let a = act(&t, super::t(label), super::t("addon.shown"));
            let Some(Ask::Save(s)) = t.w.act(a, &shown(&t.s)) else { panic!("not saved") };
            assert_eq!(s.add_on_task_shown, name);
            t.s = *s;
            t.w.dirty = true;
            t.draw();
            assert!(!t.w.hits.iter().any(|h| h.of.starts_with(super::t("addon.shown_every"))));
        }
        // the field for calendars is another one
        t.go(Section::Calendar);
        assert_eq!((t.w.link.text().as_str(), t.w.new_name(&shown(&t.s))), ("", None));
    }

    #[test]
    fn pages_move_and_hide() {
        let mut t = T::new();
        t.go(Section::Pages);
        let row = |i: usize, top: f32| top + (PAGE_ROW + GAP) * i as f32 + 20.0;
        let top = t.w.list_top;
        t.press(300.0, row(0, top));
        t.w.moved(Some((300.0, row(2, top) + 5.0)), &mut t.e);
        t.draw();
        assert!(matches!(t.release(), Some(Ask::Save(_))));
        assert_eq!(t.s.page_order, ["focus", "calendar", "music"]);
        // put down where it was
        t.press(300.0, row(1, top));
        assert_eq!(t.release(), None);
        // off, off, and the last one stays
        for i in 0..3 {
            t.press(780.0 - EDGE - PAD - 20.0, row(i, top));
            let ask = t.release();
            assert_eq!(ask.is_some(), i < 2, "{i}");
        }
        assert_eq!(t.s.hidden_pages, ["focus", "calendar"]);
    }

    /// What a screen reader is told, and the tree itself.
    fn told(t: &mut T) -> (Vec<String>, accesskit::TreeUpdate) {
        t.e.said = Some(Vec::new());
        t.draw();
        let said = t.e.said.take().unwrap();
        let tree = t.w.tree(&said, 1.0);
        (access::read(&tree), tree)
    }

    #[test]
    fn screen_readers_get_names_roles_and_states() {
        let mut t = T::new();
        t.s.calendars = vec!["https://a.b/c.ics".into()];
        for section in Section::ALL {
            t.go(section);
            let (all, tree) = told(&mut t);
            assert_eq!(all[..2], ["Window creative-island settings".to_string(), format!("Heading {}", super::t(section.look().0))], "{section:?}");
            // every control once, by a name that no other has
            let mut names: Vec<&String> = all.iter().filter(|l| !l.starts_with("Label") && !l.starts_with("Radio") && !l.starts_with("TextRun")).collect();
            let n = names.len();
            names.sort();
            names.dedup();
            assert_eq!(names.len(), n, "{section:?}: {all:#?}");
            assert!(tree.nodes.iter().all(|(_, n)| n.role() == accesskit::Role::TextRun || n.label().or(n.value()).is_some_and(|l| !l.is_empty())), "{section:?}: {all:#?}");
            let tabs = all.iter().filter(|l| l.starts_with("Tab ")).count();
            assert_eq!((tabs, all.iter().filter(|l| l.starts_with("Tab ") && l.ends_with("[on]")).count()), (Section::ALL.len(), 1));
        }
        let has = |all: &[String], line: &str| assert!(all.iter().any(|l| l == line), "{line}: {all:#?}");
        t.go(Section::Appearance);
        let all = told(&mut t).0;
        for line in ["RadioGroup Theme", "RadioButton Dark [on]", "RadioButton Light [off]", "Switch Keep the notch open [off]", "Button Size of the notch, 100%: More"] {
            has(&all, line);
        }
        // (the battery saver's switch is there with the see-through themes only)
        for (style, there) in [("glass", cfg!(windows)), ("gradient", cfg!(windows)), ("matte", false), ("colour", false)] {
            t.s.style = style.into();
            let all = told(&mut t).0;
            assert_eq!(all.iter().any(|l| l.starts_with("Switch Glass in battery saver")), there, "{style}: {all:?}");
        }
        t.go(Section::Calendar);
        has(&told(&mut t).0, &format!("TextInput {}", super::t("calendar.link")));
        t.go(Section::Pages);
        has(&told(&mut t).0, "Button Move Music: Alt+Up, Alt+Down");
    }

    #[test]
    fn screen_readers_can_press_and_go() {
        let mut t = T::new();
        t.size = (MIN_SIZE.0 as f32, MIN_SIZE.1 as f32);
        t.go(Section::Music);
        let id = |t: &mut T, name: &str| told(t).1.nodes.iter().find(|(_, n)| n.label() == Some(name)).unwrap_or_else(|| panic!("{name}")).0;
        let name = super::t("option.show_battery");
        let battery = id(&mut t, name);
        let wish = |t: &mut T, id: accesskit::NodeId, w: Wish| t.w.wish(id.0, w, &shown(&t.s), &mut t.e);
        assert_eq!(wish(&mut t, battery, Wish::Go), None);
        let (all, tree) = told(&mut t);
        assert_eq!(tree.focus, battery);
        assert!(all.contains(&format!("Switch {name} [on]")));
        assert!(t.w.at.is_some_and(|r| r.y + r.h <= t.size.1), "it has come into view");
        let Some(Ask::Save(s)) = wish(&mut t, battery, Wish::Press) else { panic!() };
        t.s = *s;
        let (all, tree) = told(&mut t);
        assert!(!t.s.show_battery && all.contains(&format!("Switch {name} [off]")));
        assert_eq!(tree.focus, battery, "still the same one");
        // a link is typed
        t.go(Section::Calendar);
        let link = id(&mut t, super::t("calendar.link"));
        wish(&mut t, link, Wish::Write("https://a.b/c.ics".into()));
        let (all, tree) = told(&mut t);
        assert_eq!((tree.focus, t.w.link.text().as_str()), (link, "https://a.b/c.ics"));
        assert!(all.contains(&"TextRun https://a.b/c.ics".into()));
        // something that is not there any more
        assert_eq!(wish(&mut t, battery, Wish::Press), None);
    }

    #[test]
    fn the_keyboard_reaches_everything() {
        let named = |t: &mut T, k, m| {
            let ask = t.w.key(&Key::Named(k), PhysicalKey::Code(KeyCode::Tab), None, m, &shown(&t.s), &mut NoClip, &mut t.e);
            if let Some(Ask::Save(s)) = &ask {
                t.s = (**s).clone();
            }
            t.draw();
            ask
        };
        let (none, shift, alt) = (ModifiersState::empty(), ModifiersState::SHIFT, ModifiersState::ALT);
        let mut t = T::new();
        t.size = (MIN_SIZE.0 as f32, MIN_SIZE.1 as f32); // most sections have to scroll
        for section in Section::ALL {
            t.go(section);
            let n = t.w.stops().len();
            let mut seen = Vec::new();
            for _ in 0..n {
                named(&mut t, NamedKey::Tab, none);
                let r = t.w.at.unwrap();
                assert!(r.y >= 0.0 && r.y + r.h <= t.size.1, "{section:?}: out of sight, {r:?}");
                let y = if r.x < SIDE { r.y } else { r.y + t.w.scroll };
                seen.push((r.x.round() as i32, y.round() as i32));
            }
            let last = t.w.at;
            seen.sort();
            seen.dedup();
            assert_eq!(seen.len(), n, "{section:?}");
            named(&mut t, NamedKey::Tab, none);
            named(&mut t, NamedKey::Tab, shift);
            assert_eq!(t.w.at, last, "{section:?}: around and back");
        }
        // a switch, and it stays there
        t.go(Section::Music);
        named(&mut t, NamedKey::Tab, none);
        assert!(matches!(named(&mut t, NamedKey::Space, none), Some(Ask::Save(_))) && !t.s.show_media);
        assert!(matches!(named(&mut t, NamedKey::Enter, none), Some(Ask::Save(_))) && t.s.show_media);
        // a click ends it, another section begins anew
        t.press(1.0, 1.0);
        assert_eq!(t.w.at, None);
        named(&mut t, NamedKey::Tab, ModifiersState::CONTROL);
        assert_eq!((t.w.section, t.w.at), (Section::Timer, None));
        // the pages' order, without dragging
        t.go(Section::Pages);
        while !t.w.at.is_some_and(|r| r.h == PAGE_ROW) {
            named(&mut t, NamedKey::Tab, none);
        }
        assert_eq!(named(&mut t, NamedKey::ArrowUp, alt), None, "the first one");
        for _ in 0..2 {
            assert!(matches!(named(&mut t, NamedKey::ArrowDown, alt), Some(Ask::Save(_))));
        }
        assert_eq!(t.s.page_order, ["focus", "calendar", "music"]);
        // the field for a link: typing goes there, Tab leaves it
        t.go(Section::Calendar);
        while !t.w.link.focused {
            named(&mut t, NamedKey::Tab, none);
        }
        named(&mut t, NamedKey::Tab, none);
        assert!(!t.w.link.focused && t.w.at.is_some());
    }

    #[test]
    fn a_new_shortcut() {
        let mut t = T::new();
        t.go(Section::Shortcuts);
        let start = |t: &mut T| {
            t.w.act(Act::Record("open_notch"), &shown(&t.s));
            assert!(t.w.recording());
        };
        let (ctrl, alt) = (ModifiersState::CONTROL, ModifiersState::ALT);
        start(&mut t);
        assert_eq!(t.w.key(&Key::Named(NamedKey::Control), PhysicalKey::Code(KeyCode::ControlLeft), None, ctrl, &shown(&t.s), &mut NoClip, &mut t.e), None);
        assert!(t.w.recording(), "it waits for the last key");
        let Some(Ask::Save(s)) = t.key("j", KeyCode::KeyJ, ctrl | alt) else { panic!("not saved") };
        assert_eq!(s.shortcuts["open_notch"], "Ctrl+Alt+J");
        assert!(!t.w.recording());
        for (c, code, m) in [("j", KeyCode::KeyJ, ModifiersState::empty()), ("n", KeyCode::KeyN, ctrl | alt)] {
            start(&mut t);
            assert_eq!(t.key(c, code, m), None, "alone, or there already");
            assert!(t.w.key_fault.is_some());
        }
        assert_eq!(keys_text(&Key::Character("!".into()), PhysicalKey::Code(KeyCode::Digit1), ctrl | ModifiersState::SHIFT).unwrap(), "Ctrl+Shift+1");
        for code in [KeyCode::ArrowUp, KeyCode::F5, KeyCode::Space, KeyCode::Comma, KeyCode::Home] {
            let keys = keys_text(&Key::Named(NamedKey::Home), PhysicalKey::Code(code), ctrl).unwrap();
            let map = [("toggle_pin".to_string(), keys)].into();
            assert_eq!(hotkeys::fault(&map, "toggle_pin"), None);
        }
    }

    #[test]
    fn a_shortcut_with_the_windows_key() {
        let mut t = T::new();
        t.go(Section::Search);
        let start = |t: &mut T, name| {
            t.w.act(Act::Record(name), &shown(&t.s));
        };
        assert_eq!(t.w.caught("Super+Q", &shown(&t.s)), None, "nobody waits");
        start(&mut t, "search");
        let Some(Ask::Save(s)) = t.w.caught("Super+Q", &shown(&t.s)) else { panic!("not saved") };
        assert_eq!((s.shortcuts["search"].as_str(), t.w.recording()), ("Super+Q", false));
        start(&mut t, "ask");
        assert!(t.s.control_win_a);
        let Some(Ask::Save(s)) = t.w.caught("Super+A", &shown(&t.s)) else { panic!("not saved") };
        assert!(!s.control_win_a, "it is for this now");
        t.s.search_win = false;
        start(&mut t, "search");
        let Some(Ask::Save(s)) = t.w.caught("Super", &shown(&t.s)) else { panic!("not saved") };
        assert!(s.search_win && s.shortcuts == t.s.shortcuts && !t.w.recording());
        start(&mut t, "ask");
        assert_eq!(t.w.caught("Super", &shown(&t.s)), None);
        assert!(t.w.recording(), "alone it is no shortcut for others");
    }

    #[test]
    fn a_click_needs_both_halves_on_the_same_control() {
        let mut t = T::new();
        t.go(Section::Music);
        let h: Vec<Rect> = t.w.hits.iter().take(2).map(|h| h.rect).collect();
        t.press(h[0].x + 5.0, h[0].y + 5.0);
        t.w.moved(Some((h[1].x + 5.0, h[1].y + 5.0)), &mut t.e);
        assert_eq!(t.release(), None);
        t.press(h[0].x + 5.0, h[0].y + 5.0);
        assert!(matches!(t.release(), Some(Ask::Save(_))) && !t.s.show_media);
    }

    #[test]
    fn scrolls_only_as_far_as_there_is_something() {
        let mut t = T::new();
        t.size.1 = 400.0;
        t.go(Section::Appearance);
        t.w.wheel(5000.0);
        assert!(t.w.scroll > 100.0 && (t.w.scroll - (t.w.tall - 400.0)).abs() < 0.5);
        t.w.wheel(-9000.0);
        assert_eq!(t.w.scroll, 0.0);
    }

    /// Each picture chooses its theme, with the pointer and with the keys, and that is what is saved.
    #[test]
    fn the_theme_is_chosen_by_its_picture() {
        let mut t = T::new();
        t.go(Section::Appearance);
        let cards: Vec<Rect> = t.w.hits.iter().filter(|h| h.of == super::t("style")).map(|h| h.rect).collect();
        assert_eq!(cards.len(), 4);
        for i in [0, 3, 1, 2] {
            t.press(cards[i].x + 20.0, cards[i].y + 30.0);
            let Some(Ask::Save(s)) = t.release() else { panic!("not saved") };
            assert_eq!(s.style, ["glass", "gradient", "matte", "colour"][i]);
            assert_eq!(Style::of(&s.style), STYLES[i].1);
            let on: Vec<bool> = t.w.hits.iter().filter(|h| h.of == super::t("style")).map(|h| h.is == Is::Choice(true)).collect();
            assert_eq!(on.iter().position(|o| *o), Some(i));
        }
        assert_eq!(t.s, Settings::default(), "nothing else has changed");
        // the first thing the keyboard comes to
        let none = ModifiersState::empty();
        for k in [NamedKey::Tab, NamedKey::Enter] {
            if let Some(Ask::Save(s)) = t.w.key(&Key::Named(k), PhysicalKey::Code(KeyCode::Tab), None, none, &shown(&t.s), &mut NoClip, &mut t.e) {
                t.s = *s;
            }
            t.draw();
        }
        assert_eq!(t.s.style, "glass");
        let all = told(&mut t).0;
        for line in ["RadioGroup Theme", "RadioButton Glass [on]", "RadioButton Gradient [off]", "RadioButton Matte [off]", "RadioButton Colour [off]"] {
            assert!(all.iter().any(|l| l == line), "{line}: {all:#?}");
        }
        assert!(!all.iter().any(|l| l.contains("82")), "what is written in the pictures is not read out");
    }

    /// The pictures are made once, and anew for dark or light.
    #[test]
    fn previews_are_kept() {
        let mut t = T::new();
        t.go(Section::Appearance);
        let first = t.w.previews.as_ref().unwrap().1[0].data().as_ptr();
        t.draw();
        assert_eq!(t.w.previews.as_ref().unwrap().1[0].data().as_ptr(), first);
        t.s.theme = "light".into();
        t.draw();
        assert!(!t.w.previews.as_ref().unwrap().0.1);
        let all = &t.w.previews.as_ref().unwrap().1;
        assert!((1..4).all(|i| all[i] != all[i - 1]));
    }

    /// Words on rows, on what is chosen and at the left can be read in every look.
    #[test]
    fn rows_can_be_read_in_every_look() {
        use crate::search::view::contrast;
        let over = |a: Rgb, k: f32, b: Rgb| (a.0 * k + b.0 * (1.0 - k), a.1 * k + b.1 * (1.0 - k), a.2 * k + b.2 * (1.0 - k));
        for (name, th) in theme::all() {
            let th = look(&th);
            let clear = th.style.is_clear();
            let ((page, much), (side, k)) = grounds(&th);
            for how in [Tone::Still, Tone::Over, Tone::Chosen] {
                let (rgb, a) = fill(&th, how);
                let all = if how == Tone::Still { vec![th.text, th.dim, th.accents.calendar] } else { vec![th.text] };
                // (on glass also over windows and wallpapers that are hard to read on)
                let seen = crate::glass::PLAIN.map(|c| crate::glass::over_plain(c, &th));
                let behind = std::iter::once(th.bg_bottom).chain(seen.into_iter().filter(|_| clear).map(|c| over(page, much, c)));
                for (b, c) in behind.flat_map(|b| all.iter().map(move |c| (b, *c))) {
                    let on = over(rgb, a, b);
                    assert!(contrast(c, on) >= 4.5, "{name} {how:?} over {b:?}: {}", contrast(c, on));
                }
            }
            for c in crate::glass::PLAIN.iter().filter(|_| clear) {
                let at_left = over(side, k, crate::glass::over_plain(*c, &th));
                assert!(contrast(th.text, over(th.text, 0.10, at_left)) >= 4.5, "{name} at the left over {c:?}");
            }
            if clear {
                // what is on, its sign, and the letters of a button in that colour
                let on = th.accents.control;
                assert!(contrast(th.on_accent, on) >= 4.0 && contrast(on, over(page, much, th.bg_bottom)) >= 3.0, "{name} blue: {} {}", contrast(th.on_accent, on), contrast(on, page));
                for s in Section::ALL {
                    assert!(contrast(WHITE, s.badge(30.0, Icon::Gear).1) >= 3.0, "{s:?}");
                }
            }
            assert!(contrast(th.text, th.control) >= 4.5 && contrast(th.dim, th.bg_top) >= 4.5, "{name} at the left");
            if let Some(b) = block(&th) {
                assert!(contrast(b.text, b.fill) >= 4.5, "{name} on a block");
            }
        }
    }

    /// Pictures of every section in every language, to look at:
    /// CREATIVE_ISLAND_PICTURES=folder cargo test -- --ignored pictures_of_settings
    #[test]
    #[ignore]
    fn pictures_of_settings() {
        let dir = std::path::PathBuf::from(std::env::var("CREATIVE_ISLAND_PICTURES").unwrap());
        let mut t = T::new();
        t.size = (780.0, 720.0);
        t.s.calendars = vec!["https://calendar.google.com/calendar/ical/x/basic.ics".into()];
        t.s.agent_always = vec![crate::agents::Always { agent: "claude".into(), folder: "/home/me/garden".into(), command: "npm test".into() }];
        for l in Lang::ALL.into_iter().filter(|_| std::env::var("UI_PAPER").is_err()) {
            t.s.language = l.code().into();
            i18n::choose(l.code());
            for section in Section::ALL {
                t.go(section);
                t.draw().save_png(dir.join(format!("{}-{section:?}.png", l.code()))).unwrap();
            }
        }
        // and each look, twice as large
        t.s.language = "en".into();
        i18n::choose("en");
        for (look, _) in theme::all() {
            let (style, tone) = look.split_once('-').unwrap();
            (t.s.style, t.s.theme) = (style.into(), tone.into());
            for section in [Section::Appearance, Section::General, Section::Pages, Section::Calendar, Section::Shortcuts, Section::Music] {
                t.go(section);
                let mut pm = Pixmap::new(1560, 1440).unwrap();
                let th = theme::choose(&t.s.style, &t.s.theme, None);
                let photo = std::env::var("UI_PAPER").ok().and_then(|f| Some(image::open(f).ok()?.resize_to_fill(1560, 1440, image::imageops::FilterType::Triangle).to_rgba8()));
                let paper = photo.and_then(|i| Pixmap::from_vec(i.into_raw(), tiny_skia::IntSize::from_wh(1560, 1440)?)).unwrap_or_else(|| paper(&mut t.e, 1560, 1440, th.is_dark()));
                let all = crate::capture::Area { x: 0, y: 0, w: 1560, h: 1440 };
                t.w.glass = crate::capture::select::behind(&paper, all, crate::glass::SOFT).filter(|_| th.style.is_clear()).and_then(|b| crate::glass::calm(&b, &th)).map(|g| (std::sync::Arc::new(g), (0, 0)));
                t.w.draw(&mut Painter::new(pm.as_mut(), 2.0, &mut t.e), t.size, &shown(&t.s), Instant::now());
                pm.save_png(dir.join(format!("look-{look}-{section:?}.png"))).unwrap();
            }
        }
    }
}
