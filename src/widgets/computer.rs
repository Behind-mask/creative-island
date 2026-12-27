//! The battery, and how busy the computer is.

use std::time::{Duration, Instant};

use super::look::{self, percent};
use super::{nothing, Size, Widget, PAD, RIM};
use crate::draw::{Align, Icon, Rgb};
use crate::i18n::t;
use crate::pages::{Action, Cx};
use crate::ui::theme::Theme;
use crate::ui::{Rect, Ui};

/// Often enough for something to glance at, and it costs only half.
const EVERY: Duration = Duration::from_millis(1900);

pub struct Battery;

#[derive(Default)]
pub struct System {
    looked: Option<Instant>,
}

impl Widget for Battery {
    fn draw(&mut self, ui: &mut Ui<Action>, cx: &Cx, r: Rect, size: Size) {
        let Some(b) = cx.battery else { return nothing(ui, r, Icon::Battery(false), t("widget.no_battery")) };
        let (th, c) = (*ui.theme, look::charge_colour(ui, b));
        let r = Rect::new(r.x + RIM, r.y + RIM, r.w - 2.0 * RIM, r.h - 2.0 * RIM);
        // (the ring on a card; its words are beside it, on the plate)
        look::card(ui, Rect { w: r.h, ..r }, c, 0.8);
        let (x, y) = (r.x + r.h / 2.0, r.y + r.h / 2.0);
        look::halo(ui, (x, y, 48.0), 5.0, b.0, c);
        look::share(ui, b.0, x, y, 34.0, th.text);
        if size == Size::Small {
            return;
        }
        let (x, w) = (r.x + r.h + 20.0, r.w - r.h - 36.0);
        // (in the middle, with one line or with two)
        let y = r.y + if b.1 { 48.0 } else { 58.0 };
        ui.name(t("home.battery"), x, y, 13.0, th.text, w);
        if b.1 {
            let size = ui.fitting(t("battery.charging"), 10.0, false, w);
            ui.label(t("battery.charging"), x, y + 21.0, size, false, th.dim, Some(w), Align::Left);
        }
        let y = y + if b.1 { 42.0 } else { 26.0 };
        ui.p.round_rect(x, y, w, 4.0, 2.0, th.text, 0.10 * ui.a);
        look::shine(ui, Rect::new(x, y, (w * b.0.clamp(0.0, 1.0)).max(4.0), 4.0), c);
    }

    fn glow(&self, cx: &Cx, th: &Theme) -> Option<Rgb> {
        cx.battery.map(|b| look::charge_of(th, b))
    }

    fn looks(&self, cx: &Cx, _: Size) -> String {
        format!("{:?}", cx.battery.map(|b| (percent(Some(b.0)), b.1)))
    }
}

impl Widget for System {
    fn draw(&mut self, ui: &mut Ui<Action>, cx: &Cx, r: Rect, size: Size) {
        ui.click(r, t("top.tasks"), Action::TaskManager);
        let (cpu, memory) = (("CPU", cx.load.processor, look::processor(ui)), ("RAM", cx.load.memory, look::memory(ui)));
        if size == Size::Small {
            for (i, (name, v, c)) in [cpu, memory].into_iter().enumerate() {
                let (x, y, w) = (r.x + PAD, r.y + 39.0 + 60.0 * i as f32, r.w - 2.0 * PAD);
                let th = *ui.theme;
                ui.p.circle(x + 4.0, y, 4.0, c, ui.a);
                ui.label(name, x + 14.0, y, 10.5, false, th.dim, Some(50.0), Align::Left);
                ui.label(&percent(v), x + w, y, 15.0, true, th.text, Some(w - 54.0), Align::Right);
                look::segments(ui, Rect::new(x, y + 17.0, w, 9.0), 10, v.unwrap_or(0.0), c);
            }
            return;
        }
        let mut all = vec![cpu, memory];
        all.extend(cx.battery.map(|b| (t("home.battery"), Some(b.0), look::charge_colour(ui, b))));
        // (side by side, with a line between two)
        let (th, gap, n) = (*ui.theme, 32.0, all.len() as f32);
        let w = (r.w - 2.0 * (PAD + 2.0) - gap * (n - 1.0)) / n;
        for (i, (name, v, c)) in all.into_iter().enumerate() {
            let x = r.x + PAD + 2.0 + (w + gap) * i as f32;
            if i > 0 {
                ui.p.round_rect(x - gap / 2.0 - 0.5, r.y + 42.0, 1.0, r.h - 84.0, 0.5, th.text, 0.10 * ui.a);
            }
            ui.p.circle(x + 3.5, r.y + 46.0, 3.5, c, ui.a);
            let size = ui.fitting(name, 9.0, false, w - 13.0);
            ui.label(name, x + 13.0, r.y + 46.0, size, false, th.dim, Some(w - 13.0), Align::Left);
            // (the number large, its sign small beside it)
            let number = v.map_or("–".into(), |v| ((v * 100.0).round() as i32).to_string());
            look::heavy(ui, &number, x, r.y + 78.0, 25.0, th.text, w, Align::Left);
            if v.is_some() {
                let wide = ui.p.text_width(&number, 25.0, true);
                ui.label("%", x + wide + 3.0, r.y + 83.0, 11.0, true, th.dim, None, Align::Left);
            }
            look::segments(ui, Rect::new(x, r.y + 107.0, w, 7.0), 7, v.unwrap_or(0.0), c);
        }
    }

    fn looks(&self, cx: &Cx, size: Size) -> String {
        let battery = cx.battery.filter(|_| size != Size::Small);
        format!("{} {} {:?}", percent(cx.load.processor), percent(cx.load.memory), battery.map(|b| (percent(Some(b.0)), b.1)))
    }

    fn refresh(&mut self, cx: &mut Cx) {
        if self.looked.is_none_or(|t| cx.now.saturating_duration_since(t) >= EVERY) {
            self.looked = Some(cx.now);
            cx.load.look(cx.now);
        }
    }
}
