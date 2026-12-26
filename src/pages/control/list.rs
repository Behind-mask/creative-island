//! A list that scrolls: groups of rows on round cards. It keeps to its place on the page,
//! with what it draws and with what can be clicked.

use super::Step;
use crate::control::sound;
use crate::draw::{Align, Icon, Rgb};
use crate::i18n::t;
use crate::pages::Action;
use crate::ui::{Axis, Rect, Ui};

pub const ROW: f32 = 50.0;
const CAPTION: f32 = 25.0;
const BETWEEN: f32 = 10.0;

impl Group {
    fn head(&self) -> f32 {
        if self.caption.is_empty() { 0.0 } else { CAPTION }
    }
}

/// Less of a control than this at the edge of the list can't be aimed at.
const SLIVER: f32 = 6.0;

pub struct Row {
    pub icon: Icon,
    /// In use: its picture is in colour.
    pub on: bool,
    pub title: String,
    pub sub: String,
    /// The line below the title says that something went wrong.
    pub bad: bool,
    pub lock: bool,
    /// Something is going on with it.
    pub busy: bool,
    pub button: Option<(&'static str, Step)>,
    /// A click anywhere else on it.
    pub tap: Option<Step>,
    /// Room below it for a form or a question.
    pub more: f32,
    /// A program's volume: a slider, and the picture mutes it.
    pub level: Option<Level>,
}

pub struct Level {
    pub id: String,
    pub value: f32,
    pub muted: bool,
}

pub struct Group {
    pub caption: &'static str,
    pub rows: Vec<Row>,
}

#[derive(Default)]
pub struct Scroll {
    at: f32,
    /// How far it goes.
    end: f32,
    place: Option<Rect>,
    /// Bring the row with room below it into view.
    pub reveal: bool,
}

impl Scroll {
    /// Move the list under (x, y). None: there is none, or all of it is in view.
    pub fn by(&mut self, (x, y): (f32, f32), by: f32) -> Option<bool> {
        self.place.filter(|r| self.end > 0.0 && r.contains(x, y))?;
        let to = (self.at + by).clamp(0.0, self.end);
        let moved = (to - self.at).abs() > 0.01;
        self.at = to;
        Some(moved)
    }

    /// Nothing to scroll is shown.
    pub fn away(&mut self) {
        (self.place, self.end) = (None, 0.0);
    }
}

fn height(groups: &[Group]) -> f32 {
    let one = |g: &Group| g.head() + g.rows.iter().map(|r| ROW + r.more).sum::<f32>();
    groups.iter().map(one).sum::<f32>() + BETWEEN * groups.len().saturating_sub(1) as f32
}

/// Draw the groups in `r`; `more` draws what belongs below a row, `spin` is told where a ring turns.
pub fn draw(
    ui: &mut Ui<Action>, s: &mut Scroll, r: Rect, groups: &[Group],
    more: &mut dyn FnMut(&mut Ui<Action>, Rect), spin: &mut dyn FnMut(f32, f32),
) {
    let th = *ui.theme;
    let all = height(groups);
    (s.place, s.end) = (Some(r), (all - r.h).max(0.0));
    if std::mem::take(&mut s.reveal) {
        let mut y = 0.0;
        for g in groups {
            y += g.head();
            for row in &g.rows {
                let below = y + ROW + row.more;
                if row.more > 0.0 {
                    s.at = s.at.clamp((below + BETWEEN - r.h).min(y), y);
                }
                y = below;
            }
            y += BETWEEN;
        }
    }
    s.at = s.at.clamp(0.0, s.end);
    let w = if s.end > 0.0 { r.w - 10.0 } else { r.w };
    let before = ui.hits.len();
    let said = ui.p.text.said.as_ref().map_or(0, Vec::len);
    ui.p.push_clip(r.x, r.y, r.w, r.h, 18.0);
    // (what is under the edge is not under the pointer)
    let pointer = ui.pointer;
    ui.pointer = pointer.filter(|(x, y)| r.contains(*x, *y));
    let mut y = r.y - s.at;
    for g in groups {
        ui.label(g.caption, r.x + 14.0, y + 11.0, 9.0, true, th.dim, Some(w - 28.0), Align::Left);
        y += g.head();
        let h: f32 = g.rows.iter().map(|r| ROW + r.more).sum();
        ui.p.round_rect(r.x, y, w, h, 18.0, th.control, 0.55 * ui.a);
        for (i, one) in g.rows.iter().enumerate() {
            let place = Rect::new(r.x, y, w, ROW);
            if i > 0 {
                ui.p.round_rect(r.x + 56.0, y - 0.5, w - 70.0, 1.0, 0.0, th.faint, 0.6 * ui.a);
            }
            // (well out of view: nothing to draw)
            if y + ROW + one.more > r.y && y < r.y + r.h {
                row(ui, one, place, spin);
                if one.more > 0.0 {
                    more(ui, Rect::new(r.x + 56.0, y + ROW - 2.0, w - 70.0, one.more));
                }
            }
            y += ROW + one.more;
        }
        y += BETWEEN;
    }
    ui.pointer = pointer;
    ui.p.pop_clip();
    // (nor is it to be read out)
    let sc = ui.p.scale;
    for s in ui.p.text.said.iter_mut().flat_map(|all| all.iter_mut().skip(said)) {
        let y = (s.rect.y + s.rect.h / 2.0) / sc;
        if y < r.y || y > r.y + r.h {
            s.text.clear();
        }
    }
    let mut hits = ui.hits.split_off(before);
    hits.retain_mut(|h| {
        let (top, end) = (h.rect.y.max(r.y), (h.rect.y + h.rect.h).min(r.y + r.h));
        h.rect = Rect::new(h.rect.x, top, h.rect.w, end - top);
        end - top >= SLIVER
    });
    ui.hits.append(&mut hits);
    if s.end > 0.0 {
        let bar = (r.h * r.h / all).max(28.0);
        let y = r.y + (r.h - bar) * s.at / s.end;
        ui.p.round_rect(r.x + r.w - 4.0, y, 4.0, bar, 2.0, th.dim, 0.7 * ui.a);
    }
}

/// While nothing is known yet: where the rows are going to be.
pub fn draw_ghosts(ui: &mut Ui<Action>, r: Rect) {
    let th = *ui.theme;
    let rows = ((r.h - CAPTION) / ROW).floor();
    ui.p.round_rect(r.x + 14.0, r.y + 7.0, 90.0, 8.0, 4.0, th.faint, 0.45 * ui.a);
    ui.p.round_rect(r.x, r.y + CAPTION, r.w, rows * ROW, 18.0, th.control, 0.4 * ui.a);
    for i in 0..rows as usize {
        let (cy, a) = (r.y + CAPTION + ROW * (i as f32 + 0.5), (0.6 - 0.12 * i as f32).max(0.12) * ui.a);
        ui.p.circle(r.x + 28.0, cy, 16.0, th.faint, a);
        ui.p.round_rect(r.x + 56.0, cy - 5.0, 150.0 - 22.0 * (i % 3) as f32, 10.0, 5.0, th.faint, a);
    }
}

fn row(ui: &mut Ui<Action>, row: &Row, r: Rect, spin: &mut dyn FnMut(f32, f32)) {
    let th = *ui.theme;
    let cy = r.y + r.h / 2.0;
    if let Some(tap) = &row.tap {
        if ui.hovered(r) {
            ui.p.round_rect(r.x + 4.0, r.y + 4.0, r.w - 8.0, r.h - 8.0, 14.0, th.control_hover, 0.7 * ui.a);
        }
        ui.click(r, &row.title, Action::Near(tap.clone()));
    }
    let (back, fg): (Rgb, Rgb) = if row.on { (th.accents.control, th.on_accent) } else { (th.faint, th.text) };
    ui.p.circle(r.x + 28.0, cy, 16.0, back, ui.a);
    ui.p.icon(row.icon, r.x + 20.0, cy - 8.0, 16.0, fg, ui.a);
    let mut right = r.x + r.w - 14.0;
    if let Some(l) = &row.level {
        const W: f32 = 230.0;
        let word = t(if l.muted { "music.unmute" } else { "music.mute" });
        let mute = sound::Do::MuteApp(l.id.clone(), !l.muted);
        ui.of(&row.title, |ui| ui.click(Rect::new(r.x + 10.0, cy - 18.0, 36.0, 36.0), word, Action::Near(Step::Sound(mute))));
        let shown = if l.muted { 0.0 } else { l.value };
        ui.label(&super::percent(shown), right, cy, 9.5, false, th.dim, None, Align::Right);
        let id = l.id.clone();
        ui.slider(Rect::new(right - 40.0 - W, cy - 8.0, W, 16.0), Axis::Horizontal, shown, None, th.level, &row.title, move |v| {
            Action::Near(Step::Sound(sound::Do::App(id.clone(), v)))
        });
        right -= W + 56.0;
    }
    if row.busy {
        spin(right - 9.0, cy);
        right -= 30.0;
    }
    if let Some((label, step)) = &row.button {
        let w = (ui.p.text_width(label, 9.5, true) + 28.0).max(84.0);
        ui.of(&row.title, |ui| ui.tint_button(Rect::new(right - w, cy - 15.0, w, 30.0), label, th.accents.control, Action::Near(step.clone())));
        right -= w + 12.0;
    }
    if row.lock {
        ui.p.icon(Icon::Lock, right - 12.0, cy - 6.0, 12.0, th.dim, ui.a);
        right -= 24.0;
    }
    let (x, sub) = (r.x + 56.0, !row.sub.is_empty());
    let room = right - x - 4.0;
    ui.label(&row.title, x, if sub { cy - 8.0 } else { cy }, 10.5, true, th.text, Some(room), Align::Left);
    if sub {
        let size = (8.5 * (room - 1.0) / ui.p.text_width(&row.sub, 8.5, false).max(1.0)).clamp(6.5, 8.5);
        ui.label(&row.sub, x, cy + 9.0, size, false, if row.bad { th.accents.calendar } else { th.dim }, Some(room), Align::Left);
    }
}
