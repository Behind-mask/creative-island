//! The battery, and how busy the computer is.

use std::time::{Duration, Instant};

use super::look::{self, percent, PAD};
use super::{Size, Widget, ROUND};
use crate::draw::Align;
use crate::i18n::t;
use crate::pages::{Action, Cx};
use crate::ui::theme::{Blocks, Style};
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
        let Some(b) = cx.battery else {
            let on = look::Part::plain(ui, r, ui.theme.dim);
            on.label(ui, t("home.battery"), 0.0);
            on.words(ui, "", t("widget.no_battery"));
            return;
        };
        let (th, c) = (*ui.theme, look::charge_colour(ui, b));
        let low = b.0 <= 0.2 && !b.1;
        let (of, number) = (move |k: &Blocks| if low { k.calendar } else { k.tasks }, percent(Some(b.0)));
        if size == Size::Small {
            _ = look::gauge(ui, r, of, c, (t("home.battery"), 0.0), &number, b.0);
            // (here only its colour shows that)
            if b.1 {
                ui.p.tell(t("battery.charging"), (r.x, r.y, r.w, r.h));
            }
            return;
        }
        let mut on = look::Part::plain(ui, r, c);
        if let Some(k) = th.blocks {
            // (a wide one is full from the left)
            let k = of(&k);
            on = look::Part { text: k.text, dim: k.dim, mark: k.text, block: true, ..on };
            ui.p.patch(r.x - 1.0, r.y - 1.0, r.w + 2.0, r.h + 2.0, ROUND + 1.0, look::empty(k), ui.a);
            let a = ui.a;
            ui.p.before(r.x, r.y, r.w, r.h, r.x + r.w * b.0.clamp(0.0, 1.0), |p| p.round_rect(r.x, r.y, r.w, r.h, ROUND, k.fill, a));
        }
        let side = if b.1 { on.side(ui, t("battery.charging")) } else { 0.0 };
        on.label(ui, t("home.battery"), side);
        on.number(ui, &number, look::LARGE, if on.block { look::ALONE } else { look::OVER_TICKS });
        if !on.block {
            on.full(ui, b.0);
        }
    }

    fn looks(&self, cx: &Cx, _: Size) -> String {
        format!("{:?}", cx.battery.map(|b| (percent(Some(b.0)), b.1)))
    }
}

impl Widget for System {
    fn draw(&mut self, ui: &mut Ui<Action>, cx: &Cx, r: Rect, size: Size) {
        ui.click(r, t("top.tasks"), Action::TaskManager);
        let th = *ui.theme;
        let blue = th.accents.control;
        let mut all = vec![("CPU", cx.load.processor, blue), ("RAM", cx.load.memory, blue)];
        if size == Size::Small {
            let on = look::Part::new(ui, r, |b| b.control, blue);
            let (x, w) = (r.x + PAD, r.w - 2.0 * PAD);
            for (i, (name, v, _)) in all.into_iter().enumerate() {
                let y = r.y + PAD + 73.0 * i as f32;
                ui.label(name, x, y + 16.0, 9.5, false, on.dim, None, Align::Left);
                look::figure(ui, &percent(v), x + w, y + 25.0, 22.0, w - 40.0, (on.text, on.dim), Align::Right);
                on.full_at(ui, Rect::new(x, y + 43.0, w, 14.0), v.unwrap_or(0.0));
            }
            return;
        }
        all.extend(cx.battery.map(|b| (t("home.battery"), Some(b.0), if th.style == Style::Colour { th.accents.tasks } else if b.0 <= 0.2 && !b.1 { th.accents.calendar } else { blue })));
        if th.blocks.is_some() {
            // (the processor on its block, the others beside it)
            let on = look::Part::new(ui, look::square(r), |b| b.control, blue);
            on.label(ui, "CPU", 0.0);
            on.number(ui, &percent(cx.load.processor), look::LARGE, look::OVER_TICKS);
            on.full(ui, cx.load.processor.unwrap_or(0.0));
            let at = look::beside(r);
            let (x, w, two) = (at.x + PAD, at.w - 2.0 * PAD, all.len() > 2);
            for (i, (name, v, c)) in all.into_iter().skip(1).enumerate() {
                let on = look::Part::plain(ui, at, c);
                let y = r.y + if two { PAD + 73.0 * i as f32 } else { 51.0 };
                let size = ui.fitting(name, 9.5, false, w - 62.0);
                ui.label(name, x, y + 16.0, size, false, on.dim, Some(w - 60.0), Align::Left);
                look::figure(ui, &percent(v), x + w, y + 25.0, 22.0, 56.0, (on.text, on.dim), Align::Right);
                on.full_at(ui, Rect::new(x, y + 43.0, w, 14.0), v.unwrap_or(0.0));
            }
            return;
        }
        // (side by side: rings on glass, ticks in the matte theme)
        let (gap, n) = (22.0, all.len() as f32);
        let w = (r.w - 2.0 * PAD - gap * (n - 1.0)) / n;
        for (i, (name, v, c)) in all.into_iter().enumerate() {
            let x = r.x + PAD + (w + gap) * i as f32;
            let on = look::Part::plain(ui, Rect::new(x - PAD, r.y, w + 2.0 * PAD, r.h), c);
            if th.style == Style::Glass {
                look::ring(ui, (x + w / 2.0, r.y + 66.0, 38.0), 3.0, v.unwrap_or(0.0), on.mark);
                look::figure(ui, &percent(v), x + w / 2.0, r.y + 73.0, 20.0, 60.0, (on.text, on.dim), Align::Center);
                ui.small(name, x + w / 2.0, r.y + 132.0, 9.5, on.dim, w);
            } else {
                on.label(ui, name, 0.0);
                on.number(ui, &percent(v), 32.0, look::OVER_TICKS);
                on.full(ui, v.unwrap_or(0.0));
            }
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
