//! The timer: set lengths, any other length, and the Pomodoro cycle.

use std::time::Duration;

use super::{minutes, phase_word, Action, Cx, Outcome, Page, PageId};
use crate::draw::{mmss, Align, Icon};
use crate::i18n::{duration, t, tf};
use crate::timer::{step_minutes, Phase};
use crate::ui::{Rect, Ui};

const GAP: f32 = 10.0;

pub struct Focus;

impl Page for Focus {
    fn id(&self) -> PageId {
        PageId::Focus
    }

    fn draw(&mut self, ui: &mut Ui<Action>, cx: &Cx, area: Rect) {
        let (accent, text, dim) = (ui.theme.accents.focus, ui.theme.text, ui.theme.dim);
        let (rx, ry) = (area.x + 72.0, area.y + area.h / 2.0);
        let (timer, left) = (&cx.timer, cx.timer.left(cx.now));
        let (done, paused, step) = (timer.done.is_some(), timer.paused(), timer.pomodoro());
        // green for a break, grey while paused
        let rgb = match step {
            _ if paused => dim,
            Some(p) if p.phase != Phase::Focus => ui.theme.accents.tasks,
            _ => accent,
        };
        let part = match left {
            Some(l) => (l / timer.length.max(1.0)) as f32,
            None => if done { 1.0 } else { 0.0 },
        };
        ui.ring(rx, ry, 62.0, 8.0, part, rgb);
        match left {
            Some(l) => {
                ui.label(&mmss(l + 0.99), rx, ry, 20.0, true, rgb, None, Align::Center);
            }
            None => ui.p.icon(if done { Icon::Check } else { Icon::Alarm }, rx - 22.0, ry - 22.0, 44.0, rgb, ui.a),
        }
        let (l, r) = (area.x + 172.0, area.x + area.w);
        let title = match step {
            Some(p) => timer.phase_name(p),
            None => t(if done { "timer.done" } else { "timer" }).into(),
        };
        let sub = match timer.next(cx.now).and_then(|n| n.pomodoro.map(|p| (p, n.len))) {
            _ if paused => t("timer.paused").into(),
            Some((p, len)) => tf("pomodoro.then", &[("phase", phase_word(p.phase)), ("time", &duration(len))]),
            None if left.is_some() => tf("timer.length", &[("time", &duration(timer.length))]),
            None if done => duration(timer.length),
            None => t("timer.choose").into(),
        };
        let (ty, y) = if left.is_some() || done { (ry - 44.0, ry + 12.0) } else { (ry - 66.0, ry - 24.0) };
        ui.label(&title, l, ty, 14.0, true, text, Some(r - l), Align::Left);
        ui.label(&sub, l, ty + 26.0, 10.0, false, dim, Some(r - l), Align::Left);
        if left.is_some() {
            let mut x = l;
            let mut button = |label: &str, act: Action| {
                let w = (ui.p.text_width(label, 9.5, true) + 28.0).max(96.0);
                ui.button(Rect::new(x, y, w, 36.0), label, act);
                x += w + GAP;
            };
            button(t(if paused { "timer.continue" } else { "timer.pause" }), Action::PauseTimer);
            if step.is_some() {
                button(t("timer.skip"), Action::SkipPhase);
            }
            button(t("timer.cancel"), Action::CancelTimer);
            return;
        }
        if done {
            ui.pill_button(l, y, 36.0, None, t("ok"), accent, Action::DismissDone);
            return;
        }
        // the set lengths, as many as there is room for
        let names: Vec<String> = timer.minutes.iter().map(|m| minutes(*m)).collect();
        let (mut widest, mut n, mut w) = (0.0f32, 0, r - l);
        for name in &names {
            widest = widest.max(ui.p.text_width(name, 9.5, true) + 16.0);
            let each = (r - l - GAP * n as f32) / (n + 1) as f32;
            if each < widest {
                break;
            }
            (n, w) = (n + 1, each);
        }
        for (i, (name, m)) in names.iter().zip(&timer.minutes).take(n).enumerate() {
            ui.button(Rect::new(l + (w + GAP) * i as f32, y, w, 34.0), name, Action::StartTimer(m * 60.0));
        }
        // any other length, and Pomodoro
        let y = y + 34.0 + GAP;
        ui.button(Rect::new(l, y, 34.0, 34.0), "−", Action::StepTimer(false));
        ui.label(&minutes(timer.custom as f64), l + 34.0 + 42.0, y + 17.0, 10.0, true, text, Some(80.0), Align::Center);
        ui.button(Rect::new(l + 118.0, y, 34.0, 34.0), "+", Action::StepTimer(true));
        ui.pill_button(l + 162.0, y, 34.0, None, t("timer.start"), accent, Action::StartTimer(timer.custom as f64 * 60.0));
        let w = ui.p.text_width(t("pomodoro"), 9.5, true) + 28.0;
        ui.button(Rect::new(r - w, y, w, 34.0), t("pomodoro"), Action::StartPomodoro);
    }

    fn act(&mut self, a: Action, cx: &mut Cx) -> Option<Outcome> {
        let (now, timer) = (cx.now, &mut cx.timer);
        match a {
            Action::StartTimer(s) => timer.start(now, s),
            Action::PauseTimer => timer.pause(now),
            Action::StepTimer(up) => timer.custom = step_minutes(timer.custom, up),
            Action::StartPomodoro => timer.start_pomodoro(now),
            Action::SkipPhase => timer.skip(now),
            Action::CancelTimer => timer.cancel(),
            Action::DismissDone => timer.done = None,
            _ => {}
        }
        None
    }

    fn moving_part(&self, _cx: &Cx, area: Rect) -> Option<Rect> {
        // the ring with the time in it
        Some(Rect::new(area.x, area.y + area.h / 2.0 - 72.0, 144.0, 144.0))
    }

    fn frame_every(&self, cx: &Cx) -> Option<Duration> {
        cx.timer.end().map(|_| Duration::from_millis(250))
    }
}
