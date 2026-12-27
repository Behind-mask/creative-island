//! Water: today's amount in a ring with waves, the week, and a glass more.

use std::time::Duration;

use super::{Action, Cx, Outcome, Page, PageId};
use crate::draw::{Align, Icon};
use crate::i18n::{t, tf};
use crate::settings_window::Section;
use crate::ui::access::Is;
use crate::ui::theme::rgb;
use crate::ui::{Rect, Ui};

const R: f32 = 70.0;

pub struct Water;

fn middle(area: Rect) -> (f32, f32) {
    (area.x + 90.0, area.y + area.h / 2.0 - 1.0)
}

impl Page for Water {
    fn id(&self) -> PageId {
        PageId::Water
    }

    fn draw(&mut self, ui: &mut Ui<Action>, cx: &Cx, area: Rect) {
        let (th, w) = (*ui.theme, &cx.water);
        let accent = th.accents.water;
        let (ml, part) = (w.today(cx.time), w.part(cx.time));
        let (mx, my) = middle(area);
        ui.ring(mx, my, R, 10.0, part, accent);
        let r = R - 14.0;
        ui.p.circle(mx, my, r, rgb(0x263142), ui.a);
        // the water stands a little higher than it should at first, to be seen at all
        let level = (part * 0.83 + 0.06).min(0.96);
        let phase = (cx.time * 0.22).fract() as f32;
        ui.p.wave(mx, my, r, level + 0.03, phase, rgb(0x8CC6F7), 0.6 * ui.a);
        ui.p.wave(mx, my, r, level - 0.03, 1.0 - (phase + 0.3).fract(), rgb(0x2F78DE), ui.a);
        let white = (1.0, 1.0, 1.0);
        ui.label(&w.litres(ml), mx, my - 6.0, 15.0, true, white, Some(2.0 * r - 16.0), Align::Center);
        ui.label(&tf("water.of", &[("goal", &w.litres(w.goal))]), mx, my + 17.0, 8.5, false, white, Some(2.0 * r - 24.0), Align::Center);

        let x = area.x + 206.0;
        let end = area.x + area.w;
        let percent = tf("percent", &[("n", &(ml as f64 * 100.0 / w.goal.max(1) as f64).round().to_string())]);
        let pw = ui.label(&percent, x, area.y + 22.0, 19.0, true, accent, None, Align::Left);
        ui.label(t("water.of_goal"), x + pw + 14.0, area.y + 25.0, 10.0, false, th.dim, Some(end - x - pw - 14.0), Align::Left);
        let left = w.goal.saturating_sub(ml);
        let to_go = if left > 0 { tf("water.to_go", &[("n", &w.litres(left.max(50)))]) } else { t("water.reached").into() };
        ui.label(&to_go, x, area.y + 50.0, 10.0, false, th.dim, Some(end - x), Align::Left);

        let base = area.y + 114.0;
        for (i, ml) in w.week(cx.time).into_iter().enumerate() {
            let part = (ml as f32 / w.goal.max(1) as f32).min(1.0);
            let h = if ml > 0 { 6.0 + 38.0 * part } else { 5.0 };
            let c = match ml {
                0 => th.faint,
                _ if i == 6 => accent,
                _ => rgb(0x1F6BFF),
            };
            ui.p.round_rect(x + 53.0 * i as f32, base - h, 45.0, h, 3.0, c, ui.a);
        }
        let label = tf("water.add", &[("n", &w.glass.to_string())]);
        let cy = area.y + 148.0;
        let bw = ui.tint_icon_button(x, cy, 38.0, Icon::Drop, &label, accent, Action::Drink);
        ui.round_button(Icon::Sliders, x + bw + 28.0, cy, 36.0, None, t("settings.reminders"), Action::Settings(Section::Reminders));
        let bell = if w.remind { Some(accent) } else { None };
        ui.round_button(Icon::Bell, x + bw + 74.0, cy, 36.0, bell, t("option.water_reminders"), Action::WaterReminders(!w.remind));
        ui.is(Is::Switch(w.remind));
    }

    fn act(&mut self, a: Action, _cx: &mut Cx) -> Option<Outcome> {
        match a {
            Action::WaterReminders(on) => Some(Outcome::WaterReminders(on)),
            Action::Settings(s) => Some(Outcome::Settings(s)),
            _ => None,
        }
    }

    fn moving_parts(&self, _cx: &Cx, area: Rect) -> Vec<Rect> {
        let (x, y) = middle(area);
        let r = R - 13.0;
        vec![Rect::new(x - r, y - r, 2.0 * r, 2.0 * r)]
    }

    fn frame_every(&self, _cx: &Cx) -> Option<Duration> {
        Some(Duration::from_millis(80))
    }
}
