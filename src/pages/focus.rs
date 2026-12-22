//! The timer.

use std::time::Duration;

use super::{Action, Cx, Outcome, Page, PageId};
use crate::draw::{mmss, Align, Icon};
use crate::i18n::{duration, t, tf};
use crate::ui::{Rect, Ui};

const MINUTES: [u32; 4] = [1, 5, 10, 25];

pub struct Focus;

impl Page for Focus {
    fn id(&self) -> PageId {
        PageId::Focus
    }

    fn draw(&mut self, ui: &mut Ui<Action>, cx: &Cx, area: Rect) {
        let (accent, text, dim) = (ui.theme.accents.focus, ui.theme.text, ui.theme.dim);
        let (rx, ry) = (area.x + 72.0, area.y + area.h / 2.0);
        let left = cx.timer.left(cx.now);
        let done = cx.timer.done.is_some();
        let part = match left {
            Some(l) => (l / cx.timer.length.max(1.0)) as f32,
            None => if done { 1.0 } else { 0.0 },
        };
        ui.ring(rx, ry, 62.0, 8.0, part, accent);
        match left {
            Some(l) => {
                ui.label(&mmss(l + 0.99), rx, ry, 20.0, true, accent, None, Align::Center);
            }
            None => ui.p.icon(if done { Icon::Check } else { Icon::Alarm }, rx - 22.0, ry - 22.0, 44.0, accent, ui.a),
        }
        let (l, r) = (area.x + 172.0, area.x + area.w);
        let (title, sub) = match left {
            Some(_) => (t("timer"), tf("timer.length", &[("time", &duration(cx.timer.length))])),
            None if done => (t("timer.done"), duration(cx.timer.length)),
            None => (t("timer"), t("timer.choose").to_string()),
        };
        ui.label(title, l, ry - 44.0, 14.0, true, text, Some(r - l), Align::Left);
        ui.label(&sub, l, ry - 18.0, 10.0, false, dim, Some(r - l), Align::Left);
        let y = ry + 12.0;
        if left.is_some() {
            ui.button(Rect::new(l, y, 104.0, 36.0), t("timer.cancel"), Action::CancelTimer);
        } else if done {
            ui.pill_button(l, y, 36.0, None, t("ok"), accent, Action::DismissDone);
        } else {
            let gap = 10.0;
            let w = (r - l - gap * 3.0) / MINUTES.len() as f32;
            for (i, m) in MINUTES.into_iter().enumerate() {
                let at = Rect::new(l + (w + gap) * i as f32, y, w, 36.0);
                ui.button(at, &tf("timer.min", &[("n", &m.to_string())]), Action::StartTimer(m as f64 * 60.0));
            }
        }
    }

    fn act(&mut self, a: Action, cx: &mut Cx) -> Option<Outcome> {
        match a {
            Action::StartTimer(s) => cx.timer.start(cx.now, s),
            Action::CancelTimer => cx.timer.cancel(),
            Action::DismissDone => cx.timer.done = None,
            _ => {}
        }
        None
    }

    fn moving_part(&self, _cx: &Cx, area: Rect) -> Option<Rect> {
        // the ring with the time in it
        Some(Rect::new(area.x, area.y + area.h / 2.0 - 72.0, 144.0, 144.0))
    }

    fn frame_every(&self, cx: &Cx) -> Option<Duration> {
        cx.timer.end.map(|_| Duration::from_millis(250))
    }
}
