//! What there is to do; a click on a line ticks it off, one beside them opens the Tasks page.

use super::{link, look, Size, Widget};
use crate::draw::Align;
use crate::i18n::t;
use crate::pages::tasks::tick_row;
use crate::pages::{Action, Cx, PageId};
use crate::ui::{Is, Rect, Ui};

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
        let (part, count, title) = (done as f32 / all.max(1) as f32, format!("{done}/{all}"), PageId::Tasks.title());
        let list = cx.tasks.list(cx.time);
        if size == Size::Small {
            let on = look::Part::new(ui, r, |b| b.tasks, green);
            let side = on.side(ui, &count);
            on.label(ui, title, side);
            let (x, w) = (r.x + look::PAD, r.w - 2.0 * look::PAD);
            on.number(ui, &(all - done).to_string(), look::LARGE, 62.0);
            on.full_at(ui, Rect::new(x, r.y + 107.0, w, 10.0), part);
            let below = list.iter().find(|t| t.done.is_none()).map_or(t("tasks.none"), |t| &t.text);
            let size = ui.readable(below, 9.5, false, w);
            ui.label(below, x, r.y + r.h - look::LAST, size, false, on.text, Some(w), Align::Left);
            return;
        }
        let (at, first, step) = if size == Size::Medium {
            look::gauge(ui, look::square(r), |b| b.tasks, green, (title, 0.0), &count, part);
            (look::beside(r), look::LINE + 1.0, 36.6)
        } else {
            let on = look::Part::plain(ui, r, green);
            let side = on.side(ui, &count);
            on.label(ui, title, side);
            (r, 62.0, 35.4)
        };
        let (x, w) = (at.x + look::PAD, at.w - 2.0 * look::PAD);
        if list.is_empty() {
            ui.p.text_block(t("tasks.none"), x, r.y + first - 8.0, w, 3, 9.5, false, th.dim, ui.a);
        }
        for (i, task) in list.into_iter().take(rows(size)).enumerate() {
            let cy = r.y + first + step * i as f32;
            tick_row(ui, task, x, cy, 9.5, w);
            ui.click_is(Rect::new(x - 4.0, cy - step / 2.0, w + 8.0, step), &task.text, Is::Check(task.done.is_some()), Action::TaskDone(task.id, task.done.is_none()));
        }
    }

    fn looks(&self, cx: &Cx, size: Size) -> String {
        let list: Vec<_> = cx.tasks.list(cx.time).into_iter().take(rows(size).max(8)).map(|t| (&t.text, t.done.is_some())).collect();
        format!("{:?} {list:?}", cx.tasks.count(cx.time))
    }
}
