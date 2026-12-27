//! A note with a picture that comes back every so many minutes.

use std::time::Duration;

use super::{Action, Cx, Outcome, Page, PageId};
use crate::draw::{mmss, Align, Icon};
use crate::i18n::{duration, t, tf};
use crate::note::STEPS;
use crate::pick::What;
use crate::ui::access::Is;
use crate::ui::textfield::TextField;

use crate::ui::{Rect, Ui};

pub struct Reminder {
    /// The note while it is being changed.
    field: Option<TextField>,
    fresh: bool, // not filled in yet
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Do {
    /// On, or off.
    Turn(bool),
    Edit,
    Done,
    Minutes(u32),
}

impl Reminder {
    pub fn new() -> Reminder {
        Reminder { field: None, fresh: false }
    }

    fn close(&mut self, cx: &mut Cx) {
        if let Some(f) = self.field.take() {
            let text = f.text().trim().to_string();
            cx.note.set(cx.now, cx.time, |n| n.note = text);
        }
    }
}

fn picture(area: Rect) -> Rect {
    Rect::new(area.x + 354.0, area.y + 6.0, 232.0, 162.0)
}

impl Page for Reminder {
    fn id(&self) -> PageId {
        PageId::Reminder
    }

    fn draw(&mut self, ui: &mut Ui<Action>, cx: &Cx, area: Rect) {
        let (th, note) = (*ui.theme, &cx.note);
        let (pink, r) = (th.accents.music, picture(area));
        match &note.picture {
            Some(img) => ui.p.picture(img, r.x, r.y, r.w, r.h, 22.0, ui.a),
            None => {
                let heart = match ui.block(pink) {
                    Some(b) => {
                        ui.p.round_rect(r.x, r.y, r.w, r.h, 22.0, b.fill, ui.a);
                        b.text
                    }
                    None => {
                        ui.face(r, 22.0, false, 1.0);
                        pink
                    }
                };
                // it beats: twice, then a rest
                let at = cx.time.rem_euclid(1.2) as f32;
                let beat = |from: f32| (1.0 - ((at - from) / 0.14).abs()).max(0.0);
                let s = 52.0 + 7.0 * beat(0.15) + 5.0 * beat(0.45);
                ui.p.icon(Icon::Heart, r.x + (r.w - s) / 2.0, r.y + (r.h - s) / 2.0, s, heart, ui.a);
            }
        }
        let (x, w) = (area.x + 14.0, 316.0);
        let every = note.minutes();
        if let Some(f) = &mut self.field {
            if std::mem::take(&mut self.fresh) {
                f.set_text(note.written(), ui.p.text);
                f.focus(true);
            }
            f.draw(ui, Rect::new(x, area.y + 10.0, w, 36.0), cx.now);
            let cy = area.y + 74.0;
            ui.name(t("reminder.every"), x + 2.0, cy, 10.0, th.text, 140.0);
            let less = STEPS.iter().rev().find(|m| **m < every).map(|m| Action::Reminder(Do::Minutes(*m)));
            let more = STEPS.iter().find(|m| **m > every).map(|m| Action::Reminder(Do::Minutes(*m)));
            ui.of(t("reminder.every"), |ui| ui.stepper(x + 146.0, cy, 170.0, &duration(every as f64 * 60.0), (t("less"), less), (t("more"), more)));
            let y = area.y + 104.0;
            ui.button(Rect::new(x, y, 150.0, 32.0), t("pick.picture"), Action::Pick(What::Picture));
            ui.tint_button(Rect::new(x + 166.0, y, 150.0, 32.0), t("done"), th.accents.music, Action::Reminder(Do::Done));
            return;
        }
        ui.p.text_block(&note.text(), x, area.y + 14.0, w, 2, 14.5, true, th.text, ui.a);
        let cy = area.y + 98.0;
        let (time, side) = match note.next() {
            Some(at) => (mmss((at - cx.time).max(0.0) + 0.99), t("reminder.left")),
            None => ("0:00".into(), t("reminder.off")),
        };
        let tw = ui.label(&time, x, cy, 28.0, false, th.text, None, Align::Left);
        ui.label(side, x + tw + 12.0, cy + 6.0, 10.0, false, th.dim, Some(80.0), Align::Left);
        ui.label(&tf("reminder.repeats", &[("time", &duration(every as f64 * 60.0))]), x, area.y + 140.0, 9.5, false, th.dim, Some(w), Align::Left);
        ui.round_button(Icon::Sliders, x + 258.0, cy, 34.0, None, t("reminder.change"), Action::Reminder(Do::Edit));
        let on = note.on();
        ui.round_button(Icon::Bell, x + 300.0, cy, 34.0, if on { Some(pink) } else { None }, t("page.reminder"), Action::Reminder(Do::Turn(!on)));
        ui.is(Is::Switch(on));
    }

    fn act(&mut self, a: Action, cx: &mut Cx) -> Option<Outcome> {
        let (now, time) = (cx.now, cx.time);
        match a {
            Action::Reminder(Do::Turn(on)) => cx.note.set(now, time, |n| n.on = on),
            Action::Reminder(Do::Minutes(m)) => cx.note.set(now, time, |n| n.minutes = m),
            Action::Reminder(Do::Edit) => (self.field, self.fresh) = (Some(TextField::new(t("reminder.usual"), false)), true),
            Action::Reminder(Do::Done) => self.close(cx),
            Action::Pick(w) => return Some(Outcome::Pick(w)),
            _ => {}
        }
        None
    }

    fn fields(&mut self, _cx: &Cx) -> Vec<&mut TextField> {
        self.field.iter_mut().collect()
    }

    fn submitted(&mut self, cx: &mut Cx) -> Option<Outcome> {
        self.close(cx);
        None
    }

    fn left(&mut self, cx: &mut Cx) {
        self.close(cx);
    }

    fn moving_parts(&self, cx: &Cx, area: Rect) -> Vec<Rect> {
        let r = picture(area);
        let mut all = Vec::new();
        if cx.note.picture.is_none() {
            all.push(Rect::new(r.x + r.w / 2.0 - 32.0, r.y + r.h / 2.0 - 32.0, 64.0, 64.0));
        }
        if self.field.is_some() || cx.note.on() {
            all.push(Rect::new(area.x, area.y, r.x - area.x - 4.0, area.h));
        }
        all
    }

    fn frame_every(&self, cx: &Cx) -> Option<Duration> {
        if cx.note.picture.is_none() {
            return Some(Duration::from_millis(80));
        }
        match &self.field {
            Some(f) => f.frame_every(),
            None => cx.note.next().map(|_| Duration::from_millis(500)),
        }
    }
}
