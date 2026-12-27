//! Timer, Pomodoro and stopwatch.

use std::time::Duration;

use super::{Action, Cx, Outcome, Page, PageId};
use crate::draw::{mmss, Align, Icon, Rgb};
use crate::focus::{phase_word, Tab};
use crate::i18n::{duration, minutes, t, tf};
use crate::timer::Phase;
use crate::ui::access::Is;
use crate::ui::theme::Style;
use crate::ui::{Axis, Rect, Ui};

const BLOCKS: usize = 12; // of five minutes, or five seconds
const BIG: f32 = 38.0;

/// The length being dragged on the Pomodoro tab, until it is let go.
#[derive(Default)]
pub struct Focus {
    changed: bool,
}

/// "05:03.4"
fn precise(s: f64) -> String {
    let tenths = (s * 10.0) as u64;
    let (h, m, s) = (tenths / 36000, tenths / 600 % 60, tenths / 10 % 60);
    if h > 0 { format!("{h}:{m:02}:{s:02}.{}", tenths % 10) } else { format!("{m:02}:{s:02}.{}", tenths % 10) }
}

fn colour(ui: &Ui<Action>, cx: &Cx) -> Rgb {
    match cx.timer.pomodoro() {
        _ if cx.timer.paused() => ui.theme.dim,
        Some(p) if p.phase != Phase::Focus => ui.theme.accents.tasks,
        _ => ui.theme.accents.focus,
    }
}

fn running(ui: &mut Ui<Action>, cx: &Cx, area: Rect, left: f64) {
    let (timer, th) = (&cx.timer, *ui.theme);
    let (rgb, cy, r) = (colour(ui, cx), area.y + 78.0, area.x + area.w - 6.0);
    let paused = timer.paused();
    // (with the time on a block that is the one in colour)
    let accent = Some(th.accents.focus).filter(|_| th.blocks.is_none());
    ui.round_button(if paused { Icon::Play } else { Icon::Pause }, area.x + 34.0, cy, 54.0, accent,
                    t(if paused { "timer.continue" } else { "timer.pause" }), Action::PauseTimer);
    let mut x = area.x + 34.0 + 66.0;
    if timer.pomodoro().is_some() {
        ui.round_button(Icon::Next, x, cy, 54.0, None, t("timer.skip"), Action::SkipPhase);
        x += 66.0;
    }
    ui.round_button(Icon::Stop, x, cy, 54.0, None, t("timer.cancel"), Action::CancelTimer);
    let what = timer.pomodoro().map_or(t("timer").to_string(), |p| timer.phase_name(p));
    let sub = match timer.next(cx.now).and_then(|n| n.pomodoro.map(|p| (p, n.len))) {
        _ if paused => t("timer.paused").into(),
        Some((p, len)) => tf("pomodoro.then", &[("phase", phase_word(p.phase)), ("time", &duration(len))]),
        None => tf("timer.length", &[("time", &duration(timer.length))]),
    };
    let block = Rect::new(area.x + area.w - 290.0, area.y + 8.0, 290.0, 154.0);
    if ui.block(th.accents.focus).is_some() {
        // (a short break is another colour's)
        let accent = if rgb == th.accents.tasks { rgb } else { th.accents.focus };
        ui.main(block, accent, |ui| {
            let (th, x, w) = (*ui.theme, block.x + 22.0, block.w - 40.0);
            ui.label(&what, x, block.y + 24.0, 11.0, true, th.text, Some(w), Align::Left);
            ui.label(&mmss(left + 0.99), x - 2.0, cy, BIG, false, th.text, None, Align::Left);
            let size = ui.fitting(&sub, 9.5, false, w);
            ui.label(&sub, x, area.y + 134.0, size, false, th.dim, Some(w), Align::Left);
        });
    } else {
        let w = ui.label(&mmss(left + 0.99), r, cy, BIG, false, rgb, None, Align::Right);
        ui.label(&what, r - w - 16.0, cy + 8.0, 12.0, true, rgb, Some(r - w - 16.0 - x - 40.0), Align::Right);
        ui.label(&sub, r, area.y + 134.0, 9.5, false, th.dim, Some(300.0), Align::Right);
    }
    if !timer.name.is_empty() {
        ui.label(&timer.name, area.x + 8.0, area.y + 134.0, 11.0, true, th.text, Some(280.0), Align::Left);
    }
}

/// Twelve blocks, `lit` of them bright; in the matte theme five ticks for each.
fn blocks(ui: &mut Ui<Action>, r: Rect, gap: f32, radius: f32, lit: f32) {
    let (accent, a) = (ui.theme.accents.focus, ui.a);
    if ui.theme.style == Style::Matte {
        return ui.ticks(r, 5 * BLOCKS, lit / BLOCKS as f32, accent);
    }
    let w = (r.w + gap) / BLOCKS as f32;
    for i in 0..BLOCKS {
        let on = (i as f32) < lit;
        ui.p.round_rect(r.x + w * i as f32, r.y, w - gap, r.h, radius, accent, if on { a } else { 0.2 * a });
    }
}

fn digits(area: Rect) -> Rect {
    Rect::new(area.x + area.w / 2.0 - 160.0, area.y + 56.0, 320.0, 100.0)
}

impl Page for Focus {
    fn id(&self) -> PageId {
        PageId::Focus
    }

    fn draw(&mut self, ui: &mut Ui<Action>, cx: &Cx, area: Rect) {
        let (accent, th, timer) = (ui.theme.accents.focus, *ui.theme, &cx.timer);
        let tab = timer.tab;
        if tab != Tab::Stopwatch {
            if let Some(left) = timer.left(cx.now) {
                running(ui, cx, area, left);
                return;
            }
            if timer.done.is_some() {
                let (mx, cy) = (area.x + area.w / 2.0, area.y + area.h / 2.0);
                ui.p.icon(Icon::Check, mx - 20.0, cy - 74.0, 40.0, accent, ui.a);
                ui.label(t("timer.done"), mx, cy - 14.0, 14.0, true, th.text, Some(area.w), Align::Center);
                ui.label(&duration(timer.length), mx, cy + 10.0, 10.0, false, th.dim, Some(area.w), Align::Center);
                let w = ui.p.text_width(t("ok"), 9.5, true).max(40.0) + 28.0;
                ui.tint_button(Rect::new(mx - w / 2.0, cy + 34.0, w, 32.0), t("ok"), accent, Action::DismissDone);
                return;
            }
        }
        let names = [t("timer"), t("pomodoro"), t("stopwatch")];
        let mut x = area.x + 8.0;
        for (tab_, name) in Tab::ALL.into_iter().zip(names) {
            let on = tab_ == tab;
            let w = ui.p.text_width(name, 10.5, true);
            ui.label(name, x, area.y + 18.0, 10.5, on, if on { th.text } else { th.dim }, None, Align::Left);
            if on {
                ui.p.round_rect(x, area.y + 31.0, w, 2.0, 1.0, accent, ui.a);
            }
            ui.click_is(Rect::new(x - 8.0, area.y + 4.0, w + 16.0, 30.0), name, Is::Tab(on), Action::FocusTab(tab_));
            x += w + 30.0;
        }
        let watch = &timer.stopwatch;
        let (label, act) = match tab {
            Tab::Timer => ("timer.start", Action::StartTimer(timer.minutes as f64 * 60.0)),
            Tab::Pomodoro => ("timer.start", Action::StartPomodoro),
            Tab::Stopwatch if watch.running() => ("stopwatch.stop", Action::Stopwatch),
            Tab::Stopwatch if watch.read(cx.now) > 0.0 => ("timer.continue", Action::Stopwatch),
            Tab::Stopwatch => ("timer.start", Action::Stopwatch),
        };
        let w = (ui.p.text_width(t(label), 10.5, true) + 32.0).max(104.0);
        let start = Rect::new(area.x + area.w - w, area.y + 2.0, w, 34.0);
        ui.tint_button(start, t(label), accent, act);

        if tab == Tab::Stopwatch {
            let s = watch.read(cx.now);
            let (mx, cy) = (area.x + area.w / 2.0, area.y + 92.0);
            ui.label(&precise(s), mx, cy, BIG, false, accent, None, Align::Center);
            blocks(ui, Rect::new(mx - 132.0, area.y + 134.0, 264.0, 14.0), 5.0, 5.0, (s % 60.0 / 5.0) as f32);
            if s > 0.0 && !watch.running() {
                let w = ui.p.text_width(t("stopwatch.reset"), 9.5, true) + 28.0;
                ui.button(Rect::new(area.x + area.w - w, area.y + 46.0, w, 30.0), t("stopwatch.reset"), Action::ClearStopwatch);
            }
            return;
        }
        let length = if tab == Tab::Timer { timer.minutes as f64 } else { timer.plan.focus / 60.0 };
        let r = Rect::new(area.x + 8.0, area.y + 72.0, 412.0, 46.0);
        blocks(ui, r, 6.0, 8.0, (length / 5.0) as f32);
        for i in [3, 6, 9, 12] {
            // (over the middle of its block, or over its minute's tick)
            let x = if th.style == Style::Matte { r.x + 1.0 + (r.w - 2.0) * (5.0 * i as f32 - 1.0) / 59.0 } else { r.x + 418.0 / 12.0 * (i as f32 - 0.5) - 3.0 };
            let rgb = if i as f64 <= length / 5.0 { accent } else { th.dim };
            ui.label(&(i * 5).to_string(), x, area.y + 60.0, 9.0, true, rgb, None, Align::Center);
        }
        let at = (length / 60.0) as f32;
        ui.drag(r, Axis::Horizontal, t("timer.minutes"), at, Action::FocusLength);
        ui.is(Is::Slider { at, steps: BLOCKS as u32, most: 60.0 });
        let block = Rect::new(area.x + area.w - 160.0, area.y + 46.0, 160.0, 82.0);
        let mx = if ui.block(accent).is_some() { block.x + block.w / 2.0 } else { area.x + 512.0 };
        let up = if ui.block(accent).is_some() { 6.0 } else { 0.0 };
        ui.main(block, accent, |ui| {
            let (dim, c) = (ui.theme.dim, ui.theme.accents.focus);
            ui.label(&mmss(length * 60.0), mx, area.y + 88.0 - up, 27.0, false, c, None, Align::Center);
            ui.label(if tab == Tab::Timer { t("timer") } else { t("phase.focus") }, mx, area.y + 116.0 - up, 9.5, false, dim, Some(144.0), Align::Center);
        });
        if tab == Tab::Timer {
            ui.label(t("timer.choose"), area.x + 8.0, area.y + 140.0, 9.5, false, th.dim, Some(560.0), Align::Left);
            return;
        }
        let facts = [
            ("pomodoro.short", minutes(timer.plan.short / 60.0)),
            ("pomodoro.long", minutes(timer.plan.long / 60.0)),
            ("pomodoro.per_long", timer.plan.rounds.to_string()),
            ("pomodoro.today", timer.done_today(cx.time).to_string()),
        ];
        for (i, (name, value)) in facts.into_iter().enumerate() {
            let x = area.x + 8.0 + 150.0 * i as f32;
            ui.label(t(name), x, area.y + 140.0, 8.5, false, th.dim, Some(142.0), Align::Left);
            ui.label(&value, x, area.y + 160.0, 11.0, true, accent, Some(142.0), Align::Left);
        }
    }

    fn act(&mut self, a: Action, cx: &mut Cx) -> Option<Outcome> {
        let (now, timer) = (cx.now, &mut cx.timer);
        match a {
            Action::StartTimer(s) => timer.start(now, s),
            Action::PauseTimer => timer.pause(now),
            Action::FocusTab(t) => timer.tab = t,
            Action::FocusLength(v) => {
                let m = ((v * BLOCKS as f32).ceil() as u32).clamp(1, BLOCKS as u32) * 5;
                if timer.tab == Tab::Pomodoro {
                    self.changed |= timer.plan.focus != m as f64 * 60.0;
                    timer.plan.focus = m as f64 * 60.0;
                } else {
                    timer.minutes = m;
                }
            }
            Action::Stopwatch => timer.stopwatch.toggle(now),
            Action::ClearStopwatch => timer.stopwatch.clear(),
            Action::StartPomodoro => timer.start_pomodoro(now, ""),
            Action::SkipPhase => timer.skip(now),
            Action::CancelTimer => timer.cancel(),
            Action::DismissDone => timer.done = None,
            _ => {}
        }
        None
    }

    fn let_go(&mut self, _done: bool, cx: &mut Cx) -> Option<Outcome> {
        std::mem::take(&mut self.changed).then_some(Outcome::PomodoroFocus(cx.timer.plan.focus / 60.0))
    }

    fn moving_parts(&self, cx: &Cx, area: Rect) -> Vec<Rect> {
        if cx.timer.tab == Tab::Stopwatch {
            return vec![digits(area)];
        }
        // the time, and what stands left of it
        vec![Rect::new(area.x + 200.0, area.y + 44.0, area.w - 200.0, 68.0)]
    }

    fn frame_every(&self, cx: &Cx) -> Option<Duration> {
        if cx.timer.tab == Tab::Stopwatch {
            return cx.timer.stopwatch.running().then_some(Duration::from_millis(100));
        }
        cx.timer.end().map(|_| Duration::from_millis(250))
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn stopwatch_digits() {
        assert_eq!([0.0, 63.49, 3599.96, 7384.3].map(super::precise), ["00:00.0", "01:03.4", "59:59.9", "2:03:04.3"]);
    }
}
