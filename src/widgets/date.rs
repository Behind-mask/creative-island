//! The day, the month, and what is on today and in the next days. A click opens the Calendar page.

use chrono::{Datelike, NaiveDate};

use super::{entry, link, look, Size, Widget, ENTRY, PAD};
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

fn list(ui: &mut Ui<Action>, cx: &Cx, r: Rect) {
    let all = next(cx);
    if all.is_empty() {
        ui.p.text_block(t("calendar.nothing"), r.x, r.y + r.h / 2.0 - 14.0, r.w, 2, 10.0, false, ui.theme.dim, ui.a);
    }
    for (i, (when, what)) in all.iter().take((r.h / ENTRY) as usize).enumerate() {
        entry(ui, r.x, r.y + ENTRY * i as f32, r.w, what, when);
    }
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
    ui.label(month(today), r.x + 3.0, r.y + h * 0.4, size + 1.0, true, red, Some(r.w), Align::Left);
    for i in 0..7 {
        // (a few letters where the name is long: Arabic)
        let name = weekday(days::plus(from, i));
        let short: String = name.strip_prefix("ال").unwrap_or(name).chars().take(3).collect();
        let fits = ui.p.text_width(name, 6.5, false) < w - 1.0;
        ui.small(if fits { name } else { &short }, r.x + w * (i as f32 + 0.5), r.y + h * 1.4, size * 0.85, th.dim, w - 1.0);
    }
    for i in 0..lines * 7 {
        let d = days::plus(from, i);
        if d.month() != today.month() {
            continue;
        }
        let (x, y) = (r.x + w * ((i % 7) as f32 + 0.5), r.y + h * ((i / 7) as f32 + 2.45));
        let c = if d == today { (1.0, 1.0, 1.0) } else if i % 7 == 6 { red } else { th.text };
        if d == today {
            ui.p.circle(x, y, h.min(w) * 0.49, red, ui.a);
        }
        ui.label(&d.day().to_string(), x, y, size, d == today, c, None, Align::Center);
        if d != today && (cx.calendar.on(d).next().is_some() || cx.tasks.on(d).next().is_some()) {
            ui.p.circle(x, y + h * 0.42, 1.4, th.accents.control, ui.a);
        }
    }
}

impl Widget for Date {
    fn draw(&mut self, ui: &mut Ui<Action>, cx: &Cx, r: Rect, size: Size) {
        link(ui, cx, r, PageId::Calendar);
        let (th, d) = (*ui.theme, days::date(cx.time));
        if size == Size::Medium {
            list(ui, cx, Rect::new(r.x + 160.0, r.y + (r.h - 2.0 * ENTRY) / 2.0, r.w - 160.0 - PAD, 2.0 * ENTRY));
        }
        let r = Rect { w: 160.0, ..r };
        let mid = r.x + r.w / 2.0;
        ui.small(weekday(d), mid, r.y + 27.0, 12.0, th.accents.calendar, r.w - 2.0 * PAD);
        let (s, apart) = (d.day().to_string(), 9.4);
        let long = look::columns(&s).unwrap_or(0.0) * apart;
        look::dots(ui, &s, mid - long / 2.0, r.y + 80.0 - look::ROWS * apart / 2.0, apart, th.text);
        ui.small(month(d), mid, r.y + 134.0, 11.0, th.dim, r.w - 2.0 * PAD);
    }

    fn looks(&self, cx: &Cx, size: Size) -> String {
        let list = if size == Size::Medium { next(cx).into_iter().take(2).collect() } else { Vec::new() };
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
        let pad = 12.0;
        if size == Size::Medium {
            grid(ui, cx, Rect::new(r.x + pad, r.y + pad, 148.0, r.h - 2.0 * pad));
            let x = r.x + 178.0;
            return list(ui, cx, Rect::new(x, r.y + PAD, r.x + r.w - x - PAD, r.h - 2.0 * PAD));
        }
        grid(ui, cx, Rect::new(r.x + pad, r.y + pad, r.w - 2.0 * pad, r.h - 2.0 * pad));
    }

    fn looks(&self, cx: &Cx, size: Size) -> String {
        let first = days::month(days::date(cx.time), 0);
        let dots: Vec<bool> = (0..31).map(|i| days::plus(first, i)).map(|d| cx.calendar.on(d).next().is_some() || cx.tasks.on(d).next().is_some()).collect();
        let list = if size == Size::Medium { next(cx).into_iter().take(2).collect() } else { Vec::new() };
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
    fn draw(&mut self, ui: &mut Ui<Action>, cx: &Cx, r: Rect, _: Size) {
        link(ui, cx, r, PageId::Calendar);
        let (th, d) = (*ui.theme, days::date(cx.time));
        let title = format!("{} {}", weekday(d), d.day());
        ui.label(&title, r.x + PAD, r.y + 24.0, 12.0, true, th.accents.calendar, Some(r.w - 2.0 * PAD), Align::Left);
        list(ui, cx, Rect::new(r.x + PAD, r.y + 44.0, r.w - 2.0 * PAD, r.h - 44.0 - 10.0));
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
