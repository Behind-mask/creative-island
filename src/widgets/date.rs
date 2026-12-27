//! The day, the month, and what is on today and in the next days. A click opens the Calendar page.

use chrono::{Datelike, NaiveDate};

use super::{entries, link, look, Size, Widget};
use crate::days;
use crate::draw::Align;
use crate::i18n::{near_day, t};
use crate::pages::calendar::{agenda, Line};
use crate::pages::{clock_time, Action, Cx, PageId};
use crate::ui::{Rect, Ui};

const AHEAD: i64 = 6;

pub struct Date;
pub struct Month;
pub struct Agenda;

fn weekday(d: NaiveDate) -> &'static str {
    t(&format!("weekday.{}", d.weekday().num_days_from_monday()))
}

fn month(d: NaiveDate) -> &'static str {
    t(&format!("month.long.{}", d.month()))
}

/// The next midnight.
fn tomorrow(cx: &Cx) -> Option<f64> {
    Some(days::at(days::plus(days::date(cx.time), 1), 0))
}

/// What is not over yet, today and in the next days: when, and what.
fn next(cx: &Cx) -> Vec<(String, String)> {
    let today = days::date(cx.time);
    let when = |d: NaiveDate, at: Option<f64>| {
        let time = at.map_or(t("calendar.all_day").into(), clock_time);
        if d == today { time } else { format!("{} · {time}", near_day(d, today)) }
    };
    let mut all = Vec::new();
    // (only the coming hours are known until the month has been read)
    if cx.calendar.loaded.is_none() {
        all.extend(cx.upcoming().map(|m| (m.start, when(days::date(m.start), Some(m.start)), m.title_shown().to_string())));
    }
    for d in (0..=AHEAD).map(|i| days::plus(today, i)) {
        let from = days::at(d, 0);
        for l in agenda(cx, d) {
            match l {
                Line::Event(e) if e.all_day => all.push((from, when(d, None), e.what.title_shown().into())),
                // (one that began the day before is there already)
                Line::Event(e) if e.what.end > cx.time && (d == today || e.what.start >= from) => all.push((e.what.start, when(d, Some(e.what.start)), e.what.title_shown().into())),
                Line::Task(t, at) if t.done.is_none() => all.push((at, when(d, Some(at)), t.text.clone())),
                _ => {}
            }
        }
    }
    all.sort_by(|a, b| a.0.total_cmp(&b.0));
    all.into_iter().map(|(_, when, what)| (when, what)).collect()
}

fn grid(ui: &mut Ui<Action>, cx: &Cx, r: Rect) {
    let (th, red) = (*ui.theme, ui.theme.accents.calendar);
    let today = days::date(cx.time);
    let first = days::month(today, 0);
    let from = days::plus(first, -(first.weekday().num_days_from_monday() as i64));
    let long = (days::month(today, 1) - from).num_days();
    let lines = (long + 6) / 7;
    let (w, h) = (r.w / 7.0, r.h / (lines + 2) as f32);
    let size = (h * 0.42).min(11.0);
    let on = look::Part::plain(ui, r, red);
    ui.label(month(today), r.x + 6.0, r.y + h * 0.42, 9.5, false, th.dim, Some(r.w - 12.0), Align::Left);
    let col = today.weekday().num_days_from_monday();
    let wide = h.min(w) * 0.96;
    for i in 0..7 {
        // (a few letters where the name is long: Arabic)
        let name = weekday(days::plus(from, i));
        let short: String = name.strip_prefix("ال").unwrap_or(name).chars().take(3).collect();
        let fits = ui.p.text_width(name, 6.5, false) < w - 1.0;
        let c = if i == col as i64 { th.text } else { th.dim };
        ui.small(if fits { name } else { &short }, r.x + w * (i as f32 + 0.5), r.y + h * 1.4, size * 0.85, c, w - 1.0);
    }
    for i in 0..lines * 7 {
        let d = days::plus(from, i);
        if d.month() != today.month() {
            continue;
        }
        let (x, y) = (r.x + w * ((i % 7) as f32 + 0.5), r.y + h * ((i / 7) as f32 + 2.45));
        let c = if d == today { if on.mark == th.text { th.bg_top } else { th.on_accent } } else { th.text };
        if d == today {
            ui.p.circle(x, y, wide / 2.0, on.mark, ui.a);
        }
        ui.label(&d.day().to_string(), x, y, size, d == today, c, None, Align::Center);
        if d != today && (cx.calendar.on(d).next().is_some() || cx.tasks.on(d).next().is_some()) {
            ui.p.circle(x, y + h * 0.40, 1.2 * (h / 20.0).min(1.6), on.mark, ui.a);
        }
    }
}

impl Widget for Date {
    fn draw(&mut self, ui: &mut Ui<Action>, cx: &Cx, r: Rect, size: Size) {
        link(ui, cx, r, PageId::Calendar);
        let (red, d) = (ui.theme.accents.calendar, days::date(cx.time));
        let on = look::Part::new(ui, look::square(r), |b| b.calendar, red);
        on.label(ui, month(d), 0.0);
        let up = on.words(ui, weekday(d), "");
        on.number(ui, &d.day().to_string(), look::LARGE, look::OVER_WORDS + up);
        if size == Size::Medium {
            entries(ui, look::beside(r), &next(cx), 3, red);
        }
    }

    fn looks(&self, cx: &Cx, size: Size) -> String {
        let list = if size == Size::Medium { next(cx).into_iter().take(3).collect() } else { Vec::new() };
        format!("{} {list:?}", days::key(days::date(cx.time)))
    }

    fn wants_month(&self) -> bool {
        true
    }

    fn wake(&self, cx: &Cx) -> Option<f64> {
        tomorrow(cx)
    }
}

impl Widget for Month {
    fn draw(&mut self, ui: &mut Ui<Action>, cx: &Cx, r: Rect, size: Size) {
        link(ui, cx, r, PageId::Calendar);
        let c = if size == Size::Large { r } else { look::square(r) };
        let pad = if size == Size::Large { 12.0 } else { 9.0 };
        grid(ui, cx, Rect::new(c.x + pad, c.y + 12.0, c.w - 2.0 * pad, c.h - if size == Size::Large { 20.0 } else { 24.0 }));
        if size == Size::Medium {
            entries(ui, look::beside(r), &next(cx), 3, ui.theme.accents.calendar);
        }
    }

    fn looks(&self, cx: &Cx, size: Size) -> String {
        let first = days::month(days::date(cx.time), 0);
        let dots: Vec<bool> = (0..31).map(|i| days::plus(first, i)).map(|d| cx.calendar.on(d).next().is_some() || cx.tasks.on(d).next().is_some()).collect();
        let list = if size == Size::Medium { next(cx).into_iter().take(3).collect() } else { Vec::new() };
        format!("{} {dots:?} {list:?}", days::date(cx.time))
    }

    fn wake(&self, cx: &Cx) -> Option<f64> {
        tomorrow(cx)
    }

    fn wants_month(&self) -> bool {
        true
    }
}

impl Widget for Agenda {
    fn draw(&mut self, ui: &mut Ui<Action>, cx: &Cx, r: Rect, size: Size) {
        link(ui, cx, r, PageId::Calendar);
        let (th, d) = (*ui.theme, days::date(cx.time));
        let on = look::Part::plain(ui, r, th.accents.calendar);
        let w = ui.label(weekday(d), r.x + look::PAD, r.y + look::LINE, 9.5, true, on.text, None, Align::Left);
        ui.label(&d.day().to_string(), r.x + look::PAD + w + 5.0, r.y + look::LINE, 9.5, false, on.dim, None, Align::Left);
        entries(ui, r, &next(cx), if matches!(size, Size::Small | Size::Medium) { 2 } else { 6 }, th.accents.calendar);
    }

    fn looks(&self, cx: &Cx, _: Size) -> String {
        format!("{} {:?}", days::date(cx.time), next(cx).into_iter().take(8).collect::<Vec<_>>())
    }

    fn wake(&self, cx: &Cx) -> Option<f64> {
        tomorrow(cx)
    }

    fn wants_month(&self) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;
    use crate::model::{Event, Meeting};

    #[test]
    fn what_comes_next() {
        let time = days::at(NaiveDate::from_ymd_opt(2026, 12, 25).unwrap(), 600);
        let mut cx = Cx::new(Instant::now(), time);
        let event = |title: &str, from: f64, to: f64, all_day| Event { what: Meeting { title: title.into(), start: time + from * 3600.0, end: time + to * 3600.0, link: String::new() }, all_day };
        cx.calendar.loaded = Some(NaiveDate::from_ymd_opt(2026, 12, 1).unwrap());
        cx.calendar.events = vec![event("over", -3.0, -2.0, false), event("on", -1.0, 1.0, false), event("late", 10.0, 20.0, false), event("next week", 170.0, 171.0, false)];
        cx.tasks.save(Instant::now(), time, None, "task", None, Some(time + 7200.0));
        let all: Vec<String> = next(&cx).into_iter().map(|n| n.1).collect();
        assert_eq!(all, ["on", "task", "late"], "one over midnight is there once");
        cx.calendar = Default::default();
        cx.meetings = vec![event("known", 1.0, 2.0, false).what];
        assert_eq!(next(&cx)[0].1, "known", "before the month has been read");
    }
}
