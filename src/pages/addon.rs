//! What an add-on shows (`crate::addon`): its pages, lists, fields and buttons, each drawn with our own controls.

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use serde_json::{json, Map, Value};

use super::{Action, Cx, Outcome, Page, PageId, SPINNER};
use crate::addon::{hours, page_of, Bar, Block, Button, Chip, Choice, Running, View};
use crate::draw::{Align, Icon, Rgb};
use crate::i18n::t;
use winit::keyboard::{Key, ModifiersState, NamedKey};

use crate::ui::access::Is;
use crate::ui::glide::Glide;
use crate::ui::textfield::TextField;
use crate::ui::theme::Theme;
use crate::ui::{Rect, Ui};
use crate::draw::Painter;
use crate::widgets::{look, Kind, Size, Widget};

const SIZE: (f32, f32) = (690.0, 366.0);
const TABS: f32 = 28.0;
const GAP: f32 = 8.0;
const ROW: f32 = 46.0;
const LINE: f32 = 32.0;
const CHIP: f32 = 24.0;
/// Rows of chips in sight.
const CHIPS: usize = 2;
const NAME: f32 = 96.0;
/// A line above them.
const ABOVE: f32 = 18.0;
/// So many pages are in front when nobody has said which.
const FRONT: usize = 3;
/// It saves by itself so long after the last change, where the service allows that.
const RESTS: Duration = Duration::from_millis(1500);
const FRAME: Duration = Duration::from_millis(16);
/// So many choices are side by side; of more there is a list.
const BESIDE: usize = 4;
/// From here on the bar warns.
const NEARLY: f32 = 0.8;

#[derive(Clone, Debug, PartialEq)]
pub enum Do {
    /// A page of the add-on; from a reminder this opens the notch.
    Open(String),
    Send(String),
    /// The same with what is in the page's fields.
    Submit(String),
    Url(String),
    /// Of this choice, that value.
    Choose(String, String),
    Chip(String, String, String),
    /// Show all values of a choice, or no longer.
    List(Option<String>),
    /// All pages of the add-on, or no longer; and this one is in front, or no longer.
    Tabs,
    Front(String),
    /// All of these chips, or no longer.
    Chips(String),
    /// The tasks that were sent here go into this field; or nowhere.
    Into(Option<String>),
    /// Begin a Pomodoro for the task.
    Focus,
}

pub fn act(b: &Button) -> Action {
    Action::AddOn(match b {
        b if !b.url.is_empty() => Do::Url(b.url.clone()),
        b if !b.at.is_empty() => Do::Open(b.at.clone()),
        b if b.fields => Do::Submit(b.act.clone()),
        b if b.act == "focus" => Do::Focus,
        b if b.act.is_empty() => return Action::Dismiss,
        b => Do::Send(b.act.clone()),
    })
}

/// Pressed on a reminder or on Home. True: its page is to be shown.
pub fn from_afar(d: Do, cx: &mut Cx) -> bool {
    match d {
        Do::Open(at) => {
            cx.addon.go(&at, Value::Null);
            return true;
        }
        Do::Send(what) | Do::Submit(what) => cx.addon.send(&what, Value::Null, false),
        Do::Focus => _ = cx.act(&Action::AddOn(Do::Focus)),
        _ => {}
    }
    false
}

/// The task that runs, in the closed notch, between these two. `named`: say which it is, also where it has an estimate.
pub fn pill(p: &mut Painter, th: &Theme, r: &Running, since: f64, (l, right, cy): (f32, f32, f32), named: bool, a: f32) {
    let part = r.bar.part(since);
    let rgb = colour(th, part);
    p.icon(Icon::Play, l + 2.0, cy - 6.0, 12.0, rgb, a);
    let ink = if named && part.is_some() { rgb } else { th.text };
    let time = p.text(&hours(r.bar.now(since)), right, cy - 8.0, 10.5, true, ink, a, None, Align::Right);
    let (x, w) = (l + 23.0, right - time - l - 33.0);
    match part.filter(|_| !named) {
        Some(v) => {
            p.round_rect(x, cy - 2.5, w, 5.0, 2.5, th.text, 0.22 * a);
            p.round_rect(x, cy - 2.5, (w * v.min(1.0)).max(5.0), 5.0, 2.5, rgb, a);
        }
        None => _ = p.text(&r.title, x, cy - 8.0, 10.0, true, th.text, a, Some(w), Align::Left),
    }
}

/// On Home: the task that runs, or ran last. Not for the desktop, where everyone sees it.
pub static RUNNING: Kind = Kind { key: "add-on", title: "addon.task", sizes: &[Size::Medium], make: || Box::new(Tile) };

struct Tile;

impl Widget for Tile {
    fn draw(&mut self, ui: &mut Ui<Action>, cx: &Cx, r: Rect, _size: Size) {
        let (th, green) = (*ui.theme, ui.theme.accents.tasks);
        let (x, w) = (r.x + look::PAD, r.w - 2.0 * look::PAD);
        ui.click(r, t("addon.task"), Action::GoTo(PageId::AddOn));
        let on = look::Part::plain(ui, r, green);
        let Some(run) = cx.addon.view.running.as_ref().filter(|_| cx.addon.on()) else {
            on.label(ui, t("addon.task"), 0.0);
            ui.p.text_block(t("addon.no_task"), x, r.y + 54.0, w, 3, 9.5, false, th.dim, ui.a);
            return;
        };
        let since = cx.addon.since(cx.time);
        let part = run.bar.part(since);
        let side = if run.more > 0 { on.side(ui, &format!("+{}", run.more)) } else { 0.0 };
        on.label(ui, t(if run.bar.runs { "addon.runs" } else { "addon.paused" }), side);
        ui.p.text_block(&run.title, x, r.y + 33.0, w, 2, 11.0, true, th.text, ui.a);
        ui.label(&run.sub, x, r.y + 73.0, 8.5, false, th.dim, Some(w), Align::Left);
        let rgb = colour(&th, part);
        ui.label(&times(&run.bar, since), x, r.y + 89.0, 9.5, true, th.text, Some(w), Align::Left);
        if let Some(v) = part {
            let v = format!("{}%", (v * 100.0).round());
            ui.label(&v, r.x + r.w - look::PAD, r.y + 89.0, 9.5, true, rgb, None, Align::Right);
        }
        ui.meter(x, r.y + 104.0, w, part.unwrap_or(0.0).min(1.0), rgb);
        let cy = r.y + r.h - look::PAD - 11.0;
        let (icon, name) = if run.bar.runs { (Icon::Pause, "timer.pause") } else { (Icon::Play, "timer.continue") };
        let end = r.x + r.w - look::PAD;
        ui.of(&run.title, |ui| {
            ui.round_button(icon, x + 14.0, cy, 28.0, Some(green), t(name), Action::AddOn(Do::Send(run.toggle.clone())));
            if !run.finish.is_empty() {
                ui.round_button(Icon::Check, x + 50.0, cy, 28.0, None, t("control.done"), Action::AddOn(Do::Send(run.finish.clone())));
            }
        });
        if cx.timer.pomodoro().is_none() {
            let label = t("pomodoro");
            let w = (ui.p.text_width(label, 9.5, true) + 28.0).min(w - 80.0);
            on.button(ui, Rect::new(end - w, cy - 14.0, w, 28.0), label, Action::AddOn(Do::Focus));
        }
    }

    fn looks(&self, cx: &Cx, _size: Size) -> String {
        let now = cx.addon.view.running.as_ref().map(|r| (r, (r.bar.now(cx.addon.since(cx.time)) / 10.0) as u64));
        format!("{} {now:?} {}", cx.addon.on(), cx.timer.pomodoro().is_some())
    }
}

struct Written {
    id: String,
    field: TextField,
    /// What it is to say from the next frame on.
    put: Option<String>,
    /// What the service knows of it.
    base: String,
    seen: bool,
}

impl Written {
    fn text(&self) -> String {
        self.put.clone().unwrap_or_else(|| self.field.text())
    }

    fn changed(&self) -> bool {
        self.text() != self.base
    }
}

type Chosen = BTreeMap<String, Vec<String>>;

/// What someone has written on a page they went away from, and has not sent.
struct Draft {
    texts: BTreeMap<String, String>,
    chosen: Chosen,
    marks: BTreeSet<String>,
}

#[derive(Default)]
pub struct AddOn {
    /// Whose fields these are.
    form: Option<(String, String)>,
    fields: Vec<Written>,
    /// What is chosen, and what of it the service knows; the same for the chips.
    chosen: Chosen,
    chosen_was: Chosen,
    /// Those that only open another view, or are kept: nothing to save.
    ways: BTreeSet<String>,
    marks: BTreeSet<String>,
    marks_was: BTreeSet<String>,
    drafts: BTreeMap<(String, String), Draft>,
    list: Option<String>,
    /// All its pages are shown.
    tabs: bool,
    /// All of the chips for these fields are shown.
    chips: BTreeSet<String>,
    glide: Glide,
    main: Option<String>,
    /// What saves by itself; what was there when it last changed, and when; and what was not taken.
    auto: Option<String>,
    typed: Option<(String, Instant)>,
    refused: Option<String>,
    /// What was sent, and how often that went well when we last looked.
    sent: Option<Value>,
    seen: u64,
    /// Tasks from the list that were written here, and whether they were sent (and how often something had been then).
    tasks: Vec<(u64, String, Option<u64>)>,
    /// Into this field they go.
    into: Option<String>,
    spins: Vec<(f32, f32)>,
}

fn colour(th: &Theme, part: Option<f32>) -> Rgb {
    match part {
        Some(p) if p > 1.0 => th.accents.calendar,
        Some(p) if p >= NEARLY => th.accents.focus,
        _ => th.accents.tasks,
    }
}

/// "0:45 / 1:00"
fn times(bar: &Bar, since: f64) -> String {
    let now = hours(bar.now(since));
    if bar.all > 0.0 { format!("{now} / {}", hours(bar.all)) } else { now }
}

fn each<'a>(all: &'a [Block], f: &mut dyn FnMut(&'a Block)) {
    for b in all {
        f(b);
        if let Block::Columns { parts } = b {
            parts.iter().for_each(|p| each(p, f));
        }
    }
}

/// So many rows of chips there are in this width.
fn rows(ui: &mut Ui<Action>, w: f32, all: &[Chip]) -> usize {
    let (mut x, mut n) = (0.0, 1);
    for c in all {
        let cw = chip_width(ui, &c.label, w);
        if x > 0.0 && x + cw > w {
            (x, n) = (0.0, n + 1);
        }
        x += cw + 6.0;
    }
    n
}

fn chip_width(ui: &mut Ui<Action>, label: &str, w: f32) -> f32 {
    (ui.p.text_width(label, 8.5, true) + 36.0).min(((w - 6.0) / 2.0).min(240.0))
}

/// Which pages are in front: those someone has chosen, else the first few. And always the one that is open.
fn front(v: &View, chosen: &[String], open: &str) -> Vec<usize> {
    let named = v.tabs.iter().any(|t| chosen.contains(&t.at));
    (0..v.tabs.len()).filter(|i| {
        let t = &v.tabs[*i];
        page_of(open) == t.at || if named { chosen.contains(&t.at) } else { *i < FRONT }
    }).collect()
}

impl AddOn {
    fn high(&self, ui: &mut Ui<Action>, w: f32, b: &Block) -> f32 {
        match b {
            Block::Title { .. } => 22.0,
            Block::Text { .. } => 20.0,
            Block::Row { .. } => ROW,
            Block::Field { lines, .. } if *lines > 1 => 24.0 + 16.0 * (*lines).min(8) as f32 + 14.0,
            Block::Field { .. } | Block::Choice { .. } | Block::Buttons { .. } => LINE,
            Block::Chips { items, .. } if items.is_empty() => 0.0,
            Block::Chips { into, items } => {
                let n = rows(ui, w, items);
                let more = n > CHIPS;
                ABOVE + (if more && !self.chips.contains(into) { CHIPS } else { n } + more as usize) as f32 * (CHIP + 4.0) - 4.0
            }
            Block::Columns { parts } => {
                let w = (w + 14.0) / parts.len().max(1) as f32 - 14.0;
                parts.iter().map(|p| p.iter().map(|b| self.high(ui, w, b) + GAP).sum::<f32>() - GAP).fold(0.0, f32::max)
            }
            Block::Unknown => 0.0,
        }
    }

    /// Which field a task from the list goes into: the first one, if that is a line, as for a title; of several boxes the
    /// one that someone has said. None: nobody has.
    fn place(&self) -> Option<usize> {
        let boxes = self.boxes();
        match &self.into {
            Some(id) => self.fields.iter().position(|f| f.id == *id),
            None if boxes.len() > 1 => None,
            None => (!self.fields.is_empty()).then_some(0),
        }
    }

    /// The boxes a task could go into, if it is not clear which.
    fn boxes(&self) -> Vec<usize> {
        if self.fields.first().is_none_or(|f| !f.field.many_lines()) {
            return Vec::new();
        }
        (0..self.fields.len()).filter(|i| self.fields[*i].field.many_lines()).collect()
    }

    /// Something is written or chosen that the service does not know.
    fn changed(&self) -> bool {
        let of = |c: &Chosen| c.iter().filter(|(id, _)| !self.ways.contains(*id)).map(|(id, v)| (id.clone(), v.clone())).collect::<Chosen>();
        self.fields.iter().any(Written::changed) || of(&self.chosen) != of(&self.chosen_was) || self.marks != self.marks_was
    }

    /// The service has taken what was sent: what was written since then is still new.
    fn taken(&mut self) {
        let Some(sent) = self.sent.take() else { return };
        for f in &mut self.fields {
            if let Some(s) = sent[f.id.as_str()].as_str() {
                f.base = s.into();
            }
        }
        let list = |v: &Value| v.as_array().into_iter().flatten().filter_map(|v| v.as_str().map(String::from)).collect::<Vec<_>>();
        self.chosen_was = self.chosen.keys().map(|id| (id.clone(), list(&sent[id.as_str()]))).collect();
        self.marks_was = list(&sent["marks"]).into_iter().chain([String::new()]).collect();
    }

    /// Another page, or the same one anew. What someone has written there stays until it is sent.
    fn turn_to(&mut self, form: (String, String)) {
        let was = std::mem::take(self);
        let same = was.form.as_ref().is_some_and(|f| page_of(&f.0) == page_of(&form.0));
        (self.drafts, self.seen, self.tasks) = (was.drafts, was.seen, was.tasks);
        if same {
            // (also the caret stays where it is)
            (self.glide, self.chips, self.sent) = (was.glide, was.chips, was.sent);
            self.fields = was.fields;
            if was.marks != was.marks_was {
                (self.marks, self.marks_was) = (was.marks, was.marks_was);
            }
            let (was_known, ways) = (was.chosen_was, was.ways);
            for (id, v) in was.chosen.into_iter().filter(|(id, v)| !ways.contains(id) && was_known.get(id) != Some(v)) {
                self.chosen_was.insert(id.clone(), was_known.get(&id).cloned().unwrap_or_default());
                self.chosen.insert(id, v);
            }
        } else if let Some(d) = self.drafts.remove(&form) {
            self.fields = d.texts.into_iter().map(|(id, text)| Written { id, field: TextField::new("", false), put: Some(text), base: String::new(), seen: false }).collect();
            (self.chosen, self.marks) = (d.chosen, d.marks);
        }
        self.form = Some(form);
    }

    /// What the page asks for, filled in; what was written stays while it is the same form.
    fn follow(&mut self, a: &crate::addon::AddOn) {
        let v = &a.view;
        if std::mem::replace(&mut self.seen, a.saved) != a.saved {
            self.taken();
        }
        let form = (v.at.clone(), v.form.clone());
        let new = self.form.as_ref() != Some(&form);
        if new {
            self.keep_draft();
            self.turn_to(form);
        }
        (self.main, self.auto) = (None, None);
        let mut asked = BTreeSet::new();
        each(&v.blocks, &mut |b| match b {
            Block::Field { id, label, hint, value, lines } => {
                asked.insert(id.clone());
                let many = *lines > 1;
                let empty = if !hint.is_empty() { hint } else if many { t("addon.write") } else { label };
                match self.fields.iter_mut().find(|f| f.id == *id) {
                    // (one that was kept, or a draft of it)
                    Some(f) if new => {
                        if f.field.placeholder.is_empty() {
                            f.field = TextField::new(empty, many);
                            f.base.clone_from(value);
                        } else if !f.changed() && f.base != *value {
                            f.put = Some(value.clone());
                            f.base.clone_from(value);
                        }
                    }
                    Some(_) => {}
                    None => self.fields.push(Written { id: id.clone(), field: TextField::new(empty, many), put: Some(value.clone()).filter(|v| !v.is_empty()), base: value.clone(), seen: false }),
                }
            }
            Block::Choice { id, value, keep, go, .. } => {
                if *keep || !go.is_empty() {
                    self.ways.insert(id.clone());
                }
                self.chosen_was.entry(id.clone()).or_insert_with(|| value.clone());
                self.chosen.entry(id.clone()).or_insert_with(|| value.clone());
            }
            Block::Chips { items, .. } if !self.marks_was.contains("") => {
                let on = items.iter().filter(|c| c.on).map(|c| c.mark.clone());
                self.marks_was.extend(on);
            }
            Block::Buttons { items } => {
                self.main = self.main.take().or(items.iter().find(|b| b.main && b.fields).map(|b| b.act.clone()));
            }
            _ => {}
        });
        self.auto = self.main.clone().filter(|_| a.saves());
        self.fields.retain(|f| asked.contains(&f.id));
        // (those that were on at first are known now)
        self.marks_was.insert(String::new());
        if !self.marks.contains("") {
            self.marks = self.marks_was.clone();
        }
    }

    /// Someone goes away from it: what they have written there waits for them.
    fn keep_draft(&mut self) {
        if let Some(form) = self.form.clone().filter(|_| self.changed()) {
            let texts = self.fields.iter().filter(|f| f.changed()).map(|f| (f.id.clone(), f.text())).collect();
            self.drafts.insert(form, Draft { texts, chosen: self.chosen.clone(), marks: self.marks.clone() });
        }
    }

    fn values(&self) -> Value {
        let mut out: Map<String, Value> = self.fields.iter().map(|f| (f.id.clone(), f.text().into())).collect();
        out.extend(self.chosen.iter().map(|(id, v)| (id.clone(), json!(v))));
        out.insert("marks".into(), self.marks.iter().filter(|m| !m.is_empty()).cloned().collect::<Vec<_>>().into());
        out.into()
    }

    fn submit(&mut self, what: &str, cx: &mut Cx) {
        if !cx.addon.acts() {
            let v = self.values();
            self.sent = Some(v.clone());
            for (_, text, sent) in &mut self.tasks {
                let there = v.as_object().is_some_and(|o| o.values().any(|v| v.as_str().is_some_and(|v| v.contains(text.as_str()))));
                *sent = there.then_some(cx.addon.saved);
            }
            cx.addon.send(what, v, true);
        }
    }

    /// Save what has changed, where the service lets that happen by itself.
    fn save(&mut self, cx: &mut Cx) {
        let Some(what) = self.auto.clone().filter(|_| self.changed() && !cx.addon.acts()) else { return };
        let v = self.values();
        // (a page with nothing on it is not sent)
        let empty = self.fields.iter().all(|f| f.text().trim().is_empty()) && self.marks.iter().all(String::is_empty);
        if !empty && self.refused.as_ref() != Some(&v.to_string()) {
            // (if it does not take that, the same is not sent over and over)
            self.refused = Some(v.to_string());
            self.sent = Some(v.clone());
            cx.addon.save(&what, v);
        }
    }

    /// Write this line into the field, or take it out again.
    fn chip(&mut self, into: &str, line: &str, mark: &str) {
        let Some(f) = self.fields.iter_mut().find(|f| f.id == into) else { return };
        let text = f.text();
        let new = if self.marks.remove(mark) {
            text.lines().filter(|l| l.trim() != line.trim()).collect::<Vec<_>>().join("\n")
        } else {
            self.marks.insert(mark.into());
            if text.trim().is_empty() { line.into() } else { format!("{}\n{line}", text.trim_end()) }
        };
        f.put = Some(new);
    }

    /// Buttons in a row, the last one at `right`. The one that was pressed shows that it works. Returns where they begin.
    fn buttons(&mut self, ui: &mut Ui<Action>, cx: &Cx, all: &[Button], mut right: f32, cy: f32, high: f32) -> f32 {
        let green = ui.theme.accents.tasks;
        for b in all.iter().rev() {
            let works = !b.act.is_empty() && cx.addon.doing() == b.act;
            if !b.icon.is_empty() {
                let icon = match b.icon.as_str() {
                    "play" => Icon::Play,
                    "pause" => Icon::Pause,
                    "timer" => Icon::Stopwatch,
                    "pen" => Icon::Pen,
                    "link" => Icon::Expand,
                    n => Icon::from_name(n),
                };
                if works {
                    ui.face(Rect::new(right - high, cy - high / 2.0, high, high), high / 2.0, true, 1.0);
                    self.spins.push((right - high / 2.0, cy));
                } else {
                    ui.round_button(icon, right - high / 2.0, cy, high, b.main.then_some(green), &b.label, act(b));
                }
                right -= high + 6.0;
                continue;
            }
            let w = (ui.p.text_width(&b.label, 9.5, true) + 28.0).clamp(60.0, 220.0);
            let r = Rect::new(right - w, cy - high / 2.0, w, high);
            if works {
                ui.face(r, high / 2.0, true, 1.0);
                self.spins.push((r.x + w / 2.0, cy));
            } else if b.main {
                ui.filled_button(r, &b.label, green, Some(act(b)));
            } else {
                ui.button(r, &b.label, act(b));
            }
            right -= w + 8.0;
        }
        right
    }

    fn row(&mut self, ui: &mut Ui<Action>, cx: &Cx, r: Rect, b: &Block) {
        let Block::Row { title, sub, warn, at, bar, buttons } = b else { return };
        let th = *ui.theme;
        let cy = r.y + r.h / 2.0;
        ui.card(Rect { h: r.h - 2.0, ..r }, 12.0);
        let mut end = ui.of(title, |ui| self.buttons(ui, cx, buttons, r.x + r.w - 9.0, cy - 1.0, 28.0)) - 6.0;
        let since = cx.time - cx.addon.paged;
        if let Some(bar) = bar {
            let part = bar.part(since);
            let w = ui.label(&times(bar, since), end, cy - if part.is_some() { 8.0 } else { 1.0 }, 9.0, bar.runs, if bar.runs { th.text } else { th.dim }, None, Align::Right).max(84.0);
            if let Some(p) = part {
                ui.meter(end - w, cy + 8.0, w, p.min(1.0), colour(&th, part));
            }
            end -= w + 12.0;
        }
        let (x, w) = (r.x + 14.0, end - r.x - 14.0);
        let up = if sub.is_empty() { 1.0 } else { 9.0 };
        ui.label(title, x, cy - up, 10.0, true, th.text, Some(w), Align::Left);
        let link = cx.addon.issue(sub);
        let sw = ui.label(sub, x, cy + 8.0, 8.5, false, if *warn { th.accents.calendar } else { th.dim }, Some(w - if link.is_some() { 20.0 } else { 0.0 }), Align::Left);
        if !at.is_empty() {
            ui.click(Rect { w: end - r.x, h: r.h - 2.0, ..r }, title, Action::AddOn(Do::Open(at.clone())));
        }
        // (a small sign right behind the number, that opens it)
        if let Some(link) = link {
            let b = Rect::new(x + sw + 3.0, cy - 1.0, 18.0, 18.0);
            let over = ui.hovered(b);
            if over {
                ui.face(b, 9.0, true, 1.0);
            }
            ui.p.icon(Icon::Expand, b.x + 3.5, b.y + 3.5, 11.0, if over { th.text } else { th.accents.control }, ui.a);
            ui.of(title, |ui| ui.click(b, t("addon.open_link"), Action::AddOn(Do::Url(link))));
        }
    }

    fn choice(&self, ui: &mut Ui<Action>, r: Rect, id: &str, label: &str, values: &[Choice], many: bool) {
        let (th, cy) = (*ui.theme, r.y + r.h / 2.0);
        ui.name(label, r.x + 4.0, cy, 10.0, th.text, NAME);
        let of = Rect::new(r.x + NAME + 12.0, r.y + 2.0, r.w - NAME - 12.0, r.h - 4.0);
        let chosen = self.chosen.get(id).map_or(&[][..], |v| v);
        ui.of(label, |ui| {
            let labels: Vec<&str> = values.iter().map(|v| v.label.as_str()).collect();
            let widest = labels.iter().map(|l| ui.p.text_width(l, 9.0, true) + 26.0).fold(56.0, f32::max) * labels.len() as f32;
            if values.len() <= BESIDE && !many && !values.is_empty() && widest <= of.w {
                let now = values.iter().position(|v| chosen.contains(&v.value)).unwrap_or(usize::MAX);
                return ui.segmented(Rect { w: widest, ..of }, &labels, now, |i| Action::AddOn(Do::Choose(id.into(), values[i].value.clone())));
            }
            let names: Vec<&str> = values.iter().filter(|v| chosen.contains(&v.value)).map(|v| v.label.as_str()).collect();
            let text = if names.is_empty() { "–".into() } else { names.join(", ") };
            let w = (ui.p.text_width(&text, 9.5, false) + 48.0).clamp(120.0, of.w);
            let b = Rect { w, ..of };
            ui.card(b, 10.0);
            ui.label(&text, b.x + 12.0, cy, 9.5, false, th.text, Some(w - 40.0), Align::Left);
            ui.p.icon(Icon::ChevronDown, b.x + w - 22.0, cy - 6.0, 12.0, th.dim, ui.a);
            ui.click(b, &text, Action::AddOn(Do::List(Some(id.into()))));
        });
    }

    /// Things to press, in rows. Those that are chosen have a tick, the others a plus. Returns how high they are.
    fn flow(ui: &mut Ui<Action>, r: Rect, all: &[(String, bool, Action)]) -> f32 {
        let (th, green) = (*ui.theme, ui.theme.accents.tasks);
        let (mut x, mut y) = (r.x, r.y);
        for (label, on, act) in all {
            let w = chip_width(ui, label, r.w);
            if x > r.x && x + w > r.x + r.w {
                (x, y) = (r.x, y + CHIP + 4.0);
            }
            if y + CHIP > r.y + r.h + 0.5 {
                break;
            }
            let c = Rect::new(x, y, w, CHIP);
            let fg = if *on { ui.filled(c, CHIP / 2.0, green) } else {
                ui.card(c, CHIP / 2.0);
                th.text
            };
            ui.p.icon(if *on { Icon::Check } else { Icon::Plus }, x + 8.0, y + CHIP / 2.0 - 5.5, 11.0, fg, if *on { ui.a } else { 0.7 * ui.a });
            ui.label(label, x + 23.0, y + CHIP / 2.0, 8.5, *on, fg, Some(w - 32.0), Align::Left);
            ui.click_is(c, label, Is::Check(*on), act.clone());
            x += w + 6.0;
        }
        y + CHIP - r.y
    }

    fn chips_of(&self, ui: &mut Ui<Action>, r: Rect, into: &str, items: &[Chip]) {
        if items.is_empty() {
            return;
        }
        let th = *ui.theme;
        ui.label(t("addon.or_add"), r.x + 4.0, r.y + 6.0, 8.5, false, th.dim, Some(r.w - 8.0), Align::Left);
        let one = |c: &Chip| (c.label.clone(), self.marks.contains(&c.mark), Action::AddOn(Do::Chip(into.into(), c.text.clone(), c.mark.clone())));
        let (all, open) = (rows(ui, r.w, items), self.chips.contains(into));
        let n = if open { all } else { all.min(CHIPS) };
        let high = n as f32 * (CHIP + 4.0) - 4.0;
        Self::flow(ui, Rect::new(r.x, r.y + ABOVE, r.w, high), &items.iter().map(one).collect::<Vec<_>>());
        if all > CHIPS {
            let label = t(if open { "notes.less" } else { "addon.all" });
            let b = Rect::new(r.x, r.y + ABOVE + high + 4.0, ui.p.text_width(label, 8.5, true) + 28.0, CHIP);
            ui.label(label, b.x + 4.0, b.y + CHIP / 2.0, 8.5, true, th.dim, None, Align::Left);
            ui.p.icon(if open { Icon::ChevronUp } else { Icon::ChevronDown }, b.x + b.w - 18.0, b.y + 7.0, 10.0, th.dim, ui.a);
            ui.click(b, label, Action::AddOn(Do::Chips(into.into())));
        }
    }

    fn block(&mut self, ui: &mut Ui<Action>, cx: &Cx, r: Rect, b: &Block) {
        let th = *ui.theme;
        let cy = r.y + r.h / 2.0;
        match b {
            Block::Title { text } => _ = ui.label(text, r.x + 4.0, cy + 2.0, 10.5, true, th.text, Some(r.w - 8.0), Align::Left),
            Block::Text { text, warn } => _ = ui.label(text, r.x + 4.0, cy, 9.5, false, if *warn { th.accents.focus } else { th.dim }, Some(r.w - 8.0), Align::Left),
            Block::Row { .. } => self.row(ui, cx, r, b),
            Block::Field { id, label, hint, lines, .. } => {
                let Some(f) = self.fields.iter_mut().find(|f| f.id == *id) else { return };
                if let Some(text) = f.put.take() {
                    f.field.set_text(&text, ui.p.text);
                }
                f.seen = true;
                let r = if *lines > 1 {
                    ui.label(label, r.x + 4.0, r.y + 10.0, 9.5, true, th.text, Some(r.w - 8.0), Align::Left);
                    Rect::new(r.x, r.y + 24.0, r.w, r.h - 24.0)
                } else if !hint.is_empty() {
                    ui.name(label, r.x + 4.0, cy, 10.0, th.text, NAME);
                    Rect::new(r.x + NAME + 12.0, r.y, r.w - NAME - 12.0, r.h)
                } else { r };
                ui.of(label, |ui| f.field.draw(ui, r, cx.now));
            }
            Block::Choice { id, label, values, many, .. } => self.choice(ui, r, id, label, values, *many),
            Block::Chips { into, items } => self.chips_of(ui, r, into, items),
            Block::Buttons { items } => {
                let from = self.buttons(ui, cx, items, r.x + r.w, cy, 30.0);
                // (beside them: whether all of it is saved)
                if items.iter().any(|b| b.fields && b.main) {
                    let state = if cx.addon.acts() { "addon.saving" } else if self.changed() { "addon.unsaved" } else { "" };
                    if !state.is_empty() {
                        ui.label(t(state), from - 6.0, cy, 9.0, false, th.dim, Some(from - r.x - 10.0), Align::Right);
                    }
                }
            }
            Block::Columns { parts } => {
                let w = (r.w + 14.0) / parts.len().max(1) as f32;
                for (i, part) in parts.iter().enumerate() {
                    let mut y = r.y;
                    for b in part {
                        let h = self.high(ui, w - 14.0, b);
                        self.block(ui, cx, Rect::new(r.x + w * i as f32, y, w - 14.0, h), b);
                        y += h + GAP;
                    }
                }
            }
            Block::Unknown => {}
        }
    }

    /// Something as high as `all` in `r`, as far down as it is now, with a thin bar for that.
    fn gliding(&mut self, ui: &mut Ui<Action>, cx: &Cx, r: Rect, all: f32) -> f32 {
        let at = self.glide.step(cx.now, all, r.h, cx.calm);
        if let Some((from, high)) = self.glide.bar(r.h) {
            ui.p.round_rect(r.x + r.w + 5.0, r.y + from, 3.0, high, 1.5, ui.theme.text, 0.28 * ui.a);
        }
        at
    }

    /// Something over the whole page, with its name and a button that ends it. Returns what is left for it.
    fn sheet(ui: &mut Ui<Action>, r: Rect, label: &str, end: &str, what: Do) -> Rect {
        let th = *ui.theme;
        ui.label(label, r.x + 4.0, r.y + 14.0, 11.0, true, th.text, Some(r.w - 140.0), Align::Left);
        let w = (ui.p.text_width(end, 9.5, true) + 28.0).max(76.0);
        ui.tint_button(Rect::new(r.x + r.w - w, r.y, w, 28.0), end, th.accents.tasks, Action::AddOn(what));
        Rect::new(r.x, r.y + 38.0, r.w, r.h - 38.0)
    }

    /// All values of a choice, over the whole page.
    fn values_of(&mut self, ui: &mut Ui<Action>, cx: &Cx, r: Rect, label: &str, id: &str, values: &[Choice], many: bool) {
        let r = Self::sheet(ui, r, label, t(if many { "control.done" } else { "tasks.cancel" }), Do::List(None));
        let chosen = self.chosen.get(id).cloned().unwrap_or_default();
        let all: Vec<_> = values.iter().map(|v| (v.label.clone(), chosen.contains(&v.value), Action::AddOn(Do::Choose(id.into(), v.value.clone())))).collect();
        let chips: Vec<Chip> = values.iter().map(|v| Chip { label: v.label.clone(), ..Chip::default() }).collect();
        let high = rows(ui, r.w, &chips) as f32 * (CHIP + 4.0) - 4.0;
        let at = self.gliding(ui, cx, r, high);
        ui.inside(r, |ui| _ = Self::flow(ui, Rect::new(r.x, r.y - at, r.w, high), &all));
    }

    /// Its pages: the ones in front, and a button for all of them. Returns where they end.
    fn tabs_in(&self, ui: &mut Ui<Action>, cx: &Cx, area: Rect) -> f32 {
        let (th, a) = (*ui.theme, &cx.addon);
        let (v, open) = (&a.view, page_of(a.wanted()).to_string());
        let shown = front(v, &a.front, &open);
        let mut x = area.x;
        let cy = area.y + TABS / 2.0;
        let most = (area.w * 0.66 / shown.len().max(1) as f32).max(70.0);
        for i in &shown {
            let (tab, on) = (&v.tabs[*i], v.tabs[*i].at == open);
            let w = ui.p.text_width(&tab.label, 10.0, true).min(most - 22.0);
            let b = Rect::new(x, area.y, w + 22.0, TABS);
            let over = ui.hovered(b);
            ui.label(&tab.label, x + 11.0, cy - 1.0, 10.0, on, if on || over { th.text } else { th.dim }, Some(w), Align::Left);
            if on {
                ui.p.round_rect(x + 11.0, area.y + TABS - 4.0, w, 2.0, 1.0, th.accents.tasks, ui.a);
            }
            ui.click_is(b, &tab.label, Is::Choice(on), Action::AddOn(Do::Open(tab.at.clone())));
            x += b.w;
        }
        if shown.len() < v.tabs.len() || !a.front.is_empty() {
            let b = Rect::new(x + 2.0, area.y, 30.0, TABS);
            let over = ui.hovered(b);
            if over || self.tabs {
                ui.face(b, TABS / 2.0, over, 1.0);
            }
            for i in 0..3 {
                ui.p.circle(b.x + 9.0 + 6.0 * i as f32, cy, 1.6, if over || self.tabs { th.text } else { th.dim }, ui.a);
            }
            ui.click(b, t("addon.pages"), Action::AddOn(Do::Tabs));
            x += 34.0;
        }
        x
    }

    /// All its pages, and which of them are in front.
    fn all_tabs(&mut self, ui: &mut Ui<Action>, cx: &Cx, r: Rect) {
        let (th, a) = (*ui.theme, &cx.addon);
        let r = Self::sheet(ui, r, t("addon.pages"), t("control.done"), Do::Tabs);
        ui.label(t("addon.front"), r.x + 4.0, r.y + 2.0, 9.0, false, th.dim, Some(r.w - 8.0), Align::Left);
        let r = Rect::new(r.x, r.y + 16.0, r.w, r.h - 16.0);
        let first = front(&a.view, &a.front, "");
        let one = LINE + 6.0;
        let at = self.gliding(ui, cx, r, a.view.tabs.len() as f32 * one - 6.0);
        ui.inside(r, |ui| for (i, tab) in a.view.tabs.iter().enumerate() {
            let b = Rect::new(r.x, r.y + one * i as f32 - at, r.w, LINE);
            let over = ui.hovered(b);
            ui.face(b, 12.0, over, 0.7);
            ui.label(&tab.label, b.x + 14.0, b.y + LINE / 2.0, 10.0, true, th.text, Some(b.w - 80.0), Align::Left);
            ui.click(b, &tab.label, Action::AddOn(Do::Open(tab.at.clone())));
            let on = first.contains(&i);
            ui.of(&tab.label, |ui| ui.icon_button(Icon::Pin, b.x + b.w - 20.0, b.y + LINE / 2.0, 24.0, on.then_some(th.accents.tasks), t(if on { "addon.not_front" } else { "addon.to_front" }), Some(Action::AddOn(Do::Front(tab.at.clone())))));
        });
    }

    /// What the page will be like, as long as nobody knows what is on it.
    fn blank(ui: &mut Ui<Action>, r: Rect) {
        let th = *ui.theme;
        for i in 0..((r.h / ROW) as usize).min(6) {
            let (y, a) = (r.y + ROW * i as f32, ui.a * (1.0 - 0.14 * i as f32));
            ui.p.round_rect(r.x, y, r.w, ROW - 6.0, 12.0, th.text, 0.05 * a);
            ui.p.round_rect(r.x + 14.0, y + 11.0, r.w * [0.42, 0.55, 0.36][i % 3], 7.0, 3.5, th.text, 0.10 * a);
            ui.p.round_rect(r.x + 14.0, y + 24.0, r.w * [0.22, 0.17, 0.26][i % 3], 5.0, 2.5, th.text, 0.07 * a);
        }
    }
}

impl AddOn {
    /// What is on the page, as far down as it is.
    fn blocks(&mut self, ui: &mut Ui<Action>, cx: &Cx, r: Rect) {
        let v = &cx.addon.view;
        let mut listed = None;
        each(&v.blocks, &mut |b| {
            if let Block::Choice { id, label, values, many, .. } = b {
                if self.list.as_ref() == Some(id) {
                    listed = Some((id, label, values, *many));
                }
            }
        });
        if let Some((id, label, values, many)) = listed {
            return self.values_of(ui, cx, r, label, id, values, many);
        }
        let mut all: Vec<(&Block, f32, f32)> = Vec::new();
        let mut y = 0.0;
        for b in &v.blocks {
            let h = self.high(ui, r.w, b);
            if h > 0.0 {
                all.push((b, y, h));
                y += h + if matches!(b, Block::Row { .. }) { 2.0 } else { GAP };
            }
        }
        // (the buttons at its end stay in sight, whatever is above them)
        let mut r = r;
        if y - GAP > r.h + 0.5 && matches!(all.last(), Some((Block::Buttons { .. }, ..))) {
            if let Some((b, at, h)) = all.pop() {
                self.block(ui, cx, Rect::new(r.x, r.y + r.h - h, r.w, h), b);
                (y, r.h) = (at, r.h - h - GAP);
            }
        }
        let foot = r.y + r.h + if y > r.h { GAP + LINE } else { 0.0 };
        let at = self.gliding(ui, cx, r, y - GAP);
        for (b, y, h) in all {
            let b_at = Rect::new(r.x, r.y + y - at, r.w, h);
            let (from, to) = (b_at.y.max(r.y), (b_at.y + h).min(r.y + r.h));
            if to - from < 1.0 {
                continue;
            }
            let mut one = |ui: &mut Ui<Action>| self.block(ui, cx, b_at, b);
            if to - from > h - 0.5 {
                one(ui);
            } else {
                // (what is cut by an edge fades towards it)
                let was = ui.a;
                ui.a *= ((to - from) / h).clamp(0.0, 1.0).sqrt();
                ui.inside(Rect::new(r.x, from, r.w, to - from), one);
                ui.a = was;
            }
        }
        self.spins.retain(|s| s.1 > r.y + 8.0 && s.1 < foot - 8.0);
    }
}

impl Page for AddOn {
    fn id(&self) -> PageId {
        PageId::AddOn
    }

    fn size(&self, _cx: &Cx) -> (f32, f32) {
        SIZE
    }

    fn draw(&mut self, ui: &mut Ui<Action>, cx: &Cx, area: Rect) {
        let (th, a) = (*ui.theme, &cx.addon);
        let v = &a.view;
        self.fields.iter_mut().for_each(|f| f.seen = false);
        if v.name.is_empty() {
            let why = a.fault.as_deref().unwrap_or(t("addon.asks"));
            let name = if a.on() { crate::addon::place(a.link()) } else { t("page.addon") };
            return super::empty(ui, area, Icon::Clipboard, th.dim, name, if a.on() { why } else { t("addon.none") });
        }
        if !a.blank {
            self.follow(a);
        }
        self.spins.clear();
        let wide = self.tabs_in(ui, cx, area) - area.x;
        // (beside them: how the last thing went)
        let bad = a.fault.is_some() || a.bad;
        let said = a.fault.as_deref().unwrap_or(&a.said);
        let end = area.x + area.w - 4.0;
        let right = end - if a.loads() { SPINNER + 8.0 } else { 0.0 };
        ui.label(said, right, area.y + TABS / 2.0, 9.0, bad, if bad { th.accents.calendar } else { th.dim }, Some((right - area.x - wide - 12.0).max(20.0)), Align::Right);
        let r = Rect::new(area.x, area.y + TABS + 8.0, area.w, area.h - TABS - 8.0);
        if self.tabs {
            return self.all_tabs(ui, cx, r);
        }
        if a.blank {
            Self::blank(ui, r);
        } else if let Some((_, text)) = a.offers.first().filter(|_| !a.loads() && page_of(&v.at) == page_of(&a.tasks) && self.into.is_none() && self.boxes().len() > 1) {
            // (which of the boxes: they have the names they have on the page)
            let r = Self::sheet(ui, r, t("addon.into"), t("tasks.cancel"), Do::Into(None));
            ui.label(text, r.x + 4.0, r.y + 2.0, 10.0, false, th.dim, Some(r.w - 8.0), Align::Left);
            let mut names = BTreeMap::new();
            each(&v.blocks, &mut |b| if let Block::Field { id, label, .. } = b { _ = names.insert(id.clone(), label.clone()) });
            // (also which view of the page it is, such as the morning's: that can be changed here)
            let mut top = 20.0;
            let mut ways = Vec::new();
            each(&v.blocks, &mut |b| if let Block::Choice { id, label, values, many: false, go, .. } = b { if !go.is_empty() { ways.push((id, label, values)) } });
            for (id, label, values) in ways.into_iter().take(2) {
                self.choice(ui, Rect::new(r.x, r.y + top, r.w, LINE), id, label, values, false);
                top += LINE + 8.0;
            }
            for (n, i) in self.boxes().into_iter().enumerate().take(5) {
                let id = &self.fields[i].id;
                let b = Rect::new(r.x, r.y + top + (LINE + 6.0) * n as f32, r.w, LINE);
                let over = ui.hovered(b);
                let name = names.get(id).filter(|n| !n.is_empty()).unwrap_or(id);
                ui.face(b, 12.0, over, 0.8);
                ui.label(name, b.x + 14.0, b.y + LINE / 2.0, 10.0, true, th.text, Some(b.w - 28.0), Align::Left);
                ui.click(b, name, Action::AddOn(Do::Into(Some(id.clone()))));
            }
        } else {
            self.blocks(ui, cx, r);
        }
        if a.loads() {
            self.spins.push((end - SPINNER / 2.0, area.y + TABS / 2.0));
        }
    }

    fn act(&mut self, a: Action, cx: &mut Cx) -> Option<Outcome> {
        let Action::AddOn(what) = a else { return None };
        match what {
            Do::Open(at) => {
                self.save(cx);
                if page_of(&at) != page_of(cx.addon.wanted()) {
                    self.glide.reset();
                }
                (self.list, self.tabs) = (None, false);
                let v = self.values();
                cx.addon.go(&at, v);
            }
            Do::Send(what) => cx.addon.send(&what, Value::Null, true),
            Do::Submit(what) => self.submit(&what, cx),
            Do::Into(None) => cx.addon.offers.clear(),
            Do::Into(to) => self.into = to,
            Do::Tabs => {
                self.tabs = !self.tabs;
                self.glide.reset();
            }
            Do::Chips(into) => if !self.chips.remove(&into) { _ = self.chips.insert(into) },
            Do::Front(at) => {
                let a = &cx.addon;
                let mut all: Vec<String> = front(&a.view, &a.front, "").into_iter().map(|i| a.view.tabs[i].at.clone()).collect();
                match all.iter().position(|t| *t == at) {
                    // (one there is always)
                    Some(i) if all.len() > 1 => _ = all.remove(i),
                    Some(_) => {}
                    None => all.push(at),
                }
                return Some(Outcome::AddOnFront(all));
            }
            Do::Url(url) => return url.starts_with("https://").then_some(Outcome::OpenUrl(url)),
            Do::Chip(into, line, mark) => self.chip(&into, &line, &mark),
            Do::List(id) => {
                self.list = id;
                self.glide.reset();
            }
            Do::Choose(id, value) => {
                let (mut many, mut keep, mut go) = (false, false, String::new());
                each(&cx.addon.view.blocks, &mut |b| {
                    if let Block::Choice { id: i, many: m, keep: k, go: g, .. } = b {
                        if *i == id {
                            (many, keep, go) = (*m, *k, g.clone());
                        }
                    }
                });
                let now = self.chosen.entry(id.clone()).or_default();
                match now.iter().position(|v| *v == value) {
                    Some(i) if many => _ = now.remove(i),
                    _ if many => now.push(value.clone()),
                    _ => *now = vec![value.clone()],
                }
                if !many && self.list.take().is_some() {
                    self.glide.reset();
                }
                if keep {
                    return Some(Outcome::AddOnKeeps(id, value));
                }
                if !go.is_empty() {
                    cx.addon.go(&go, self.values());
                }
            }
            Do::Focus => _ = cx.act(&Action::AddOn(Do::Focus)),
        }
        None
    }

    fn refresh(&mut self, cx: &mut Cx) {
        cx.addon.look(cx.time);
    }

    fn fields(&mut self, cx: &Cx) -> Vec<&mut TextField> {
        let asks = !cx.addon.offers.is_empty() && self.into.is_none() && self.boxes().len() > 1;
        let covered = self.list.is_some() || self.tabs || asks;
        self.fields.iter_mut().filter(|f| f.seen && !covered).map(|f| &mut f.field).collect()
    }

    fn submitted(&mut self, cx: &mut Cx) -> Option<Outcome> {
        if let Some(what) = self.main.clone() {
            self.submit(&what, cx);
        }
        None
    }

    /// (while nobody writes, the keys go through the page)
    fn key(&mut self, key: &Key, _m: ModifiersState, _cx: &mut Cx) -> bool {
        let by = match key {
            Key::Named(NamedKey::ArrowDown) => 60.0,
            Key::Named(NamedKey::ArrowUp) => -60.0,
            Key::Named(NamedKey::PageDown) => 220.0,
            Key::Named(NamedKey::PageUp) => -220.0,
            _ => return false,
        };
        !self.fields.iter().any(|f| f.field.focused) && self.glide.by(by) == Some(true)
    }

    fn scroll(&mut self, _at: (f32, f32), by: f32) -> Option<bool> {
        self.glide.by(by)
    }

    fn spinners(&self, _cx: &Cx) -> Vec<(f32, f32)> {
        self.spins.clone()
    }

    /// It saves by itself a while after the last change.
    fn rests(&mut self, now: Instant, cx: &mut Cx) -> Option<Outcome> {
        // a task from the list: what is there already is never replaced
        let here = !cx.addon.blank && !cx.addon.loads() && !cx.addon.acts() && page_of(&cx.addon.view.at) == page_of(&cx.addon.tasks);
        let ready = here && self.form.as_ref().is_some_and(|f| *f == (cx.addon.view.at.clone(), cx.addon.view.form.clone()));
        while ready && !cx.addon.offers.is_empty() {
            // (where there are several boxes, such as for what is done and what is planned, someone says which)
            let Some(i) = self.place() else {
                if self.fields.is_empty() {
                    cx.addon.offers.clear();
                    cx.addon.said = t("addon.no_field").into();
                }
                break;
            };
            let f = &mut self.fields[i];
            let text = f.text();
            let (old, new) = (text.trim_end(), cx.addon.offers[0].1.clone());
            if old.trim().is_empty() {
                f.put = Some(new);
            } else if f.field.many_lines() {
                // (below the others)
                if !old.lines().any(|l| l.trim() == new) {
                    f.put = Some(format!("{old}\n{new}"));
                }
            } else {
                // (one line has room for one: the next comes when that is sent)
                if cx.addon.said.is_empty() {
                    cx.addon.said = t("addon.written").into();
                }
                break;
            }
            let (id, text) = cx.addon.offers.remove(0);
            if cx.addon.offers.is_empty() {
                self.into = None; // (the next one may be for another)
            }
            self.tasks.retain(|k| k.0 != id);
            self.tasks.push((id, text, None));
        }
        // they were sent, and taken
        let saved = cx.addon.saved;
        let gone: Vec<u64> = self.tasks.extract_if(.., |k| k.2.is_some_and(|n| saved > n)).map(|k| k.0).collect();
        gone.into_iter().for_each(|id| cx.tasks.set_sent(now, id));
        // it saves by itself
        if self.auto.is_some() && self.changed() {
            let v = self.values().to_string();
            match &self.typed {
                Some((was, since)) if *was == v => {
                    if now >= *since + RESTS {
                        self.save(cx);
                    }
                }
                _ => self.typed = Some((v, now)),
            }
        }
        None
    }

    fn left(&mut self, cx: &mut Cx) {
        self.save(cx);
        (self.tabs, self.list) = (false, None);
    }

    fn frame_every(&self, cx: &Cx) -> Option<Duration> {
        if self.glide.moves() {
            return Some(FRAME);
        }
        let types = self.fields.iter().filter_map(|f| f.field.frame_every()).min();
        let saves = (self.auto.is_some() && self.changed()).then_some(Duration::from_millis(500));
        types.into_iter().chain(saves).min().or(cx.addon.runs().map(|_| Duration::from_secs(10)))
    }
}
