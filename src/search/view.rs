//! What the search window shows and does: a field, the results below it, and what else can be done
//! with the chosen one. No windows here: `app/search.rs` has that.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use winit::keyboard::{Key, ModifiersState, NamedKey};

use super::rank::Used;
use super::peek::Peek;
use super::{answers, find, more, short, with_files, Act, Item, Known, Sign};
use crate::control::power::End;
use crate::draw::{Align, Icon, Painter, Rgb, TextEngine};
use crate::i18n::{t, tf};
use crate::pages::Action;
use crate::shell::Art;
use crate::ui::textfield::{Clip, TextField, Typed};
use crate::ui::theme::{self, Block, Theme};
use crate::ui::{hit_at, spring, Hit, Rect, Ui};

/// Its window (points): the plate grows and shrinks in it.
pub const SIZE: (f32, f32) = (WIDE + 2.0 * AROUND, HEAD + 24.0 + ROWS as f32 * LINE + FOOT + 6.0 + 2.0 * AROUND);
pub const AROUND: f32 = 12.0;
const WIDE: f32 = 660.0;
const HEAD: f32 = 66.0;
pub const LINE: f32 = 44.0;
/// So many lines are to be seen at once.
const ROWS: usize = 10;
/// Below the last line.
const FOOT: f32 = 4.0;
/// The letters in the field.
const LARGE: f32 = 17.0;
/// The line with all programs and the ways to end, before something is typed; and the number of its
/// first button: those before are the lines.
const BAR: f32 = 50.0;
const BUTTONS: usize = 100;
/// Only a press that comes so long after the question is an answer to it: not the second half of a
/// double click.
const THINKS: Duration = Duration::from_millis(700);
/// Nobody can have seen what came so lately.
const SEEN: Duration = Duration::from_millis(350);
const PAD: f32 = 10.0;
/// How high a look into a file is.
const PEEK: f32 = 420.0;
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
    since: Instant,
    all: Vec<(&'static str, Icon, Act)>,
    at: usize,
}

/// Whether this cannot be taken back: it takes a clear yes.
fn is_final(a: &Act) -> bool {
    matches!(a, Act::End(_) | Act::Uninstall(_))
}

/// Moves to its place: where it is, and how fast.
#[derive(Clone, Copy, Default)]
pub struct Moves(pub f32, pub f32);

impl Moves {
    pub fn step(&mut self, to: f32, stiff: f32, dt: f32) -> bool {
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
    /// The file that is looked into, and how it looks once that is known.
    peek: Option<(PathBuf, Option<Peek>, Instant)>,
    wants_peek: bool,
    /// What gets a short word: that is what is typed now.
    naming: Option<Item>,
    /// All programs are listed: which line is the first to be seen, where the list is on its way there, and
    /// how far the wheel has turned towards the next line.
    all: bool,
    first: usize,
    scroll: Moves,
    turned: f32,
    /// When it was opened: the second half of a double click starts nothing.
    listed: Option<Instant>,
    /// The line was chosen with the arrow keys: then Space is a look into it, and no letter.
    by_key: bool,
    /// What Enter would have opened until a moment ago: something better came just now.
    before: Option<(Item, Instant)>,
    /// Someone has chosen a line: it stays that one, whatever comes later.
    chose: bool,
    /// Counts what was typed: files that come for something older are not taken.
    number: u64,
    files: Vec<PathBuf>,
    inside: Vec<PathBuf>,
    wants_files: bool,
    high: Moves,
    mark: Moves,
    stepped: Option<Instant>,
    pointer: Option<(f32, f32)>,
    pressed: Option<(Act, Instant)>,
    hits: Vec<Hit<usize>>,
    /// What is behind the window, blurred, and the pixel where that begins; only glass wants it.
    pub glass: Option<(Arc<crate::glass::Sheet>, (i32, i32))>,
    pub dirty: bool,
}

/// What the chosen line stands on (how strongly), and what is written there.
pub fn mark_of(th: &Theme) -> (Rgb, f32, Block) {
    if let Some(b) = th.blocks {
        return (b.control.fill, 1.0, b.control);
    }
    if !th.style.is_clear() {
        return (th.control, 1.0, Block { fill: th.control, text: th.text, dim: th.dim });
    }
    // (less important words are stronger there: what is behind may be bright, too)
    let mix = |a: f32, b: f32| a * 0.7 + b * 0.3;
    let dim = (mix(th.text.0, th.dim.0), mix(th.text.1, th.dim.1), mix(th.text.2, th.dim.2));
    (th.text, 0.09, Block { fill: th.text, text: th.text, dim })
}

/// The theme for the field: its caret is to be seen on glass as well.
pub fn field_theme(th: &Theme) -> Theme {
    let mut f = *th;
    if th.style.is_clear() {
        f.accents.control = if th.is_dark() { theme::rgb(0xE4E5EA) } else { theme::rgb(0x33363E) };
    }
    f
}

/// WCAG contrast of two colours, 1 to 21.
#[cfg(test)]
pub fn contrast(a: Rgb, b: Rgb) -> f32 {
    let lum = |c: Rgb| {
        let f = |v: f32| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
        0.2126 * f(c.0) + 0.7152 * f(c.1) + 0.0722 * f(c.2) + 0.05
    };
    lum(a).max(lum(b)) / lum(a).min(lum(b))
}

impl View {
    pub fn new(known: Known, icons: HashMap<String, Option<Arc<Art>>>, now: &Now) -> View {
        let mut field = TextField::bare(t("search.hint"), LARGE);
        field.focus(true);
        let mut v = View {
            field, known, icons, asked: Vec::new(), typed: String::new(), items: Vec::new(), at: 0, more: None, peek: None, wants_peek: false, naming: None, all: false, first: 0, scroll: Moves::default(), turned: 0.0, listed: None, by_key: false, before: None, chose: false, number: NUMBER.fetch_add(1, Ordering::Relaxed), files: Vec::new(), inside: Vec::new(), wants_files: false,
            high: Moves::default(), mark: Moves::default(), stepped: None, pointer: None, pressed: None, hits: Vec::new(), glass: None, dirty: true,
        };
        v.look(now);
        (v.high.0, v.mark.0) = (v.height(), v.line(0));
        v
    }

    /// Search again. What was chosen stays so while the same is typed.
    pub fn look(&mut self, now: &Now) {
        let typed = self.field.text();
        let same = typed == self.typed;
        let last = self.items.get(self.at).cloned().filter(|_| same && !typed.trim().is_empty());
        let was = last.as_ref().map(|i| i.act.clone()).filter(|_| self.chose);
        if !same {
            // (from a window that was closed something may still come: never the same number)
            (self.number, self.wants_files, self.more, self.chose) = (NUMBER.fetch_add(1, Ordering::Relaxed), true, None, false);
            (self.peek, self.by_key) = (None, false);
            self.files.clear();
            self.inside.clear();
            // (what is typed is looked for everywhere, unless it is a short word for one of them)
            self.all &= self.naming.is_some();
        }
        if let Some(of) = &self.naming {
            (self.items, self.at, self.wants_files) = (short::offer(typed.trim(), &of.key, &of.title, &self.known).into_iter().collect(), 0, false);
            (self.typed, self.dirty) = (typed, true);
            return;
        }
        if self.all {
            // (others may have come or gone: the chosen one stays so, and the list where it is)
            let was = self.items.get(self.at).map(|i| i.key.clone());
            self.items = super::programs(&self.known);
            self.at = was.and_then(|w| self.items.iter().position(|i| i.key == w)).unwrap_or(0);
            self.first = self.first.min(self.items.len().saturating_sub(ROWS));
            (self.wants_files, self.dirty) = (false, true);
            return;
        }
        let answer = answers::answer(&typed, now.time, now.own, now.convert);
        self.items = find(&typed, &self.known, now.used, answer, now.time);
        if !typed.trim().is_empty() {
            with_files(&mut self.items, &self.files, self.known.inside.then_some(&self.inside[..]));
        }
        self.at = was.and_then(|w| self.items.iter().position(|i| i.act == w)).unwrap_or(0);
        self.before = last.filter(|l| self.items.get(self.at).is_some_and(|i| i.act != l.act)).map(|l| (l, Instant::now()));
        if self.peek.as_ref().is_some_and(|p| self.file() != Some(&p.0)) {
            self.peek = None;
        }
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

    /// `inside`: the words are in their texts.
    pub fn set_files(&mut self, number: u64, all: Vec<PathBuf>, inside: bool, now: &Now) {
        let old = if inside { &mut self.inside } else { &mut self.files };
        if number == self.number && all != *old {
            *old = all;
            self.look(now);
        }
    }

    /// A look into this file is wanted, once.
    pub fn wants_peek(&mut self) -> Option<PathBuf> {
        std::mem::take(&mut self.wants_peek).then(|| self.peek.as_ref().map(|p| p.0.clone())).flatten()
    }

    pub fn set_peek(&mut self, file: &std::path::Path, p: Peek) {
        if let Some(o) = self.peek.as_mut().filter(|o| o.0 == file) {
            o.1 = Some(p);
            self.dirty = true;
        }
    }

    /// The chosen one, if it can be looked into.
    fn file(&self) -> Option<&PathBuf> {
        match &self.items.get(self.at)?.act {
            Act::File(f) if self.more.is_none() => Some(f),
            _ => None,
        }
    }

    fn look_into(&mut self) {
        self.peek = self.file().map(|f| (f.clone(), None, Instant::now()));
        (self.wants_peek, self.dirty) = (self.peek.is_some(), true);
    }

    /// Ask for a short word for the chosen one, or for none any more.
    fn name(&mut self, of: Option<Item>, e: &mut TextEngine, now: &Now) {
        self.field.placeholder = of.as_ref().map_or_else(|| t("search.hint").to_string(), |_| t("search.word_hint").to_string());
        (self.naming, self.more) = (of, None);
        self.field.set_text("", e);
        self.look(now);
    }

    /// This is typed now, instead of what was.
    pub fn set_typed(&mut self, s: &str, e: &mut TextEngine, now: &Now) {
        self.name(None, e, now);
        self.field.set_text(s, e);
        self.look(now);
    }

    /// Someone is still at what can be done with this one.
    pub fn is_on(&self, key: &str) -> bool {
        self.more.as_ref().is_some_and(|m| m.of.key == key)
    }

    /// Space opens or closes a look now, and is no letter.
    pub fn space_looks(&self) -> bool {
        self.peek.is_some() || self.by_key && self.file().is_some()
    }

    /// What uninstalling it would be: ask whether that is to be done. Someone may have gone on meanwhile.
    pub fn ask_removal(&mut self, key: &str, found: super::remove::Found) {
        if self.is_on(key) {
            let of = Item { key: String::new(), title: found.name.clone(), about: found.by.clone(), kind: "", sign: Sign::Icon(Icon::Close), act: Act::Uninstall(Box::new(found)) };
            self.list_more(of);
        }
    }

    /// All programs, or what was there before.
    fn list_all(&mut self, on: bool, e: &mut TextEngine, now: &Now) {
        self.name(None, e, now);
        (self.all, self.chose, self.by_key) = (on, false, false);
        (self.first, self.at, self.scroll, self.turned, self.listed) = (0, 0, Moves::default(), 0.0, Some(Instant::now()));
        self.look(now);
    }

    /// The list goes to where the chosen line is to be seen.
    fn follow(&mut self) {
        let last = self.items.len().saturating_sub(ROWS);
        self.first = self.first.clamp((self.at + 1).saturating_sub(ROWS), self.at).min(last);
    }

    /// By so many lines; down is forward.
    pub fn wheel(&mut self, by: f32) {
        if !self.scrolls() {
            return;
        }
        self.turned += by;
        let lines = self.turned.trunc();
        self.turned -= lines;
        let to = (self.first as f32 + lines).clamp(0.0, self.items.len().saturating_sub(ROWS) as f32) as usize;
        self.dirty |= to != self.first;
        self.first = to;
        // (what the keys act on is always to be seen)
        self.at = self.at.clamp(to, to + ROWS - 1).min(self.items.len().saturating_sub(1));
    }

    /// Out of giving a short word, to where it began.
    fn unname(&mut self, e: &mut TextEngine, now: &Now) {
        let (all, first, key) = (self.all, self.first, self.naming.as_ref().map(|i| i.key.clone()));
        self.name(None, e, now);
        if all {
            self.list_all(true, e, now);
            self.first = first.min(self.items.len().saturating_sub(ROWS));
            self.at = self.items.iter().position(|i| Some(&i.key) == key.as_ref()).unwrap_or(self.first);
            self.follow();
        }
    }

    /// A blank is no beginning of a word, and none is searched for in the list.
    pub fn ignores_space(&self) -> bool {
        self.scrolls()
    }

    /// It is the list of all programs that is to be seen.
    fn scrolls(&self) -> bool {
        self.all && self.more.is_none() && self.peek.is_none() && self.naming.is_none()
    }

    /// How far the lines are scrolled now.
    fn off(&self) -> f32 {
        if self.scrolls() { self.scroll.0 } else { 0.0 }
    }

    /// The icons that are to be seen and were not asked for yet.
    pub fn wants_icons(&mut self) -> Vec<String> {
        // (of all programs only those that are near)
        let from = if self.all { self.first.saturating_sub(2) } else { 0 };
        let new: Vec<String> = self.items.iter().skip(from).take(ROWS + 6).filter_map(|i| match &i.sign {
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
        if self.more.is_some() || self.peek.is_some() || self.naming.is_some() || self.typed.trim().is_empty() && !self.items.is_empty() { HEAD + 24.0 } else { HEAD }
    }

    fn line(&self, i: usize) -> f32 {
        self.head() + i as f32 * LINE
    }

    fn height(&self) -> f32 {
        if self.scrolls() {
            return self.head() + self.lines().min(ROWS) as f32 * LINE + FOOT + 6.0;
        }
        if self.peek.is_some() {
            return self.head() + PEEK + 8.0;
        }
        self.line(self.lines()) + if self.is_plain() { BAR } else { FOOT + 6.0 }
    }

    /// Nothing is typed, and nothing chosen.
    fn is_plain(&self) -> bool {
        self.typed.trim().is_empty() && self.more.is_none() && self.peek.is_none() && self.naming.is_none() && !self.all
    }

    /// The buttons there: all programs first, the others at the right.
    fn bar(&self) -> Vec<(Icon, &'static str, Act)> {
        let go = |a: crate::pages::Action| Act::Do(a);
        let mut all = vec![
            (Icon::Computer, t("search.programs"), Act::Programs),
            (Icon::Gear, t("tray.settings"), go(crate::pages::Action::Settings(crate::settings_window::Section::General))),
            (Icon::Lock, t("top.lock"), go(crate::pages::Action::Control(crate::control::Do::Lock))),
        ];
        if self.known.can_sleep {
            all.push((Icon::Moon, t("top.sleep"), go(crate::pages::Action::Control(crate::control::Do::Sleep))));
        }
        all.extend([End::Leave, End::Restart, End::Off].map(|e| (super::end_icon(e), e.label(), Act::Sure(e))));
        all
    }

    /// How the chosen name goes on after what is typed; None: it does not begin with that.
    fn rest(&self) -> Option<String> {
        // (what is made of the typed words is no name)
        let i = self.items.get(self.at).filter(|i| self.more.is_none() && !self.typed.is_empty() && !matches!(i.act, Act::Web(_) | Act::Ask(_) | Act::Order(_) | Act::Copy(_) | Act::Url(_) | Act::Learn(..)))?;
        let (title, n) = (i.title.as_str(), self.typed.chars().count());
        let begins: String = title.chars().take(n).collect();
        let rest: String = title.chars().skip(n).collect();
        (!rest.is_empty() && super::rank::plain(&begins) == super::rank::plain(&self.typed)).then_some(rest)
    }

    /// The plate as it is now.
    pub fn plate(&self) -> Rect {
        Rect::new(AROUND, AROUND, WIDE, self.high.0)
    }

    fn enter(&mut self, second: bool) -> Option<Out> {
        let (act, of) = match &self.more {
            Some(m) => (m.all.get(m.at)?.2.clone(), m.of.clone()),
            None => {
                let late = self.before.take().filter(|(_, t)| !self.chose && self.peek.is_none() && t.elapsed() < SEEN).map(|(i, _)| i);
                let i = late.or_else(|| self.items.get(self.at).cloned())?;
                // (nothing is forgotten that way)
                let other = || more(&i, &self.known).get(1).map(|a| a.2.clone()).filter(|a| !matches!(a, Act::Unlearn(_) | Act::Name));
                (if second && !matches!(i.act, Act::Sure(_)) { other()? } else { i.act.clone() }, i)
            }
        };
        self.take(act, of)
    }

    fn take(&mut self, act: Act, of: Item) -> Option<Out> {
        match act {
            // (it is asked first, also when someone presses Enter twice)
            Act::Sure(_) => self.list_more(of),
            Act::Back => (self.more, self.dirty) = (None, true),
            Act::Peek(_) => {
                self.more = None;
                self.look_into();
            }
            act => return Some(Out::Do(act, of.key)),
        }
        None
    }

    fn list_more(&mut self, of: Item) {
        self.more = Some(More { all: more(&of, &self.known), of, since: Instant::now(), at: 0 });
        (self.dirty, self.chose) = (true, true);
    }

    fn open_more(&mut self) {
        if let Some(i) = self.items.get(self.at) {
            let mut all = more(i, &self.known);
            // (two words may mean the same: the one that was typed is meant)
            for a in &mut all {
                if let Act::Unlearn(w) = &mut a.2 {
                    if let Some(s) = short::said(&self.typed, w, &self.known) {
                        *w = s.into();
                    }
                }
            }
            // (one of those that are used often)
            if self.typed.trim().is_empty() && !self.all {
                all.push((t("search.forget"), Icon::Close, Act::Forget(i.key.clone())));
            }
            self.more = Some(More { of: i.clone(), since: Instant::now(), all, at: 0 });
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
            Key::Named(NamedKey::ArrowDown | NamedKey::ArrowUp) if n > 0 => {
                self.choose((at + if *key == Key::Named(NamedKey::ArrowDown) { 1 } else { n - 1 }) % n);
                self.by_key = true;
                if self.scrolls() {
                    self.follow();
                }
                // (a look goes on to the next one)
                if self.peek.is_some() {
                    self.look_into();
                }
            }
            Key::Named(NamedKey::Space | NamedKey::Escape) if self.peek.is_some() => self.peek = None,
            Key::Named(NamedKey::Space) if m.is_empty() && self.by_key && self.file().is_some() => self.look_into(),
            Key::Named(k @ (NamedKey::PageDown | NamedKey::PageUp | NamedKey::Home | NamedKey::End)) if self.scrolls() && n > 0 => {
                self.choose(match k {
                    NamedKey::PageDown => (at + ROWS - 1).min(n - 1),
                    NamedKey::PageUp => (at + 1).saturating_sub(ROWS),
                    NamedKey::Home => 0,
                    _ => n - 1,
                });
                self.follow();
            }
            Key::Named(NamedKey::Space) if self.ignores_space() => {}
            Key::Named(NamedKey::Escape) if self.scrolls() => self.list_all(false, e, now),
            Key::Named(NamedKey::Escape) if self.naming.is_some() => self.unname(e, now),
            Key::Named(NamedKey::Tab) if self.naming.is_some() => {}
            Key::Named(NamedKey::Tab) => match self.peek.take().map_or(self.more.take(), |_| None) {
                Some(_) => {}
                None => self.open_more(),
            },
            // (what is offered to go on with is taken as it is)
            Key::Named(NamedKey::ArrowRight | NamedKey::End) if m.is_empty() && self.field.at_end() && !self.field.runs_left() && self.rest().is_some() => {
                let all = self.items.get(self.at).map(|i| i.title.clone()).unwrap_or_default();
                self.field.set_text(&all, e);
                self.look(now);
            }
            Key::Named(NamedKey::Enter) => {
                let out = self.enter(m.control_key());
                return self.named(out, e, now);
            }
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

    /// To give something a short word needs no one else.
    fn named(&mut self, out: Option<Out>, e: &mut TextEngine, now: &Now) -> Option<Out> {
        if let Some(Out::Do(Act::Programs, _)) = out {
            self.list_all(true, e, now);
            return None;
        }
        if let Some(Out::Do(Act::Name, _)) = out {
            let of = self.more.as_ref().map(|m| m.of.clone()).or_else(|| self.items.get(self.at).cloned());
            self.name(of, e, now);
            return None;
        }
        out
    }

    /// Text from an input method.
    pub fn insert(&mut self, text: &str, e: &mut TextEngine, now: &Now) {
        self.field.insert(text, e);
        self.look(now);
    }

    /// The pointer chooses only when it moves: what comes to lie under it does not.
    pub fn moved(&mut self, at: Option<(f32, f32)>) {
        let was = std::mem::replace(&mut self.pointer, at);
        // (and not at first: the window came to it; nor what ends the session: that takes a click, or the
        // arrow keys, so that Enter never does it by accident)
        self.dirty |= was.and_then(|(x, y)| self.line_at(x, y)) != at.and_then(|(x, y)| self.line_at(x, y));
        if let Some(i) = at.filter(|_| was.is_some() && was != at).and_then(|(x, y)| self.act_at(x, y)).filter(|(i, a)| *i < BUTTONS && *i != self.chosen() && !is_final(a)).map(|(i, _)| i) {
            self.choose(i);
            self.by_key = false;
        }
    }

    fn line_at(&self, x: f32, y: f32) -> Option<usize> {
        hit_at(&self.hits, x, y).filter(|h| h.rect.contains(x, y)).map(|h| h.action(x, y))
    }

    /// The line there, and what a click on it does.
    fn act_at(&self, x: f32, y: f32) -> Option<(usize, Act)> {
        let i = self.line_at(x, y)?;
        if let Some(n) = i.checked_sub(BUTTONS) {
            return self.bar().get(n).map(|b| (i, b.2.clone()));
        }
        let act = match &self.more {
            Some(m) => &m.all.get(i)?.2,
            None => &self.items.get(i)?.act,
        };
        Some((i, act.clone()))
    }

    pub fn press(&mut self) {
        self.pressed = self.pointer.and_then(|(x, y)| self.act_at(x, y)).map(|(_, a)| (a, Instant::now()));
    }

    pub fn release(&mut self, e: &mut TextEngine, now: &Now) -> Option<Out> {
        let out = self.let_go();
        self.named(out, e, now)
    }

    fn let_go(&mut self) -> Option<Out> {
        let (was, at) = self.pressed.take()?;
        if is_final(&was) && self.more.as_ref().is_none_or(|m| at < m.since + THINKS) {
            return None;
        }
        if self.scrolls() && self.listed.is_some_and(|t| at < t + THINKS) {
            return None;
        }
        // (nor does the second half of the click that opened a look open the file)
        if self.peek.as_ref().is_some_and(|p| at < p.2 + THINKS) {
            return None;
        }
        let (x, y) = self.pointer?;
        // (something else may have come to lie there meanwhile)
        let (i, _) = self.act_at(x, y).filter(|(_, a)| *a == was)?;
        if let Some(b) = i.checked_sub(BUTTONS).and_then(|n| self.bar().into_iter().nth(n)) {
            let of = Item { key: String::new(), title: b.1.into(), about: String::new(), kind: "", sign: Sign::Icon(b.0), act: b.2.clone() };
            return self.take(b.2, of);
        }
        self.choose(i);
        self.enter(false)
    }

    /// The other button: what else can be done with it.
    pub fn other(&mut self) {
        if let Some(i) = self.pointer.and_then(|(x, y)| self.line_at(x, y)).filter(|i| self.more.is_none() && self.peek.is_none() && self.naming.is_none() && *i < BUTTONS) {
            self.choose(i);
            self.open_more();
        }
    }

    /// True: it moves, and is to be drawn again.
    pub fn step(&mut self, now: Instant, still: bool) -> bool {
        let dt = self.stepped.map_or(1.0 / 60.0, |t| (now - t).as_secs_f32()).clamp(0.001, 0.05);
        let scroll = if self.all { self.first as f32 * LINE } else { 0.0 };
        let (high, mark) = (self.height(), self.line(self.chosen()) - if self.scrolls() { scroll } else { 0.0 });
        if still {
            let news = self.high.0 != high || self.mark.0 != mark || self.scroll.0 != scroll;
            (self.high, self.mark, self.scroll) = (Moves(high, 0.0), Moves(mark, 0.0), Moves(scroll, 0.0));
            return news;
        }
        let moves = self.high.step(high, GROWS, dt) | self.mark.step(mark, MARKS, dt) | self.scroll.step(scroll, MARKS, dt);
        self.stepped = moves.then_some(now);
        moves
    }

    pub fn draw(&mut self, p: &mut Painter, th: &Theme, now: Instant) -> (f32, f32, f32, f32) {
        self.dirty = false;
        let m = self.plate();
        p.clear((0.0, 0.0, SIZE.0, SIZE.1));
        theme::liquid(p, th, (m.x, m.y, m.w, m.h), 26.0, self.glass.as_ref().map(|g| (&*g.0, g.1)));
        let mut ui = Ui::new(p, th, 1.0, self.pointer);
        ui.p.icon(Icon::Search, m.x + 22.0, m.y + 22.0, 22.0, th.dim, 1.0);
        let chosen = self.items.get(self.at).filter(|_| !self.typed.trim().is_empty()).cloned();
        let field = Rect::new(m.x + 58.0, m.y + 12.0, m.w - 58.0 - if chosen.is_some() { 66.0 } else { 22.0 }, HEAD - 24.0);
        self.field.draw(&mut Ui::<usize>::new(ui.p, &field_theme(th), 1.0, None), field, now);
        if let Some(i) = &chosen {
            self.draw_rest(&mut ui, i, field);
            self.draw_sign(&mut ui, i, Rect::new(m.x + m.w - 52.0, m.y + (HEAD - 32.0) / 2.0, 32.0, 32.0), th.text);
        }
        ui.hits.clear();
        if m.h > HEAD + 2.0 {
            // (only what the plate reaches to is to be seen)
            ui.p.push_clip(m.x, m.y + HEAD, m.w, (m.h - HEAD).max(0.0), 0.0);
            ui.p.round_rect(m.x + 1.0, m.y + HEAD - 5.0, m.w - 2.0, 1.0, 0.0, th.text, 0.08);
            if self.head() > HEAD {
                let (icon, s) = match &self.more {
                    _ if self.peek.is_some() => {
                        let about = self.peek.as_ref().and_then(|p| p.1.as_ref()).map_or("", |p| &p.about);
                        let name = self.items.get(self.at).map_or("", |i| &i.title);
                        (Icon::Eye(true), if about.is_empty() { name.into() } else { format!("{name}  ·  {about}") })
                    }
                    _ if self.naming.is_some() => (Icon::Pen, self.naming.as_ref().map(|i| tf("search.word_for", &[("name", &i.title)])).unwrap_or_default()),
                    Some(m) if matches!(m.of.act, Act::Uninstall(_)) => {
                        (Icon::Info, format!("{}{}", tf("search.remove_sure", &[("name", &m.of.title)]), if m.of.about.is_empty() { String::new() } else { format!("  ·  {}", m.of.about) }))
                    }
                    Some(m) if matches!(m.of.act, Act::Sure(_)) => (Icon::Info, format!("{}? {}", m.of.title, t("top.save_first"))),
                    Some(m) => (Icon::ChevronLeft, m.of.title.clone()),
                    None if self.all => (Icon::Computer, t("search.programs").into()),
                    None => (Icon::Again, t("search.often").into()),
                };
                // (what limits the list stands on a block)
                let c = match th.blocks.filter(|_| self.scrolls()) {
                    Some(b) => {
                        let w = ui.p.text_width(&s, 8.5, true) + 31.0;
                        ui.p.round_rect(m.x + 14.0, m.y + HEAD + 3.5, w, 22.0, 11.0, b.control.fill, 1.0);
                        b.control.text
                    }
                    None => th.dim,
                };
                ui.p.icon(icon, m.x + 21.0, m.y + HEAD + 9.0, 11.0, c, 1.0);
                ui.label(&s, m.x + 37.0, m.y + HEAD + 14.5, 8.5, true, c, Some(m.w - 60.0), Align::Left);
            }
            let (mark, off_now) = (mark_of(th), self.off());
            // (a line has the mark's colours once most of the mark is there)
            let on = |i: usize| (self.line(i) - if self.scrolls() { off_now } else { 0.0 } - self.mark.0).abs() < LINE / 2.0;
            // (the lines go away below what stands above them)
            let (top, off) = (m.y + self.head(), self.off());
            let end = if self.scrolls() { (top + ROWS as f32 * LINE).min(m.y + m.h) } else { m.y + m.h };
            ui.p.push_clip(m.x, top, m.w, (end - top).max(0.0), 0.0);
            if self.lines() > 0 && self.peek.is_none() {
                ui.p.round_rect(m.x + PAD, m.y + self.mark.0 + 1.0, m.w - 2.0 * PAD, LINE - 2.0, 13.0, mark.0, mark.1);
            }
            match &self.more {
                _ if self.peek.is_some() => self.draw_peek(&mut ui, Rect::new(m.x + PAD, m.y + self.head(), m.w - 2.0 * PAD, PEEK)),
                Some(o) => {
                    for (i, (name, icon, _)) in o.all.iter().enumerate() {
                        let r = Rect::new(m.x + PAD, m.y + self.line(i), m.w - 2.0 * PAD, LINE);
                        let c = if i == o.at && on(i) { mark.2.text } else { th.text };
                        ui.p.icon(*icon, r.x + 14.0, r.y + LINE / 2.0 - 9.0, 18.0, c, 0.9);
                        ui.name(name, r.x + 48.0, r.y + LINE / 2.0, 10.5, c, r.w - 62.0);
                        ui.click(r, name, i);
                    }
                }
                None => {
                    for (i, one) in self.items.iter().enumerate() {
                        let r = Rect::new(m.x + PAD, m.y + self.line(i) - off, m.w - 2.0 * PAD, LINE);
                        if r.y + LINE <= top + 0.5 || r.y >= end - 0.5 {
                            continue;
                        }
                        // (the last two are no results)
                        if i > 0 && matches!(one.act, Act::Web(_)) {
                            ui.p.round_rect(r.x + 12.0, r.y - 0.5, r.w - 24.0, 1.0, 0.0, th.text, 0.07);
                        }
                        self.draw_item(&mut ui, one, r, i == self.at, if i == self.at && on(i) { (mark.2.text, mark.2.dim) } else { (th.text, th.dim) });
                        let y = r.y.max(top);
                        ui.click(Rect::new(r.x, y, r.w, (r.y + LINE).min(end) - y), &one.title, i);
                    }
                }
            }
            if self.scrolls() && self.lines() > ROWS {
                let (h, n) = (ROWS as f32 * LINE - 8.0, self.lines() as f32);
                let long = h * ROWS as f32 / n;
                ui.p.round_rect(m.x + m.w - 7.0, top + 4.0 + (h - long) * off / ((n - ROWS as f32) * LINE), 3.0, long, 1.5, th.text, 0.25);
            }
            if self.is_plain() {
                self.draw_bar(&mut ui, m);
            }
            ui.p.pop_clip();
            ui.p.pop_clip();
        }
        self.hits = ui.hits;
        (0.0, 0.0, SIZE.0, SIZE.1)
    }

    /// Behind what is typed: how the name goes on, or what is chosen.
    fn draw_rest(&self, ui: &mut Ui<usize>, i: &Item, field: Rect) {
        // (letters that run to the left have their end elsewhere)
        if !self.field.at_end() || self.field.runs_left() {
            return;
        }
        let th = *ui.theme;
        let s = match self.rest() {
            Some(rest) => rest,
            None if i.kind == answers::label() => format!(" {}", if i.title.starts_with('=') { i.title.clone() } else { format!("= {}", i.title) }),
            None if matches!(i.act, Act::Web(_) | Act::Ask(_) | Act::Learn(..)) => return,
            None => format!(" — {}", i.title),
        };
        let from = field.x + ui.p.text_width(&self.typed, LARGE, false) + if self.typed.ends_with(' ') { 5.0 } else { 0.0 };
        let room = field.x + field.w - from;
        if room > 30.0 {
            ui.label(&s, from, field.y + field.h / 2.0, LARGE, false, th.dim, Some(room), Align::Left);
        }
    }

    /// A look into the chosen file; a click opens it.
    #[inline(never)]
    fn draw_peek(&self, ui: &mut Ui<usize>, r: Rect) {
        let th = *ui.theme;
        let Some((_, p, _)) = &self.peek else { return };
        ui.p.round_rect(r.x, r.y, r.w, r.h, 14.0, th.text, 0.05);
        ui.click(r, t("notify.open"), self.at);
        // (until it is there nothing is said: mostly that takes no time)
        let Some(p) = p else { return };
        if let Some(pic) = &p.picture {
            // (never larger than it is on the screen)
            let (w, h) = (pic.width() as f32, pic.height() as f32);
            let k = ((r.w - 24.0) / w).min((r.h - 24.0) / h).min(1.0 / ui.p.scale);
            let (w, h) = (w * k, h * k);
            ui.p.picture(pic, r.x + (r.w - w) / 2.0, r.y + (r.h - h) / 2.0, w, h, 8.0, 1.0);
        } else if p.text.is_empty() {
            ui.label(t("search.no_preview"), r.x + r.w / 2.0, r.y + r.h / 2.0, 10.0, false, th.dim, Some(r.w - 40.0), Align::Center);
        }
        const STEP: f32 = 13.4;
        for (i, l) in p.text.iter().enumerate().take(((r.h - 24.0) / STEP) as usize) {
            // (the end of a long line is not to be seen; its beginning is what it is for)
            let mut end = l.chars().count().min(130);
            while end > 8 && ui.p.text_width(&l.chars().take(end).collect::<String>(), 8.5, false) > r.w - 28.0 {
                end -= 1 + end / 12;
            }
            let shown: String = l.chars().take(end).collect();
            ui.label(&shown, r.x + 14.0, r.y + 12.0 + STEP * (i as f32 + 0.5), 8.5, false, th.text, None, Align::Left);
        }
    }

    // (put into `draw` as one, the compiler of 2026 runs out of memory over it: LLVM, with thin LTO)
    #[inline(never)]
    fn draw_sign(&self, ui: &mut Ui<usize>, i: &Item, r: Rect, text: Rgb) {
        let (th, mx, my) = (*ui.theme, r.x + r.w / 2.0, r.y + r.h / 2.0);
        let plain = |ui: &mut Ui<usize>, icon, c, a: f32| ui.p.icon(icon, mx - r.w * 0.32, my - r.w * 0.32, r.w * 0.64, c, a);
        match &i.sign {
            Sign::Of(k) => match self.icons.get(k) {
                Some(Some(a)) => ui.p.sticker(a.at(r.w * ui.p.scale), r.x, r.y, r.w, 1.0),
                Some(None) => plain(ui, if matches!(i.act, Act::File(_)) { Icon::Clipboard } else { Icon::Computer }, text, 0.7),
                None => ui.p.round_rect(r.x + 2.0, r.y + 2.0, r.w - 4.0, r.h - 4.0, r.w * 0.24, text, 0.08),
            },
            Sign::Icon(s) => plain(ui, *s, if matches!(i.act, Act::Copy(_)) && text == th.text { th.accents.tasks } else { text }, if matches!(i.act, Act::Web(_) | Act::Ask(_)) { 0.55 } else { 0.85 }),
        }
    }

    #[inline(never)]
    fn draw_item(&self, ui: &mut Ui<usize>, i: &Item, r: Rect, chosen: bool, (text, dim): (Rgb, Rgb)) {
        let cy = r.y + LINE / 2.0;
        self.draw_sign(ui, i, Rect::new(r.x + 10.0, cy - 14.0, 28.0, 28.0), text);
        // at the right: for the chosen one what Enter does, for the others where it is from
        let mut right = r.x + r.w - 14.0;
        if chosen {
            let all = more(i, &self.known);
            if self.by_key && matches!(i.act, Act::File(_)) {
                right = draw_key(ui, t("search.space"), t("search.preview"), right, cy, (text, dim));
            }
            if all.len() > 1 && self.naming.is_none() {
                right = draw_key(ui, "Tab", t("search.more"), right, cy, (text, dim));
            }
            if let Some(first) = all.first().filter(|_| !matches!(i.act, Act::Sure(_))) {
                right = draw_key(ui, "Enter", first.0, right, cy, (text, dim));
            }
        } else {
            let from = match &i.act {
                Act::File(_) if i.kind == t("search.inside") => i.kind.to_string(),
                Act::File(p) => p.parent().and_then(|d| d.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
                Act::Window(_) => i.kind.to_string(),
                // (when it is due)
                Act::Do(Action::Tasks(_)) if !i.about.is_empty() => i.about.clone(),
                Act::Open(_) | Act::Web(_) | Act::Ask(_) => String::new(),
                _ => i.kind.to_string(),
            };
            let room = r.w * 0.3;
            let size = ui.readable(&from, 8.5, false, room);
            right -= ui.label(&from, right, cy, size, false, dim, Some(room), Align::Right) + 14.0;
        }
        let (x, w) = (r.x + 50.0, right - r.x - 50.0);
        // (where the chosen one lies, in full)
        let two = !i.about.is_empty() && (chosen || i.kind == answers::label());
        let y = if two { cy - 8.0 } else { cy };
        let size = ui.readable(&i.title, 11.0, chosen, w);
        ui.label(&i.title, x, y, size, chosen, text, Some(w), Align::Left);
        if two {
            let size = ui.readable(&i.about, 8.0, false, w);
            ui.label(&i.about, x, cy + 10.0, size, false, dim, Some(w), Align::Left);
        }
    }

    fn draw_bar(&self, ui: &mut Ui<usize>, m: Rect) {
        let (th, y) = (*ui.theme, m.y + self.line(self.lines()));
        let cy = y + BAR / 2.0 + 1.0;
        if self.lines() > 0 {
            ui.p.round_rect(m.x + PAD, y + 1.0, m.w - 2.0 * PAD, 1.0, 0.5, th.text, 0.10);
        }
        let all = self.bar();
        let n = all.len();
        let mut told = None;
        for (i, (icon, label, _)) in all.into_iter().enumerate() {
            if i == 0 {
                let r = Rect::new(m.x + 14.0, cy - 16.0, ui.p.text_width(label, 9.5, true) + 48.0, 32.0);
                ui.p.round_rect(r.x, r.y, r.w, r.h, 16.0, if ui.hovered(r) { th.control_hover } else { th.control }, 0.8);
                for d in 0..9 {
                    ui.p.circle(r.x + 15.0 + 5.0 * (d % 3) as f32, cy + 5.0 * (d / 3 - 1) as f32, 1.6, th.text, 0.9);
                }
                ui.label(label, r.x + 36.0, cy, 9.5, true, th.text, None, Align::Left);
                ui.click(r, label, BUTTONS);
                continue;
            }
            let r = Rect::new(m.x + m.w - 14.0 - 32.0 - (n - 1 - i) as f32 * 38.0, cy - 16.0, 32.0, 32.0);
            if ui.hovered(r) {
                told = Some((label, r));
                ui.p.circle(r.x + 16.0, cy, 16.0, th.control_hover, 0.9);
            }
            ui.p.icon(icon, r.x + 8.0, cy - 8.0, 16.0, th.text, 0.85);
            ui.click(r, label, BUTTONS + i);
        }
        // (what the sign under the pointer means)
        if let Some((label, _)) = told {
            ui.label(label, m.x + m.w - 14.0 - 38.0 * (n - 1) as f32 - 8.0, cy, 9.0, false, th.dim, Some(200.0), Align::Right);
        }
    }
}

/// What a key does, and the key, up to `right`. Returns where there is room again.
pub fn draw_key<A>(ui: &mut Ui<A>, key: &str, what: &str, right: f32, cy: f32, (text, dim): (Rgb, Rgb)) -> f32 {
    let w = ui.p.text_width(key, 7.0, true) + 11.0;
    let x = right - w;
    ui.p.frame(x, cy - 8.5, w, 17.0, 5.0, 1.0, text, 0.28);
    ui.label(key, x + w / 2.0, cy, 7.0, true, dim, None, Align::Center);
    x - 6.0 - ui.label(what, x - 6.0, cy, 8.5, false, dim, None, Align::Right) - 14.0
}

#[cfg(test)]
pub mod tests {
    use tiny_skia::Pixmap;
    use super::*;
    use crate::i18n::{self, Lang};
    use crate::pages::PageId;
    use crate::search::{Recent, Window};
    use crate::shell::Program;

    pub fn known() -> Known {
        let app = |name: &str| Program { key: format!("file:C:\\Apps\\{}.exe", name.to_lowercase().replace(' ', "")), name: name.into(), icon: None };
        Known {
            apps: ["Visual Studio Code", "Spotify", "Paint", "Word", "Microsoft Excel", "Settings", "Notepad"].map(app).into(),
            windows: vec![Window { id: 7, program: "file:C:\\Apps\\word.exe".into(), name: "Word".into(), title: "Report for March - Word".into() }],
            recent: vec![Recent { title: "report march.docx".into(), file: "C:/Files/report march.docx".into() }],
            tasks: Vec::new(), pages: vec![PageId::Music, PageId::Weather], can_sleep: true, dock: true, outside: true, words: Default::default(), inside: false, pins: vec!["file:C:\\Apps\\spotify.exe".into()],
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

    /// The to-do list is found, too: open ones first, with what can be done with them.
    #[test]
    fn finds_tasks() {
        let mut list = crate::tasks::Tasks::default();
        let now = Instant::now();
        let old = list.save(now, TIME, None, "Invoice for the plumber", None, None);
        list.set_done(now, TIME - 5.0 * 86400.0, old, true);
        let open = list.save(now, TIME, None, "Send the invoice to Mira", None, Some(TIME + 60.0));
        let mut r = Run::new();
        r.v.known.tasks = list.all().to_vec();
        let edit = |id| Act::Do(Action::Tasks(crate::pages::tasks::Do::Edit(id)));
        for s in ["invoice", "invioce"] {
            r.typed(s);
            assert_eq!(r.v.items.iter().take(2).map(|i| i.act.clone()).collect::<Vec<_>>(), [edit(open), edit(old)], "{s}: {:?}", r.titles());
        }
        assert!(!r.v.items[0].about.is_empty());
        picture(&mut r, "tasks", theme::all()[0].1);
        let acts = |r: &Run, i: usize| more(&r.v.items[i], &r.v.known).into_iter().map(|a| a.2).collect::<Vec<_>>();
        assert_eq!(acts(&r, 0), [edit(open), Act::Do(Action::TaskDone(open, true)), Act::Do(Action::FocusOn(open))]);
        assert_eq!(acts(&r, 1), [edit(old), Act::Do(Action::TaskDone(old, false))]);
        assert!(matches!(r.press(NamedKey::Enter, PLAIN), Some(Out::Do(a, k)) if a == edit(open) && k.is_empty()));
    }

    /// Files come later: below what is there, and only for what is typed now.
    #[test]
    fn nothing_moves_when_files_come() {
        let mut r = Run::new();
        r.typed("report");
        let (n, wanted) = r.v.wants_files().unwrap();
        assert!(wanted == "report" && r.v.wants_files().is_none());
        let before: Vec<String> = r.titles().into_iter().map(String::from).collect();
        let files: Vec<PathBuf> = ["C:/Files/report march.docx", "D:/old/report.pdf", "D:/old/reports"].map(PathBuf::from).into();
        with(&r.used, |now| r.v.set_files(n - 1, files.clone(), false, now));
        assert_eq!(r.titles(), before, "too late");
        r.v.choose(1);
        let chosen = r.v.items[1].act.clone();
        with(&r.used, |now| r.v.set_files(n, files, false, now));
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
        assert_eq!(r.v.chosen(), all.len() - 1, "from the first one up to the last");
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

    /// What the field offers to go on with, and Right takes it.
    #[test]
    fn it_goes_on_by_itself() {
        let mut r = Run::new();
        r.typed("spo");
        assert_eq!(r.v.rest().as_deref(), Some("tify"));
        r.press(NamedKey::ArrowRight, PLAIN);
        assert_eq!((r.v.typed(), r.v.rest()), ("Spotify", None));
        r.typed("vsc");
        assert_eq!(r.v.rest(), None, "that is no beginning");
        r.press(NamedKey::ArrowRight, PLAIN);
        assert_eq!(r.v.typed(), "vsc");
        // our own sentences are no names
        r.typed("search t");
        assert_eq!(r.v.rest(), None);
        // letters that run to the left
        r.v.known.apps.push(Program { key: "file:x".into(), name: "الحاسبة".into(), icon: None });
        r.typed("الحا");
        // (which way they run is known once they were drawn)
        let mut pm = tiny_skia::Pixmap::new(SIZE.0 as u32, SIZE.1 as u32).unwrap();
        r.v.draw(&mut Painter::new(pm.as_mut(), 1.0, &mut r.e), &Theme::dark(), Instant::now());
        assert!(r.v.rest().is_some() && r.v.field.runs_left());
        r.press(NamedKey::ArrowRight, PLAIN);
        assert_eq!(r.v.typed(), "الحا");
        // not while the caret is somewhere else
        r.typed("spo");
        r.press(NamedKey::ArrowLeft, PLAIN);
        assert!(!r.v.field.at_end());
        r.press(NamedKey::ArrowRight, PLAIN);
        assert_eq!(r.v.typed(), "spo", "only back to the end");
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
        assert!(matches!(with(&r.used, |n| r.v.release(&mut r.e, n)), Some(Out::Do(a, _)) if a == want));
        // something else lies there when the button is let go
        r.v.press();
        r.v.items.insert(0, r.v.items[5].clone());
        assert_eq!(with(&r.used, |n| r.v.release(&mut r.e, n)), None);
    }

    /// The ways to end the session ask first, whoever presses what.
    #[test]
    fn ending_asks_first() {
        let mut r = Run::new();
        r.typed("shut down");
        assert_eq!(r.v.items[0].act, Act::Sure(End::Off));
        // Enter, and Enter again: nothing happens
        assert_eq!([r.press(NamedKey::Enter, PLAIN), r.press(NamedKey::Enter, PLAIN)], [None, None]);
        assert!(r.v.more.is_none());
        r.press(NamedKey::Enter, PLAIN);
        r.press(NamedKey::ArrowDown, PLAIN);
        assert!(matches!(r.press(NamedKey::Enter, PLAIN), Some(Out::Do(Act::End(End::Off), _))));
        assert_eq!(r.press(NamedKey::Escape, PLAIN), None);
        assert_eq!(r.press(NamedKey::Enter, ModifiersState::CONTROL), None, "nor with Ctrl");
        // the same with the pointer, on the buttons that are there before something is typed
        r.press(NamedKey::Escape, PLAIN);
        r.typed("");
        let click = |r: &mut Run, n: usize| {
            r.v.step(Instant::now(), true);
            let mut pm = tiny_skia::Pixmap::new(SIZE.0 as u32, SIZE.1 as u32).unwrap();
            r.v.draw(&mut Painter::new(pm.as_mut(), 1.0, &mut r.e), &Theme::dark(), Instant::now());
            let at = r.v.hits.iter().find(|h| h.action(0.0, 0.0) == n).map(|h| (h.rect.x + h.rect.w / 2.0, h.rect.y + h.rect.h / 2.0)).unwrap();
            assert!(at.1 < r.v.plate().y + r.v.plate().h);
            r.v.moved(Some(at));
            r.v.press();
            with(&r.used, |n| r.v.release(&mut r.e, n))
        };
        let last = r.v.bar().len() - 1;
        assert_eq!(click(&mut r, BUTTONS + last), None);
        assert!(r.v.more.as_ref().is_some_and(|m| m.all[1].2 == Act::End(End::Off)));
        // the second half of a double click is no answer; and the pointer alone chooses none
        assert_eq!(click(&mut r, 1), None);
        assert_eq!(r.v.chosen(), 0);
        assert_eq!(r.press(NamedKey::Enter, PLAIN), None);
        assert!(r.v.more.is_none(), "Enter took what does nothing");
        assert_eq!(click(&mut r, BUTTONS + last), None);
        r.v.more.as_mut().unwrap().since -= THINKS;
        assert!(matches!(click(&mut r, 1), Some(Out::Do(Act::End(End::Off), k)) if k.is_empty()));
        r.press(NamedKey::Escape, PLAIN);
        assert_eq!(click(&mut r, BUTTONS), None);
        assert!(r.v.all, "all programs");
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

    fn picture(r: &mut Run, name: &str, th: Theme) {
        r.v.step(Instant::now(), true);
        let mut pm = tiny_skia::Pixmap::new(SIZE.0 as u32 * 2, SIZE.1 as u32 * 2).unwrap();
        r.v.draw(&mut Painter::new(pm.as_mut(), 2.0, &mut r.e), &th, Instant::now());
        assert!(r.v.plate().h + 2.0 * AROUND <= SIZE.1, "{name}: {}", r.v.plate().h);
        if let Some(d) = std::env::var_os("UI_GALLERY").map(PathBuf::from) {
            pm.save_png(d.join(format!("search-{name}.png"))).unwrap();
        }
    }

    /// All programs, with the wheel and with the keys.
    #[test]
    fn all_programs_from_a_to_z() {
        let mut r = Run::new();
        r.v.known.apps = (0..60).map(|i| Program { key: format!("file:{i}"), name: format!("Program {i:02}"), icon: None }).collect();
        r.typed("all programs");
        assert_eq!((r.v.items[0].act.clone(), r.press(NamedKey::Enter, PLAIN)), (Act::Programs, None));
        assert!(r.v.all && r.v.typed().is_empty() && r.v.items.len() == 60 && r.v.wants_files().is_none());
        assert!(r.v.wants_icons().len() < 20, "only those that are near");
        picture(&mut r, "all", Theme::dark());
        assert_eq!(r.v.hits.len(), ROWS, "only lines that can be read");
        // the chosen one is always to be seen
        let seen = |r: &Run| (r.v.first..r.v.first + ROWS).contains(&r.v.at);
        for k in [NamedKey::ArrowDown, NamedKey::PageDown, NamedKey::PageDown, NamedKey::ArrowUp, NamedKey::End, NamedKey::ArrowDown, NamedKey::ArrowUp, NamedKey::PageUp, NamedKey::Home] {
            r.press(k, PLAIN);
            assert!(seen(&r), "{k:?}: {} from {}", r.v.at, r.v.first);
        }
        assert_eq!((r.v.at, r.v.first), (0, 0));
        r.press(NamedKey::ArrowUp, PLAIN);
        assert_eq!((r.v.at, r.v.first), (59, 50), "round and round");
        // the wheel stops at both ends, and a click opens what is there
        r.v.wheel(-500.0);
        assert_eq!(r.v.first, 0);
        r.v.wheel(3.5);
        r.v.wheel(0.5);
        assert_eq!(r.v.first, 4);
        picture(&mut r, "all-scrolled", Theme::light());
        let p = (AROUND + 100.0, AROUND + r.v.head() + 20.0);
        r.v.moved(Some((p.0 - 1.0, p.1)));
        r.v.moved(Some(p));
        assert_eq!((r.v.at, r.v.first), (4, 4));
        r.v.listed = Some(Instant::now());
        r.v.press();
        assert_eq!(with(&r.used, |n| r.v.release(&mut r.e, n)), None, "the second half of a double click");
        r.v.listed = None;
        r.v.press();
        assert_eq!(with(&r.used, |n| r.v.release(&mut r.e, n)), Some(Out::Do(Act::Open("file:4".into()), "file:4".into())));
        // names and other news come: nothing moves
        r.v.known.apps.insert(0, Program { key: "file:new".into(), name: "A new one".into(), icon: None });
        with(&r.used, |n| r.v.look(n));
        assert_eq!((r.v.items[r.v.at].title.as_str(), r.v.first), ("Program 04", 4));
        r.v.known.apps.remove(0);
        with(&r.used, |n| r.v.look(n));
        // the wheel takes the choice along; a blank does nothing
        r.v.wheel(20.0);
        assert_eq!((r.v.at, r.v.first), (24, 24));
        r.v.wheel(-20.0);
        assert_eq!((r.v.at, r.v.first), (13, 4));
        r.press(NamedKey::Space, PLAIN);
        assert!(r.v.all && r.v.typed().is_empty());
        for _ in 0..9 {
            r.press(NamedKey::ArrowUp, PLAIN);
        }
        // a short word for it: rather not
        with(&r.used, |n| r.v.name(r.v.items.get(4).cloned(), &mut r.e, n));
        r.typed("x");
        r.press(NamedKey::Escape, PLAIN);
        assert_eq!((r.v.at, r.v.first, r.v.all, r.v.naming.is_none()), (4, 4, true, true));
        // what else can be done with it, and back to the same place
        r.press(NamedKey::Tab, PLAIN);
        picture(&mut r, "all-more", Theme::dark());
        assert!(!r.v.more.as_ref().unwrap().all.iter().any(|a| matches!(a.2, Act::Forget(_))));
        r.press(NamedKey::Escape, PLAIN);
        assert_eq!((r.v.at, r.v.first, r.v.all), (4, 4, true));
        // fewer all at once
        r.v.known.apps.truncate(3);
        with(&r.used, |n| r.v.look(n));
        assert_eq!((r.v.items.len(), r.v.first), (3, 0));
        // someone types: everything is searched; and Esc goes back from the list
        r.typed("program 01");
        assert!(!r.v.all && r.v.items[0].title == "Program 01");
        r.typed("");
        with(&r.used, |n| r.v.list_all(true, &mut r.e, n));
        assert_eq!(r.press(NamedKey::Escape, PLAIN), None);
        assert!(!r.v.all && r.v.is_plain());
    }

    /// Those with the words in their texts come last, and push nothing away.
    #[test]
    fn found_by_what_is_in_them() {
        let mut r = Run::new();
        r.v.known.inside = true;
        r.typed("report");
        let n = r.v.wants_files().unwrap().0;
        let some = |a: &str, n: usize| (0..n).map(|i| PathBuf::from(format!("C:/{a}/{i}.txt"))).collect::<Vec<_>>();
        with(&r.used, |now| r.v.set_files(n, some("names", 20), false, now));
        let before: Vec<Act> = r.v.items.iter().map(|i| i.act.clone()).collect();
        with(&r.used, |now| r.v.set_files(n, [some("names", 1), some("texts", 20)].concat(), true, now));
        let after: Vec<Act> = r.v.items.iter().map(|i| i.act.clone()).collect();
        let end = before.len() - 2;
        assert_eq!(after[..end], before[..end]);
        assert_eq!(r.v.items.iter().filter(|i| i.kind == t("search.inside")).count(), 2);
        assert_eq!(after.len(), crate::search::MOST + 2);
        picture(&mut r, "inside", Theme::dark());
    }

    /// Someone presses Enter for what is there, and just then something else takes its place.
    #[test]
    fn enter_is_for_what_was_seen() {
        let mut r = Run::new();
        r.v.known.inside = true;
        r.typed("zzqqxx");
        let n = r.v.wants_files().unwrap().0;
        with(&r.used, |now| r.v.set_files(n, vec!["C:/Files/a.txt".into()], true, now));
        assert!(matches!(r.v.items[0].act, Act::File(_)));
        assert!(matches!(r.press(NamedKey::Enter, PLAIN), Some(Out::Do(Act::Web(_), _))));
        assert!(matches!(r.press(NamedKey::Enter, PLAIN), Some(Out::Do(Act::File(_), _))), "now it was seen");
        // few places left: the names have them
        let mut items = r.v.items.clone();
        items.truncate(1);
        items = (0..7).map(|_| items[0].clone()).collect();
        with_files(&mut items, &["C:/Files/b.txt".into()], Some(&["C:/Files/b.txt".into(), "C:/Files/c.txt".into()]));
        assert_eq!(items.len(), 8);
        assert_eq!(items[7].title, "b.txt");
        // Ctrl+Enter forgets no word
        r.v.known.words.insert("adr".into(), "text:1 Long Road".into());
        r.typed("adr");
        assert_eq!(r.press(NamedKey::Enter, ModifiersState::CONTROL), None);
    }

    #[test]
    fn a_look_into_a_file() {
        let mut r = Run::new();
        r.typed("report");
        let n = r.v.wants_files().unwrap().0;
        with(&r.used, |now| r.v.set_files(n, vec!["C:/Files/report.txt".into()], false, now));
        let i = r.v.items.iter().position(|i| matches!(i.act, Act::File(_))).unwrap();
        // the pointer chose it: Space is a letter
        r.v.choose(i);
        r.press(NamedKey::Space, PLAIN);
        assert!(r.v.peek.is_none());
        let n = r.v.wants_files().unwrap().0;
        with(&r.used, |now| r.v.set_files(n, vec!["C:/Files/report.txt".into()], false, now));
        r.v.choose(i - 1);
        r.press(NamedKey::ArrowDown, PLAIN);
        picture(&mut r, "chosen", Theme::dark());
        r.press(NamedKey::Space, PLAIN);
        let file = r.v.wants_peek().unwrap();
        assert!(r.v.wants_peek().is_none() && r.v.typed() == "report ", "the first one was a letter");
        let text = |s: &str| Peek { text: vec![s.into(); 40], about: "12 KB".into(), picture: None };
        r.v.set_peek(std::path::Path::new("C:/other"), text("x"));
        assert!(r.v.peek.as_ref().unwrap().1.is_none(), "of another one");
        r.v.set_peek(&file, text("The first line of a report that is a little longer than the window is wide, so that its end is not to be seen there; it goes on and on"));
        picture(&mut r, "peek", Theme::dark());
        // on to the next one; Enter opens; Esc goes back
        r.press(NamedKey::ArrowDown, PLAIN);
        assert_ne!(r.v.wants_peek(), Some(file));
        r.press(NamedKey::ArrowUp, PLAIN);
        let mut pic = tiny_skia::Pixmap::new(900, 600).unwrap();
        pic.fill(tiny_skia::Color::from_rgba8(70, 120, 190, 255));
        let file = r.v.wants_peek().unwrap();
        r.v.set_peek(&file, Peek { picture: Some(pic), ..Peek::default() });
        picture(&mut r, "peek-picture", Theme::light());
        assert!(matches!(r.press(NamedKey::Enter, PLAIN), Some(Out::Do(Act::File(f), _)) if f == file));
        r.press(NamedKey::Escape, PLAIN);
        assert!(r.v.peek.is_none() && r.v.typed() == "report ");
        // with Tab, too
        r.press(NamedKey::Tab, PLAIN);
        let at = r.v.more.as_ref().unwrap().all.iter().position(|a| matches!(a.2, Act::Peek(_))).unwrap();
        r.v.choose(at);
        assert_eq!(r.press(NamedKey::Enter, PLAIN), None);
        assert!(r.v.peek.is_some() && r.v.more.is_none());
        r.typed("reports");
        assert!(r.v.peek.is_none(), "something else is typed");
    }

    #[test]
    fn a_short_word_for_it() {
        let mut r = Run::new();
        r.typed("spotify");
        r.press(NamedKey::Tab, PLAIN);
        let last = r.v.lines() - 1;
        r.v.choose(last);
        assert_eq!(r.press(NamedKey::Enter, PLAIN), None);
        assert!(r.v.naming.is_some() && r.v.typed().is_empty() && r.v.items.is_empty());
        r.typed("no word");
        assert!(r.v.items.is_empty());
        r.typed("mu");
        picture(&mut r, "naming", Theme::dark());
        let to = "file:C:\\Apps\\spotify.exe";
        assert_eq!(r.press(NamedKey::Enter, PLAIN), Some(Out::Do(Act::Learn("mu".into(), to.into()), String::new())));
        r.v.known.words.insert("mu".into(), to.into());
        with(&r.used, |n| r.v.set_typed("mu", &mut r.e, n));
        assert!(r.v.naming.is_none() && r.v.items[0].act == Act::Open(to.into()), "{:?}", r.titles());
        assert!(more(&r.v.items[0], &r.v.known).iter().any(|a| a.2 == Act::Unlearn("mu".into())));
        // typed as a whole
        r.typed("gh = github.com");
        picture(&mut r, "learn", Theme::light());
        assert!(matches!(r.press(NamedKey::Enter, PLAIN), Some(Out::Do(Act::Learn(w, to), _)) if w == "gh" && to == "https://github.com"));
        // Esc: rather not
        r.typed("spotify");
        r.press(NamedKey::Tab, PLAIN);
        r.v.choose(0);
        r.v.more = None;
        with(&r.used, |n| r.v.name(r.v.items.first().cloned(), &mut r.e, n));
        assert_eq!(r.press(NamedKey::Escape, PLAIN), None);
        assert!(r.v.naming.is_none());
    }

    /// As with the ways to end: nothing goes without a clear yes.
    #[test]
    fn uninstalling_asks_first() {
        use crate::search::remove::{Found, How};
        let mut r = Run::new();
        r.typed("paint");
        let key = r.v.items[0].key.clone();
        let found = || Found { name: "Paint 5.1".into(), by: "Some Company".into(), how: How::Package("x".into()) };
        r.press(NamedKey::Tab, PLAIN);
        r.v.ask_removal("file:other", found());
        assert!(!r.v.more.as_ref().unwrap().all.iter().any(|a| is_final(&a.2)), "someone went on");
        r.v.ask_removal(&key, found());
        picture(&mut r, "remove", Theme::dark());
        assert_eq!(r.press(NamedKey::Enter, PLAIN), None);
        assert!(r.v.more.is_none(), "Enter alone goes back");
        r.v.ask_removal(&key, found());
        assert!(r.v.more.is_none(), "the answer came too late");
        r.press(NamedKey::Tab, PLAIN);
        r.v.ask_removal(&key, found());
        let at = (AROUND + 100.0, AROUND + r.v.line(1) + 20.0);
        picture(&mut r, "remove", Theme::dark());
        r.v.moved(Some((at.0 - 1.0, at.1)));
        r.v.moved(Some(at));
        assert_eq!(r.v.chosen(), 0, "the pointer only rests there");
        r.v.more.as_mut().unwrap().since = Instant::now();
        r.v.press();
        assert_eq!(with(&r.used, |n| r.v.release(&mut r.e, n)), None, "too soon to be an answer");
        r.press(NamedKey::ArrowDown, PLAIN);
        assert!(matches!(r.press(NamedKey::Enter, PLAIN), Some(Out::Do(Act::Uninstall(f), k)) if *f == found() && k.is_empty()));
    }

    /// Words can be read on the plate, on the chosen line and where they are marked, in every look; on
    /// glass over any wallpaper.
    #[test]
    fn can_be_read_on_the_mark() {
        let over = |a: Rgb, k: f32, b: Rgb| (a.0 * k + b.0 * (1.0 - k), a.1 * k + b.1 * (1.0 - k), a.2 * k + b.2 * (1.0 - k));
        for (name, th) in theme::all() {
            let glass = th.style.is_clear();
            for plate in if glass { crate::glass::PLAIN.map(|c| crate::glass::over_plain(c, &th)).to_vec() } else { vec![th.bg_bottom] } {
                let (rgb, a, b) = mark_of(&th);
                let row = over(rgb, a, plate);
                for (what, c, on) in [("title", b.text, row), ("less", b.dim, row), ("plain", th.text, plate), ("dim", th.dim, plate)] {
                    assert!(contrast(c, on) >= 4.5, "{name} {what}: {}", contrast(c, on));
                }
                let marked = over(theme::mark(&th), 130.0 / 255.0, plate);
                assert!(contrast(th.text, marked) >= 4.5, "{name} marked: {}", contrast(th.text, marked));
                assert!(contrast(field_theme(&th).accents.control, plate) >= 3.0, "{name} caret");
            }
        }
    }

    /// Pictures in every look, on glass with a wallpaper behind it:
    /// UI_GALLERY=/some/folder cargo test search_gallery -- --ignored
    #[test]
    #[ignore]
    fn search_gallery() {
        let Some(dir) = std::env::var_os("UI_GALLERY").map(PathBuf::from) else { return };
        for (name, th) in theme::all() {
            for (n, s) in ["", "s", "7*12", "all programs"].into_iter().enumerate() {
                let mut r = Run::new();
                r.used.note("do:lock", TIME);
                r.used.note("file:C:\\Apps\\paint.exe", TIME);
                r.v.known.apps.extend((0..30).map(|i| Program { key: format!("file:{i}"), name: format!("Program {i:02}"), icon: None }));
                r.typed(if s.is_empty() { "x" } else { s });
                r.typed(s);
                if n == 3 {
                    r.press(NamedKey::Enter, PLAIN);
                }
                r.press(NamedKey::ArrowDown, PLAIN);
                r.v.step(Instant::now(), true);
                let (w, h) = (SIZE.0 as u32 * 2, SIZE.1 as u32 * 2);
                let mut all = crate::settings_window::paper(&mut r.e, w, h, th.is_dark());
                let part = crate::capture::Area { x: 0, y: 0, w: w as i32, h: h as i32 };
                r.v.glass = crate::capture::select::behind(&all, part, crate::glass::SOFT).filter(|_| th.style.is_clear()).and_then(|b| crate::glass::calm(&b, &th)).map(|g| (Arc::new(g), (0, 0)));
                let mut pm = Pixmap::new(w, h).unwrap();
                r.v.draw(&mut Painter::new(pm.as_mut(), 2.0, &mut r.e), &th, Instant::now());
                all.draw_pixmap(0, 0, pm.as_ref(), &tiny_skia::PixmapPaint::default(), tiny_skia::Transform::identity(), None);
                all.save_png(dir.join(format!("search-{name}-{n}.png"))).unwrap();
            }
        }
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
                    r.v.draw(&mut Painter::new(pm.as_mut(), k, &mut r.e), &theme::all()[(n + 3 * deep as usize) % 6].1, Instant::now());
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
