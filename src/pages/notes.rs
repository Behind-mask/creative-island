//! The notification centre: what other programs have told and nobody has cleared yet, by program, the latest first. On
//! Windows it is the system's own list: what goes here goes there, and nothing of it is kept by us.

use super::{Action, Cx, Outcome, Page, PageId, PAGE};
use crate::draw::{Align, Icon};
use crate::i18n::{t, tf};
use crate::notify::Kept;
use crate::ui::{Rect, Ui};

const HIGH: (f32, f32) = (PAGE.0, 392.0);
const TOP: f32 = 30.0;
const HEAD: f32 = 28.0;
const CARD: f32 = 54.0;
const GAP: f32 = 6.0;

#[derive(Clone, Debug, PartialEq)]
pub enum Do {
    /// Go to the program; it is read then.
    Open(u32),
    Remove(u32),
    /// All of this program.
    RemoveOf(String),
    Clear,
}

/// One below the other: the name of a program, and what it tells.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Row {
    Head(usize),
    Note(usize),
}

impl Row {
    fn high(self) -> f32 {
        if matches!(self, Row::Head(_)) { HEAD } else { CARD + GAP }
    }
}

/// By program: the one with the latest first, and in each the latest first.
fn rows(all: &[Kept]) -> Vec<Row> {
    let mut apps: Vec<&str> = Vec::new();
    for k in all {
        if !apps.contains(&k.note.app.as_str()) {
            apps.push(&k.note.app);
        }
    }
    let mut out = Vec::new();
    for a in apps {
        let of: Vec<usize> = (0..all.len()).filter(|i| all[*i].note.app == a).collect();
        out.push(Row::Head(of[0]));
        out.extend(of.into_iter().map(Row::Note));
    }
    out
}

/// The last row that may be at the top: from there on all that follow are in sight.
fn last(rows: &[Row], high: f32) -> usize {
    let mut room = high;
    let fit = rows.iter().rev().take_while(|r| { room -= r.high(); room >= -GAP }).count();
    rows.len() - fit
}

/// How long ago, or the day.
fn when(then: f64, now: f64) -> String {
    match ((now - then).max(0.0) / 60.0) as i64 {
        0 => t("notes.now").into(),
        m @ 1..60 => tf("notes.minutes", &[("n", &m.to_string())]),
        m @ 60..720 => tf("notes.hours", &[("n", &(m / 60).to_string())]),
        _ => super::day(then),
    }
}

#[derive(Default)]
pub struct Notes {
    /// The row at the top.
    from: usize,
    /// How many there are, and the last that can be at the top: as it was drawn.
    most: usize,
}

impl Notes {
    fn note(&self, ui: &mut Ui<Action>, cx: &Cx, k: &Kept, r: Rect) {
        let th = *ui.theme;
        let over = ui.hovered(r);
        ui.face(r, 14.0, over, 0.8);
        let (x, right) = (r.x + 14.0, r.x + r.w - 14.0);
        let at = when(k.time, cx.time);
        let aw = if over { 26.0 } else { ui.label(&at, right, r.y + 14.0, 8.5, false, th.dim, None, Align::Right) };
        ui.label(&k.note.title, x, r.y + 14.0, 10.0, true, th.text, Some(right - x - aw - 10.0), Align::Left);
        ui.p.text_block(&k.note.body, x, r.y + 23.0, right - x - 26.0, 2, 9.0, false, th.dim, ui.a);
        let name = if k.note.body.is_empty() { k.note.title.clone() } else { format!("{}, {}", k.note.title, k.note.body) };
        if k.note.open.is_some() {
            ui.click(r, &name, Action::Notes(Do::Open(k.id)));
        }
        // (always there for the keyboard and for screen readers; seen where the pointer is)
        let was = ui.a;
        ui.a = if over { was } else { 0.0 };
        ui.of(&name, |ui| ui.round_button(Icon::Close, right - 6.0, r.y + 15.0, 20.0, None, t("notes.clear_one"), Action::Notes(Do::Remove(k.id))));
        ui.a = was;
    }
}

impl Page for Notes {
    fn id(&self) -> PageId {
        PageId::Notes
    }

    fn size(&self, cx: &Cx) -> (f32, f32) {
        if cx.notes.is_empty() { PAGE } else { HIGH }
    }

    fn largest(&self, _cx: &Cx) -> (f32, f32) {
        HIGH
    }

    fn draw(&mut self, ui: &mut Ui<Action>, cx: &Cx, area: Rect) {
        let th = *ui.theme;
        if cx.notes.is_empty() {
            self.most = 0;
            let (title, hint) = if cx.notifications { ("notes.none", "notes.none_hint") } else { ("notes.off", "notes.off_hint") };
            super::empty(ui, area, Icon::Bubble, th.accents.control, t(title), t(hint));
            if !cx.notifications {
                let label = t("clip.turn_on");
                let w = ui.p.text_width(label, 9.5, true) + 28.0;
                ui.pill_button(area.x + (area.w - w) / 2.0, area.y + area.h - 36.0, 32.0, None, label, th.accents.control, Action::Notifications(true));
            }
            return;
        }
        ui.label(&tf("notes.count", &[("n", &cx.notes.len().to_string())]), area.x + 2.0, area.y + 12.0, 9.5, true, th.dim, None, Align::Left);
        let label = t("notes.clear");
        let w = ui.p.text_width(label, 9.5, true) + 28.0;
        ui.button(Rect::new(area.x + area.w - w, area.y - 1.0, w, 26.0), label, Action::Notes(Do::Clear));

        let rows = rows(&cx.notes);
        let low = area.y + area.h;
        self.most = last(&rows, area.h - TOP);
        self.from = self.from.min(self.most);
        let mut y = area.y + TOP;
        for row in &rows[self.from..] {
            if y + row.high() - GAP > low + 0.5 {
                break;
            }
            match *row {
                Row::Head(i) => {
                    let n = &cx.notes[i].note;
                    let cy = y + HEAD / 2.0;
                    match &n.art {
                        Some(a) => ui.p.image(a, area.x + 4.0, cy - 9.0, 18.0, 5.0, ui.a),
                        None => ui.p.icon(Icon::Bubble, area.x + 5.0, cy - 8.0, 16.0, th.dim, ui.a),
                    }
                    let name = if n.app.is_empty() { t("notes.other") } else { &n.app };
                    ui.label(name, area.x + 30.0, cy, 10.0, true, th.text, Some(area.w - 80.0), Align::Left);
                    ui.of(name, |ui| ui.icon_button(Icon::Close, area.x + area.w - 13.0, cy, 20.0, None, t("notes.clear_of"), Some(Action::Notes(Do::RemoveOf(n.app.clone())))));
                }
                Row::Note(i) => self.note(ui, cx, &cx.notes[i], Rect::new(area.x, y, area.w, CARD)),
            }
            y += row.high();
        }
        // (how far down it is)
        if self.most > 0 {
            let (top, all) = (area.y + TOP, area.h - TOP);
            let h = (all * (rows.len() - self.most) as f32 / rows.len() as f32).max(24.0);
            ui.p.round_rect(area.x + area.w + 5.0, top + (all - h) * self.from as f32 / self.most as f32, 3.0, h, 1.5, th.faint, ui.a);
        }
    }

    fn act(&mut self, a: Action, cx: &mut Cx) -> Option<Outcome> {
        let what = match a {
            Action::Notes(what) => what,
            Action::Notifications(on) => return Some(Outcome::Notifications(on)),
            _ => return None,
        };
        let gone: Vec<u32> = match &what {
            Do::Open(id) | Do::Remove(id) => vec![*id],
            Do::RemoveOf(app) => cx.notes.iter().filter(|k| k.note.app == *app).map(|k| k.id).collect(),
            Do::Clear => cx.notes.iter().map(|k| k.id).collect(),
        };
        let open = matches!(what, Do::Open(_)).then(|| cx.notes.iter().find(|k| gone.contains(&k.id))?.note.open.clone()).flatten();
        cx.notes.retain(|k| !gone.contains(&k.id));
        Some(Outcome::NotesGone(gone, open))
    }

    fn scroll(&mut self, _at: (f32, f32), by: f32) -> Option<bool> {
        if self.most == 0 {
            return None;
        }
        // (at least one: a wheel turned a little is to do something)
        let rows = (by / CARD).round();
        let step = if rows == 0.0 { by.signum() } else { rows };
        let to = self.from.saturating_add_signed(step as isize).min(self.most);
        Some(std::mem::replace(&mut self.from, to) != to)
    }

    fn left(&mut self, _cx: &mut Cx) {
        self.from = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::notify::Note;

    fn kept(id: u32, app: &str) -> Kept {
        Kept { id, note: Note { app: app.into(), title: format!("title {id}"), ..Note::default() }, time: 0.0 }
    }

    #[test]
    fn by_program_and_the_latest_first() {
        let all = [kept(9, "Mail"), kept(8, "Talk"), kept(7, "Mail")];
        assert_eq!(rows(&all), [Row::Head(0), Row::Note(0), Row::Note(2), Row::Head(1), Row::Note(1)]);
        assert!(rows(&[]).is_empty());
        // all fit; the last two do; not even one
        assert_eq!([400.0, HEAD + CARD, 10.0].map(|h| last(&rows(&all), h)), [0, 3, 5]);
    }

    #[test]
    fn how_long_ago() {
        let now = 1_798_230_600.0;
        assert_eq!([5.0, 60.0, 3599.0, 7300.0].map(|s| when(now - s, now)), ["now", "1 min", "59 min", "2 h"]);
        assert_eq!(when(now + 20.0, now), "now", "their clock is a little ahead");
        assert!(when(now - 90_000.0, now).len() > 5);
    }
}
