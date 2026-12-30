//! The to-do list: today's part in a ring, the tasks in the order they are due, and a form
//! to write or change one.

use std::time::Duration;

use super::{Action, Cx, Outcome, Page, PageId};
use crate::days;
use crate::draw::{Align, Icon};
use crate::i18n::{self, t, tf};
use crate::tasks::Task;
use crate::ui::access::Is;
use crate::ui::textfield::TextField;
use crate::ui::{Rect, Ui};

const ROWS: usize = 3;
const DAY: f64 = 86400.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Which {
    Start,
    Due,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Do {
    New,
    /// Change tasks, or tick them off again.
    Pen,
    Edit(u64),
    Tick(u64, bool),
    /// Begin a Pomodoro for it.
    Focus(u64),
    Delete(u64),
    /// Write it on the add-on's page for new tasks; and that is this one of its pages.
    Hand(u64),
    Place(usize),
    /// More rows of the list.
    Turn(i32),
    When(Which, Option<f64>),
    Save,
    Cancel,
}

struct Form {
    id: Option<u64>,
    field: TextField,
    fresh: bool, // not filled in yet
    start: Option<f64>,
    due: Option<f64>,
}

pub struct Tasks {
    form: Option<Form>,
    pen: bool,
    from: usize, // the first row shown
    hand: Option<u64>, // this one is to be sent, but where to?
}

impl Tasks {
    pub fn new() -> Tasks {
        Tasks { form: None, pen: false, from: 0, hand: None }
    }

    fn save(&mut self, cx: &mut Cx) {
        let Some(f) = self.form.take_if(|f| !f.field.text().trim().is_empty()) else { return };
        // due before it starts: then it starts when it is due
        let start = f.start.map(|s| s.min(f.due.unwrap_or(s)));
        cx.tasks.save(cx.now, cx.time, f.id, &f.field.text(), start, f.due);
    }
}

/// "Today 17:00", "Tomorrow 09:30", "24 Dec 09:30"
pub fn when(at: f64, time: f64) -> String {
    format!("{} {}", i18n::near_day(days::date(at), days::date(time)), super::clock_time(at))
}

fn form(ui: &mut Ui<Action>, cx: &Cx, area: Rect, f: &mut Form) {
    let th = *ui.theme;
    if std::mem::take(&mut f.fresh) {
        if let Some(t) = f.id.and_then(|id| cx.tasks.get(id)) {
            f.field.set_text(&t.text, ui.p.text);
        }
        f.field.focus(true);
    }
    f.field.draw(ui, Rect::new(area.x + 6.0, area.y + 4.0, area.w - 12.0, 36.0), cx.now);
    let today = days::date(cx.time);
    for (i, (which, name, at)) in [(Which::Start, "tasks.start", f.start), (Which::Due, "tasks.due", f.due)].into_iter().enumerate() {
        let cy = area.y + 66.0 + 36.0 * i as f32;
        ui.name(t(name), area.x + 10.0, cy, 10.0, th.text, 104.0);
        ui.of = t(name).into();
        let set = |v: Option<f64>| Some(Action::Tasks(Do::When(which, v)));
        let x = area.x + 120.0;
        let Some(at) = at else {
            // the next full hour, today or tomorrow
            let next = (cx.time / 3600.0).floor() * 3600.0 + 3600.0;
            ui.stepper(x, cy, 190.0, t("tasks.no_time"), (t("less"), None), (t("more"), set(Some(next))));
            continue;
        };
        let (day, m) = (days::date(at), days::minute(at));
        let on = |d: i64, m: u32| set(Some(days::at(days::plus(day, d), m)));
        let less = if day > today { on(-1, m) } else { set(None) };
        ui.stepper(x, cy, 190.0, &i18n::near_day(day, today), (t("less"), less), (t("more"), on(1, m)));
        let (h, min) = (m / 60, m % 60);
        let (hour, minute) = crate::clock::apart(m);
        ui.stepper(x + 206.0, cy, 116.0, &hour, (t("less"), on(0, (h + 23) % 24 * 60 + min)), (t("more"), on(0, (h + 1) % 24 * 60 + min)));
        ui.label(":", x + 330.0, cy, 11.0, true, th.text, None, Align::Center);
        let five = |by: u32| h * 60 + (min / 5 * 5 + by) % 60;
        ui.stepper(x + 338.0, cy, 116.0, &minute, (t("less"), on(0, five(55))), (t("more"), on(0, five(5))));
    }
    ui.of.clear();
    let y = area.y + 134.0;
    let mut right = area.x + area.w - 6.0;
    let mut place = |ui: &mut Ui<Action>, label: &str| {
        let w = (ui.p.text_width(label, 9.5, true) + 28.0).max(90.0);
        right -= w + 10.0;
        Rect::new(right + 10.0, y, w, 32.0)
    };
    let r = place(ui, t("tasks.save"));
    ui.tint_button(r, t("tasks.save"), th.accents.tasks, Action::Tasks(Do::Save));
    let r = place(ui, t("tasks.cancel"));
    ui.button(r, t("tasks.cancel"), Action::Tasks(Do::Cancel));
    if let Some(id) = f.id {
        let w = (ui.p.text_width(t("tasks.delete"), 9.5, true) + 28.0).max(90.0);
        ui.tint_button(Rect::new(area.x + 6.0, y, w, 32.0), t("tasks.delete"), th.accents.calendar, Action::Tasks(Do::Delete(id)));
    }
}

/// A round box to tick and the task's words. Returns how wide they are.
pub fn tick_row(ui: &mut Ui<Action>, task: &Task, x: f32, cy: f32, size: f32, w: f32) {
    let th = *ui.theme;
    let (done, green, r) = (task.done.is_some(), th.accents.tasks, size * 0.85);
    if done {
        ui.p.circle(x + r, cy, r, green, ui.a);
        ui.p.icon(Icon::Check, x + r * 0.35, cy - r * 0.65, r * 1.3, th.on_accent, ui.a);
    } else {
        ui.p.arc(x + r, cy, r - 0.8, 0.0, 360.0, 1.6, th.dim, ui.a);
    }
    let left = x + 2.0 * r + 10.0;
    let wide = ui.label(&task.text, left, cy, size, !done, if done { th.dim } else { th.text }, Some(w - 2.0 * r - 10.0), Align::Left);
    if done {
        ui.p.round_rect(left, cy - 0.5, wide, 1.2, 0.0, th.dim, ui.a);
    }
}

impl Page for Tasks {
    fn id(&self) -> PageId {
        PageId::Tasks
    }

    fn draw(&mut self, ui: &mut Ui<Action>, cx: &Cx, area: Rect) {
        if let Some(f) = &mut self.form {
            return form(ui, cx, area, f);
        }
        let (th, green) = (*ui.theme, ui.theme.accents.tasks);
        let act = |d: Do| Action::Tasks(d);
        if self.hand.is_some() {
            // (asked once; the Settings have it, too)
            ui.label(&tf("tasks.where", &[("name", crate::addon::called())]), area.x + 6.0, area.y + 14.0, 11.5, true, th.text, Some(area.w - 12.0), Align::Left);
            ui.p.text_block(t("tasks.where_hint"), area.x + 6.0, area.y + 28.0, area.w - 12.0, 2, 9.5, false, th.dim, ui.a);
            let (mut x, mut y) = (area.x + 6.0, area.y + 70.0);
            for (i, tab) in cx.addon.view.tabs.iter().enumerate() {
                let w = (ui.p.text_width(&tab.label, 9.5, true) + 30.0).min(area.w - 12.0);
                if x + w > area.x + area.w {
                    (x, y) = (area.x + 6.0, y + 38.0);
                }
                ui.button(Rect::new(x, y, w, 30.0), &tab.label, act(Do::Place(i)));
                x += w + 8.0;
            }
            let w = (ui.p.text_width(t("tasks.cancel"), 9.5, true) + 28.0).max(90.0);
            ui.button(Rect::new(area.x + area.w - w, area.y + area.h - 36.0, w, 32.0), t("tasks.cancel"), act(Do::Cancel));
            return;
        }
        let list = cx.tasks.list(cx.time);
        if list.is_empty() {
            // (nothing to count: only what one can do here)
            let (mid, y) = (area.x + area.w / 2.0, area.y + (area.h - 132.0) / 2.0);
            ui.p.icon(Icon::Done, mid - 19.0, y, 38.0, th.dim, ui.a);
            ui.label(t("tasks.none"), mid, y + 62.0, 13.0, true, th.text, Some(area.w - 40.0), Align::Center);
            let w = (ui.p.text_width(t("tasks.new"), 9.5, true) + 52.0).max(120.0);
            ui.filled_button(Rect::new(mid - w / 2.0, y + 92.0, w, 36.0), t("tasks.new"), green, Some(act(Do::New)));
            return;
        }
        let (done, all) = cx.tasks.count(cx.time);
        let (mx, my) = (area.x + 66.0, area.y + 64.0);
        ui.main(Rect::new(area.x, area.y - 2.0, 132.0, 132.0), green, |ui| {
            let (th, c) = (*ui.theme, ui.theme.accents.tasks);
            ui.ring(mx, my, 50.0, 8.0, if all > 0 { done as f32 / all as f32 } else { 0.0 }, c);
            ui.label(&format!("{done}/{all}"), mx, my - 6.0, 18.0, false, th.text, Some(84.0), Align::Center);
            ui.small(t("tasks.done"), mx, my + 16.0, 8.0, th.dim, 80.0);
        });
        ui.tint_button(Rect::new(area.x + 4.0, area.y + 138.0, 124.0, 32.0), t("tasks.new"), green, act(Do::New));
        self.from = self.from.min((list.len() - 1) / ROWS * ROWS);
        let (from, more) = (self.from, list.len() > ROWS);
        let r = Rect::new(area.x + 146.0, area.y + 2.0, area.w - 146.0, 172.0);
        if ui.block(green).is_none() {
            ui.divider(r.x + 4.0, r.y + 4.0, r.h - 8.0);
        }
        let h = if more { 45.0 } else { 52.0 };
        if more {
            // (below the rows: which of them these are, and the others)
            let (cy, right) = (r.y + r.h - 14.0, r.x + r.w);
            for (icon, name, by, x, can) in [(Icon::ChevronLeft, "tasks.up", -1, right - 46.0, from > 0), (Icon::ChevronRight, "tasks.down", 1, right - 15.0, from + ROWS < list.len())] {
                ui.icon_button(icon, x, cy, 28.0, None, t(name), can.then_some(act(Do::Turn(by))));
            }
            let which = format!("{}–{} / {}", from + 1, (from + ROWS).min(list.len()), list.len());
            ui.label(&which, right - 70.0, cy, 9.0, false, th.dim, None, Align::Right);
        }
        for (i, task) in list.iter().skip(from).take(ROWS).enumerate() {
            let cy = r.y + 8.0 + h * (i as f32 + 0.5);
            let right = r.x + r.w - 2.0;
            let done = task.done.is_some();
            let mut end = right;
            if i > 0 {
                ui.p.round_rect(r.x + 20.0, cy - h / 2.0, r.w - 22.0, 1.0, 0.0, th.faint, 0.5 * ui.a);
            }
            if self.pen {
                let c = Rect::new(right - 32.0, cy - 16.0, 32.0, 32.0);
                ui.of(&task.text, |ui| {
                    ui.round_button(Icon::Close, c.x + 16.0, cy, 28.0, Some(th.accents.calendar), t("tasks.delete"), act(Do::Delete(task.id)));
                    ui.round_button(Icon::Pen, c.x - 20.0, cy, 28.0, None, t("tasks.edit"), act(Do::Edit(task.id)));
                });
                end = c.x - 40.0;
            } else if !done {
                let w = ui.p.text_width(t("page.focus"), 9.5, true) + 26.0;
                ui.of(&task.text, |ui| ui.button(Rect::new(right - w, cy - 14.0, w, 28.0), t("page.focus"), act(Do::Focus(task.id))));
                end = right - w - 12.0;
                // (only with an add-on: it has this one, or someone may send it there)
                if cx.addon.on() && !cx.addon.view.tabs.is_empty() {
                    let name = crate::addon::called();
                    if task.sent {
                        ui.p.icon(Icon::Check, end - 13.0, cy - 6.5, 13.0, green, ui.a);
                        end -= 19.0 + ui.label(name, end - 19.0, cy, 8.5, false, th.dim, Some(90.0), Align::Right);
                    } else {
                        let label = crate::addon::lasting(&tf("tasks.send", &[("name", name)]));
                        ui.of(&task.text, |ui| ui.round_button(Icon::Send, end - 14.0, cy, 28.0, None, label, act(Do::Hand(task.id))));
                        end -= 28.0;
                    }
                    end -= 12.0;
                }
            }
            if let (Some(at), false) = (task.due.or(task.start), done) {
                let late = task.due.is_some_and(|d| d < cx.time);
                let rgb = if late { th.accents.calendar } else { th.dim };
                end -= ui.label(&when(at, cx.time), end, cy, 9.0, false, rgb, None, Align::Right) + 12.0;
            }
            let row = Rect::new(r.x + 8.0, cy - h / 2.0 + 4.0, end - r.x - 8.0, h - 8.0);
            tick_row(ui, task, r.x + 20.0, cy, 10.5, end - r.x - 20.0);
            let is = if self.pen { Is::Button } else { Is::Check(done) };
            ui.click_is(row, &task.text, is, act(if self.pen { Do::Edit(task.id) } else { Do::Tick(task.id, !done) }));
        }
    }

    fn header_buttons(&self, cx: &Cx) -> Vec<(Icon, &'static str, bool, Action)> {
        let any = self.form.is_none() && !cx.tasks.list(cx.time).is_empty();
        any.then(|| (Icon::Pen, t("tasks.change"), self.pen, Action::Tasks(Do::Pen))).into_iter().collect()
    }

    fn act(&mut self, a: Action, cx: &mut Cx) -> Option<Outcome> {
        let Action::Tasks(what) = a else { return None };
        match what {
            Do::New => {
                let field = TextField::new(t("tasks.what"), false);
                self.form = Some(Form { id: None, field, fresh: true, start: None, due: None });
            }
            Do::Edit(id) => {
                // (from Search: something may be half written here, and is not to be lost)
                self.save(cx);
                let task = cx.tasks.get(id)?;
                let field = TextField::new(t("tasks.what"), false);
                self.form = Some(Form { id: Some(id), field, fresh: true, start: task.start, due: task.due });
            }
            Do::Pen => self.pen = !self.pen,
            Do::Turn(by) => self.from = self.from.saturating_add_signed(by as isize * ROWS as isize),
            Do::Delete(id) => {
                cx.tasks.delete(cx.now, id);
                self.form = None;
                self.pen &= !cx.tasks.list(cx.time).is_empty();
            }
            Do::When(which, at) => {
                let at = at.map(|v| v.min(cx.time + 3650.0 * DAY));
                if let Some(f) = &mut self.form {
                    if which == Which::Start { f.start = at } else { f.due = at }
                }
            }
            Do::Save => self.save(cx),
            Do::Cancel => (self.form, self.hand) = (None, None),
            Do::Hand(id) => {
                let known = cx.addon.view.tabs.iter().any(|t| t.at == cx.addon.tasks);
                let text = cx.tasks.get(id)?.text.clone();
                if !known {
                    self.hand = Some(id);
                    return None;
                }
                cx.addon.hand(id, &text);
                return Some(Outcome::GoTo(PageId::AddOn));
            }
            Do::Place(i) => {
                let (id, at) = (self.hand.take()?, cx.addon.view.tabs.get(i)?.at.clone());
                let text = cx.tasks.get(id)?.text.clone();
                cx.addon.tasks.clone_from(&at);
                cx.addon.hand(id, &text);
                return Some(Outcome::AddOnTasks(at));
            }
            Do::Focus(id) => {
                cx.act(&Action::FocusOn(id));
                return Some(Outcome::GoTo(PageId::Focus));
            }
            Do::Tick(id, on) => _ = cx.act(&Action::TaskDone(id, on)),
        }
        None
    }

    fn fields(&mut self, _cx: &Cx) -> Vec<&mut TextField> {
        self.form.iter_mut().map(|f| &mut f.field).collect()
    }

    fn submitted(&mut self, cx: &mut Cx) -> Option<Outcome> {
        self.save(cx);
        None
    }

    fn left(&mut self, _cx: &mut Cx) {
        (self.pen, self.hand) = (false, None); // (what is being written stays)
    }

    fn moving_parts(&self, _cx: &Cx, area: Rect) -> Vec<Rect> {
        vec![Rect::new(area.x, area.y, area.w, 44.0)]
    }

    fn frame_every(&self, _cx: &Cx) -> Option<Duration> {
        self.form.as_ref().and_then(|f| f.field.frame_every())
    }
}
