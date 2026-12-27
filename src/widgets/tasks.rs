//! What there is to do; a click on a line ticks it off, one beside them opens the Tasks page.

use super::{link, look, Size, Widget, PAD};
use crate::draw::Align;
use crate::i18n::t;
use crate::pages::tasks::tick_row;
use crate::pages::{Action, Cx, PageId};
use crate::ui::{Is, Rect, Ui};

const LINE: f32 = 29.0;

pub struct Tasks;

fn rows(size: Size) -> usize {
    match size {
        Size::Small => 0,
        Size::Medium => 4,
        _ => 9,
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
            let (x, w) = (r.x + PAD, r.w - 2.0 * PAD);
            ui.name(PageId::Tasks.title(), x, r.y + 29.0, 11.0, green, w);
            let open = (all - done).to_string();
            let wide = ui.label(&open, x, r.y + 64.0, 30.0, true, th.text, Some(w), Align::Left);
            ui.label(&count, x + wide + 8.0, r.y + 71.0, 10.5, false, th.dim, Some((w - wide - 8.0).max(1.0)), Align::Left);
            look::segments(ui, Rect::new(x, r.y + 94.0, w, 9.0), all.clamp(1, 10), part, green);
            let next = cx.tasks.list(cx.time).into_iter().find(|t| t.done.is_none()).map(|t| t.text.clone());
            let below = next.as_deref().unwrap_or(t("tasks.none"));
            let size = ui.readable(below, 9.5, false, w);
            ui.label(below, x, r.y + 127.0, size, false, th.dim, Some(w), Align::Left);
            return;
        }
        let list = cx.tasks.list(cx.time);
        let (x, y, w) = if size == Size::Medium {
            let (mx, my) = (r.x + 66.0, r.y + 80.0);
            ui.ring(mx, my, 40.0, 7.0, part, green);
            ui.small(&count, mx, my, 14.0, th.text, 58.0);
            (r.x + 128.0, r.y + 36.0, r.w - 128.0 - PAD)
        } else {
            let cw = ui.label(&count, r.x + r.w - PAD, r.y + 24.0, 11.0, true, green, None, Align::Right);
            ui.label(PageId::Tasks.title(), r.x + PAD, r.y + 24.0, 12.0, true, th.text, Some(r.w - 2.0 * PAD - cw - 6.0), Align::Left);
            (r.x + PAD, r.y + 58.0, r.w - 2.0 * PAD)
        };
        if list.is_empty() {
            ui.p.text_block(t("tasks.none"), x, y - 8.0, w, 3, 10.0, false, th.dim, ui.a);
        }
        for (i, task) in list.into_iter().take(rows(size)).enumerate() {
            let cy = y + LINE * i as f32;
            tick_row(ui, task, x, cy, 10.0, w);
            ui.click_is(Rect::new(x - 4.0, cy - LINE / 2.0, w + 8.0, LINE), &task.text, Is::Check(task.done.is_some()), Action::TaskDone(task.id, task.done.is_none()));
        }
    }

    fn looks(&self, cx: &Cx, size: Size) -> String {
        let list: Vec<_> = cx.tasks.list(cx.time).into_iter().take(rows(size).max(9)).map(|t| (&t.text, t.done.is_some())).collect();
        format!("{:?} {list:?}", cx.tasks.count(cx.time))
    }
}
