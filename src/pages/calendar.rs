//! A month and what is on the chosen day: events from the calendars and tasks.

use chrono::{Datelike, NaiveDate};

use super::{clock_time, tasks, Action, Cx, Outcome, Page, PageId};
use crate::calendar::weeks;
use crate::days;
use crate::draw::{Align, Icon, Rgb};
use crate::i18n::{near_day, t, tn};
use crate::model::Event;
use crate::settings_window::Section;
use crate::ui::access::Is;
use crate::ui::{Rect, Ui};

const JOIN: f64 = 15.0 * 60.0; // Join shows this long before the start
const ROWS: usize = 4;
const COLUMN: f32 = 28.0;

/// What the calendar is turned to.
#[derive(Default)]
pub struct View {
    /// Another month than this one, by its first day.
    turned: Option<NaiveDate>,
    /// Another day than today.
    chosen: Option<NaiveDate>,
    /// What is in the weeks around this month.
    pub loaded: Option<NaiveDate>,
    pub events: Vec<Event>,
    /// There are calendars in the settings.
    pub any: bool,
}

impl View {
    pub fn month(&self, time: f64) -> NaiveDate {
        self.turned.unwrap_or_else(|| days::month(days::date(time), 0))
    }

    fn day(&self, time: f64) -> NaiveDate {
        self.chosen.unwrap_or_else(|| days::date(time))
    }

    /// What is on a day.
    pub fn on(&self, d: NaiveDate) -> impl Iterator<Item = &Event> {
        let (from, to) = (days::at(d, 0), days::at(days::plus(d, 1), 0));
        self.events.iter().filter(move |e| e.what.start < to && (e.what.end > from || e.what.start >= from))
    }
}

/// One line of a day's list.
pub enum Line<'a> {
    Event(&'a Event),
    Task(&'a crate::tasks::Task, f64),
}

impl Line<'_> {
    fn order(&self) -> (bool, f64) {
        match self {
            Line::Event(e) => (!e.all_day, e.what.start),
            Line::Task(_, at) => (true, *at),
        }
    }
}

/// Everything on a day: whole-day events, then by time.
pub fn agenda(cx: &Cx, d: NaiveDate) -> Vec<Line<'_>> {
    let mut all: Vec<Line> = cx.calendar.on(d).map(Line::Event).chain(cx.tasks.on(d).map(|(t, at)| Line::Task(t, at))).collect();
    all.sort_by(|a, b| {
        let (a, b) = (a.order(), b.order());
        a.0.cmp(&b.0).then(a.1.total_cmp(&b.1))
    });
    all
}

/// The month's first letters of the weekdays, Monday first.
fn weekday(i: u32) -> &'static str {
    t(&format!("weekday.{i}"))
}

/// Days of a month in a grid, what is on them as dots. `act`: what choosing a day does.
fn grid(ui: &mut Ui<Action>, cx: &Cx, x: f32, y: f32, month: NaiveDate, chosen: NaiveDate) {
    let th = *ui.theme;
    let red = th.accents.calendar;
    let (back, on) = ui.active(red);
    let today = days::date(cx.time);
    let (from, _) = weeks(month);
    let lines = if days::plus(from, 35).month() == month.month() { 6 } else { 5 };
    let high = if lines == 6 { 21.0 } else { 24.5 };
    let sunday: Rgb = (th.dim.0 * 0.6 + red.0 * 0.4, th.dim.1 * 0.6 + red.1 * 0.4, th.dim.2 * 0.6 + red.2 * 0.4);
    for i in 0..7 {
        ui.small(weekday(i), x + COLUMN * i as f32, y, 7.5, if i == 6 { sunday } else { th.dim }, COLUMN - 1.0);
    }
    for i in 0..lines * 7 {
        let d = days::plus(from, i as i64);
        let (cx_, cy) = (x + COLUMN * (i % 7) as f32, y + 22.0 + high * (i / 7) as f32);
        let inside = d.month() == month.month();
        let r = 10.5;
        let rgb = match () {
            _ if d == today => on,
            _ if !inside => th.faint,
            _ if i % 7 == 6 => sunday,
            _ => th.text,
        };
        if d == today {
            ui.p.circle(cx_, cy, r, back, ui.a);
        }
        if d == chosen {
            ui.p.arc(cx_, cy, r + 0.7, 0.0, 360.0, 1.0, th.text, ui.a);
        }
        ui.label(&d.day().to_string(), cx_, cy, 9.0, d == today, rgb, None, Align::Center);
        if inside && (cx.calendar.on(d).next().is_some() || cx.tasks.on(d).next().is_some()) {
            ui.p.circle(cx_, cy + r + 0.5, 1.6, if d == today { th.text } else { red }, ui.a);
        }
        ui.click_is(Rect::new(cx_ - COLUMN / 2.0, cy - high / 2.0, COLUMN, high), &crate::i18n::date(&d), Is::Choice(d == chosen), Action::Day(d));
    }
}

/// One line of a day's list: when, and what.
pub fn line(ui: &mut Ui<Action>, cx: &Cx, l: &Line, x: f32, cy: f32, w: f32) {
    let th = *ui.theme;
    let c = th.accents;
    let (time, title, on, join) = match l {
        Line::Event(e) => {
            let m = &e.what;
            let on = !e.all_day && m.start <= cx.time && cx.time < m.end;
            let join = !e.all_day && !m.link.is_empty() && m.start - JOIN <= cx.time && cx.time < m.end;
            (if e.all_day { t("calendar.all_day").into() } else { clock_time(m.start) }, m.title_shown(), on, join.then(|| m.link.clone()))
        }
        Line::Task(t, at) => (clock_time(*at), t.text.as_str(), false, None),
    };
    ui.small(&time, x + 23.0, cy, 9.5, if on { c.tasks } else { th.dim }, 46.0);
    let done = matches!(l, Line::Task(t, _) if t.done.is_some());
    match l {
        Line::Event(_) => ui.p.round_rect(x + 54.0, cy - 8.0, 2.5, 16.0, 1.2, if on { c.tasks } else { c.calendar }, ui.a),
        Line::Task(..) if done => ui.p.circle(x + 55.5, cy, 4.5, c.tasks, ui.a),
        Line::Task(..) => ui.p.arc(x + 55.5, cy, 4.0, 0.0, 360.0, 1.5, c.tasks, ui.a),
    }
    let mut room = w - 68.0;
    if let Some(url) = join {
        let bw = ui.p.text_width(t("meeting.join"), 9.5, true) + 28.0;
        ui.pill_button(x + w - bw, cy - 11.5, 23.0, None, t("meeting.join"), c.tasks, Action::Join(url));
        room -= bw + 8.0;
    }
    ui.label(title, x + 68.0, cy, 10.0, !done, if done { th.dim } else { th.text }, Some(room), Align::Left);
}

#[derive(Default)]
pub struct Calendar {
    from: usize, // the first line shown
}

impl Page for Calendar {
    fn id(&self) -> PageId {
        PageId::Calendar
    }

    fn draw(&mut self, ui: &mut Ui<Action>, cx: &Cx, area: Rect) {
        let (th, red) = (*ui.theme, ui.theme.accents.calendar);
        let (month, chosen, today) = (cx.calendar.month(cx.time), cx.calendar.day(cx.time), days::date(cx.time));
        let x = area.x + 30.0;
        let plain = ui.block(red).is_none();
        ui.main(Rect::new(area.x, area.y - 6.0, 228.0, area.h + 6.0), red, |ui| {
            let red = ui.theme.accents.calendar;
            let name = format!("{} {}", t(&format!("month.long.{}", month.month())), month.year());
            let w = ui.label(&name, x - 10.0, area.y + 10.0, 10.5, true, red, Some(136.0), Align::Left);
            ui.click(Rect::new(x - 14.0, area.y, w + 8.0, 22.0), t("today"), Action::Today);
            ui.icon_button(Icon::ChevronLeft, x + 144.0, area.y + 10.0, 22.0, None, t("calendar.earlier"), Some(Action::Month(-1)));
            ui.icon_button(Icon::ChevronRight, x + 170.0, area.y + 10.0, 22.0, None, t("calendar.later"), Some(Action::Month(1)));
            grid(ui, cx, x, area.y + 33.0, month, chosen);
        });
        if plain {
            ui.p.round_rect(area.x + 230.0, area.y + 4.0, 1.0, area.h - 8.0, 0.0, th.faint, ui.a);
        }

        let (x, right) = (area.x + 250.0, area.x + area.w);
        let list = agenda(cx, chosen);
        let count = if list.is_empty() { String::new() } else { tn("events", list.len() as u64) };
        let cw = ui.label(&count, right - 4.0, area.y + 12.0, 9.5, false, th.dim, None, Align::Right);
        ui.label(&near_day(chosen, today), x, area.y + 12.0, 12.0, true, th.text, Some(right - x - cw - 16.0), Align::Left);
        self.from = self.from.min(list.len().saturating_sub(1) / ROWS * ROWS);
        if list.is_empty() {
            ui.label(t("calendar.nothing"), x, area.y + 48.0, 10.0, false, th.dim, Some(right - x), Align::Left);
        }
        for (i, l) in list.iter().skip(self.from).take(ROWS).enumerate() {
            line(ui, cx, l, x - 4.0, area.y + 42.0 + 25.0 * i as f32, right - x + 4.0);
        }
        let cy = area.y + 155.0;
        let mut bx = x;
        if cx.pages.contains(&PageId::Tasks) {
            bx += ui.tint_icon_button(bx, cy, 30.0, Icon::Plus, t("calendar.task"), th.text, Action::TaskOn(chosen)) + 8.0;
        }
        if !cx.calendar.any {
            let label = t("calendar.add");
            let w = ui.p.text_width(label, 9.5, true) + 28.0;
            ui.button(Rect::new(bx, cy - 15.0, w, 30.0), label, Action::Settings(Section::Calendar));
        }
        if list.len() > ROWS {
            let act = |by: i32, can: bool| can.then_some(Action::Lines(by));
            ui.icon_button(Icon::ChevronLeft, right - 48.0, cy, 28.0, None, t("calendar.lines_up"), act(-1, self.from > 0));
            ui.icon_button(Icon::ChevronRight, right - 14.0, cy, 28.0, None, t("calendar.lines_down"), act(1, self.from + ROWS < list.len()));
        }
    }

    fn act(&mut self, a: Action, cx: &mut Cx) -> Option<Outcome> {
        let month = cx.calendar.month(cx.time);
        match a {
            Action::Join(url) => return Some(Outcome::OpenUrl(url)),
            Action::Settings(s) => return Some(Outcome::Settings(s)),
            Action::Month(by) => cx.calendar.turned = Some(days::month(month, by)),
            Action::Today => (cx.calendar.turned, cx.calendar.chosen, self.from) = (None, None, 0),
            Action::Day(d) => {
                (cx.calendar.chosen, self.from) = (Some(d), 0);
                cx.calendar.turned = Some(days::month(d, 0));
            }
            Action::Lines(by) => self.from = self.from.saturating_add_signed(by as isize * ROWS as isize),
            Action::TaskOn(d) => {
                // the next full hour of today, or nine in the morning
                let next = (cx.time / 3600.0).floor() * 3600.0 + 3600.0;
                let at = if days::date(cx.time) == d { next } else { days::at(d, 9 * 60) };
                return Some(Outcome::On(PageId::Tasks, Box::new(Action::Tasks(tasks::Do::NewOn(at)))));
            }
            _ => {}
        }
        None
    }

    fn left(&mut self, cx: &mut Cx) {
        (cx.calendar.turned, cx.calendar.chosen, self.from) = (None, None, 0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Meeting;
    use std::time::Instant;

    #[test]
    fn a_day_with_everything() {
        let d = days::from_key("2026-09-21").unwrap();
        let mut cx = Cx::new(Instant::now(), days::at(d, 600));
        let e = |title: &str, start: f64, end: f64, all_day| Event { what: Meeting { title: title.into(), start, end, link: String::new() }, all_day };
        cx.calendar.events = vec![
            e("evening", days::at(d, 1200), days::at(d, 1260), false),
            e("over midnight", days::at(d, 0) - 3600.0, days::at(d, 30), false),
            e("holiday", days::at(d, 0), days::at(days::plus(d, 1), 0), true),
            e("moment", days::at(d, 0), days::at(d, 0), false),
            e("next day", days::at(days::plus(d, 1), 0), days::at(days::plus(d, 1), 60), false),
        ];
        cx.tasks.save(cx.now, cx.time, None, "task", None, Some(days::at(d, 900)));
        let names: Vec<&str> = agenda(&cx, d).iter().map(|l| match l {
            Line::Event(e) => e.what.title.as_str(),
            Line::Task(t, _) => t.text.as_str(),
        }).collect();
        assert_eq!(names, ["holiday", "over midnight", "moment", "task", "evening"]);
        assert_eq!(cx.calendar.month(cx.time), days::from_key("2026-09-01").unwrap());
    }
}
