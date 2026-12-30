//! An add-on: a web service of someone's own that says what a page of the notch shows, what to remind of and which
//! task runs. docs/ADD-ONS.md has the whole exchange. There is none until someone pastes a link to one, and nothing
//! of it is a program that runs here: it is words, fields and buttons, drawn by us.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::mpsc::{channel, Sender};
use std::sync::Mutex;
use std::time::Duration;

use serde::Deserialize;
use serde_json::{json, Value};

use crate::i18n::t;
use crate::model::{AppEvent, Tx};
use crate::net::Request;
use crate::timer::Phase;

/// Its key's name in the system's key store.
const KEY: &str = "add-on";
const LARGEST: usize = 512 << 10;
const SLOW: Duration = Duration::from_secs(25);
/// Seconds between two questions, whatever it says itself; and after one that failed.
const OFTEN: (f64, f64) = (20.0, 3600.0);
const FAILED: f64 = 120.0;
const MOST: usize = 200;
/// So many pages are remembered.
const PAGES: usize = 24;

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Tab {
    pub at: String,
    pub label: String,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Button {
    pub label: String,
    pub icon: String,
    /// What it asks the add-on to do, or the page of it that it opens.
    #[serde(rename = "do")]
    pub act: String,
    pub at: String,
    pub url: String,
    /// The thing to do next; and it takes the page's fields along.
    pub main: bool,
    pub fields: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Bar {
    /// Seconds.
    pub done: f64,
    pub all: f64,
    pub runs: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Choice {
    pub value: String,
    pub label: String,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Chip {
    pub label: String,
    /// The line it writes into the field, and what is sent along as chosen.
    pub text: String,
    pub mark: String,
    pub on: bool,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Block {
    Title { text: String },
    Text { text: String, #[serde(default)] warn: bool },
    Row { title: String, #[serde(default)] sub: String, #[serde(default)] warn: bool, #[serde(default)] at: String, #[serde(default)] bar: Option<Bar>, #[serde(default)] buttons: Vec<Button> },
    Field { id: String, #[serde(default)] label: String, #[serde(default)] hint: String, #[serde(default)] value: String, #[serde(default)] lines: usize },
    Choice { id: String, label: String, values: Vec<Choice>, #[serde(default)] value: Vec<String>, #[serde(default)] many: bool, #[serde(default)] keep: bool, #[serde(default)] go: String },
    Chips { into: String, items: Vec<Chip> },
    Buttons { items: Vec<Button> },
    Columns { parts: Vec<Vec<Block>> },
    /// From a newer version of the exchange.
    #[serde(other)]
    Unknown,
}

/// The task that runs, or ran last.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Running {
    pub id: String,
    pub title: String,
    pub sub: String,
    pub bar: Bar,
    /// So many others run as well.
    pub more: u32,
    /// Pause it, or let it go on; and it is done.
    pub toggle: String,
    pub finish: String,
    /// It is to rest during the breaks of a Pomodoro.
    pub breaks: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Notice {
    pub id: String,
    pub title: String,
    pub text: String,
    pub buttons: Vec<Button>,
    /// Minutes until it comes again; 0: once.
    pub again: f64,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct View {
    pub name: String,
    pub at: String,
    pub tabs: Vec<Tab>,
    /// While it is the same, what was typed stays.
    pub form: String,
    pub blocks: Vec<Block>,
    pub running: Option<Running>,
    pub notices: Vec<Notice>,
    pub every: f64,
    pub say: String,
}

/// What is in the fields as the service sends them.
fn written(all: &[Block], out: &mut BTreeMap<String, String>) {
    for b in all {
        match b {
            Block::Field { id, value, .. } => _ = out.insert(id.clone(), value.clone()),
            Block::Columns { parts } => parts.iter().for_each(|p| written(p, out)),
            _ => {}
        }
    }
}

/// Whether to save something by itself again would perhaps make another new thing: the page is not any more what was
/// sent, but another form or an empty one. `sent`: its fields.
fn made_new(was: (&str, &str), sent: &Value, now: &View) -> bool {
    let mut has = BTreeMap::new();
    written(&now.blocks, &mut has);
    let kept = has.iter().all(|(id, v)| sent[id.as_str()].as_str() == Some(v.as_str()));
    let empty = has.values().all(|v| v.trim().is_empty());
    page_of(&now.at) != page_of(was.0) || !kept && (now.form != was.1 || empty)
}

/// "owner/name", from that or from its address on GitHub.
pub fn repository(s: &str) -> Option<String> {
    let s = s.trim().trim_end_matches('/');
    let s = ["https://github.com/", "http://github.com/", "github.com/"].iter().find_map(|p| s.strip_prefix(p)).unwrap_or(s);
    let mut parts = s.split('/');
    let (owner, name) = (parts.next()?, parts.next()?);
    let name = name.strip_suffix(".git").unwrap_or(name);
    let good = |s: &str| !s.is_empty() && s.len() <= 100 && !s.starts_with('.') && s.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c));
    (good(owner) && good(name)).then(|| format!("{owner}/{name}"))
}

/// The first "#12" in a line.
fn number(s: &str) -> Option<u64> {
    s.match_indices('#').find_map(|(i, _)| {
        let digits: String = s[i + 1..].chars().take_while(char::is_ascii_digit).collect();
        let (before, after) = (s[..i].chars().next_back(), s[i + 1 + digits.len()..].chars().next());
        let alone = |c: Option<char>| c.is_none_or(|c| !c.is_alphanumeric() && c != '/' && c != '&');
        (alone(before) && alone(after)).then(|| digits.parse().ok()).flatten()
    })
}

/// The number of the issue that an address is of.
fn issue_of(url: &str) -> Option<u64> {
    let (rest, n) = url.strip_prefix("https://github.com/")?.trim_end_matches('/').rsplit_once('/')?;
    (rest.ends_with("/issues") || rest.ends_with("/pull")).then(|| n.parse().ok()).flatten()
}

fn buttons<'a>(all: &'a [Block], out: &mut Vec<&'a Button>) {
    for b in all {
        match b {
            Block::Row { buttons, .. } => out.extend(buttons),
            Block::Buttons { items } => out.extend(items),
            Block::Columns { parts } => parts.iter().for_each(|p| buttons(p, out)),
            _ => {}
        }
    }
}

/// A page's place without what is asked of it: "day?when=evening" is the page "day".
pub fn page_of(at: &str) -> &str {
    at.split('?').next().unwrap_or(at)
}

impl Bar {
    /// Seconds by now, `since` seconds after it was told.
    pub fn now(&self, since: f64) -> f64 {
        self.done.max(0.0) + if self.runs { since.max(0.0) } else { 0.0 }
    }

    /// None: nobody has said how long it may take.
    pub fn part(&self, since: f64) -> Option<f32> {
        (self.all > 0.0).then(|| (self.now(since) / self.all) as f32)
    }
}

/// When the closed notch shows the task that runs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shown {
    /// While nothing more urgent is there.
    Always,
    /// For a moment when it begins, and again each time so long after.
    Every(std::time::Duration),
    Never,
}

impl Shown {
    pub fn named(name: &str, minutes: f64) -> Shown {
        match name {
            "always" => Shown::Always,
            "never" => Shown::Never,
            _ => Shown::Every(std::time::Duration::from_secs_f64((minutes * 60.0).clamp(60.0, 86400.0))),
        }
    }
}

/// "1:05": hours and minutes.
pub fn hours(seconds: f64) -> String {
    let m = (seconds.max(0.0) / 60.0) as u64;
    format!("{}:{:02}", m / 60, m % 60)
}

#[derive(Debug)]
pub struct Call {
    turn: u64,
    link: String,
    body: String,
    page: bool,
}

#[cfg(test)]
impl Call {
    pub fn parts(&self) -> (u64, bool, Value) {
        (self.turn, self.page, serde_json::from_str(&self.body).unwrap())
    }
}

#[derive(Debug)]
pub enum Answer {
    /// The key is in the store, for this link; "" as link: it is gone from there.
    Kept(Result<String, String>),
    View { turn: u64, page: bool, view: Result<Box<View>, String> },
}

#[derive(Default)]
pub struct AddOn {
    /// Where it is; empty: there is none.
    link: String,
    /// What was chosen in it for good; it is told each time.
    pub keep: BTreeMap<String, String>,
    pub view: View,
    /// When that came (Unix seconds).
    pub got: f64,
    /// When its page did: news come without one.
    pub paged: f64,
    /// Why there is nothing newer.
    pub fault: Option<String>,
    /// What it said last, until something else is done.
    pub said: String,
    /// ... and that it did not work.
    pub bad: bool,
    /// The page it is to show.
    pub at: String,
    /// What someone calls it, and which pages they want in front (none: as it says itself).
    called: String,
    pub front: Vec<String>,
    /// Its pages as they were the last time: shown at once, until there is an answer.
    pages: BTreeMap<String, Sheet>,
    /// Nothing is known of the page yet that is to be shown.
    pub blank: bool,
    /// Where someone was before: back there if the page can't be had.
    back: Option<String>,
    /// Someone waits for the answer; and this was pressed for it.
    asked: bool,
    doing: String,
    /// It saves by itself. What is wanted meanwhile comes after that.
    auto: bool,
    later: Option<Later>,
    /// The pages that someone lets save by themselves; what was sent for that (page, form, fields); and a page where
    /// that would perhaps make something new each time.
    pub saves: Vec<String>,
    /// The page where new tasks are made ("": nobody has said), and those that are to be written there.
    pub tasks: String,
    pub offers: Vec<(u64, String)>,
    trial: Option<(String, String, Value)>,
    pub stopped: Option<String>,
    /// Where the numbers in its lists are from ("owner/name"), and the addresses of some that it has told itself.
    pub repo: Option<String>,
    issues: BTreeMap<u64, String>,
    /// So often fields were taken.
    pub saved: u64,
    calls: Vec<Call>,
    turn: u64,
    waits: bool,
    /// What it waits for is something it is to do.
    acts: bool,
    next: f64,
    /// When each notice may come again.
    told: BTreeMap<String, f64>,
    focus: Option<Focus>,
}

/// What is on one of its pages.
#[derive(Clone, Default)]
struct Sheet {
    at: String,
    form: String,
    blocks: Vec<Block>,
}

enum Later {
    Go(String, Value),
    Send(String, Value, bool),
}

/// The Pomodoro is for this task.
#[derive(Clone, Default)]
struct Focus {
    id: String,
    /// How the two were when we last looked.
    ran: bool,
    held: bool,
    /// Only a break has stopped the task.
    rests: bool,
}

impl AddOn {
    pub fn on(&self) -> bool {
        !self.link.is_empty()
    }

    pub fn link(&self) -> &str {
        &self.link
    }

    /// From the settings.
    pub fn set(&mut self, link: &str, keep: &BTreeMap<String, String>) {
        if self.link != link {
            *self = AddOn { link: link.into(), turn: self.turn + 1, called: std::mem::take(&mut self.called), front: std::mem::take(&mut self.front), saves: std::mem::take(&mut self.saves), tasks: std::mem::take(&mut self.tasks), repo: self.repo.take(), ..AddOn::default() };
            self.tell_name();
        }
        if self.keep != *keep {
            self.keep = keep.clone();
            if self.on() && !self.acts && !self.view.name.is_empty() {
                self.ask(Value::Null, Value::Null, true);
            }
        }
    }

    /// The key was changed: what was wrong with the old one is over.
    pub fn again(&mut self) {
        (self.fault, self.next) = (None, 0.0);
    }

    /// From the settings: its name ("": the one it has itself), and the pages in front.
    pub fn call(&mut self, name: &str, front: &[String]) {
        (self.called, self.front) = (name.trim().into(), front.to_vec());
        self.tell_name();
    }

    fn tell_name(&self) {
        let name = if !self.on() { "" } else if self.called.is_empty() { self.view.name.trim() } else { &self.called };
        CALLED.set(if name.is_empty() { "" } else { lasting(name) });
    }

    fn ask(&mut self, act: Value, fields: Value, page: bool) {
        self.turn += 1;
        (self.waits, self.asked) = (true, false);
        self.doing.clear();
        let at = if page { self.at.as_str() } else { "" };
        let body = json!({"v": 1, "page": page, "at": at, "do": act, "fields": fields, "keep": self.keep, "lang": crate::i18n::current().code()});
        self.calls.push(Call { turn: self.turn, link: self.link.clone(), body: body.to_string(), page });
    }

    /// Show what is known of this page.
    fn put(&mut self, at: &str) {
        let sheet = self.pages.get(at).cloned();
        // (another view of the same page: what is there stays until it comes)
        if sheet.is_none() && page_of(at) == page_of(&self.view.at) && !self.blank {
            return;
        }
        self.blank = sheet.is_none();
        let s = sheet.unwrap_or_else(|| Sheet { at: at.into(), ..Sheet::default() });
        (self.view.at, self.view.form, self.view.blocks) = (s.at, s.form, s.blocks);
    }

    /// Another page of it.
    pub fn go(&mut self, at: &str, fields: Value) {
        if !self.on() {
            return;
        }
        if self.acts {
            self.later = Some(Later::Go(at.into(), fields));
            return;
        }
        let was = std::mem::replace(&mut self.at, at.into());
        if !self.view.name.is_empty() {
            self.back.get_or_insert(was);
            self.put(at);
        }
        self.said.clear();
        self.ask(Value::Null, fields, true);
        self.asked = true;
    }

    /// The page that is wanted, also when it comes after something else.
    pub fn wanted(&self) -> &str {
        if let Some(Later::Go(at, _)) = &self.later { at } else { &self.at }
    }

    /// Do this. `page`: someone looks at its page.
    pub fn send(&mut self, what: &str, fields: Value, page: bool) {
        if !self.on() || what.is_empty() {
            return;
        }
        if self.acts {
            // (one after the other: a second click is not a second task)
            if self.auto {
                self.later = Some(Later::Send(what.into(), fields, page));
            }
            return;
        }
        self.said.clear();
        self.ask(what.into(), fields, page);
        (self.acts, self.asked, self.doing) = (true, true, what.into());
    }

    /// The same without anyone having pressed it.
    pub fn save(&mut self, what: &str, fields: Value) {
        if !self.acts {
            self.trial = Some((self.view.at.clone(), self.view.form.clone(), fields.clone()));
            self.send(what, fields, true);
            self.auto = self.acts;
        }
    }

    /// Its pages (place, name) on which something can be saved, as far as that is known.
    pub fn forms(&self) -> Vec<(String, String)> {
        let main = |s: &Sheet| {
            let mut all = Vec::new();
            buttons(&s.blocks, &mut all);
            all.iter().any(|b| b.main && b.fields)
        };
        self.view.tabs.iter().filter(|t| self.pages.get(&t.at).is_none_or(main)).map(|t| (t.at.clone(), t.label.clone())).collect()
    }

    /// Write this task on the page for that. Someone looks at it there and sends it.
    pub fn hand(&mut self, id: u64, text: &str) {
        if self.offers.iter().all(|o| o.0 != id) {
            self.offers.push((id, text.into()));
        }
        // (as someone has it open: this morning's stays this morning's)
        let at = if page_of(self.wanted()) == page_of(&self.tasks) { self.wanted().to_string() } else { self.tasks.clone() };
        self.go(&at, Value::Null);
    }

    /// Someone lets this page save by itself.
    pub fn saves(&self) -> bool {
        self.saves.iter().any(|p| p == page_of(&self.view.at))
    }

    /// Where the number in this line leads, if that is known.
    pub fn issue(&self, line: &str) -> Option<String> {
        let n = number(line)?;
        self.issues.get(&n).filter(|u| !u.is_empty()).cloned().or_else(|| Some(format!("https://github.com/{}/issues/{n}", self.repo.as_ref()?)))
    }

    #[cfg(test)]
    pub fn busy(&self) -> bool {
        self.waits
    }

    /// Someone waits for a page; not for news that nobody has asked for.
    pub fn loads(&self) -> bool {
        self.waits && self.asked && !self.acts
    }

    /// It is doing something; and what was pressed for that.
    pub fn acts(&self) -> bool {
        self.acts
    }

    pub fn doing(&self) -> &str {
        if self.waits { &self.doing } else { "" }
    }

    /// The page is open: see to it that it is not too old.
    pub fn look(&mut self, time: f64) {
        let old = time - self.paged > self.every();
        if self.on() && !self.waits && old && (self.fault.is_none() || time >= self.next) {
            self.ask(Value::Null, Value::Null, true);
        }
    }

    fn every(&self) -> f64 {
        if self.view.every > 0.0 { self.view.every.clamp(OFTEN.0, OFTEN.1) } else { 60.0 }
    }

    pub fn calls(&mut self) -> Vec<Call> {
        std::mem::take(&mut self.calls)
    }

    /// Seconds since its times were told.
    pub fn since(&self, time: f64) -> f64 {
        time - self.got
    }

    /// The task that runs now.
    pub fn runs(&self) -> Option<&Running> {
        self.view.running.as_ref().filter(|r| r.bar.runs && self.on())
    }

    /// An answer. Some: what came of something it was to do, and whether that went wrong.
    pub fn take(&mut self, time: f64, turn: u64, page: bool, view: Result<Box<View>, String>) -> Option<(String, bool)> {
        if turn != self.turn {
            return None; // (something newer was asked meanwhile, or it is another add-on's)
        }
        (self.waits, self.auto) = (false, false);
        let acted = std::mem::take(&mut self.acts);
        let trial = self.trial.take();
        let came = match view {
            Err(e) if acted => {
                (self.said, self.bad) = (e.clone(), true);
                Some((e, true))
            }
            Err(e) => {
                // (back to where someone was, and say why)
                if let Some(at) = self.back.take() {
                    self.at.clone_from(&at);
                    self.put(&at);
                }
                self.next = time + FAILED;
                self.fault = Some(e);
                None
            }
            Ok(mut v) => {
                v.blocks.truncate(MOST);
                v.notices.truncate(8);
                if !page {
                    (v.at, v.blocks, v.form) = (std::mem::take(&mut self.view.at), std::mem::take(&mut self.view.blocks), std::mem::take(&mut self.view.form));
                } else {
                    if self.pages.len() >= PAGES {
                        self.pages.clear();
                    }
                    let sheet = Sheet { at: v.at.clone(), form: v.form.clone(), blocks: v.blocks.clone() };
                    // (it may be called something else than what was asked for)
                    for at in [std::mem::replace(&mut self.at, v.at.clone()), v.at.clone()] {
                        self.pages.insert(at, sheet.clone());
                    }
                    (self.paged, self.blank, self.back) = (time, false, None);
                    if let Some((at, form, sent)) = trial {
                        if made_new((&at, &form), &sent, &v) {
                            self.stopped = Some(page_of(&at).into());
                        }
                    }
                    let mut all = Vec::new();
                    buttons(&v.blocks, &mut all);
                    for (n, url) in all.iter().filter_map(|b| Some((issue_of(&b.url)?, &b.url))) {
                        // (two that have the same number, from two places: nobody knows which)
                        let known = self.issues.entry(n).or_insert_with(|| url.clone());
                        if known != url {
                            known.clear();
                        }
                    }
                }
                self.saved += (acted && page) as u64;
                self.view = *v;
                self.tell_name();
                (self.got, self.fault) = (time, None);
                self.next = time + self.every();
                // (what is over may come back another day)
                self.told.retain(|id, _| self.view.notices.iter().any(|n| n.id == *id));
                let say = std::mem::take(&mut self.view.say);
                if acted || page {
                    (self.said, self.bad) = (say.clone(), false);
                }
                (acted && !say.is_empty()).then_some((say, false))
            }
        };
        match self.later.take() {
            Some(Later::Go(at, fields)) => self.go(&at, fields),
            Some(Later::Send(what, fields, page)) => self.send(&what, fields, page),
            None => {}
        }
        came
    }

    /// The notices whose time has come.
    pub fn due(&mut self, time: f64) -> Vec<Notice> {
        let told = &mut self.told;
        let due = |n: &&Notice| !n.title.is_empty() && told.get(&n.id).is_none_or(|at| *at <= time);
        let all: Vec<Notice> = self.view.notices.iter().filter(due).cloned().collect();
        for n in &all {
            told.insert(n.id.clone(), if n.again > 0.0 { time + n.again.max(1.0) * 60.0 } else { f64::MAX });
        }
        all
    }

    /// When to look again.
    pub fn wake(&self) -> Option<f64> {
        let back = self.told.values().copied().fold(f64::MAX, f64::min);
        let at = if self.waits { back } else { back.min(self.next) };
        (self.on() && at < f64::MAX).then_some(at)
    }

    /// The Pomodoro that begins now is for the task that is shown. Returns its name.
    pub fn focus(&mut self) -> Option<String> {
        let r = self.view.running.clone().filter(|_| self.on())?;
        self.focus = Some(Focus { id: r.id.clone(), ran: r.bar.runs, ..Focus::default() });
        if !r.bar.runs {
            self.send(&r.toggle, Value::Null, false);
        }
        Some(r.title)
    }

    /// Now and then: ask what is new, and keep the Pomodoro and its task together.
    pub fn step(&mut self, now: std::time::Instant, time: f64, timer: &mut crate::focus::Countdown) {
        if !self.on() {
            return;
        }
        if !self.waits && time >= self.next {
            self.ask(Value::Null, Value::Null, false);
        }
        let Some(mut f) = self.focus.clone() else { return };
        let Some(phase) = timer.pomodoro().map(|p| p.phase) else {
            self.focus = None; // (someone has ended it)
            return;
        };
        let Some(r) = self.view.running.clone().filter(|r| r.id == f.id) else {
            // done, or another one was begun
            self.focus = None;
            return timer.cancel();
        };
        let (runs, held) = (r.bar.runs, timer.paused());
        let mut toggles = false;
        if runs != f.ran {
            // it was paused or begun, here or elsewhere
            f.ran = runs;
            if !(f.rests && !runs) && held == runs {
                timer.pause(now);
            }
            f.held = timer.paused();
        } else if !self.acts && held != f.held {
            // the timer was
            f.held = held;
            toggles = phase == Phase::Focus && runs == held;
        } else if r.breaks && !self.acts && !held && phase != Phase::Focus && runs && !f.rests {
            (f.rests, toggles) = (true, true);
        } else if !self.acts && phase == Phase::Focus && f.rests {
            (f.rests, toggles) = (false, !runs);
        }
        self.focus = Some(f);
        if toggles {
            self.send(&r.toggle, Value::Null, false);
        }
    }
}

thread_local!(static CALLED: std::cell::Cell<&'static str> = const { std::cell::Cell::new("") });

/// What its page is called.
pub fn called() -> &'static str {
    let name = CALLED.get();
    if name.is_empty() { t("page.addon") } else { name }
}

/// The same words, for as long as the app runs: the pill's buttons keep theirs so. There are only a few different ones.
pub fn lasting(s: &str) -> &'static str {
    static ALL: Mutex<BTreeSet<&'static str>> = Mutex::new(BTreeSet::new());
    let s: String = s.chars().take(40).collect();
    let mut all = ALL.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(have) = all.get(s.as_str()) {
        return have;
    }
    if all.len() >= 500 {
        return "…";
    }
    let new: &'static str = Box::leak(s.into_boxed_str());
    all.insert(new);
    new
}

/// What someone pastes: "https://place/path#key". Returns the two.
pub fn read_link(s: &str) -> Option<(String, String)> {
    let (link, key) = s.trim().split_once('#')?;
    let plain = |s: &str| !s.is_empty() && s.len() <= 500 && s.chars().all(|c| c.is_ascii_graphic());
    let host = link.split_once("://")?.1;
    let good = link.starts_with("https://") || at_home(link);
    (good && !host.starts_with('/') && !host.is_empty() && !host.contains('@') && plain(link) && plain(key)).then(|| (link.into(), key.into()))
}

/// On this computer: for those who make one.
fn at_home(link: &str) -> bool {
    ["http://127.0.0.1:", "http://localhost:"].iter().any(|h| link.starts_with(h))
}

/// Where it is, for people: without the path.
pub fn place(link: &str) -> &str {
    link.split_once("://").map_or(link, |(_, r)| r).split('/').next().unwrap_or(link)
}

/// Keep the key (None: forget it), then say so.
pub fn keep(new: Option<(String, String)>, tx: Tx) {
    std::thread::spawn(move || {
        let kept = match new {
            // (with where it is for: it is never sent to another place)
            Some((link, key)) => crate::secrets::set(KEY, &format!("{link}#{key}")).map(|()| link),
            None => crate::secrets::remove(KEY).map(|()| String::new()),
        };
        let _ = tx.send_event(AppEvent::AddOn(Answer::Kept(kept)));
    });
}

fn ask(c: &Call, key: &str) -> Result<Box<View>, String> {
    let mut r = Request::post(&c.link, c.body.clone()).header("Authorization", &format!("Bearer {key}")).header("Content-Type", "application/json").timeout(SLOW).limit(LARGEST);
    if at_home(&c.link) {
        r = r.allow_http();
    }
    let r = r.send()?;
    let v: Value = serde_json::from_slice(&r.body).unwrap_or_default();
    if r.ok() && v["ok"] == true {
        return serde_json::from_value(v["data"].clone()).map(Box::new).map_err(|_| t("addon.unclear").into());
    }
    let why = v["error"]["message"].as_str().map(|s| s.chars().take(200).collect::<String>()).filter(|s| !s.is_empty());
    Err(why.unwrap_or_else(|| t(if r.status == 401 { "addon.bad_key" } else { "addon.unclear" }).into()))
}

/// One thread asks, one question after the other.
pub fn start(tx: Tx) -> Sender<Call> {
    let (send, recv) = channel::<Call>();
    std::thread::Builder::new().name("add-on".into()).spawn(move || {
        for c in recv {
            let view = match crate::secrets::get(KEY) {
                Ok(Some(kept)) if kept.starts_with(&format!("{}#", c.link)) => {
                    let key = &kept[c.link.len() + 1..];
                    ask(&c, key).map_err(|e| e.replace(key, "…"))
                }
                Ok(_) => Err(t("addon.bad_key").into()),
                Err(e) => Err(e),
            };
            if tx.send_event(AppEvent::AddOn(Answer::View { turn: c.turn, page: c.page, view })).is_err() {
                return;
            }
        }
    }).expect("add-on thread");
    send
}

#[cfg(test)]
pub fn sample() -> View {
    serde_json::from_str(include_str!("../docs/add-on-sample.json")).unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::focus::Countdown;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::time::Instant;

    const T: f64 = 1_790_000_000.0;

    fn new() -> AddOn {
        let mut a = AddOn::default();
        a.set("https://example.org/x", &BTreeMap::new());
        a
    }

    /// Answer the question that waits.
    fn tell(a: &mut AddOn, time: f64, v: View) -> Option<(String, bool)> {
        let c = a.calls().pop().expect("a question");
        a.take(time, c.turn, c.page, Ok(Box::new(v)))
    }

    fn task(id: &str, runs: bool, breaks: bool) -> View {
        let bar = Bar { done: 600.0, all: 3600.0, runs };
        View { running: Some(Running { id: id.into(), title: "Report".into(), bar, toggle: format!("toggle {id}"), breaks, ..Running::default() }), ..View::default() }
    }

    #[test]
    fn links() {
        let ok = |s: &str| read_link(s).map(|(a, b)| format!("{a} {b}"));
        assert_eq!(ok(" https://a.example/api/x#key_1\n").unwrap(), "https://a.example/api/x key_1");
        assert!(ok("http://127.0.0.1:3000/x#k").is_some() && ok("http://localhost:3000/x#k").is_some());
        for bad in ["", "https://a.example/x", "https://a.example/x#", "http://a.example/x#k", "http://localhost.example/x#k", "https:///x#k", "https://me@a.example/#k", "ftp://a#k", "https://a.example/x#k y", "javascript://a#k"] {
            assert_eq!(ok(bad), None, "{bad}");
        }
        assert_eq!(place("https://a.example:8443/api/x"), "a.example:8443");
    }

    #[test]
    fn asks_from_time_to_time() {
        let (mut a, mut c, now) = (new(), Countdown::default(), Instant::now());
        AddOn::default().step(now, T, &mut c);
        a.step(now, T, &mut c);
        a.step(now, T + 1.0, &mut c);
        tell(&mut a, T, View { every: 60.0, ..View::default() });
        a.step(now, T + 59.0, &mut c);
        assert!(a.calls().is_empty());
        a.step(now, T + 60.0, &mut c);
        let q = a.calls().pop().unwrap();
        assert!(a.take(T + 60.0, q.turn, false, Err("away".into())).is_none());
        a.step(now, T + 100.0, &mut c);
        assert!(a.calls().is_empty() && a.fault.is_some(), "it is left alone for a while");
        a.set("", &BTreeMap::new());
        a.step(now, T + 1e6, &mut c);
        assert!(a.calls().is_empty() && a.wake().is_none(), "none any more");
    }

    #[test]
    fn a_click_counts_once_and_old_answers_do_not() {
        let mut a = new();
        a.go("one", Value::Null);
        let old = a.calls().pop().unwrap();
        a.go("two", Value::Null);
        a.send("save", Value::Null, true);
        a.send("save", Value::Null, true);
        a.go("three", Value::Null);
        let all: Vec<_> = a.calls().into_iter().skip(1).collect();
        assert_eq!((all.len(), a.at.as_str(), a.wanted(), a.doing()), (1, "two", "three", "save"), "it is at work: that comes later");
        assert_eq!(a.take(T, old.turn, true, Ok(Box::new(sample()))), None);
        assert!(a.busy() && a.view.blocks.is_empty());
        assert_eq!(a.take(T, all[0].turn, true, Ok(Box::new(View { say: "Hi".into(), ..sample() }))), Some(("Hi".into(), false)));
        assert_eq!((a.at.as_str(), a.saved), ("three", 1));
        tell(&mut a, T, sample());
        a.send("save", Value::Null, true);
        let turn = a.calls().pop().unwrap().turn;
        assert_eq!(a.take(T, turn, true, Err("No".into())), Some(("No".into(), true)));
        assert!(a.bad && a.fault.is_none() && !a.view.blocks.is_empty(), "what was written is still there");
    }

    fn page(at: &str) -> View {
        View { name: "x".into(), at: at.into(), form: at.into(), blocks: vec![Block::Title { text: at.into() }], ..View::default() }
    }

    #[test]
    fn a_page_that_is_known_is_there_at_once() {
        let mut a = new();
        a.go("one", Value::Null);
        tell(&mut a, T, page("one"));
        a.go("two", Value::Null);
        assert!(a.blank && a.view.blocks.is_empty() && a.loads(), "nobody knows it yet");
        tell(&mut a, T, page("two"));
        a.go("one", Value::Null);
        assert_eq!((a.blank, &a.view.blocks), (false, &page("one").blocks));
        // (another view of the same one: what is there stays)
        a.go("one?day=2", Value::Null);
        assert_eq!((a.blank, &a.view.blocks), (false, &page("one").blocks));
        tell(&mut a, T, page("one?day=2"));
        // it can't be had: back to where someone was
        a.go("three", Value::Null);
        a.go("four", Value::Null);
        let c = a.calls().pop().unwrap();
        a.take(T, c.turn, true, Err("Away".into()));
        assert_eq!((a.at.as_str(), &a.view.blocks, a.fault.as_deref()), ("one?day=2", &page("one?day=2").blocks, Some("Away")));
        // what nobody has asked for is no reason to show that it works
        a.look(T + 1e5);
        assert!(a.busy() && !a.loads());
    }

    #[test]
    fn what_is_wanted_while_it_saves_by_itself_comes_after_that() {
        let mut a = new();
        a.go("one", Value::Null);
        tell(&mut a, T, page("one"));
        a.save("save", json!({"note": "x"}));
        a.send("done 1", Value::Null, true);
        assert_eq!(a.calls().len(), 1);
        let turn = a.turn;
        a.take(T, turn, true, Ok(Box::new(page("one"))));
        assert_eq!((a.saved, a.doing()), (1, "done 1"));
    }

    fn form(at: &str, form: &str, note: &str) -> View {
        View { form: form.into(), blocks: vec![Block::Field { id: "note".into(), label: String::new(), hint: String::new(), value: note.into(), lines: 1 }], ..page(at) }
    }

    #[test]
    fn it_stops_saving_by_itself_where_that_makes_something_new() {
        // (what comes back after "x" was sent, and whether that is the end of it)
        for (v, stops) in [(form("day", "1", "x"), false), (form("day", "2", "x"), false), (form("day", "1", "y"), false), (form("day", "2", ""), true), (form("day", "1", ""), true), (form("jobs", "1", "x"), true), (form("day?when=now", "1", "x"), false)] {
            let mut a = new();
            a.go("day", Value::Null);
            tell(&mut a, T, form("day", "1", ""));
            a.save("keep", json!({"note": "x"}));
            tell(&mut a, T, v.clone());
            assert_eq!(a.stopped, stops.then(|| "day".into()), "{v:?}");
        }
        // someone goes to another page meanwhile: that says nothing
        let mut a = new();
        a.go("day", Value::Null);
        tell(&mut a, T, form("day", "1", ""));
        a.save("keep", json!({"note": "x"}));
        a.go("jobs", Value::Null);
        let c = a.calls().pop().unwrap();
        a.take(T, c.turn, true, Ok(Box::new(form("day", "1", "x"))));
        assert_eq!((a.stopped.as_ref(), a.at.as_str()), (None, "jobs"));
        // and what is pressed is no trial
        let mut a = new();
        a.go("day", Value::Null);
        tell(&mut a, T, form("day", "1", ""));
        a.send("keep", json!({"note": "x"}), true);
        tell(&mut a, T, form("day", "2", ""));
        assert_eq!(a.stopped, None);
    }

    #[test]
    fn where_a_number_leads() {
        for (s, want) in [("owner/some-name", Some("owner/some-name")), (" https://github.com/owner/name.git ", Some("owner/name")), ("https://github.com/owner/name/issues", Some("owner/name")), ("github.com/a/b/", Some("a/b")), ("owner", None), ("https://example.org/a/b", None), ("a b/c", None), ("", None), ("../x", None)] {
            assert_eq!(repository(s).as_deref(), want, "{s}");
        }
        for (s, want) in [("In progress · no estimate · #465", Some(465)), ("#7", Some(7)), ("(#7)", Some(7)), ("a#7", None), ("#7b", None), ("# 7", None), ("#", None), ("#a, #12", Some(12)), ("é #3", Some(3))] {
            assert_eq!(number(s), want, "{s}");
        }
        let mut a = new();
        assert_eq!(a.issue("#12"), None, "nobody has said where: no guess");
        let button = |url: &str| Block::Buttons { items: vec![Button { url: url.into(), ..Button::default() }] };
        a.go("one", Value::Null);
        tell(&mut a, T, View { blocks: vec![button("https://github.com/a/b/pull/12"), button("https://github.com/a/b/issues/13"), button("https://github.com/a/c/issues/13"), button("https://example.org/issues/14")], ..page("one") });
        assert_eq!((a.issue("open · #12").as_deref(), a.issue("#13"), a.issue("#14")), (Some("https://github.com/a/b/pull/12"), None, None));
        a.repo = Some("a/d".into());
        assert_eq!(a.issue("#14").as_deref(), Some("https://github.com/a/d/issues/14"));
    }

    #[test]
    fn it_has_a_name() {
        let mut a = new();
        assert_eq!(called(), t("page.addon"));
        a.go("", Value::Null);
        tell(&mut a, T, sample());
        assert_eq!(called(), "Garden club");
        a.call(" My garden ", &[]);
        assert_eq!(called(), "My garden");
        a.set("", &BTreeMap::new());
        assert_eq!(called(), t("page.addon"));
    }

    #[test]
    fn news_leave_the_open_page_alone() {
        let mut a = new();
        a.go("one", Value::Null);
        tell(&mut a, T, sample());
        let (blocks, at) = (a.view.blocks.clone(), a.at.clone());
        a.ask(Value::Null, Value::Null, false);
        tell(&mut a, T + 60.0, task("1", true, false));
        assert_eq!((&a.view.blocks, &a.at), (&blocks, &at));
        assert!(a.runs().is_some());
        // but whoever looks at it gets a new one once it is old
        a.look(T + 60.0);
        assert!(a.calls().is_empty());
        a.look(T + 61.0);
        assert!(a.calls()[0].page);
        a.waits = false;
        assert_eq!(a.view.running.as_ref().unwrap().bar.now(a.since(T + 90.0)), 630.0);
    }

    #[test]
    fn notices_come_again() {
        let mut a = new();
        let n = |id: &str, again| Notice { id: id.into(), title: "Hey".into(), again, ..Notice::default() };
        let v = View { notices: vec![n("a", 30.0), n("b", 0.0)], ..View::default() };
        a.ask(Value::Null, Value::Null, false);
        tell(&mut a, T, v.clone());
        assert_eq!(a.due(T).len(), 2);
        assert!(a.due(T + 60.0).is_empty());
        assert_eq!(a.due(T + 1800.0).iter().map(|n| n.id.as_str()).collect::<Vec<_>>(), ["a"]);
        a.ask(Value::Null, Value::Null, false);
        tell(&mut a, T + 1900.0, View::default());
        assert!(a.due(T + 9000.0).is_empty(), "it was dealt with");
        a.ask(Value::Null, Value::Null, false);
        tell(&mut a, T + 9000.0, v);
        assert_eq!(a.due(T + 9000.0).len(), 2, "a new one");
    }

    #[test]
    fn a_pomodoro_goes_with_its_task() {
        let (mut a, mut c, now) = (new(), Countdown::default(), Instant::now());
        a.ask(Value::Null, Value::Null, false);
        tell(&mut a, T, task("1", false, false));
        c.start_pomodoro(now, &a.focus().unwrap());
        assert!(a.busy(), "the task begins, too");
        tell(&mut a, T, task("1", true, false));
        a.step(now, T, &mut c);
        assert!(!c.paused());
        a.ask(Value::Null, Value::Null, false);
        tell(&mut a, T, task("1", false, false));
        a.step(now, T, &mut c);
        assert!(c.paused(), "paused with it, wherever that was done");
        a.ask(Value::Null, Value::Null, false);
        tell(&mut a, T, task("1", true, false));
        a.step(now, T, &mut c);
        assert!(!c.paused());
        c.pause(now);
        a.step(now, T, &mut c);
        assert!(a.busy(), "the timer pauses the task, too");
        tell(&mut a, T, task("1", false, false));
        a.step(now, T, &mut c);
        assert!(c.paused() && !a.busy());
        c.pause(now);
        a.step(now, T, &mut c);
        tell(&mut a, T, task("1", true, false));
        a.step(now, T, &mut c);
        assert!(!c.paused() && !a.busy());
        c.skip(now);
        a.step(now, T, &mut c);
        assert!(!a.busy(), "a break does not stop the task");
        a.ask(Value::Null, Value::Null, false);
        tell(&mut a, T, task("2", true, false));
        a.step(now, T, &mut c);
        assert!(c.timer.is_none() && a.focus.is_none(), "it is done");
    }

    #[test]
    fn a_task_rests_in_the_breaks_if_wanted() {
        let (mut a, mut c, now) = (new(), Countdown::default(), Instant::now());
        a.ask(Value::Null, Value::Null, false);
        tell(&mut a, T, task("1", true, true));
        c.start_pomodoro(now, &a.focus().unwrap());
        a.step(now, T, &mut c);
        assert!(!a.busy());
        c.skip(now);
        a.step(now, T, &mut c);
        assert!(a.busy());
        tell(&mut a, T, task("1", false, true));
        a.step(now, T, &mut c);
        assert!(!c.paused() && !a.busy(), "the break goes on");
        c.skip(now);
        a.step(now, T, &mut c);
        assert!(a.busy(), "and so does the task");
        tell(&mut a, T, task("1", true, true));
        a.step(now, T, &mut c);
        assert!(!c.paused() && !a.busy());
    }

    #[test]
    fn speaks_as_agreed() {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let link = format!("http://{}/view", l.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            let mut heard = Vec::new();
            for (status, body) in [("200 OK", format!("{{\"ok\":true,\"data\":{}}}", include_str!("../docs/add-on-sample.json"))), ("409 Conflict", "{\"ok\":false,\"error\":{\"message\":\"Changed elsewhere\"}}".into()), ("401 Unauthorized", "no".into()), ("200 OK", "<html>".into())] {
                let (mut s, _) = l.accept().unwrap();
                let mut r = BufReader::new(s.try_clone().unwrap());
                let (mut head, mut long) = (String::new(), 0);
                loop {
                    let mut line = String::new();
                    r.read_line(&mut line).unwrap();
                    if let Some(n) = line.to_lowercase().strip_prefix("content-length:") {
                        long = n.trim().parse().unwrap();
                    }
                    if line.trim().is_empty() {
                        break;
                    }
                    head += &line;
                }
                let mut b = vec![0; long];
                r.read_exact(&mut b).unwrap();
                heard.push((head, serde_json::from_slice::<Value>(&b).unwrap()));
                write!(s, "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
            }
            heard
        });
        let mut a = new();
        a.set(&link, &BTreeMap::from([("tone".into(), "loud".into())]));
        a.at = "one".into();
        a.send("save 1", json!({"note": "é \"x\""}), true);
        let c = a.calls().pop().unwrap();
        assert_eq!(*ask(&c, "k-1").unwrap(), sample());
        assert_eq!(ask(&c, "k-1").unwrap_err(), "Changed elsewhere");
        assert_eq!(ask(&c, "k-1").unwrap_err(), t("addon.bad_key"));
        assert_eq!(ask(&c, "k-1").unwrap_err(), t("addon.unclear"));
        let (head, body) = server.join().unwrap().remove(0);
        assert!(head.starts_with("POST /view") && head.contains("Authorization: Bearer k-1"));
        assert_eq!(body, json!({"v": 1, "page": true, "at": "one", "do": "save 1", "fields": {"note": "é \"x\""}, "keep": {"tone": "loud"}, "lang": "en"}));
    }

    #[test]
    fn what_is_new_to_it_is_passed_over() {
        let v: View = serde_json::from_value(json!({"name": "x", "later": 1, "blocks": [{"kind": "hologram", "size": 3}, {"kind": "text", "text": "a", "extra": true}]})).unwrap();
        assert_eq!(v.blocks, [Block::Unknown, Block::Text { text: "a".into(), warn: false }]);
        assert_eq!((hours(3900.0), hours(59.0)), ("1:05".into(), "0:00".into()));
    }
}
