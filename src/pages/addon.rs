//! What an add-on shows (`crate::addon`): its pages, lists, fields and buttons, each drawn with our own controls.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use serde_json::{json, Map, Value};

use super::{Action, Cx, Outcome, Page, PageId, SPINNER};
use crate::addon::{hours, Bar, Block, Button, Chip, Choice, Running, View};
use crate::draw::{Align, Icon, Rgb};
use crate::i18n::t;
use crate::ui::access::Is;
use crate::ui::textfield::TextField;
use crate::ui::theme::Theme;
use crate::ui::{Rect, Ui};
use crate::draw::Painter;
use crate::widgets::{look, Kind, Size, Widget};

const SIZE: (f32, f32) = (690.0, 356.0);
const TABS: f32 = 26.0;
const GAP: f32 = 8.0;
const ROW: f32 = 46.0;
const LINE: f32 = 32.0;
const CHIP: f32 = 24.0;
/// Rows of chips in sight.
const CHIPS: usize = 2;
const NAME: f32 = 96.0;
/// So far a finger pulls for the next part of a list.
const STEP: f32 = 30.0;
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
    /// More of the page, or of the list.
    Turn(i32),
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

/// The task that runs, in the closed notch, between these two.
pub fn pill(p: &mut Painter, th: &Theme, r: &Running, since: f64, (l, right, cy): (f32, f32, f32), a: f32) {
    let part = r.bar.part(since);
    let rgb = colour(th, part);
    p.icon(Icon::Play, l + 2.0, cy - 6.0, 12.0, rgb, a);
    let time = p.text(&hours(r.bar.now(since)), right, cy - 8.0, 10.5, true, th.text, a, None, Align::Right);
    let (x, w) = (l + 23.0, right - time - l - 33.0);
    match part {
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
    seen: bool,
}

#[derive(Default)]
pub struct AddOn {
    /// Whose fields these are.
    form: Option<(String, String)>,
    fields: Vec<Written>,
    chosen: BTreeMap<String, Vec<String>>,
    marks: BTreeSet<String>,
    list: Option<String>,
    from: usize,
    /// The first one that did not fit any more.
    until: usize,
    /// There is something after that; and so far it was pulled towards it.
    more: bool,
    pulled: f32,
    main: Option<String>,
    spin: Option<(f32, f32)>,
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

fn high(b: &Block) -> f32 {
    match b {
        Block::Title { .. } => 22.0,
        Block::Text { .. } => 20.0,
        Block::Row { .. } => ROW,
        Block::Field { lines, .. } if *lines > 1 => 24.0 + 16.0 * (*lines).min(8) as f32 + 14.0,
        Block::Field { .. } | Block::Choice { .. } | Block::Buttons { .. } => LINE,
        Block::Chips { items, .. } if items.is_empty() => 0.0,
        Block::Chips { .. } => CHIPS as f32 * (CHIP + 4.0) - 4.0,
        Block::Columns { parts } => parts.iter().map(|p| p.iter().map(|b| high(b) + GAP).sum::<f32>() - GAP).fold(0.0, f32::max),
        Block::Unknown => 0.0,
    }
}

impl AddOn {
    /// What the page asks for, filled in; what was written stays while it is the same form.
    fn follow(&mut self, v: &View) {
        let form = (v.at.clone(), v.form.clone());
        if self.form.as_ref() != Some(&form) {
            *self = AddOn { form: Some(form), ..AddOn::default() };
        }
        self.main = None;
        each(&v.blocks, &mut |b| match b {
            Block::Field { id, label, hint, value, lines } if self.fields.iter().all(|f| f.id != *id) => {
                self.fields.push(Written { id: id.clone(), field: TextField::new(if hint.is_empty() && *lines < 2 { label } else { hint }, *lines > 1), put: Some(value.clone()).filter(|v| !v.is_empty()), seen: false });
            }
            Block::Choice { id, value, .. } if !self.chosen.contains_key(id) => _ = self.chosen.insert(id.clone(), value.clone()),
            Block::Chips { items, .. } if !self.marks.contains("") => self.marks.extend(items.iter().filter(|c| c.on).map(|c| c.mark.clone())),
            Block::Buttons { items } => self.main = self.main.take().or(items.iter().find(|b| b.main && b.fields).map(|b| b.act.clone())),
            _ => {}
        });
        self.marks.insert(String::new()); // (those that were on at first are known now)
    }

    fn values(&self) -> Value {
        let mut out: Map<String, Value> = self.fields.iter().map(|f| (f.id.clone(), f.put.clone().unwrap_or_else(|| f.field.text()).into())).collect();
        out.extend(self.chosen.iter().map(|(id, v)| (id.clone(), json!(v))));
        out.insert("marks".into(), self.marks.iter().filter(|m| !m.is_empty()).cloned().collect::<Vec<_>>().into());
        out.into()
    }

    /// Write this line into the field, or take it out again.
    fn chip(&mut self, into: &str, line: &str, mark: &str) {
        let Some(f) = self.fields.iter_mut().find(|f| f.id == into) else { return };
        let text = f.put.clone().unwrap_or_else(|| f.field.text());
        let new = if self.marks.remove(mark) {
            text.lines().filter(|l| l.trim() != line.trim()).collect::<Vec<_>>().join("\n")
        } else {
            self.marks.insert(mark.into());
            if text.trim().is_empty() { line.into() } else { format!("{}\n{line}", text.trim_end()) }
        };
        f.put = Some(new);
    }

    /// Buttons in a row, the last one at `right`. Returns where they begin.
    fn buttons(ui: &mut Ui<Action>, all: &[Button], mut right: f32, cy: f32, high: f32) -> f32 {
        let green = ui.theme.accents.tasks;
        for b in all.iter().rev() {
            if !b.icon.is_empty() {
                let icon = match b.icon.as_str() {
                    "play" => Icon::Play,
                    "pause" => Icon::Pause,
                    "timer" => Icon::Stopwatch,
                    "pen" => Icon::Pen,
                    "link" => Icon::Expand,
                    n => Icon::from_name(n),
                };
                ui.round_button(icon, right - high / 2.0, cy, high, b.main.then_some(green), &b.label, act(b));
                right -= high + 6.0;
                continue;
            }
            let w = (ui.p.text_width(&b.label, 9.5, true) + 28.0).clamp(60.0, 220.0);
            let r = Rect::new(right - w, cy - high / 2.0, w, high);
            if b.main { ui.filled_button(r, &b.label, green, Some(act(b))) } else { ui.button(r, &b.label, act(b)) }
            right -= w + 8.0;
        }
        right
    }

    fn row(ui: &mut Ui<Action>, cx: &Cx, r: Rect, b: &Block) {
        let Block::Row { title, sub, warn, at, bar, buttons } = b else { return };
        let th = *ui.theme;
        let cy = r.y + r.h / 2.0;
        ui.card(Rect { h: r.h - 2.0, ..r }, 12.0);
        let mut end = ui.of(title, |ui| Self::buttons(ui, buttons, r.x + r.w - 9.0, cy - 1.0, 28.0)) - 6.0;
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
        ui.label(sub, x, cy + 8.0, 8.5, false, if *warn { th.accents.calendar } else { th.dim }, Some(w), Align::Left);
        if !at.is_empty() {
            ui.click(Rect { w: end - r.x, h: r.h - 2.0, ..r }, title, Action::AddOn(Do::Open(at.clone())));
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

    /// Things to press, in rows. Returns how many had room.
    fn flow(ui: &mut Ui<Action>, r: Rect, all: &[(String, bool, Action)]) -> usize {
        let (th, green) = (*ui.theme, ui.theme.accents.tasks);
        let (mut x, mut y) = (r.x, r.y);
        for (i, (label, on, act)) in all.iter().enumerate() {
            let w = (ui.p.text_width(label, 8.5, *on) + 22.0).min(((r.w - 6.0) / 2.0).min(230.0));
            if x > r.x && x + w > r.x + r.w {
                (x, y) = (r.x, y + CHIP + 4.0);
            }
            if y + CHIP > r.y + r.h + 0.5 {
                return i;
            }
            let c = Rect::new(x, y, w, CHIP);
            let fg = if *on { ui.filled(c, CHIP / 2.0, green) } else {
                ui.card(c, CHIP / 2.0);
                th.text
            };
            ui.label(label, x + w / 2.0, y + CHIP / 2.0, 8.5, *on, fg, Some(w - 16.0), Align::Center);
            ui.click_is(c, label, Is::Check(*on), act.clone());
            x += w + 6.0;
        }
        all.len()
    }

    fn chips(&self, ui: &mut Ui<Action>, r: Rect, into: &str, items: &[Chip]) {
        let one = |c: &Chip| (c.label.clone(), self.marks.contains(&c.mark), Action::AddOn(Do::Chip(into.into(), c.text.clone(), c.mark.clone())));
        Self::flow(ui, r, &items.iter().map(one).collect::<Vec<_>>());
    }

    fn block(&mut self, ui: &mut Ui<Action>, cx: &Cx, r: Rect, b: &Block) {
        let th = *ui.theme;
        let cy = r.y + r.h / 2.0;
        match b {
            Block::Title { text } => _ = ui.label(text, r.x + 4.0, cy + 2.0, 10.5, true, th.text, Some(r.w - 8.0), Align::Left),
            Block::Text { text, warn } => _ = ui.label(text, r.x + 4.0, cy, 9.5, false, if *warn { th.accents.focus } else { th.dim }, Some(r.w - 8.0), Align::Left),
            Block::Row { .. } => Self::row(ui, cx, r, b),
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
            Block::Chips { into, items } => self.chips(ui, r, into, items),
            Block::Buttons { items } => _ = Self::buttons(ui, items, r.x + r.w, cy, 30.0),
            Block::Columns { parts } => {
                let w = (r.w + 14.0) / parts.len().max(1) as f32;
                for (i, part) in parts.iter().enumerate() {
                    let mut y = r.y;
                    for b in part {
                        self.block(ui, cx, Rect::new(r.x + w * i as f32, y, w - 14.0, high(b)), b);
                        y += high(b) + GAP;
                    }
                }
            }
            Block::Unknown => {}
        }
    }

    /// What comes after what is in sight, or before it.
    fn turn(&mut self, by: f32) -> bool {
        let page = self.until.saturating_sub(self.from).max(1);
        let to = match by {
            b if b < 0.0 => self.from.saturating_sub(page),
            _ if self.more => self.until,
            _ => self.from,
        };
        std::mem::replace(&mut self.from, to) != to
    }

    /// All values of a choice, over the whole page.
    fn values_of(&mut self, ui: &mut Ui<Action>, r: Rect, label: &str, id: &str, values: &[Choice], many: bool) {
        let th = *ui.theme;
        ui.label(label, r.x + 4.0, r.y + 14.0, 11.0, true, th.text, Some(r.w - 240.0), Align::Left);
        let name = t(if many { "control.done" } else { "tasks.cancel" });
        let w = (ui.p.text_width(name, 9.5, true) + 28.0).max(76.0);
        ui.tint_button(Rect::new(r.x + r.w - w, r.y, w, 28.0), name, th.accents.tasks, Action::AddOn(Do::List(None)));
        let chosen = self.chosen.get(id).cloned().unwrap_or_default();
        let all: Vec<_> = values.iter().skip(self.from).map(|v| (v.label.clone(), chosen.contains(&v.value), Action::AddOn(Do::Choose(id.into(), v.value.clone())))).collect();
        let shown = Self::flow(ui, Rect::new(r.x, r.y + 38.0, r.w, r.h - 38.0), &all);
        self.until = self.from + shown;
        self.more = self.until < values.len();
        Self::turns(ui, r.x + r.w - w - 12.0, r.y + 14.0, self.from > 0, self.more);
    }

    fn turns(ui: &mut Ui<Action>, right: f32, cy: f32, up: bool, down: bool) {
        if up || down {
            let go = |by| Some(Action::AddOn(Do::Turn(by)));
            ui.icon_button(Icon::ChevronUp, right - 42.0, cy, 24.0, None, t("tasks.up"), go(-1).filter(|_| up));
            ui.icon_button(Icon::ChevronDown, right - 13.0, cy, 24.0, None, t("tasks.down"), go(1).filter(|_| down));
        }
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
        self.follow(v);
        let labels: Vec<&str> = v.tabs.iter().map(|t| t.label.as_str()).collect();
        let now = v.tabs.iter().position(|t| a.at.split('?').next() == Some(&t.at)).unwrap_or(usize::MAX);
        let wide = labels.iter().map(|l| ui.p.text_width(l, 9.0, true) + 26.0).fold(56.0, f32::max) * labels.len() as f32;
        let wide = wide.min(area.w * 0.72);
        ui.segmented(Rect::new(area.x, area.y, wide, TABS), &labels, now, |i| Action::AddOn(Do::Open(v.tabs[i].at.clone())));
        // (beside them: how the last thing went)
        let bad = a.fault.is_some() || a.bad;
        let said = a.fault.as_deref().unwrap_or(&a.said);
        let r = Rect::new(area.x, area.y + TABS + 10.0, area.w, area.h - TABS - 10.0);

        let mut listed = None;
        each(&v.blocks, &mut |b| {
            if let Block::Choice { id, label, values, many, .. } = b {
                if self.list.as_ref() == Some(id) {
                    listed = Some((id, label, values, *many));
                }
            }
        });
        if let Some((id, label, values, many)) = listed {
            self.from = self.from.min(values.len().saturating_sub(1));
            return self.values_of(ui, r, label, id, values, many);
        }
        self.from = self.from.min(v.blocks.len().saturating_sub(1));
        let mut y = r.y;
        self.until = v.blocks.len();
        for (i, b) in v.blocks.iter().enumerate().skip(self.from) {
            let h = high(b);
            if y + h > r.y + r.h + 1.0 && i > self.from {
                self.until = i;
                break;
            }
            self.block(ui, cx, Rect::new(r.x, y, r.w, h), b);
            y += if h > 0.0 { h + if matches!(b, Block::Row { .. }) { 2.0 } else { GAP } } else { 0.0 };
        }
        self.more = self.until < v.blocks.len();
        let more = self.from > 0 || self.more;
        Self::turns(ui, area.x + area.w, area.y + TABS / 2.0, self.from > 0, self.more);
        self.spin = Some((area.x + area.w - if more { 66.0 } else { 4.0 } - SPINNER / 2.0, area.y + TABS / 2.0));
        let right = area.x + area.w - if more { 66.0 } else { 4.0 } - if a.busy() { SPINNER + 8.0 } else { 0.0 };
        ui.label(said, right, area.y + TABS / 2.0, 9.0, bad, if bad { th.accents.calendar } else { th.dim }, Some(right - area.x - wide - 12.0), Align::Right);
    }

    fn act(&mut self, a: Action, cx: &mut Cx) -> Option<Outcome> {
        let Action::AddOn(what) = a else { return None };
        match what {
            Do::Open(at) => {
                (self.list, self.from) = (None, 0);
                cx.addon.go(&at, self.values());
            }
            Do::Send(what) => cx.addon.send(&what, Value::Null, true),
            Do::Submit(what) => cx.addon.send(&what, self.values(), true),
            Do::Url(url) => return url.starts_with("https://").then_some(Outcome::OpenUrl(url)),
            Do::Chip(into, line, mark) => self.chip(&into, &line, &mark),
            Do::List(id) => (self.list, self.from) = (id, 0),
            Do::Turn(by) => _ = self.turn(by as f32),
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
                if !many {
                    (self.list, self.from) = (None, 0);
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

    fn fields(&mut self, _cx: &Cx) -> Vec<&mut TextField> {
        self.fields.iter_mut().filter(|f| f.seen && self.list.is_none()).map(|f| &mut f.field).collect()
    }

    fn submitted(&mut self, cx: &mut Cx) -> Option<Outcome> {
        if let Some(what) = self.main.clone() {
            cx.addon.send(&what, self.values(), true);
        }
        None
    }

    fn scroll(&mut self, _at: (f32, f32), by: f32) -> Option<bool> {
        if self.from == 0 && !self.more {
            return None;
        }
        self.pulled += by;
        if self.pulled.abs() < STEP {
            return Some(false);
        }
        let moves = self.turn(self.pulled);
        self.pulled = 0.0;
        Some(moves)
    }

    fn spinners(&self, cx: &Cx) -> Vec<(f32, f32)> {
        Vec::from_iter(cx.addon.busy().then_some(self.spin).flatten())
    }

    fn frame_every(&self, cx: &Cx) -> Option<Duration> {
        let types = self.fields.iter().filter_map(|f| f.field.frame_every()).min();
        types.or(cx.addon.runs().map(|_| Duration::from_secs(10)))
    }
}
