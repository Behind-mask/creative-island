//! How much water was drunk today, and a glass more.

use super::{link, look, Size, Widget, RIM};
use crate::draw::{Align, Icon, Rgb};
use crate::i18n::{t, tf};
use crate::pages::{Action, Cx, PageId};
use crate::ui::theme::Theme;
use crate::ui::{Rect, Ui};

pub struct Water;

impl Widget for Water {
    fn draw(&mut self, ui: &mut Ui<Action>, cx: &Cx, r: Rect, size: Size) {
        link(ui, cx, r, PageId::Water);
        let (th, w, c) = (*ui.theme, &cx.water, ui.theme.accents.water);
        let ml = w.today(cx.time);
        let label = tf("water.add", &[("n", &w.glass.to_string())]);
        let card = look::square(r);
        look::card(ui, card, c, 0.9);
        let litres = w.litres(ml);
        let percent = tf("percent", &[("n", &(ml as f64 * 100.0 / w.goal.max(1) as f64).round().to_string())]);
        if size == Size::Small {
            let (x, wide) = (card.x + 13.0, card.w - 26.0);
            ui.p.icon(Icon::Drop, x - 1.0, card.y + 13.0, 15.0, c, ui.a);
            ui.label(&percent, x + wide, card.y + 21.0, 10.0, false, th.dim, Some(wide - 22.0), Align::Right);
            look::number(ui, &litres, x - 1.0, card.y + 56.0, 30.0, wide, Align::Left);
            look::level(ui, x, card.y + 82.0, wide, w.part(cx.time), c);
            return look::pill(ui, Rect::new(x, card.y + 99.0, wide, 30.0), &label, Action::Drink);
        }
        let (mx, my, big) = (card.x + card.w / 2.0, card.y + card.h / 2.0, 48.0);
        look::halo(ui, (mx, my, big), 5.0, w.part(cx.time), c);
        ui.p.icon(Icon::Drop, mx - 7.0, my - 32.0, 14.0, c, ui.a);
        look::number(ui, &litres, mx, my + 4.0, 20.0, 2.0 * big - 20.0, Align::Center);
        let (x, wide) = (card.x + card.w + 18.0, r.w - card.w - RIM - 18.0 - 16.0);
        look::number(ui, &percent, x - 1.0, r.y + 30.0, 20.0, wide, Align::Left);
        let left = w.goal.saturating_sub(ml);
        let to_go = if left > 0 { tf("water.to_go", &[("n", &w.litres(left.max(50)))]) } else { t("water.reached").into() };
        ui.label(&to_go, x, r.y + 55.0, 9.5, false, th.dim, Some(wide), Align::Left);
        let step = wide / 7.0;
        for (i, ml) in w.week(cx.time).into_iter().enumerate() {
            let h = if ml > 0 { 5.0 + 25.0 * (ml as f32 / w.goal.max(1) as f32).min(1.0) } else { 4.0 };
            ui.p.round_rect(x + step * i as f32, r.y + 102.0 - h, step - 6.0, h, 2.0, if ml > 0 { c } else { th.text }, ui.a * if ml == 0 { 0.12 } else if i == 6 { 1.0 } else { 0.55 });
        }
        look::pill(ui, Rect::new(x, r.y + 114.0, wide, 29.0), &label, Action::Drink);
    }

    fn glow(&self, _: &Cx, th: &Theme) -> Option<Rgb> {
        Some(th.accents.water)
    }

    fn looks(&self, cx: &Cx, _: Size) -> String {
        format!("{:?} {} {} {}", cx.water.week(cx.time), cx.water.goal, cx.water.glass, cx.pages.contains(&PageId::Water))
    }
}
