//! A month and what is on the chosen day: events from the calendars. What is to be done then is on the Tasks
//! page; here is only how much that is.

use chrono::{Datelike, NaiveDate};

use super::{clock_time, Action, Cx, Outcome, Page, PageId};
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
const WIDE: f32 = 228.0; // the month,
const ROOM: f32 = 14.0; // ... and what is free around it, to the ring of a day at the edge
const COLUMN: f32 = 29.5;
const TURN: f32 = 22.0; // the arrows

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

/// How many weeks a month needs, and how large a day is: six of them stand closer.
fn rows(month: NaiveDate) -> (i32, f32) {
    if days::plus(weeks(month).0, 35).month() == month.month() { (6, 9.0) } else { (5, 10.5) }
}

/// Days of a month in a grid, what is on them as dots. The last week always ends at `foot`.
fn grid(ui: &mut Ui<Action>, cx: &Cx, x: f32, (y, foot): (f32, f32), month: NaiveDate, chosen: NaiveDate) {
    let th = *ui.theme;
    let red = th.accents.calendar;
    let (back, on) = ui.active(red);
    let today = days::date(cx.time);
    let (from, _) = weeks(month);
    let (lines, r) = rows(month);
    let first = y + 8.0 + r;
    let high = (foot - r - 0.7 - first) / (lines - 1) as f32;
    let sunday: Rgb = (th.dim.0 * 0.6 + red.0 * 0.4, th.dim.1 * 0.6 + red.1 * 0.4, th.dim.2 * 0.6 + red.2 * 0.4);
    for i in 0..7 {
        ui.small(weekday(i), x + COLUMN * i as f32, y, 7.5, if i == 6 { sunday } else { th.dim }, COLUMN - 1.0);
    }
    for i in 0..lines * 7 {
        let d = days::plus(from, i as i64);
        let (cx_, cy) = (x + COLUMN * (i % 7) as f32, first + high * (i / 7) as f32);
        let inside = d.month() == month.month();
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
        let x = area.x + (WIDE - 6.0 * COLUMN) / 2.0;
        let plain = ui.block(red).is_none();
        let room = if plain { 8.0 } else { ROOM }; // (there is no edge to keep away from)
        let top = area.y + room + TURN / 2.0;
        ui.main(Rect::new(area.x, area.y, WIDE, area.h), red, |ui| {
            let red = ui.theme.accents.calendar;
            let name = format!("{} {}", t(&format!("month.long.{}", month.month())), month.year());
            let w = ui.label(&name, x - 10.0, top, 10.5, true, red, Some(136.0), Align::Left);
            ui.click(Rect::new(x - 14.0, top - TURN / 2.0, w + 8.0, TURN), t("today"), Action::Today);
            let last = area.x + WIDE - ROOM - TURN / 2.0;
            ui.icon_button(Icon::ChevronLeft, last - 26.0, top, TURN, None, t("calendar.earlier"), Some(Action::Month(-1)));
            ui.icon_button(Icon::ChevronRight, last, top, TURN, None, t("calendar.later"), Some(Action::Month(1)));
            grid(ui, cx, x, (top + 19.0, area.y + area.h - room), month, chosen);
        });
        if plain {
            ui.divider(area.x + 230.0, area.y + 4.0, area.h - 8.0);
        }

        let (x, right) = (area.x + 250.0, area.x + area.w);
        let mut list: Vec<Line> = cx.calendar.on(chosen).map(Line::Event).collect();
        list.sort_by(|a, b| {
            let (a, b) = (a.order(), b.order());
            a.0.cmp(&b.0).then(a.1.total_cmp(&b.1))
        });
        let count = if list.is_empty() { String::new() } else { tn("events", list.len() as u64) };
        let cw = ui.label(&count, right - 4.0, top, 9.5, false, th.dim, None, Align::Right);
        ui.label(&near_day(chosen, today), x, top, 12.0, true, th.text, Some(right - x - cw - 16.0), Align::Left);
        self.from = self.from.min(list.len().saturating_sub(1) / ROWS * ROWS);
        if list.is_empty() {
            ui.label(t("calendar.nothing"), x, top + 33.0, 10.0, false, th.dim, Some(right - x), Align::Left);
        }
        for (i, l) in list.iter().skip(self.from).take(ROWS).enumerate() {
            line(ui, cx, l, x - 4.0, top + 27.0 + 25.0 * i as f32, right - x + 4.0);
        }
        let cy = area.y + area.h - if plain { 22.0 } else { 15.0 };
        let mut bx = x;
        let tasks = cx.tasks.on(chosen).filter(|(t, _)| t.done.is_none()).count();
        if tasks > 0 && cx.pages.contains(&PageId::Tasks) {
            bx += ui.tint_icon_button(bx, cy, 30.0, Icon::Done, &tn("calendar.tasks", tasks as u64), th.text, Action::GoTo(PageId::Tasks)) + 8.0;
        }
        if !cx.calendar.any {
            let label = t("calendar.connect");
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

    /// The month stands on a block in the colour theme: the arrows and the last week keep away from its edges.
    #[test]
    fn the_month_has_room_around_it() {
        let (day, mut text) = (days::from_key("2026-09-21").unwrap(), crate::draw::TextEngine::new());
        let area = Rect::new(0.0, 0.0, 602.0, 177.0);
        for (month, last, weeks) in [("2026-09-01", "2026-10-04", 5), ("2026-08-01", "2026-09-06", 6)] {
            let mut cx = Cx::new(Instant::now(), days::at(day, 600));
            cx.calendar.turned = days::from_key(month);
            let mut pm = tiny_skia::Pixmap::new(602, 177).unwrap();
            let mut p = crate::draw::Painter::new(pm.as_mut(), 1.0, &mut text);
            let th = crate::ui::theme::Theme::of(crate::ui::theme::Style::Colour, false);
            let mut ui = Ui::new(&mut p, &th, 1.0, None);
            Calendar::default().draw(&mut ui, &cx, area);
            let at = |label: &str| ui.hits.iter().find(|h| h.label == label).unwrap().rect;
            let (lines, r) = rows(days::from_key(month).unwrap());
            assert_eq!(lines, weeks);
            let (arrow, day) = (at(t("calendar.later")), at(&crate::i18n::date(&days::from_key(last).unwrap())));
            let (x, y) = (day.x + day.w / 2.0, day.y + day.h / 2.0);
            // (a dot below a day reaches further than the ring round it)
            for (what, room) in [("top", arrow.y), ("arrow", WIDE - arrow.x - arrow.w), ("side", WIDE - x - r - 1.2), ("foot", area.h - y - r - 2.1)] {
                assert!((12.0..=16.0).contains(&room), "{weeks} weeks, {what}: {room}");
            }
        }
    }
}
