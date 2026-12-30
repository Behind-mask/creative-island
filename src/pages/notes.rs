//! The notification centre: what other programs have told and nobody has cleared yet, the latest first. On Windows it is
//! the system's own list: what goes here goes there, and nothing of it is kept by us.
//!
//! It behaves as the one of a phone: those of one program are a stack that fans out when it is clicked; a card is pulled
//! to the left for what can be done with it, or all the way to clear it; held, it shows all of its text; and what does not
//! fit lies behind the last one.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use super::{Action, Cx, Outcome, Page, PageId, PAGE};
use crate::draw::{Align, Icon, Painter};
use crate::i18n::{t, tf};
use crate::notify::Kept;
use crate::ui::{self, Rect, Ui};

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
/// One behind another looks out by so much, and is so much narrower at each side.
const BEHIND: (f32, f32) = (11.0, 14.0);
/// The same for those of a stack.
const STACK: (f32, f32) = (5.0, 10.0);
/// So many lines are shown of a text, and of one that is opened.
const LINES: (usize, usize) = (2, 9);
/// How quickly it moves (see `ui::spring`), and while a finger or the pointer has it.
const STIFF: f32 = 17.0;
const FRAME: Duration = Duration::from_millis(16);
/// Pulled by more than this it is no click.
const PULLS: f32 = 6.0;
/// Its buttons: how wide each is, and both with the room between them and the card. Pulled by one of them they stay.
const BUTTON: f32 = 82.0;
const BOTH: f32 = 2.0 * (BUTTON + 8.0);
/// Pulled by so much further it is cleared: its buttons have faded away by then. To the right there are none.
const FURTHER: f32 = 64.0;
const RIGHT: f32 = 170.0;
/// A cleared one goes quickly: how much (see `ui::spring`), and with which speed it sets out.
const GOES: (f32, f32) = (24.0, 1500.0);
/// So much of it is left (of 100) when the others close up.
const LEAVES: f32 = 30.0;
/// At the right end of a card are its buttons: who holds one of them does not mean the text.
const BUTTONS: f32 = 110.0;
/// Held for so long it opens.
const HOLD: Duration = Duration::from_millis(450);
/// The touchpad has let go when nothing has come for so long.
const LET_GO: Duration = Duration::from_millis(140);
/// So long the button waits for the second click.
const SURE: Duration = Duration::from_secs(4);

#[derive(Clone, Debug, PartialEq)]
pub enum Do {
    /// Go to the program; it is read then.
    Open(u32),
    Remove(u32),
    /// All of this program.
    RemoveOf(String),
    /// Show all of this program, or only its latest again.
    Unfold(String),
    /// Show all of its text, or no longer.
    Long(u32),
    /// What can be done with its program; or no longer.
    Options(u32),
    /// The pill does not tell of this program: for how long.
    Mute(String, Mute),
    /// Everything, once that is confirmed.
    Clear,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mute {
    Hour,
    Today,
    Always,
    Never,
}

/// Until when (Unix seconds); 0: for good. None: it is told of again.
fn until(m: Mute, now: f64) -> Option<f64> {
    use chrono::TimeZone;
    match m {
        Mute::Hour => Some(now + 3600.0),
        Mute::Today => {
            let day = chrono::Local.timestamp_opt(now as i64, 0).single()?.date_naive().succ_opt()?;
            Some(day.and_hms_opt(0, 0, 0)?.and_local_timezone(chrono::Local).earliest().map_or(now + 86400.0, |t| t.timestamp() as f64))
        }
        Mute::Always => Some(0.0),
        Mute::Never => None,
    }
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

/// Where a card is that would be at `y`: those that reach below `low` lie behind the last one above. With how deep it
/// lies there (0: not at all).
fn laid(y: f32, h: f32, low: f32) -> (f32, f32) {
    let deep = ((y + h - low) / (CARD + GAP)).max(0.0);
    if deep == 0.0 { (y, 0.0) } else { (low - h + BEHIND.0 * deep.min(2.5), deep) }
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

/// Something that is on its way to a place.
#[derive(Clone, Copy, Debug, Default)]
struct Way {
    at: f32,
    speed: f32,
}

impl Way {
    fn new(at: f32) -> Way {
        Way { at, speed: 0.0 }
    }

    /// True: it has not arrived.
    fn go(&mut self, to: f32, dt: f32) -> bool {
        self.go_as(to, STIFF, dt)
    }

    fn go_as(&mut self, to: f32, stiff: f32, dt: f32) -> bool {
        (self.at, self.speed) = ui::spring(self.at, self.speed, to, stiff, dt);
        if (self.at - to).abs() < 0.3 && self.speed.abs() < 4.0 {
            *self = Way::new(to);
            return false;
        }
        true
    }
}

/// A card as it is seen now.
#[derive(Clone, Copy, Debug)]
struct Live {
    y: Way,
    h: Way,
    /// How far it is pulled to the side.
    x: Way,
    /// How much of it there is: 0 to 100.
    a: Way,
}

/// One that was cleared, on its way out.
struct Gone {
    kept: Kept,
    live: Live,
    to: f32,
    /// Its buttons were there, and whether they were those of a stack.
    side: Option<bool>,
}

/// What is pressed or pulled.
#[derive(Clone, Copy, Debug)]
struct Held {
    id: u32,
    from: (f32, f32),
    /// Where the card was then.
    x: f32,
    since: Instant,
    pulls: bool,
    /// It was held for so long that it has opened.
    opened: bool,
}

pub struct Notes {
    live: HashMap<u32, Live>,
    gone: Vec<Gone>,
    /// How far down the list is, and is to be; and how far it can be.
    scroll: Way,
    to: f32,
    most: f32,
    /// All of this program are shown; all the text of this one; and what can be done with this one.
    open: Option<String>,
    long: Option<u32>,
    options: Option<u32>,
    /// Its buttons are to be seen.
    side: Option<u32>,
    held: Option<Held>,
    /// The touchpad moves this one, and when it did last.
    pan: Option<(u32, f32, Instant)>,
    /// Someone has asked to clear all.
    sure: Option<Instant>,
    /// Where the cards were drawn: whose, and all of one program.
    places: Vec<(u32, Rect)>,
    /// Those with more text than is shown at first.
    texts: Vec<u32>,
    wide: f32,
    now: Option<Instant>,
    moving: bool,
}

impl Default for Notes {
    fn default() -> Notes {
        Notes {
            live: HashMap::new(), gone: Vec::new(), scroll: Way::default(), to: 0.0, most: 0.0, open: None, long: None, options: None, side: None, held: None,
            pan: None, sure: None, places: Vec::new(), texts: Vec::new(), wide: PAGE.0, now: None, moving: false,
        }
    }
}

/// How a card is drawn.
struct Look<'a> {
    kept: &'a Kept,
    row: Row,
    first: bool,
    much: f32,
    lines: usize,
    /// There is more text than is shown; or all of it is.
    more: Option<bool>,
    muted: bool,
    /// Pulled by so much: what is left of its plate ends round where the others end.
    by: f32,
}

/// The part of a card's plate that is left when it is pulled by so much.
fn left_of(r: Rect, by: f32) -> Rect {
    if by < 0.0 { Rect::new(r.x - by, r.y, r.w + by, r.h) } else { Rect::new(r.x, r.y, r.w - by, r.h) }
}

impl Notes {
    fn card(ui: &mut Ui<Action>, time: f64, c: &Look, r: Rect) {
        let th = *ui.theme;
        let (row, first, k) = (c.row, c.first, c.kept);
        let n = &k.note;
        let over = ui.hovered(r);
        ui.face(left_of(r, c.by), ROUND, over, c.much);
        let name = if n.body.is_empty() { n.title.clone() } else { format!("{}, {}", n.title, n.body) };
        // (a stack fans out first)
        if row.hidden > 0 {
            ui.click(r, &name, Action::Notes(Do::Unfold(n.app.clone())));
        } else if n.open.is_some() {
            ui.click(r, &name, Action::Notes(Do::Open(k.id)));
        }
        let size = if first { 42.0 } else { 34.0 };
        let (ix, iy) = (r.x + 16.0 + (42.0 - size) / 2.0, if first { r.y + 16.0 } else { r.y + (CARD - size) / 2.0 });
        match &n.art {
            Some(a) => ui.p.image(a, ix, iy, size, size * 0.28, ui.a),
            None => {
                ui.p.circle(ix + size / 2.0, iy + size / 2.0, size / 2.0, th.dim, 0.18 * ui.a);
                ui.p.icon(Icon::Bubble, ix + size * 0.25, iy + size * 0.25, size * 0.5, th.text, ui.a);
            }
        }
        let (x, right) = (r.x + 74.0, r.x + r.w - 16.0);
        let top = r.y + if first { 20.0 } else { 19.0 };
        let mut end = right;
        // the arrow: more of the program, or of the text
        let arrow = if row.leads && row.several {
            Some((row.hidden == 0, if row.hidden > 0 { "notes.more" } else { "notes.less" }, Do::Unfold(n.app.clone())))
        } else {
            c.more.map(|all| (all, if all { "notes.less" } else { "notes.all_text" }, Do::Long(k.id)))
        };
        if let Some((up, label, what)) = arrow {
            ui.p.icon(if up { Icon::ChevronUp } else { Icon::ChevronDown }, end - 12.0, top - 6.5, 13.0, th.dim, ui.a);
            ui.of(&n.app, |ui| ui.click(Rect::new(end - 20.0, top - 14.0, 28.0, 28.0), t(label), Action::Notes(what)));
            end -= 20.0;
        }
        let at = when(k.time, time);
        // (what is told comes first: from whom and when is paler)
        let was = ui.a;
        ui.a = was * QUIET;
        let mut aw = if over { 48.0 } else { ui.label(&at, end, top, 9.0, false, th.dim, None, Align::Right) };
        if c.muted {
            ui.p.icon(Icon::BellOff, end - aw - 18.0, top - 6.5, 13.0, th.dim, ui.a);
            aw += 20.0;
        }
        // (always there for the keyboard and for screen readers; seen where the pointer is)
        ui.a = if over { was } else { 0.0 };
        if row.hidden > 0 {
            ui.of(&n.app, |ui| ui.round_button(Icon::Close, end - 9.0, top, 20.0, None, t("notes.clear_of"), Action::Notes(Do::RemoveOf(n.app.clone()))));
        } else {
            ui.of(&name, |ui| ui.round_button(Icon::Close, end - 9.0, top, 20.0, None, t("notes.clear_one"), Action::Notes(Do::Remove(k.id))));
        }
        ui.of(&n.app, |ui| ui.round_button(if c.muted { Icon::BellLine } else { Icon::BellOff }, end - 33.0, top, 20.0, None, t(if c.muted { "notes.unmute" } else { "notes.mute" }), Action::Notes(Do::Options(k.id))));
        ui.a = was;
        // (what is not shown of this program: under the time)
        let mut side = right;
        if row.hidden > 0 && !first {
            let more = format!("+{}", row.hidden);
            side -= ui.label(&more, right, r.y + CARD - 18.0, 9.0, true, th.dim, None, Align::Right) + 10.0;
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
            ui.p.text_block(&n.body, x, r.y + 48.0, side - x, c.lines, 10.0, false, th.text, 0.82 * ui.a);
        } else if n.body.is_empty() {
            ui.label(&n.title, x, r.y + r.h / 2.0, 11.0, true, th.text, Some(wide), Align::Left);
        } else {
            ui.label(&n.title, x, top - 2.0, 11.0, true, th.text, Some(wide), Align::Left);
            ui.p.text_block(&n.body, x, r.y + 27.0, side - x, c.lines, 9.5, false, th.text, 0.78 * ui.a);
        }
    }

    /// What can be done with its program, in place of the card.
    fn choices(ui: &mut Ui<Action>, c: &Look, r: Rect) {
        let th = *ui.theme;
        let n = &c.kept.note;
        ui.face(left_of(r, c.by), ROUND, false, c.much);
        let (cy, mut x) = (r.y + r.h / 2.0, r.x + r.w - 16.0);
        ui.of(&n.app, |ui| ui.round_button(Icon::Close, x - 13.0, cy, 26.0, None, t("notes.back"), Action::Notes(Do::Options(c.kept.id))));
        x -= 38.0;
        let all: &[(&str, Mute)] = if c.muted { &[("notes.unmute", Mute::Never)] } else { &[("notes.mute_always", Mute::Always), ("notes.mute_today", Mute::Today), ("notes.mute_hour", Mute::Hour)] };
        for (label, m) in all {
            let w = ui.p.text_width(t(label), 9.5, true) + 26.0;
            x -= w;
            ui.of(&n.app, |ui| ui.button(Rect::new(x, cy - 15.0, w, 30.0), t(label), Action::Notes(Do::Mute(n.app.clone(), *m))));
            x -= 8.0;
        }
        let app = if n.app.is_empty() { t("notes.other") } else { &n.app };
        ui.label(app, r.x + 20.0, cy, 11.0, true, th.text, Some((x - r.x - 28.0).max(10.0)), Align::Left);
    }

    /// The buttons of a card that is pulled to the left by `room`: they grow with that until they have their size, and
    /// stay where they are then. `shown`: how much there is of them.
    fn buttons(ui: &mut Ui<Action>, k: &Kept, stack: bool, card: Rect, seen: Rect, room: f32, shown: f32) {
        let one = (room.min(BOTH) / 2.0 - 8.0).min(BUTTON);
        if one < 6.0 || shown <= 0.02 {
            return;
        }
        let (th, right, was) = (*ui.theme, card.x + card.w, ui.a);
        let wide = 2.0 * one + 8.0;
        Notes::inside(ui, Rect::new(right - wide, seen.y, wide, seen.h), |ui| {
            ui.a *= shown * (one / BUTTON).powi(2);
            let clear = if stack { Do::RemoveOf(k.note.app.clone()) } else { Do::Remove(k.id) };
            for (x, label, what) in [(right - wide, t("notes.options"), Do::Options(k.id)), (right - one, t(if stack { "notes.clear" } else { "notes.clear_one" }), clear)] {
                let b = Rect::new(x, card.y, one, card.h);
                let over = ui.hovered(b);
                ui.face(b, ROUND.min(one / 2.0), over, 1.3);
                // (the words come when there is room for them)
                if one > BUTTON * 0.7 {
                    ui.label(label, b.x + b.w / 2.0, b.y + b.h / 2.0, 10.0, true, th.text, Some(b.w - 12.0), Align::Center);
                }
                if shown > 0.5 {
                    ui.of(&k.note.title, |ui| ui.click(b, label, Action::Notes(what)));
                }
            }
        });
        ui.a = was;
    }

    /// Paint in `r` and nowhere else; what can be pressed is kept as far as it is in there.
    fn inside(ui: &mut Ui<Action>, r: Rect, f: impl FnOnce(&mut Ui<Action>)) {
        if r.w <= 1.0 || r.h <= 1.0 {
            return;
        }
        let (th, a, at, spot) = (*ui.theme, ui.a, ui.pointer.filter(|(x, y)| r.contains(*x, *y)), ui.spot);
        let mut hits = Vec::new();
        ui.p.below(r.x, r.y, r.w, r.h, r.y, |p: &mut Painter| {
            let mut inner = Ui::new(p, &th, a, at);
            inner.spot = spot;
            f(&mut inner);
            hits = std::mem::take(&mut inner.hits);
        });
        for mut h in hits {
            let (x0, y0) = (h.rect.x.max(r.x), h.rect.y.max(r.y));
            let (x1, y1) = ((h.rect.x + h.rect.w).min(r.x + r.w), (h.rect.y + h.rect.h).min(r.y + r.h));
            if x1 - x0 > 4.0 && y1 - y0 > 4.0 {
                h.rect = Rect::new(x0, y0, x1 - x0, y1 - y0);
                ui.hits.push(h);
            }
        }
    }

    /// What a pull has come to: it goes, its buttons stay, or it is as it was.
    fn settle(&mut self, id: u32, cx: &mut Cx) -> Option<Outcome> {
        let x = self.live.get(&id)?.x.at;
        if x < -(BOTH + FURTHER) || x > RIGHT {
            let i = cx.notes.iter().position(|k| k.id == id)?;
            let app = cx.notes[i].note.app.clone();
            let stack = self.open.as_deref() != Some(&app);
            return self.act(Action::Notes(if stack { Do::RemoveOf(app) } else { Do::Remove(id) }), cx);
        }
        self.side = (x < -(BUTTON + 8.0)).then_some(id);
        None
    }

    fn at(&self, at: (f32, f32)) -> Option<u32> {
        self.places.iter().find(|p| p.1.contains(at.0, at.1)).map(|p| p.0)
    }
}

impl Page for Notes {
    fn id(&self) -> PageId {
        PageId::Notes
    }

    fn size(&self, cx: &Cx) -> (f32, f32) {
        if cx.notes.is_empty() && self.gone.is_empty() { PAGE } else { HIGH }
    }

    fn largest(&self, _cx: &Cx) -> (f32, f32) {
        HIGH
    }

    fn draw(&mut self, ui: &mut Ui<Action>, cx: &Cx, area: Rect) {
        let th = *ui.theme;
        // (the first time all are where they belong; and without motion they always are)
        let begins = self.now.is_none() || cx.calm;
        let dt = self.now.replace(cx.now).map_or(0.0, |t| cx.now.saturating_duration_since(t).as_secs_f32()).min(0.05);
        self.places.clear();
        self.moving = false;
        if cx.calm {
            self.gone.clear();
        }
        for g in &mut self.gone {
            g.live.x.go_as(g.to, GOES.0, dt);
            g.live.a.go_as(0.0, GOES.0, dt);
        }
        self.gone.retain(|g| g.live.a.at > 2.0);
        if cx.notes.is_empty() && self.gone.is_empty() {
            (self.most, self.sure) = (0.0, None);
            self.live.clear();
            let (title, hint) = if cx.notifications { ("notes.none", "notes.none_hint") } else { ("notes.off", "notes.off_hint") };
            super::empty(ui, area, Icon::Bubble, th.accents.control, t(title), t(hint));
            if !cx.notifications {
                let label = t("clip.turn_on");
                let w = ui.p.text_width(label, 9.5, true) + 28.0;
                ui.pill_button(area.x + (area.w - w) / 2.0, area.y + area.h - 36.0, 32.0, None, label, th.accents.control, Action::Notifications(true));
            }
            return;
        }
        self.wide = area.w;
        // (held for a while it opens)
        let texts = &self.texts;
        if let Some(h) = self.held.as_mut().filter(|h| !h.pulls && !h.opened && cx.now >= h.since + HOLD && texts.contains(&h.id) && h.from.0 < area.x + area.w - BUTTONS) {
            h.opened = true;
            self.long = Some(h.id);
        }
        self.texts.clear();
        let rows = rows(&cx.notes, self.open.as_deref());
        // where each belongs
        let low = area.h - LOW;
        let mut y = 0.0;
        let mut all = Vec::with_capacity(rows.len());
        for (i, row) in rows.iter().enumerate() {
            let k = &cx.notes[row.at];
            let first = i == 0;
            let (size, wide) = if first { (10.0, area.w - 90.0 - if k.note.open.is_some() { ui.p.text_width(t("notify.open"), 9.5, true) + 42.0 } else { 0.0 }) } else { (9.5, area.w - 90.0) };
            // (only what may be in sight is measured)
            let lines = if (y - self.scroll.at) < area.h + CARD { ui.p.wrapped(&k.note.body, wide, LINES.1, size).len() } else { 0 };
            let long = self.long == Some(k.id) && lines > LINES.0;
            if lines > LINES.0 {
                self.texts.push(k.id);
            }
            let mut h = if first { FIRST } else { CARD };
            if long {
                h += (lines - LINES.0) as f32 * ui::widgets::line_height(size);
            }
            let muted = cx.quiet.get(&k.note.app).is_some_and(|t| *t == 0.0 || *t > cx.time);
            all.push((y, h, Look { kept: k, row: *row, first, much: 0.0, lines: if long { LINES.1 } else { LINES.0 }, more: (lines > LINES.0).then_some(long), muted, by: 0.0 }));
            y += h + GAP + if row.hidden > 0 { STACK.0 * row.hidden.min(2) as f32 } else { 0.0 };
        }
        self.most = (y - GAP - low).max(0.0);
        self.to = self.to.clamp(0.0, self.most);
        if begins {
            self.scroll = Way::new(self.to);
        }
        self.moving |= self.scroll.go(self.to, dt);
        // each goes there
        let ids: std::collections::HashSet<u32> = rows.iter().map(|r| cx.notes[r.at].id).collect();
        self.live.retain(|id, _| ids.contains(id));
        let mut leader = 0.0;
        // (what lies below one that goes waits until that is nearly gone)
        let waits = self.gone.iter().filter(|g| g.live.a.at > LEAVES).map(|g| g.live.y.at).fold(f32::MAX, f32::min);
        for (y, h, c) in &mut all {
            let id = c.kept.id;
            if c.row.leads {
                leader = self.live.get(&id).map_or(*y, |l| l.y.at);
            }
            let (y, h) = (&*y, &*h);
            let l = self.live.entry(id).or_insert_with(|| {
                // (a new one comes from above, those of a stack out of it)
                let from = if begins { *y } else if c.row.leads { *y - 0.6 * h } else { leader };
                Live { y: Way::new(from), h: Way::new(*h), x: Way::default(), a: Way::new(if begins { 100.0 } else { 0.0 }) }
            });
            let held = self.held.is_some_and(|h| h.id == id && h.pulls) || self.pan.is_some_and(|p| p.0 == id);
            let rest = if self.side == Some(id) { -BOTH } else { 0.0 };
            if begins {
                // (what is pulled is where the pointer has it, also without motion)
                *l = Live { y: Way::new(*y), h: Way::new(*h), x: if held { l.x } else { Way::new(rest) }, a: Way::new(100.0) };
            }
            let mut moves = l.a.go(100.0, dt);
            if l.y.at <= waits {
                moves |= l.y.go(*y, dt) | l.h.go(*h, dt);
            }
            // (it is laid out as the first once it has grown for that)
            c.first &= l.h.at > (FIRST + CARD) / 2.0;
            if !held {
                moves |= l.x.go(rest, dt);
            }
            self.moving |= moves;
        }
        // (from the top; each only below the one before it, as glass shows what is behind it)
        let (mut under, mut n) = (0.0f32, 0);
        for (_, _, c) in &mut all {
            let l = self.live[&c.kept.id];
            let h = l.h.at;
            let (y, deep) = laid(l.y.at - self.scroll.at, h, low);
            if y + h < 0.5 || deep > 2.9 {
                continue;
            }
            c.much = 1.15 - PALER * n.min(6) as f32;
            n += 1;
            let from = y.max(if deep > 0.0 { under } else { 0.0 }).max(0.0);
            let bottom = y + h;
            let inset = BEHIND.1 * deep.min(2.5);
            let was = ui.a;
            ui.a *= (l.a.at / 100.0).clamp(0.0, 1.0) * (1.0 - 0.28 * deep).clamp(0.0, 1.0);
            let r = Rect::new(area.x + inset, area.y + y, area.w - 2.0 * inset, h);
            let seen = Rect::new(r.x, area.y + from, r.w, bottom - from);
            if seen.h > 0.5 {
                if deep < 1.0 {
                    self.places.push((c.kept.id, seen));
                }
                let x = l.x.at;
                c.by = if x.abs() < 0.5 { 0.0 } else { x.clamp(-r.w, r.w) };
                let time = cx.time;
                let options = self.options == Some(c.kept.id);
                let draw = |ui: &mut Ui<Action>, r: Rect| if options { Notes::choices(ui, c, r) } else { Notes::card(ui, time, c, r) };
                if deep >= 1.0 {
                    // (only its edge is seen)
                    let much = c.much;
                    Notes::inside(ui, seen, |ui| ui.face(r, ROUND, false, much));
                } else if x.abs() < 0.5 && seen.h > h - 0.5 {
                    draw(ui, r);
                } else {
                    Notes::inside(ui, seen, |ui| draw(ui, Rect::new(r.x + x, r.y, r.w, r.h)));
                    // what can be done with it, where it was
                    let shown = 1.0 - ((-x - BOTH) / FURTHER).clamp(0.0, 1.0);
                    Notes::buttons(ui, c.kept, c.row.hidden > 0, r, seen, -x, shown);
                }
                // those of a stack, below it
                if c.row.hidden > 0 && deep == 0.0 && x.abs() < 0.5 {
                    for i in 0..c.row.hidden.min(2) {
                        let (inset, y) = (STACK.1 * (i + 1) as f32, r.y + h + STACK.0 * i as f32);
                        let b = Rect::new(r.x + inset, y + STACK.0 - 2.5 * ROUND, r.w - 2.0 * inset, 2.5 * ROUND);
                        let (much, cut) = (c.much * (0.8 - 0.25 * i as f32), y.min(area.y + low + STACK.0 * 2.0).max(area.y));
                        Notes::inside(ui, Rect::new(b.x, cut, b.w, b.y + b.h - cut), |ui| ui.face(b, ROUND, false, much));
                    }
                }
            }
            ui.a = was;
            under = under.max(bottom + if deep > 0.0 { 1.0 } else { GAP * 0.5 });
        }
        // those that go
        for g in &self.gone {
            let (y, h) = (g.live.y.at - self.scroll.at, g.live.h.at);
            let r = Rect::new(area.x, area.y + y, area.w, h);
            let seen = Rect::new(r.x, r.y.max(area.y), r.w, (r.y + h).min(area.y + low) - r.y.max(area.y));
            let row = Row { at: 0, leads: false, hidden: 0, several: false };
            let look = Look { kept: &g.kept, row, first: h > CARD + 20.0, much: 1.0, lines: LINES.0, more: None, muted: false, by: g.live.x.at.clamp(-r.w, r.w) };
            let was = ui.a;
            ui.a *= (g.live.a.at / 100.0).clamp(0.0, 1.0);
            let hits = ui.hits.len();
            Notes::inside(ui, seen, |ui| Notes::card(ui, cx.time, &look, Rect::new(r.x + g.live.x.at, r.y, r.w, r.h)));
            // (they fade where they are, and are not taken along; nothing of them is left when the others close up)
            if let Some(stack) = g.side {
                Notes::buttons(ui, &g.kept, stack, r, seen, BOTH, ((g.live.a.at - LEAVES) / (100.0 - LEAVES)).clamp(0.0, 1.0));
            }
            ui.hits.truncate(hits);
            ui.a = was;
        }
        self.moving |= !self.gone.is_empty();
        if cx.notes.is_empty() {
            return;
        }
        // all of them: once more to be sure
        self.sure = self.sure.filter(|t| cx.now < *t + SURE);
        let label = t(if self.sure.is_some() { "notes.clear_sure" } else { "notes.clear" });
        let w = if self.sure.is_some() { (ui.p.text_width(label, 10.0, true) + 36.0).max(84.0) } else { 84.0 };
        let r = Rect::new(area.x + (area.w - w) / 2.0, area.y + area.h - 32.0, w, 32.0);
        let over = ui.hovered(r);
        ui.face(r, 16.0, over, 1.5);
        if self.sure.is_some() {
            ui.label(label, r.x + w / 2.0, r.y + 16.0, 10.0, true, th.text, None, Align::Center);
        } else {
            ui.p.icon(Icon::Close, r.x + 34.0, r.y + 8.0, 16.0, th.text, ui.a);
        }
        ui.click(r, label, Action::Notes(Do::Clear));
    }

    fn act(&mut self, a: Action, cx: &mut Cx) -> Option<Outcome> {
        let what = match a {
            Action::Notes(what) => what,
            Action::Notifications(on) => return Some(Outcome::Notifications(on)),
            _ => return None,
        };
        let sure = self.sure.take();
        let side = self.side.take();
        let gone: Vec<u32> = match &what {
            // (its buttons are to be seen: a click on it only puts them away)
            Do::Open(id) if side == Some(*id) => return None,
            Do::Open(id) | Do::Remove(id) => vec![*id],
            Do::RemoveOf(app) => cx.notes.iter().filter(|k| k.note.app == *app).map(|k| k.id).collect(),
            Do::Unfold(app) => {
                if side.is_none() {
                    self.open = if self.open.as_ref() == Some(app) { None } else { Some(app.clone()) };
                }
                return None;
            }
            Do::Long(id) => {
                self.long = if self.long == Some(*id) { None } else { Some(*id) };
                return None;
            }
            Do::Options(id) => {
                self.options = if self.options == Some(*id) { None } else { Some(*id) };
                return None;
            }
            Do::Mute(app, m) => {
                self.options = None;
                let to = until(*m, cx.time);
                match to {
                    Some(t) => _ = cx.quiet.insert(app.clone(), t),
                    None => _ = cx.quiet.remove(app),
                }
                return Some(Outcome::Quiet(cx.quiet.clone()));
            }
            Do::Clear if sure.is_none() => {
                self.sure = Some(cx.now);
                return None;
            }
            Do::Clear => cx.notes.iter().map(|k| k.id).collect(),
        };
        let open = matches!(what, Do::Open(_)).then(|| cx.notes.iter().find(|k| gone.contains(&k.id))?.note.open.clone()).flatten();
        for (i, k) in cx.notes.iter().filter(|k| gone.contains(&k.id)).enumerate() {
            let Some(live) = self.live.get(&k.id).copied().filter(|_| i < 8) else { continue };
            // (the way it was pulled; else to the right)
            let way = if live.x.at < -1.0 { -1.0 } else { 1.0 };
            let live = Live { x: Way { speed: way * GOES.1, ..live.x }, ..live };
            let stack = self.open.as_deref() != Some(&k.note.app) && cx.notes.iter().filter(|o| o.note.app == k.note.app).count() > 1;
            self.gone.push(Gone { kept: k.clone(), live, to: way * self.wide * 1.05, side: (side == Some(k.id)).then_some(stack) });
        }
        cx.notes.retain(|k| !gone.contains(&k.id));
        if self.open.as_ref().is_some_and(|a| cx.notes.iter().filter(|k| k.note.app == *a).count() < 2) {
            self.open = None;
        }
        Some(Outcome::NotesGone(gone, open))
    }

    fn scroll(&mut self, _at: (f32, f32), by: f32) -> Option<bool> {
        if self.most <= 0.0 {
            return None;
        }
        let to = (self.to + by).clamp(0.0, self.most);
        self.side = None;
        Some(std::mem::replace(&mut self.to, to) != to)
    }

    fn grip(&mut self, at: (f32, f32), now: Instant) -> bool {
        self.held = self.at(at).filter(|id| self.options != Some(*id)).map(|id| Held { id, from: at, x: self.live.get(&id).map_or(0.0, |l| l.x.at), since: now, pulls: false, opened: false });
        if self.side.is_some() && self.held.map(|h| h.id) != self.side {
            self.side = None;
        }
        self.held.is_some()
    }

    fn pulled(&mut self, at: (f32, f32)) -> bool {
        let Some(h) = &mut self.held else { return false };
        let (dx, dy) = (at.0 - h.from.0, at.1 - h.from.1);
        if dx.hypot(dy) > PULLS && !h.pulls && !h.opened {
            h.pulls = dx.abs() > dy.abs();
            if !h.pulls {
                self.held = None; // (up or down: that is no pull)
                return false;
            }
        }
        if h.pulls {
            if let Some(l) = self.live.get_mut(&h.id) {
                l.x = Way::new(h.x + dx);
            }
        }
        h.pulls || h.opened
    }

    fn let_loose(&mut self, done: bool, cx: &mut Cx) -> (bool, Option<Outcome>) {
        let Some(h) = self.held.take() else { return (false, None) };
        (h.pulls || h.opened, if h.pulls && done { self.settle(h.id, cx) } else { None })
    }

    fn pan(&mut self, at: (f32, f32), by: f32, now: Instant) -> bool {
        let Some(id) = self.pan.map(|p| p.0).or_else(|| self.at(at)).filter(|id| self.options != Some(*id)) else { return false };
        let Some(l) = self.live.get_mut(&id) else { return false };
        l.x = Way::new(l.x.at + by);
        self.pan = Some((id, by, now));
        true
    }

    /// The touchpad has let go of it.
    fn rests(&mut self, now: Instant, cx: &mut Cx) -> Option<Outcome> {
        let (id, ..) = self.pan.take_if(|p| now >= p.2 + LET_GO)?;
        self.settle(id, cx)
    }

    /// (a pull may lead beyond the notch)
    fn holds(&self, _cx: &Cx) -> bool {
        self.held.is_some() || self.pan.is_some()
    }

    fn frame_every(&self, _cx: &Cx) -> Option<Duration> {
        if self.moving || self.held.is_some() || self.pan.is_some() { Some(FRAME) } else { self.sure.map(|_| Duration::from_millis(500)) }
    }

    fn left(&mut self, _cx: &mut Cx) {
        *self = Notes::default();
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
    }

    #[test]
    fn what_does_not_fit_lies_behind_the_last() {
        assert_eq!(laid(100.0, CARD, 300.0), (100.0, 0.0));
        assert_eq!(laid(300.0 - CARD, CARD, 300.0), (300.0 - CARD, 0.0), "it just fits");
        let (y, deep) = laid(300.0 + GAP, CARD, 300.0);
        assert_eq!((y, deep), (300.0 - CARD + BEHIND.0, 1.0));
        // (and it gets there without a jump)
        assert!((laid(300.5 - CARD, CARD, 300.0).0 - (300.0 - CARD)).abs() < 0.5);
    }

    #[test]
    fn muted_until() {
        let now = 1_798_230_600.0;
        assert_eq!((until(Mute::Hour, now), until(Mute::Always, now), until(Mute::Never, now)), (Some(now + 3600.0), Some(0.0), None));
        let today = until(Mute::Today, now).unwrap();
        assert!(today > now && today <= now + 90_000.0, "{today}");
    }

    #[test]
    fn how_long_ago() {
        let now = 1_798_230_600.0;
        assert_eq!([5.0, 60.0, 3599.0, 7300.0].map(|s| when(now - s, now)), ["now", "1 min", "59 min", "2 h"]);
        assert_eq!(when(now + 20.0, now), "now", "their clock is a little ahead");
        assert!(when(now - 90_000.0, now).len() > 5);
    }
}
