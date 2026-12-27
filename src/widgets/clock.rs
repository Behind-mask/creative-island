//! The time; with more room also the day and what comes next. A click opens the Calendar page.

use super::{entries, link, look, Size, Widget};
use crate::days;
use crate::i18n::near_day;
use crate::pages::{clock_time, Action, Cx, PageId};
use crate::ui::{Rect, Ui};

pub struct Clock;

/// Meetings and tasks of the next hours that have not begun: when, and what.
fn next(cx: &Cx) -> Vec<(f64, String)> {
    let today = days::date(cx.time);
    let tasks = cx.tasks.on(today).filter(|(t, at)| t.done.is_none() && *at > cx.time).map(|(t, at)| (at, t.text.clone()));
    let mut all: Vec<_> = cx.upcoming().filter(|m| m.start > cx.time).map(|m| (m.start, m.title_shown().to_string())).chain(tasks).collect();
    all.sort_by(|a, b| a.0.total_cmp(&b.0));
    all
}

fn rows(size: Size) -> usize {
    if matches!(size, Size::Large | Size::Medium) { 3 } else { 0 }
}

/// "Fri 25 Dec"
fn day(time: f64) -> String {
    let d = days::date(time);
    // (seen from far away, so that it is not "Today")
    near_day(d, days::plus(d, 9))
}

impl Widget for Clock {
    fn draw(&mut self, ui: &mut Ui<Action>, cx: &Cx, area: Rect, size: Size) {
        link(ui, cx, area, PageId::Calendar);
        let (large, amber, paper) = (size == Size::Large, ui.theme.accents.focus, look::paper(ui.theme));
        // (a large one has the time in its upper half)
        let part = look::Part::new(ui, if large { Rect { h: super::HALF, ..area } } else { look::square(area) }, |_| paper, amber);
        part.label(ui, &day(cx.time), 0.0);
        part.number(ui, &clock_time(cx.time), if large { 66.0 } else { look::LARGE }, look::ALONE);
        if rows(size) > 0 {
            let all: Vec<_> = next(cx).into_iter().map(|(at, what)| (clock_time(at), what)).collect();
            entries(ui, if large { area } else { look::beside(area) }, &all, rows(size), amber);
        }
    }

    fn looks(&self, cx: &Cx, size: Size) -> String {
        format!("{} {} {:?} {}", clock_time(cx.time), day(cx.time), next(cx).iter().take(rows(size)).collect::<Vec<_>>(), cx.pages.contains(&PageId::Calendar))
    }

    fn wake(&self, cx: &Cx) -> Option<f64> {
        Some((cx.time / 60.0).floor() * 60.0 + 60.0)
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;

    #[test]
    fn once_a_minute() {
        let mut cx = Cx::new(Instant::now(), 1_766_620_830.0);
        let next = Clock.wake(&cx).unwrap();
        assert_eq!(next, 1_766_620_860.0);
        let look = |cx: &Cx| Clock.looks(cx, Size::Small);
        let before = look(&cx);
        cx.time = next - 0.1;
        assert_eq!(look(&cx), before, "nothing to draw before that");
        cx.time = next;
        assert_ne!(look(&cx), before);
        assert_eq!(Clock.wake(&cx), Some(next + 60.0));
    }
}
