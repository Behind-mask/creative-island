//! The time; with more room also the day and what comes next. A click opens the Calendar page.

use super::{entry, link, look, Size, Widget, ENTRY, PAD};
use crate::days;
use crate::draw::Align;
use crate::i18n::t;
use crate::pages::{clock_time, day, Action, Cx, PageId};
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
    match size {
        Size::Large => 3,
        Size::Medium => 2,
        _ => 0,
    }
}

impl Widget for Clock {
    fn draw(&mut self, ui: &mut Ui<Action>, cx: &Cx, area: Rect, size: Size) {
        let th = *ui.theme;
        link(ui, cx, area, PageId::Calendar);
        // (the clock itself is as large as a small widget; in a large one it has the upper half)
        let (w, h) = (Size::Small.points().0 as f32, Size::Small.points().1 as f32);
        let left = Rect::new(area.x, area.y, if size == Size::Large { area.w } else { w }, h);
        let mid = left.x + left.w / 2.0;
        let time = clock_time(cx.time);
        let long = look::columns(&time).unwrap_or(25.0);
        let apart = (left.w - 2.0 * PAD) / long;
        let y = left.y + h * 0.46 - look::ROWS * apart / 2.0;
        if !look::dots(ui, &time, left.x + PAD, y, apart, th.text) {
            let large = ui.fitting(&time, 40.0, true, left.w - 2.0 * PAD);
            ui.label(&time, mid, left.y + h * 0.44, large, true, th.text, None, Align::Center);
        }
        let below = if size == Size::Large { left.y + h * 0.90 } else { left.y + h * 0.77 };
        ui.small(&day(cx.time), mid, below, 10.0, th.dim, left.w - 2.0 * PAD);
        let n = rows(size);
        if n == 0 {
            return;
        }
        let list = match size {
            Size::Large => Rect::new(area.x + PAD, area.y + h + 4.0, area.w - 2.0 * PAD, area.h - h - PAD - 4.0),
            _ => Rect::new(area.x + w, area.y + PAD, area.w - w - PAD, area.h - 2.0 * PAD),
        };
        let all = next(cx);
        if all.is_empty() {
            ui.p.text_block(t("calendar.nothing"), list.x, list.y + list.h / 2.0 - 14.0, list.w, 2, 10.0, false, th.dim, ui.a);
        }
        let shown = all.len().min(n);
        let top = if size == Size::Large { list.y + 4.0 } else { list.y + (list.h - ENTRY * shown as f32) / 2.0 };
        for (i, (at, title)) in all.iter().take(n).enumerate() {
            entry(ui, list.x, top + ENTRY * i as f32, list.w, title, &clock_time(*at), ui.theme.accents.calendar);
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
