//! The repeat timer: rings every so many minutes until someone stops it.

use std::time::Instant;

use serde::{Deserialize, Serialize};

use super::tools::{self, Tools};
use crate::draw::{mmss, Align, Icon, Rgb};
use crate::i18n::{duration, t, tf};
use crate::pages::{Action, Cx};
use crate::ui::theme::Theme;
use crate::ui::{Rect, Ui};
use crate::widgets::{look, Size, Widget};

/// The lengths to choose from (minutes).
const STEPS: [u32; 14] = [1, 2, 3, 5, 10, 15, 20, 25, 30, 45, 60, 90, 120, 180];
const PAD: f32 = 18.0;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Saved {
    pub minutes: u32,
    /// When it rings next (Unix seconds); None: it does not run.
    pub next: Option<f64>,
    /// How often it has rung.
    pub rounds: u32,
}

impl Default for Saved {
    fn default() -> Saved {
        Saved { minutes: 20, next: None, rounds: 0 }
    }
}

impl Saved {
    fn length(&self) -> f64 {
        self.minutes.max(1) as f64 * 60.0
    }

    /// How much is left of this round (seconds).
    pub fn left(&self, time: f64) -> Option<f64> {
        Some((self.next? - time).clamp(0.0, self.length()))
    }

    /// From 1 to 0 in each round.
    pub fn part(&self, time: f64) -> Option<f32> {
        Some((self.left(time)? / self.length()) as f32)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Do {
    Start,
    Stop,
    Every(u32),
}

pub fn act(tools: &mut Tools, now: Instant, time: f64, d: &Do) {
    tools.change(now, |s| {
        let r = &mut s.repeat;
        match d {
            Do::Start => (r.next, r.rounds) = (Some(time + r.length()), 0),
            Do::Stop => r.next = None,
            Do::Every(m) => {
                r.minutes = *m;
                // (the round begins anew)
                r.next = r.next.map(|_| time + r.length());
            }
        }
    });
}

/// It has rung. However long the computer slept, that was once; the rounds stay in step.
pub fn rung(tools: &mut Tools, now: Instant, time: f64) {
    tools.change(now, |s| {
        let r = &mut s.repeat;
        let Some(at) = r.next.filter(|at| *at <= time) else { return };
        let over = ((time - at) / r.length()).floor() + 1.0;
        r.next = Some(at + over * r.length());
        r.rounds = r.rounds.saturating_add(1);
    });
}

/// What is said when it rings.
pub fn words(s: &Saved) -> String {
    format!("{}  ·  {}", tf("repeat.round", &[("n", &s.rounds.to_string())]), tf("repeat.every", &[("time", &duration(s.length()))]))
}

fn act_of(d: Do) -> Action {
    Action::Tool(tools::Do::Repeat(d))
}

pub struct Card;

impl Widget for Card {
    fn draw(&mut self, ui: &mut Ui<Action>, cx: &Cx, r: Rect, _: Size) {
        let (th, c, s) = (*ui.theme, ui.theme.accents.focus, &cx.tools.saved().repeat);
        let (mx, my, big) = (r.x + 80.0, r.y + r.h / 2.0, 48.0);
        look::card(ui, look::square(r), c, 0.8);
        look::halo(ui, (mx, my, big), 5.0, s.part(cx.time).unwrap_or(0.0), c);
        match s.left(cx.time) {
            Some(left) => look::number(ui, &mmss(left.ceil()), mx, my, 25.0, 2.0 * big - 20.0, Align::Center),
            None => ui.p.icon(Icon::Again, mx - 13.0, my - 13.0, 26.0, c, ui.a),
        }
        let (x, w) = (r.x + 168.0, r.w - 168.0 - 16.0);
        ui.label(t("tool.repeat"), x + w / 2.0, r.y + PAD + 10.0, 10.5, true, th.text, Some(w), Align::Center);
        let other = |on: bool| if on { STEPS.iter().find(|m| **m > s.minutes) } else { STEPS.iter().rfind(|m| **m < s.minutes) }.map(|m| act_of(Do::Every(*m)));
        ui.stepper(x, r.y + PAD + 40.0, w, &duration(s.length()), (t("repeat.less"), other(false)), (t("repeat.more"), other(true)));
        let line = if s.next.is_some() { tf("repeat.round", &[("n", &(s.rounds + 1).to_string())]) } else { String::new() };
        ui.label(&line, x + w / 2.0, r.y + PAD + 68.0, 9.5, false, th.dim, Some(w), Align::Center);
        let at = Rect::new(x, r.y + r.h - PAD - 32.0, w, 32.0);
        if s.next.is_some() {
            ui.tint_button(at, t("stopwatch.stop"), th.accents.calendar, act_of(Do::Stop));
        } else {
            ui.filled_button(at, t("timer.start"), c, Some(act_of(Do::Start)));
        }
    }

    fn glow(&self, _: &Cx, th: &Theme) -> Option<Rgb> {
        Some(th.accents.focus)
    }

    fn looks(&self, cx: &Cx, _: Size) -> String {
        let s = &cx.tools.saved().repeat;
        format!("{} {} {:?}", s.minutes, s.rounds, s.left(cx.time).map(f64::ceil))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rounds_stay_in_step() {
        let (mut t, now, start) = (Tools::default(), Instant::now(), 1_798_230_600.0);
        act(&mut t, now, start, &Do::Every(5));
        assert_eq!(t.saved().repeat.next, None, "a length does not start it");
        act(&mut t, now, start, &Do::Start);
        assert_eq!(t.saved().repeat.left(start + 60.0), Some(240.0));
        rung(&mut t, now, start + 299.0);
        assert_eq!(t.saved().repeat.rounds, 0, "not yet");
        rung(&mut t, now, start + 300.4);
        assert_eq!((t.saved().repeat.next, t.saved().repeat.rounds), (Some(start + 600.0), 1));
        // asleep for more than an hour
        rung(&mut t, now, start + 4000.0);
        assert_eq!((t.saved().repeat.next, t.saved().repeat.rounds), (Some(start + 4200.0), 2));
        act(&mut t, now, start + 4000.0, &Do::Every(10));
        assert_eq!(t.saved().repeat.next, Some(start + 4600.0));
        act(&mut t, now, start, &Do::Stop);
        rung(&mut t, now, start + 9000.0);
        assert_eq!((t.saved().repeat.next, t.saved().repeat.rounds), (None, 2));
    }
}
