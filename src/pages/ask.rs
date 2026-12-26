//! Ask: a line to type in that grows with its answer. Sums and simple orders are done here;
//! everything else goes to the service from the settings.

use std::time::Duration;

use winit::keyboard::{Key, ModifiersState};

use super::{tasks::when, Action, Cx, Outcome, Page, PageId};
use crate::ask::{End, Plan, State, Wish};
use crate::commands::{self, Command};
use crate::draw::{Align, Icon, Rgb};
use crate::i18n::{t, tf};
use crate::settings_window::Section;
use crate::ui::textfield::TextField;
use crate::ui::widgets::line_height;
use crate::ui::{Rect, Ui};
use crate::volume::Set;

const W: f32 = 690.0;
const LOW: f32 = 75.0;
const CHIPS: f32 = 45.0;
const TALL: f32 = 430.0;
const SIZE: f32 = 10.0;
/// Lines of an answer that are shown at once.
const LINES: usize = 11;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Do {
    Wish(Wish),
    Copy,
    New,
    Stop,
    /// Keep the suggested task or event.
    Save,
    Speak,
}

pub struct Ask {
    field: TextField,
    fresh: bool, // take the keyboard at the next draw
    empty: bool, // ... and nothing else is in the field
    put: Option<String>, // a new text for the field
    h: f32,
    /// The first line of the answer shown, and the lines it has. Until someone scrolls, an
    /// answer that is coming in shows its end.
    from: usize,
    lines: Vec<String>,
    made_of: (usize, u32, String), // bytes, scale and question the lines are of
    scrolled: f32,
    copied: bool,
}

impl Ask {
    pub fn new() -> Ask {
        Ask {
            field: TextField::new("", false), fresh: true, empty: true, put: None, h: LOW, from: 0, lines: Vec::new(),
            made_of: (0, 0, String::new()), scrolled: 0.0, copied: false,
        }
    }

    /// What the buttons work on: the text in the field, else the answer.
    fn text(&self, cx: &Cx) -> String {
        let typed = self.field.text();
        if typed.trim().is_empty() { cx.talk.answer.clone() } else { typed }
    }

    fn follow(&mut self, cx: &Cx, ui: &mut Ui<Action>, w: f32) {
        let k = &cx.talk;
        let now = (k.answer.len(), ui.p.scale.to_bits(), k.question.clone());
        if now != self.made_of {
            self.copied = false;
            if now.2 != self.made_of.2 || now.0 < self.made_of.0 {
                self.from = 0;
            }
            self.lines = ui.p.lines(&k.answer, w, SIZE);
            self.made_of = now;
        }
        self.from = self.from.min(self.lines.len().saturating_sub(LINES));
    }

    fn plan(ui: &mut Ui<Action>, cx: &Cx, p: &Plan, r: Rect) {
        let th = *ui.theme;
        let c = if p.event { th.accents.calendar } else { th.accents.tasks };
        ui.p.round_rect(r.x, r.y, r.w, r.h, 14.0, th.control, 0.55 * ui.a);
        let cy = r.y + r.h / 2.0;
        ui.p.icon(if p.event { Icon::Calendar } else { Icon::Check }, r.x + 14.0, cy - 10.0, 20.0, c, ui.a);
        let label = if cx.talk.planned { t("ask.saved") } else { t("tasks.save") };
        let w = (ui.p.text_width(label, 9.5, true) + 28.0).max(90.0);
        let b = Rect::new(r.x + r.w - w - 10.0, cy - 15.0, w, 30.0);
        if cx.talk.planned {
            ui.label(label, b.x + w / 2.0, cy, 9.5, true, th.good, None, Align::Center);
        } else {
            ui.tint_button(b, label, c, Action::Ask(Do::Save));
        }
        let room = b.x - r.x - 58.0;
        ui.label(&p.title, r.x + 46.0, cy - 9.0, 10.0, true, th.text, Some(room), Align::Left);
        let kind = if p.event { t("ask.event") } else { t("calendar.task") };
        let at = p.start.filter(|_| p.event).or(p.end).or(p.start);
        let text = at.map_or(kind.into(), |at| format!("{kind} · {}", when(at, cx.time)));
        ui.label(&text, r.x + 46.0, cy + 9.0, 9.0, false, th.dim, Some(room), Align::Left);
    }

    /// Do what the text says, or ask about it.
    fn send(&mut self, cx: &mut Cx) -> Option<Outcome> {
        let text = self.field.text();
        if text.trim().is_empty() {
            return None;
        }
        self.put = Some(String::new());
        let Some(c) = commands::read(&text, crate::apps::find) else {
            cx.talk.ask(&text, Wish::Answer, cx.time);
            return None;
        };
        let (say, out) = match c {
            Command::Sum(r) => {
                cx.talk.answered(&text, r);
                return None;
            }
            Command::Open(a) => (tf("ask.opens", &[("name", &a.name)]), Outcome::Start(a)),
            Command::Volume(v) => {
                cx.volume = cx.volume.map(|_| ((v / 100.0) as f32, false));
                (tf("ask.volume", &[("n", &v.round().to_string())]), Outcome::Volume(Set { level: Some(v), muted: Some(false) }))
            }
            Command::Mute(m) => (t(if m { "music.mute" } else { "music.unmute" }).into(), Outcome::Volume(Set { level: None, muted: Some(m) })),
            Command::Media(c) => (t("done").into(), Outcome::Media(c)),
            Command::Timer(s) => {
                cx.timer.start(cx.now, s);
                cx.talk.answered(&text, Ok(tf("ask.timer", &[("time", &crate::i18n::duration(s))])));
                return None;
            }
        };
        cx.talk.answered(&text, Ok(say));
        Some(out)
    }
}

/// It is about the key: a button leads to where it is set.
fn wants_key(cx: &Cx, why: &str) -> bool {
    why == t("ask.bad_key") || why == tf("ask.no_key", &[("name", cx.talk.provider.name())])
}

/// A small button as wide as its text, with an icon. Returns where the next one goes.
fn chip(ui: &mut Ui<Action>, x: f32, cy: f32, icon: Option<Icon>, label: &str, rgb: Rgb, act: Do) -> f32 {
    let extra = if icon.is_some() { 18.0 } else { 0.0 };
    let w = ui.p.text_width(label, 9.0, true) + 24.0 + extra;
    let r = Rect::new(x, cy - 14.0, w, 28.0);
    let th = *ui.theme;
    ui.p.round_rect(r.x, r.y, r.w, r.h, 14.0, if ui.hovered(r) { th.control_hover } else { th.control }, ui.a);
    if let Some(i) = icon {
        ui.p.icon(i, x + 11.0, cy - 6.5, 13.0, rgb, ui.a);
    }
    ui.label(label, x + 12.0 + extra, cy, 9.0, true, th.text, None, Align::Left);
    ui.click(r, label, Action::Ask(act));
    x + w + 8.0
}

impl Page for Ask {
    fn id(&self) -> PageId {
        PageId::Ask
    }

    fn size(&self, _cx: &Cx) -> (f32, f32) {
        (W, self.h)
    }

    fn largest(&self, _cx: &Cx) -> (f32, f32) {
        (W, TALL)
    }

    fn bare(&self) -> bool {
        true
    }

    fn draw(&mut self, ui: &mut Ui<Action>, cx: &Cx, area: Rect) {
        let (th, c) = (*ui.theme, ui.theme.accents.shelf);
        let k = &cx.talk;
        self.field.placeholder = if cx.listening { t("speech.listening") } else { t("ask.hint") }.into();
        if let Some(s) = self.put.take() {
            self.field.set_text(&s, ui.p.text);
        }
        if std::mem::take(&mut self.fresh) {
            self.field.focus(true);
        }
        self.empty = self.field.text().trim().is_empty();

        // the line to type in
        let cy = area.y + 25.0;
        ui.p.icon(Icon::Search, area.x + 4.0, cy - 10.0, 20.0, c, ui.a);
        let mut right = area.x + area.w;
        ui.icon_button(Icon::Close, right - 14.0, cy, 28.0, None, t("place.close"), Some(Action::Back));
        right -= 38.0;
        if crate::speech::AVAILABLE {
            ui.round_button(Icon::Mic, right - 14.0, cy, 28.0, cx.listening.then_some(th.accents.calendar), t("speech.speak"), Action::Ask(Do::Speak));
            right -= 38.0;
        }
        ui.of(t("ask"), |ui| self.field.draw(ui, Rect::new(area.x + 36.0, cy - 18.0, right - area.x - 36.0, 36.0), cx.now));
        let mut h = LOW;

        // what can be done with the text
        if !self.empty || !k.answer.is_empty() {
            let (cy, mut x) = (area.y + 70.0, area.x + 36.0);
            for (icon, name, w) in [
                (Some(Icon::Translate), "ask.translate", Wish::Translate), (None, "ask.summarize", Wish::Summarize),
                (Some(Icon::Pen), "ask.tidy", Wish::Tidy), (Some(Icon::Calendar), "ask.plan", Wish::Plan),
            ] {
                x = chip(ui, x, cy, icon, t(name), c, Do::Wish(w));
            }
            let room = area.x + area.w - x;
            if ui.p.text_width(k.provider.name(), 9.0, false) < room {
                ui.label(k.provider.name(), area.x + area.w, cy, 9.0, false, th.dim, None, Align::Right);
            }
            h += CHIPS;
        }

        // question, answer and what became of it
        if k.state != State::Empty || !k.answer.is_empty() {
            let (x, w) = (area.x + 36.0, area.w - 48.0);
            let mut y = area.y + h - 20.0;
            ui.label(&k.question.replace('\n', " "), x, y + 8.0, 9.0, false, th.dim, Some(w), Align::Left);
            y += 24.0;
            self.follow(cx, ui, w);
            let step = line_height(SIZE);
            let shown = self.lines.len().min(LINES);
            for (i, l) in self.lines.iter().skip(self.from).take(shown).enumerate() {
                ui.p.text(l, x, y + step * i as f32, SIZE, false, th.text, ui.a, Some(w), Align::Left);
            }
            if self.lines.len() > shown {
                let (tall, all) = (step * shown as f32, self.lines.len() as f32);
                let bar = (tall * shown as f32 / all).max(20.0);
                let at = (tall - bar) * self.from as f32 / (self.lines.len() - shown) as f32;
                ui.p.round_rect(x + w + 8.0, y + at, 3.0, bar, 1.5, th.faint, ui.a);
            }
            y += step * shown as f32 + if shown > 0 { 8.0 } else { 0.0 };
            if let Some(p) = &k.plan {
                Ask::plan(ui, cx, p, Rect::new(x, y, w, 50.0));
                y += 58.0;
            }
            let (say, rgb) = match &k.state {
                State::Busy if k.answer.is_empty() => (Some(tf("ask.busy", &[("name", k.provider.name())])), th.dim),
                State::Over(End::Cut) => (Some(t("ask.cut").into()), th.dim),
                State::Over(End::Refused) => (Some(t("ask.refused").into()), th.alarm),
                State::Over(End::Failed(e)) => (Some(if e.is_empty() { t("ask.failed").into() } else { e.clone() }), th.alarm),
                _ => (None, th.dim),
            };
            if let Some(s) = &say {
                y += ui.p.text_block(s, x, y, w, 3, 9.5, false, rgb, ui.a) + 8.0;
            }
            let cy = y + 14.0;
            let mut left = x;
            if k.busy() {
                left = chip(ui, left, cy, Some(Icon::Stop), t("ask.stop"), th.alarm, Do::Stop);
            } else {
                if !k.answer.is_empty() {
                    left = chip(ui, left, cy, Some(Icon::Clipboard), t(if self.copied { "clip.copied" } else { "ask.copy" }), c, Do::Copy);
                }
                left = chip(ui, left, cy, Some(Icon::Plus), t("ask.new"), c, Do::New);
            }
            if matches!(&k.state, State::Over(End::Failed(e)) if wants_key(cx, e)) {
                ui.pill_button(left, cy - 14.0, 28.0, Some(Icon::Gear), t("ask.add_key"), c, Action::Settings(Section::Ask));
            }
            h = y + 28.0 + 14.0 - (area.y - 12.0);
        }
        self.h = h.min(TALL);
    }

    fn act(&mut self, a: Action, cx: &mut Cx) -> Option<Outcome> {
        let what = match a {
            Action::Ask(d) => d,
            Action::Settings(s) => return Some(Outcome::Settings(s)),
            _ => return None,
        };
        self.fresh = true; // (a click on a button took the keyboard from the field)
        match what {
            Do::Wish(w) => {
                let text = self.text(cx);
                self.put = Some(String::new());
                cx.talk.ask(&text, w, cx.time);
            }
            Do::Copy => {
                self.copied = true;
                return Some(Outcome::Copy(cx.talk.answer.clone()));
            }
            Do::New => cx.talk.clear(),
            Do::Stop => cx.talk.halt(),
            Do::Speak => {
                cx.listening = true;
                return Some(Outcome::Listen);
            }
            Do::Save => {
                let p = cx.talk.plan.clone().filter(|_| !cx.talk.planned)?;
                cx.talk.planned = true;
                if p.event {
                    return Some(Outcome::AddEvent(p));
                }
                cx.tasks.save(cx.now, cx.time, None, &p.title, p.start, p.end);
            }
        }
        None
    }

    fn fields(&mut self, _cx: &Cx) -> Vec<&mut TextField> {
        vec![&mut self.field]
    }

    fn submitted(&mut self, cx: &mut Cx) -> Option<Outcome> {
        self.send(cx)
    }

    fn key(&mut self, _key: &Key, _m: ModifiersState, cx: &mut Cx) -> bool {
        cx.listening = false; // typing instead
        false
    }

    fn escaped(&mut self, _cx: &mut Cx) -> Option<Outcome> {
        Some(Outcome::Back)
    }

    fn wheel(&mut self, turns: f32) -> bool {
        self.scrolled += turns * 3.0;
        let by = self.scrolled.trunc();
        self.scrolled -= by;
        let most = self.lines.len().saturating_sub(LINES);
        self.from = self.from.saturating_add_signed(by as isize).min(most);
        true
    }

    fn left(&mut self, cx: &mut Cx) {
        self.fresh = true;
        cx.listening = false;
    }

    fn moving_parts(&self, _cx: &Cx, area: Rect) -> Vec<Rect> {
        vec![Rect::new(area.x + 30.0, area.y, area.w - 30.0, 50.0)]
    }

    fn frame_every(&self, _cx: &Cx) -> Option<Duration> {
        self.field.frame_every()
    }
}
