//! The battery, and how busy the computer is.

use std::time::{Duration, Instant};

use super::{nothing, Size, Widget};
use crate::draw::{Icon, Rgb};
use crate::i18n::{t, tf};
use crate::pages::{Action, Cx};
use crate::ui::{Rect, Ui};

/// Often enough for something to glance at, and it costs only half.
const EVERY: Duration = Duration::from_millis(1900);

pub struct Battery;

#[derive(Default)]
pub struct System {
    looked: Option<Instant>,
}

fn percent(v: Option<f32>) -> String {
    v.map_or("–".into(), |v| tf("percent", &[("n", &(v * 100.0).round().to_string())]))
}

fn colour(ui: &Ui<Action>, (level, charging): (f32, bool)) -> Rgb {
    if level <= 0.2 && !charging { ui.theme.accents.calendar } else { ui.theme.accents.tasks }
}

fn dial(ui: &mut Ui<Action>, (x, y, r): (f32, f32, f32), name: &str, v: Option<f32>, c: Rgb) {
    let th = *ui.theme;
    ui.ring(x, y, r, r * 0.17, v.unwrap_or(0.0), c);
    ui.small(&percent(v), x, y, r * 0.36, th.text, r * 1.45);
    ui.small(name, x, y + r + 18.0, 9.5, th.dim, 2.0 * r + 10.0);
}

impl Widget for Battery {
    fn draw(&mut self, ui: &mut Ui<Action>, cx: &Cx, r: Rect, _: Size) {
        let Some(b) = cx.battery else { return nothing(ui, r, Icon::Battery(false), t("widget.no_battery")) };
        let c = colour(ui, b);
        dial(ui, (r.x + 80.0, r.y + 68.0, 44.0), t("home.battery"), Some(b.0), c);
        if b.1 {
            ui.p.icon(Icon::Battery(true), r.x + 71.0, r.y + 38.0, 18.0, c, ui.a);
        }
    }

    fn looks(&self, cx: &Cx, _: Size) -> String {
        format!("{:?}", cx.battery.map(|b| (percent(Some(b.0)), b.1)))
    }
}

impl Widget for System {
    fn draw(&mut self, ui: &mut Ui<Action>, cx: &Cx, r: Rect, size: Size) {
        let a = ui.theme.accents;
        ui.click(r, t("top.tasks"), Action::TaskManager);
        let (cpu, memory) = ((t("home.processor"), cx.load.processor, a.control), (t("home.memory"), cx.load.memory, a.focus));
        if size == Size::Small {
            for (i, (name, v, c)) in [cpu, memory].into_iter().enumerate() {
                dial(ui, (r.x + 43.0 + 74.0 * i as f32, r.y + 70.0, 29.0), name, v, c);
            }
            return;
        }
        let mut all = vec![cpu, memory];
        all.extend(cx.battery.map(|b| (t("home.battery"), Some(b.0), colour(ui, b))));
        let step = r.w / all.len() as f32;
        for (i, (name, v, c)) in all.into_iter().enumerate() {
            dial(ui, (r.x + step * (i as f32 + 0.5), r.y + 70.0, 40.0), name, v, c);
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
