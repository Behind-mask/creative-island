//! The notification centre: what other programs have told and nobody has cleared yet, by program, the latest first. On
//! Windows it is the system's own list: what goes here goes there, and nothing of it is kept by us.

use super::{Action, Cx, Outcome, Page, PageId, PAGE};
use crate::draw::{Align, Icon};
use crate::i18n::{t, tf};
use crate::notify::Kept;
use crate::ui::{Rect, Ui};

const HIGH: (f32, f32) = (PAGE.0, 434.0);
/// The latest of all is larger than the others, and brighter; each further down is a little paler.
const FIRST: f32 = 92.0;
const CARD: f32 = 60.0;
const GAP: f32 = 8.0;
const ROUND: f32 = 20.0;
/// Below the cards, for those that lie behind the last one and for the button that clears all.
const LOW: f32 = 58.0;
const PALER: f32 = 0.12;
const QUIET: f32 = 0.78;
/// The one behind the last looks out by so much, and is so much narrower at each side.
const BEHIND: (f32, f32) = (11.0, 14.0);

#[derive(Clone, Debug, PartialEq)]
pub enum Do {
    /// Go to the program; it is read then.
    Open(u32),
    Remove(u32),
    /// All of this program.
    RemoveOf(String),
    /// Show all of this program, or only its latest again.
    Unfold(String),
    Clear,
}

/// One card: a notification, and what else its program has told.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Row {
    at: usize,
    /// The program's latest. So many of it are not shown.
    leads: bool,
    hidden: usize,
    /// It has more than one.
    several: bool,
}

/// By program: the one with the latest first. Of each only the latest is shown, or all of the `open` one.
fn rows(all: &[Kept], open: Option<&str>) -> Vec<Row> {
    let mut apps: Vec<&str> = Vec::new();
    for k in all {
        if !apps.contains(&k.note.app.as_str()) {
            apps.push(&k.note.app);
        }
    }
    let mut out = Vec::new();
    for a in apps {
        let of: Vec<usize> = (0..all.len()).filter(|i| all[*i].note.app == a).collect();
        let shown = if open == Some(a) { of.len() } else { 1 };
        out.extend(of.iter().take(shown).enumerate().map(|(n, i)| Row { at: *i, leads: n == 0, hidden: of.len() - shown, several: of.len() > 1 }));
    }
    out
}

/// How high the card in this place is.
fn high(i: usize) -> f32 {
    if i == 0 { FIRST } else { CARD }
}

/// The last card that may be at the top: from there on all that follow are in sight.
fn last(n: usize, room: f32) -> usize {
    let mut left = room + GAP;
    let fit = (0..n).rev().take_while(|i| { left -= high(*i) + GAP; left >= 0.0 }).count();
    n - fit.max(1).min(n)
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
    /// The card at the top.
    from: usize,
    /// The last that can be at the top, as it was drawn.
    most: usize,
    /// All of this program are shown.
    open: Option<String>,
}

impl Notes {
    fn card(&self, ui: &mut Ui<Action>, cx: &Cx, row: Row, first: bool, much: f32, r: Rect) {
        let th = *ui.theme;
        let k = &cx.notes[row.at];
        let n = &k.note;
        let over = ui.hovered(r);
        ui.face(r, ROUND, over, much);
        let name = if n.body.is_empty() { n.title.clone() } else { format!("{}, {}", n.title, n.body) };
        if n.open.is_some() {
            ui.click(r, &name, Action::Notes(Do::Open(k.id)));
        }
        let size = if first { 42.0 } else { 34.0 };
        let (ix, iy) = (r.x + 16.0 + (42.0 - size) / 2.0, if first { r.y + 16.0 } else { r.y + (r.h - size) / 2.0 });
        match &n.art {
            Some(a) => ui.p.image(a, ix, iy, size, size * 0.28, ui.a),
            None => {
                ui.p.circle(ix + size / 2.0, iy + size / 2.0, size / 2.0, th.dim, 0.18 * ui.a);
                ui.p.icon(Icon::Bubble, ix + size * 0.25, iy + size * 0.25, size * 0.5, th.text, ui.a);
            }
        }
        let (x, right) = (r.x + 74.0, r.x + r.w - 16.0);
        let top = r.y + if first { 20.0 } else { 19.0 };
        // when it came, and how many more there are
        let mut end = right;
        if row.leads && row.several {
            let (label, icon) = if row.hidden > 0 { (t("notes.more"), Icon::ChevronDown) } else { (t("notes.less"), Icon::ChevronUp) };
            ui.p.icon(icon, end - 12.0, top - 6.5, 13.0, th.dim, ui.a);
            ui.of(&n.app, |ui| ui.click(Rect::new(end - 20.0, top - 14.0, 28.0, 28.0), label, Action::Notes(Do::Unfold(n.app.clone()))));
            end -= 20.0;
        }
        let at = when(k.time, cx.time);
        // (what is told comes first: from whom and when is paler)
        let was = ui.a;
        ui.a = was * QUIET;
        let aw = if over { 24.0 } else { ui.label(&at, end, top, 9.0, false, th.dim, None, Align::Right) };
        // (always there for the keyboard and for screen readers; seen where the pointer is)
        ui.a = if over { was } else { 0.0 };
        if row.hidden > 0 {
            ui.of(&n.app, |ui| ui.round_button(Icon::Close, end - 9.0, top, 20.0, None, t("notes.clear_of"), Action::Notes(Do::RemoveOf(n.app.clone()))));
        } else {
            ui.of(&name, |ui| ui.round_button(Icon::Close, end - 9.0, top, 20.0, None, t("notes.clear_one"), Action::Notes(Do::Remove(k.id))));
        }
        ui.a = was;
        // (what is not shown of this program: under the time)
        let mut side = right;
        if row.hidden > 0 && !first {
            let more = format!("+{}", row.hidden);
            side -= ui.label(&more, right, r.y + r.h - 18.0, 9.0, true, th.dim, None, Align::Right) + 10.0;
        }
        let wide = end - aw - 12.0 - x;
        if first {
            let app = if n.app.is_empty() { t("notes.other") } else { &n.app };
            let app = if row.hidden > 0 { format!("{app}  +{}", row.hidden) } else { app.to_string() };
            ui.a = was * QUIET;
            ui.label(&app, x, top, 9.5, false, th.dim, Some(wide), Align::Left);
            ui.a = was;
            if n.open.is_some() {
                let label = t("notify.open");
                let w = ui.p.text_width(label, 9.5, true) + 28.0;
                ui.of(&name, |ui| ui.button(Rect::new(right - w, r.y + r.h - 42.0, w, 28.0), label, Action::Notes(Do::Open(k.id))));
                side -= w + 14.0;
            }
            ui.label(&n.title, x, r.y + 38.0, 12.5, true, th.text, Some(side - x), Align::Left);
            ui.p.text_block(&n.body, x, r.y + 48.0, side - x, 2, 10.0, false, th.text, 0.82 * ui.a);
        } else if n.body.is_empty() {
            ui.label(&n.title, x, r.y + r.h / 2.0, 11.0, true, th.text, Some(wide), Align::Left);
        } else {
            ui.label(&n.title, x, top - 2.0, 11.0, true, th.text, Some(wide), Align::Left);
            ui.p.text_block(&n.body, x, r.y + 27.0, side - x, 2, 9.5, false, th.text, 0.78 * ui.a);
        }
    }

    /// Those that follow lie behind the last card in sight, each a little narrower and paler.
    fn behind(ui: &mut Ui<Action>, card: Rect, n: usize, much: f32) {
        let (th, a) = (*ui.theme, ui.a);
        for i in 0..n.min(2) {
            let (from, inset) = (card.y + card.h + BEHIND.0 * i as f32, BEHIND.1 * (i + 1) as f32);
            let r = Rect::new(card.x + inset, from + BEHIND.0 - 3.0 * ROUND, card.w - 2.0 * inset, 3.0 * ROUND);
            ui.p.below(r.x, r.y, r.w, r.h, from + 1.0, |p| Ui::<Action>::new(p, &th, a, None).face(r, ROUND, false, much * (0.75 - 0.25 * i as f32)));
        }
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
        let rows = rows(&cx.notes, self.open.as_deref());
        let low = area.y + area.h - LOW;
        self.most = last(rows.len(), area.h - LOW);
        self.from = self.from.min(self.most);
        let (mut y, mut shown) = (area.y, None);
        for (i, row) in rows.iter().enumerate().skip(self.from) {
            if shown.is_some() && y + high(i) > low + 0.5 {
                break;
            }
            let r = Rect::new(area.x, y, area.w, high(i));
            // (the further down, the paler)
            let much = 1.15 - PALER * (i - self.from).min(6) as f32;
            self.card(ui, cx, *row, i == 0, much, r);
            shown = Some((i, r, much));
            y += high(i) + GAP;
        }
        if let Some((i, r, much)) = shown {
            Self::behind(ui, r, rows.len() - 1 - i, much);
        }
        let (r, th) = (Rect::new(area.x + area.w / 2.0 - 42.0, area.y + area.h - 32.0, 84.0, 32.0), *ui.theme);
        let over = ui.hovered(r);
        ui.face(r, 16.0, over, 1.5);
        ui.p.icon(Icon::Close, r.x + 34.0, r.y + 8.0, 16.0, th.text, ui.a);
        ui.click(r, t("notes.clear"), Action::Notes(Do::Clear));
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
            Do::Unfold(app) => {
                self.open = if self.open.as_ref() == Some(app) { None } else { Some(app.clone()) };
                return None;
            }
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
        (self.from, self.open) = (0, None);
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
        let row = |at, leads, hidden, several| Row { at, leads, hidden, several };
        assert_eq!(rows(&all, None), [row(0, true, 1, true), row(1, true, 0, false)]);
        assert_eq!(rows(&all, Some("Mail")), [row(0, true, 0, true), row(2, false, 0, true), row(1, true, 0, false)]);
        assert!(rows(&[], None).is_empty());
        // all fit; the last two do; and one is always there
        assert_eq!([FIRST + 2.0 * (CARD + GAP), 2.0 * CARD + GAP, 10.0].map(|h| last(3, h)), [0, 1, 2]);
    }

    #[test]
    fn how_long_ago() {
        let now = 1_798_230_600.0;
        assert_eq!([5.0, 60.0, 3599.0, 7300.0].map(|s| when(now - s, now)), ["now", "1 min", "59 min", "2 h"]);
        assert_eq!(when(now + 20.0, now), "now", "their clock is a little ahead");
        assert!(when(now - 90_000.0, now).len() > 5);
    }
}
