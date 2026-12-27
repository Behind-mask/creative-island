//! The time; with more room also the day and what comes next. A click opens the Calendar page.

use super::{entry, link, look, Size, Widget, ENTRY, PAD};
use crate::days;
use crate::draw::{Align, Rgb};
use crate::i18n::t;
use crate::pages::{clock_time, day, Action, Cx, PageId};
use crate::ui::theme::Theme;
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
        let (c, amber) = (if size == Size::Large { look::whole(area) } else { look::square(area) }, th.accents.focus);
        look::card(ui, c, amber, 1.0);
        let (x, w) = (c.x + 13.0, c.w - 26.0);
        let (time, day) = (clock_time(cx.time), day(cx.time));
        // (a large one has the time in its upper part, and below a line what comes next)
        let (mid, below) = if size == Size::Large { (57.0, 117.0) } else { (62.0, 121.0) };
        look::number(ui, &time, x - 1.5, c.y + mid, if size == Size::Large { 70.0 } else { 46.0 }, w, Align::Left);
        let small = ui.fitting(&day, 10.5, true, w);
        ui.label(&day, x, c.y + below, small, true, th.text, Some(w), Align::Left);
        let n = rows(size);
        if n == 0 {
            return;
        }
        let list = if size == Size::Large {
            ui.p.round_rect(x, c.y + 142.0, w, 0.7, 0.3, th.text, 0.12 * ui.a);
            Rect::new(x, c.y + 148.0, w, 3.0 * ENTRY)
        } else {
            let x = c.x + c.w + 18.0;
            Rect::new(x, area.y + PAD, area.x + area.w - x - 14.0, area.h - 2.0 * PAD)
        };
        let all = next(cx);
        if all.is_empty() {
            ui.p.text_block(t("calendar.nothing"), list.x, list.y + list.h / 2.0 - 14.0, list.w, 2, 10.0, false, th.dim, ui.a);
        }
        let shown = all.len().min(n);
        let top = if size == Size::Large { list.y + 4.0 } else { list.y + (list.h - ENTRY * shown as f32) / 2.0 };
        for (i, (at, title)) in all.iter().take(n).enumerate() {
            entry(ui, list.x, top + ENTRY * i as f32, list.w, title, &clock_time(*at), amber);
        }
    }

    fn glow(&self, _: &Cx, th: &Theme) -> Option<Rgb> {
        Some(th.accents.focus)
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
