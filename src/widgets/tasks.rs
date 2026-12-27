//! What there is to do; a click on a line ticks it off, one beside them opens the Tasks page.

use super::{link, look, Size, Widget, PAD};
use crate::draw::{Align, Rgb};
use crate::i18n::t;
use crate::pages::tasks::tick_row;
use crate::pages::{Action, Cx, PageId};
use crate::ui::theme::Theme;
use crate::ui::{Rect, Ui};

const LINE: f32 = 29.0;

pub struct Tasks;

fn rows(size: Size) -> usize {
    match size {
        Size::Small => 0,
        Size::Medium => 4,
        _ => 8,
    }
}

impl Widget for Tasks {
    fn draw(&mut self, ui: &mut Ui<Action>, cx: &Cx, r: Rect, size: Size) {
        link(ui, cx, r, PageId::Tasks);
        let (th, green) = (*ui.theme, ui.theme.accents.tasks);
        let (done, all) = cx.tasks.count(cx.time);
        let part = done as f32 / all.max(1) as f32;
        let count = format!("{done}/{all}");
        if size == Size::Small {
            let c = look::square(r);
            look::card(ui, c, green, 0.9);
            let (x, w) = (c.x + 13.0, c.w - 26.0);
            let cw = ui.label(&count, x + w, c.y + 20.0, 10.0, false, th.dim, None, Align::Right);
            ui.name(PageId::Tasks.title(), x, c.y + 20.0, 11.0, th.text, w - cw - 6.0);
            look::number(ui, &(all - done).to_string(), x - 1.5, c.y + 58.0, 40.0, w, Align::Left);
            look::level(ui, x, c.y + 91.0, w, part, green);
            let next = cx.tasks.list(cx.time).into_iter().find(|t| t.done.is_none()).map(|t| t.text.clone());
            let below = next.as_deref().unwrap_or(t("tasks.none"));
            let size = ui.readable(below, 9.5, false, w);
            ui.label(below, x, c.y + 117.0, size, false, th.text, Some(w), Align::Left);
            return;
        }
        let list = cx.tasks.list(cx.time);
        let (x, y, w) = if size == Size::Medium {
            let c = look::square(r);
            look::card(ui, c, green, 0.8);
            let (mx, my) = (c.x + c.w / 2.0, c.y + c.h / 2.0);
            look::halo(ui, (mx, my, 48.0), 5.0, part, green);
            look::number(ui, &count, mx, my, 27.0, 74.0, Align::Center);
            (r.x + 170.0, r.y + 36.0, r.w - 170.0 - 14.0)
        } else {
            look::card(ui, look::whole(r), green, 0.7);
            let (x, w) = (r.x + PAD + 3.0, r.w - 2.0 * PAD - 6.0);
            let cw = ui.label(&count, x + w, r.y + 29.0, 11.0, false, th.dim, None, Align::Right);
            ui.label(PageId::Tasks.title(), x, r.y + 29.0, 12.0, true, th.text, Some(w - cw - 6.0), Align::Left);
            (x, r.y + 62.0, w)
        };
        if list.is_empty() {
            ui.p.text_block(t("tasks.none"), x, y - 8.0, w, 3, 10.0, false, th.dim, ui.a);
        }
        for (i, task) in list.into_iter().take(rows(size)).enumerate() {
            let cy = y + LINE * i as f32;
            tick_row(ui, task, x, cy, 10.0, w);
            ui.click(Rect::new(x - 4.0, cy - LINE / 2.0, w + 8.0, LINE), &task.text, Action::TaskDone(task.id, task.done.is_none()));
        }
    }

    fn glow(&self, _: &Cx, th: &Theme) -> Option<Rgb> {
        Some(th.accents.tasks)
    }

    fn looks(&self, cx: &Cx, size: Size) -> String {
        let list: Vec<_> = cx.tasks.list(cx.time).into_iter().take(rows(size).max(8)).map(|t| (&t.text, t.done.is_some())).collect();
        format!("{:?} {list:?}", cx.tasks.count(cx.time))
    }
}
