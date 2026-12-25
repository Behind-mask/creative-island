//! How much water was drunk today, and a glass more.

use super::{link, look, Size, Widget, PAD};
use crate::draw::{Align, Icon};
use crate::i18n::{t, tf};
use crate::pages::{Action, Cx, PageId};
use crate::ui::{Rect, Ui};

pub struct Water;

impl Widget for Water {
    fn draw(&mut self, ui: &mut Ui<Action>, cx: &Cx, r: Rect, size: Size) {
        link(ui, cx, r, PageId::Water);
        let (th, w, c) = (*ui.theme, &cx.water, ui.theme.accents.water);
        let ml = w.today(cx.time);
        let label = tf("water.add", &[("n", &w.glass.to_string())]);
        if size != Size::Small {
            let (mx, my, big) = (r.x + 80.0, r.y + 80.0, 54.0);
            ui.ring(mx, my, big, 10.0, w.part(cx.time), c);
            ui.p.icon(Icon::Drop, mx - 8.0, my - big * 0.62, 16.0, c, ui.a);
            let litres = w.litres(ml);
            let size = ui.fitting(&litres, 15.0, true, 2.0 * big - 24.0);
            ui.label(&litres, mx, my + 7.0, size, true, th.text, None, Align::Center);
        } else {
            let (x, wide) = (r.x + PAD, r.w - 2.0 * PAD);
            ui.p.icon(Icon::Drop, x, r.y + 20.0, 18.0, c, ui.a);
            ui.label(&w.litres(w.goal), x + wide, r.y + 29.0, 10.0, false, th.dim, Some(wide - 26.0), Align::Right);
            let litres = w.litres(ml);
            let size = ui.fitting(&litres, 22.0, true, wide);
            ui.label(&litres, x, r.y + 62.0, size, true, th.text, Some(wide), Align::Left);
            look::segments(ui, Rect::new(x, r.y + 87.0, wide, 9.0), 10, w.part(cx.time), c);
            return ui.tint_button(Rect::new(r.x + PAD, r.y + 116.0, r.w - 2.0 * PAD, 30.0), &label, c, Action::Drink);
        }
        let (x, wide) = (r.x + 160.0, r.w - 160.0 - PAD);
        let percent = tf("percent", &[("n", &(ml as f64 * 100.0 / w.goal.max(1) as f64).round().to_string())]);
        ui.label(&percent, x, r.y + 28.0, 15.0, true, c, Some(wide), Align::Left);
        let left = w.goal.saturating_sub(ml);
        let to_go = if left > 0 { tf("water.to_go", &[("n", &w.litres(left.max(50)))]) } else { t("water.reached").into() };
        ui.label(&to_go, x, r.y + 48.0, 9.5, false, th.dim, Some(wide), Align::Left);
        let step = wide / 7.0;
        for (i, ml) in w.week(cx.time).into_iter().enumerate() {
            let h = if ml > 0 { 5.0 + 31.0 * (ml as f32 / w.goal.max(1) as f32).min(1.0) } else { 4.0 };
            ui.p.round_rect(x + step * i as f32, r.y + 102.0 - h, step - 4.0, h, 2.5, if ml > 0 { c } else { th.faint }, if i == 6 { 1.0 } else { 0.65 });
        }
        ui.tint_button(Rect::new(x, r.y + 114.0, wide, 30.0), &label, c, Action::Drink);
    }

    fn looks(&self, cx: &Cx, _: Size) -> String {
        format!("{:?} {} {} {}", cx.water.week(cx.time), cx.water.goal, cx.water.glass, cx.pages.contains(&PageId::Water))
    }
}
