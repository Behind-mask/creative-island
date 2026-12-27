//! How much water was drunk today, and a glass more.

use super::{link, look, Size, Widget};
use crate::draw::Icon;
use crate::i18n::{t, tf};
use crate::pages::{Action, Cx, PageId};
use crate::ui::{Rect, Ui};

pub struct Water;

impl Widget for Water {
    fn draw(&mut self, ui: &mut Ui<Action>, cx: &Cx, r: Rect, size: Size) {
        link(ui, cx, r, PageId::Water);
        let (w, c) = (&cx.water, ui.theme.accents.water);
        let ml = w.today(cx.time);
        let (label, small) = (tf("water.add", &[("n", &w.glass.to_string())]), size == Size::Small);
        let on = look::gauge(ui, look::square(r), |b| b.water, c, (PageId::Water.title(), if small { 32.0 } else { 0.0 }), &w.litres(ml), w.part(cx.time));
        if small {
            return on.corner_button(ui, Icon::Plus, &label, Action::Drink);
        }
        let on = look::Part::plain(ui, look::beside(r), c);
        let left = w.goal.saturating_sub(ml);
        on.label(ui, &if left > 0 { tf("water.to_go", &[("n", &w.litres(left.max(50)))]) } else { t("water.reached").into() }, 0.0);
        // (the last seven days, today at the right)
        let (x, wide) = (on.r.x + look::PAD, on.r.w - 2.0 * look::PAD);
        let (step, bar, foot) = ((wide - 10.0) / 6.0, 10.0, r.y + 98.0);
        for (i, ml) in w.week(cx.time).into_iter().enumerate() {
            let h = if ml > 0 { 8.0 + 42.0 * (ml as f32 / w.goal.max(1) as f32).min(1.0) } else { 4.0 };
            let (c, a) = if ml == 0 { (ui.theme.faint, 1.0) } else { (on.mark, if i == 6 { 1.0 } else { 0.5 }) };
            ui.p.round_rect(x + step * i as f32, foot - h, bar, h, 2.5, c, ui.a * a);
        }
        on.button(ui, Rect::new(x, r.y + r.h - look::PAD - 30.0, wide, 30.0), &label, Action::Drink);
    }

    fn looks(&self, cx: &Cx, _: Size) -> String {
        format!("{:?} {} {} {}", cx.water.week(cx.time), cx.water.goal, cx.water.glass, cx.pages.contains(&PageId::Water))
    }
}
