//! The battery, and how busy the computer is.

use std::time::{Duration, Instant};

use super::look::{self, percent};
use super::{nothing, Size, Widget, PAD};
use crate::draw::{Align, Icon};
use crate::i18n::t;
use crate::pages::{Action, Cx};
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
        if size == Size::Small {
            return look::charge(ui, (r.x + r.w / 2.0, r.y + r.h / 2.0, 54.0), b);
        }
        look::charge(ui, (r.x + 80.0, r.y + r.h / 2.0, 54.0), b);
        let (th, c, x, w) = (*ui.theme, look::charge_colour(ui, b), r.x + 160.0, r.w - 160.0 - PAD);
        ui.name(t("home.battery"), x, r.y + 37.0, 11.0, th.dim, w);
        look::heavy(ui, &percent(Some(b.0)), x, r.y + 68.0, 24.0, th.text, w, Align::Left);
        if b.1 {
            ui.name(t("battery.charging"), x, r.y + 96.0, 10.5, c, w);
        }
        look::segments(ui, Rect::new(x, r.y + 116.0, w, 10.0), 10, b.0, c);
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
                let (x, y, w) = (r.x + PAD, r.y + 32.0 + 62.0 * i as f32, r.w - 2.0 * PAD);
                let th = *ui.theme;
                ui.p.circle(x + 4.0, y, 4.0, c, ui.a);
                ui.label(name, x + 14.0, y, 10.5, false, th.dim, Some(50.0), Align::Left);
                ui.label(&percent(v), x + w, y, 15.0, true, th.text, Some(w - 54.0), Align::Right);
                look::segments(ui, Rect::new(x, y + 17.0, w, 9.0), 10, v.unwrap_or(0.0), c);
            }
            return;
        }
        let mut all: Vec<_> = [cpu, memory].map(|(n, v, c)| (n, v, look::busy(v), c)).into();
        all.extend(cx.battery.map(|b| (t("home.battery"), Some(b.0), b.1.then(|| t("battery.charging")), look::charge_colour(ui, b))));
        let (gap, k) = (22.0, 2.25);
        let w = (r.w - 2.0 * PAD - gap * (all.len() - 1) as f32) / all.len() as f32;
        for (i, (name, v, word, c)) in all.into_iter().enumerate() {
            look::load(ui, (r.x + PAD + (w + gap) * i as f32, r.y + 27.0, w), k, name, v, word, c);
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
