//! The next meetings from the calendars, with a Join button when it is time.

use super::{clock_time, empty, Action, Cx, Outcome, Page, PageId};
use crate::draw::{Align, Icon};
use crate::i18n::{t, tf};
use crate::model::Meeting;
use crate::ui::{Rect, Ui};

const JOIN: f64 = 15.0 * 60.0; // Join shows this long before the start
const ROWS: usize = 4;

pub struct Calendar;

impl Page for Calendar {
    fn id(&self) -> PageId {
        PageId::Calendar
    }

    fn draw(&mut self, ui: &mut Ui<Action>, cx: &Cx, area: Rect) {
        let c = ui.theme.accents;
        let meetings: Vec<&Meeting> = cx.upcoming().take(ROWS).collect();
        if meetings.is_empty() {
            empty(ui, area, Icon::Calendar, c.calendar, t("meeting.none"), t("meeting.none_hint"));
            return;
        }
        let (text, dim) = (ui.theme.text, ui.theme.dim);
        let h = area.h / ROWS as f32;
        let top = area.y + (area.h - h * meetings.len() as f32) / 2.0;
        for (i, e) in meetings.into_iter().enumerate() {
            let cy = top + h * (i as f32 + 0.5);
            let on = e.start <= cx.time;
            let r = area.x + area.w;
            ui.label(&clock_time(e.start), area.x + 46.0, cy, 10.5, true, if on { c.tasks } else { dim }, None, Align::Right);
            ui.p.round_rect(area.x + 60.0, cy - 15.0, 4.0, 30.0, 2.0, if on { c.tasks } else { c.control }, ui.a);
            let join = !e.link.is_empty() && e.start - JOIN <= cx.time;
            let w = r - area.x - 76.0 - if join { 84.0 } else { 0.0 };
            ui.label(e.title_shown(), area.x + 76.0, cy - 9.0, 10.5, true, text, Some(w), Align::Left);
            ui.label(&when(e, cx.time), area.x + 76.0, cy + 10.0, 9.0, false, dim, Some(w), Align::Left);
            if join {
                let w = ui.p.text_width(t("meeting.join"), 9.5, true) + 28.0;
                ui.pill_button(r - w, cy - 14.0, 28.0, None, t("meeting.join"), c.tasks, Action::Join(e.link.clone()));
            }
        }
    }

    fn act(&mut self, a: Action, _cx: &mut Cx) -> Option<Outcome> {
        match a {
            Action::Join(url) => Some(Outcome::OpenUrl(url)),
            _ => None,
        }
    }
}

fn when(e: &Meeting, now: f64) -> String {
    let until = clock_time(e.end);
    if e.start <= now {
        return tf("meeting.now_until", &[("time", &until)]);
    }
    let mins = ((e.start - now) / 60.0).ceil() as i64;
    let far = match (mins / 60, mins % 60) {
        (0, m) => tf("meeting.in_min", &[("m", &m.to_string())]),
        (h, 0) => tf("meeting.in_hours", &[("h", &h.to_string())]),
        (h, m) => tf("meeting.in_hours_min", &[("h", &h.to_string()), ("m", &m.to_string())]),
    };
    tf("meeting.until", &[("time", &until), ("far", &far)])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_when() {
        let e = |start: f64| Meeting { title: String::new(), start, end: start + 1800.0, link: String::new() };
        assert!(when(&e(1000.0), 1000.0).starts_with("Now"));
        assert!(when(&e(1000.0 + 61.0), 1000.0).ends_with("in 2 min"));
        assert!(when(&e(1000.0 + 7200.0), 1000.0).ends_with("in 2 h"));
        assert!(when(&e(1000.0 + 5400.0), 1000.0).ends_with("in 1 h 30 min"));
    }
}
