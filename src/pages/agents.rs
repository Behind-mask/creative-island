//! What AI agents that write code are doing (`crate::agents`): how far each is, what it changes and runs, and what
//! one asks leave for, with all of it to read before saying yes.

use std::time::Duration;

use super::{Action, Cx, Outcome, Page, PageId};
use crate::agents::{does, tool_name, Ask, Change, Does, Kind, Session, State, Tool, Verdict, Went};
use crate::draw::{mmss, Align, Icon, Rgb, BLACK, WHITE};
use crate::i18n::{t, tf, tn};
use crate::ui::access::Is;
use crate::ui::theme::Theme;
use crate::ui::{away, Rect, Ui};

const SIZE: (f32, f32) = (690.0, 304.0);
const SIDE: f32 = 150.0;
const STAGE: f32 = 32.0;
const TABS: f32 = 26.0;
const STEP: f32 = 21.0;
const LINE: f32 = 15.0;
const SMALL: f32 = 9.0;
const CODE: f32 = 8.5;
/// The rows above and below the lines of a file.
const HEAD: f32 = 26.0;
/// Lines of a question in sight.
const SEEN: usize = 9;
/// Buttons under a question.
pub const BUTTON: f32 = 28.0;

#[derive(Clone, Debug, PartialEq)]
pub enum Do {
    Choose(String),
    Answer(u64, Verdict),
    /// Yes, and to the same command in the same folder from now on.
    Always(u64),
    /// More of what one asks leave for: so many lines on.
    Lines(i32),
    /// All it has done, one after the other, or the file it is at.
    Steps,
}

#[derive(Default)]
pub struct Agents {
    /// The session that was clicked; else the one where most goes on.
    chosen: Option<String>,
    steps: bool,
    from: usize,
    /// The question's lines as they fit, and for which and how wide that was made.
    lines: Vec<(Kind, String)>,
    of: Option<(u64, u32)>,
    /// Where something turns.
    spins: Vec<(f32, f32)>,
}

/// "Claude Code wants to run a command".
pub fn wants(tool: Tool, name: &str) -> String {
    let who = ("name", tool.name());
    match does(name) {
        Does::Runs => tf("agents.run", &[who]),
        Does::Changes => tf("agents.change", &[who]),
        _ => tf("agents.use", &[who, ("tool", &tool_name(name))]),
    }
}

/// Each session has a colour of its own.
fn tone(th: &Theme, s: &Session) -> Rgb {
    let a = &th.accents;
    [a.focus, a.control, a.shelf, a.tasks, a.music][s.number % 5]
}

/// A command, or lines of a change, one under the other from `y` on. They are as wide as they are: nothing is cut here
/// without a sign.
pub fn lines(ui: &mut Ui<Action>, lines: &[(Kind, String)], runs: bool, first: bool, x: f32, y: f32) {
    let th = *ui.theme;
    ui.mono(|ui| {
        for (i, (kind, text)) in lines.iter().enumerate() {
            let cy = y + LINE * (i as f32 + 0.5);
            let (sign, rgb) = match kind {
                Kind::Plain if runs && first && i == 0 => ("$", th.accents.tasks),
                Kind::Plain | Kind::Said => ("", th.text),
                Kind::Added => ("+", th.accents.tasks),
                Kind::Removed => ("−", th.accents.calendar),
            };
            ui.label(sign, x, cy, SMALL, true, rgb, None, Align::Left);
            // (it is not what will be done, and is not to look like it)
            let a = ui.a;
            ui.a *= if *kind == Kind::Said { 0.6 } else { 1.0 };
            ui.label(text, x + 14.0, cy, SMALL, false, th.text, None, Align::Left);
            ui.a = a;
        }
    });
}

/// The button for what is to be done next: as light as the letters.
fn light_button(ui: &mut Ui<Action>, r: Rect, label: &str, act: Action) {
    let th = *ui.theme;
    let (back, on) = if th.style.is_clear() { (th.level, th.on_level) } else { (th.text, if th.is_dark() { BLACK } else { WHITE }) };
    let plate = if ui.hovered(r) { away(back, on, 0.16) } else { back };
    ui.p.round_rect(r.x, r.y, r.w, r.h, r.h / 2.0, plate, ui.a);
    ui.label(label, r.x + r.w / 2.0, r.y + r.h / 2.0, 9.5, true, on, None, Align::Center);
    ui.click(r, label, act);
}

/// The answers to a question, in a row between `left` and `right`. `readable`: all of it is in sight, or can be.
pub fn answers(ui: &mut Ui<Action>, id: u64, always: bool, readable: bool, page: bool, (left, right): (f32, f32), cy: f32) {
    let th = *ui.theme;
    let answer = |v| Action::Agents(Do::Answer(id, v));
    let mut at = right;
    let mut place = |ui: &mut Ui<Action>, label: &str| {
        let w = (ui.p.text_width(label, 9.5, true) + 28.0).max(70.0);
        at -= w + 8.0;
        Rect::new(at + 8.0, cy - BUTTON / 2.0, w, BUTTON)
    };
    if readable {
        let r = place(ui, t("agents.allow"));
        light_button(ui, r, t("agents.allow"), answer(Verdict::Allow));
    } else if !page {
        let r = place(ui, t("notify.open"));
        light_button(ui, r, t("notify.open"), Action::GoTo(PageId::Agents));
    }
    let r = place(ui, t("agents.deny"));
    ui.button(r, t("agents.deny"), answer(Verdict::Deny));
    if page {
        let r = place(ui, t("agents.there"));
        ui.button(r, t("agents.there"), answer(Verdict::There));
    }
    if always && readable {
        let label = t("agents.always");
        let size = ui.fitting(label, 9.5, true, at - left);
        let w = ui.p.text_width(label, size, true);
        let r = Rect::new(left - 6.0, cy - BUTTON / 2.0, w + 12.0, BUTTON);
        let rgb = if ui.hovered(r) { th.text } else { th.dim };
        ui.label(label, left, cy, size, true, rgb, None, Align::Left);
        ui.click(r, label, Action::Agents(Do::Always(id)));
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Part {
    Word,
    Name,
    Text,
    Number,
    Remark,
}

/// A line of a program in parts, as far as one can tell without knowing its language.
fn parts(l: &str) -> Vec<(Part, &str)> {
    const NAMES: &str = " as async await break case class const continue def else enum export extends false finally fn for from func function if impl import in interface let match mod mut new None null package private pub public return self static struct super switch this throw trait true True False try type undefined use var void while with yield ";
    let mut out: Vec<(Part, &str)> = Vec::new();
    let mut rest = l;
    while let Some(c) = rest.chars().next() {
        let before_is_space = out.last().is_none_or(|(_, s)| s.ends_with(' '));
        let word = |c: char| c.is_alphanumeric() || c == '_';
        let (part, len) = if rest.starts_with("//") || c == '#' && before_is_space {
            (Part::Remark, rest.len())
        } else if matches!(c, '"' | '\'' | '`') {
            // (up to the same sign again; a lone one, as in "don't", is none)
            rest[1..].find(c).map_or((Part::Word, 1), |i| (Part::Text, i + 2))
        } else if word(c) {
            let len = rest.find(|c| !word(c)).unwrap_or(rest.len());
            let part = if c.is_ascii_digit() { Part::Number } else if NAMES.contains(&format!(" {} ", &rest[..len])) { Part::Name } else { Part::Word };
            (part, len)
        } else {
            (Part::Word, rest.find(|c| word(c) || matches!(c, '"' | '\'' | '`' | '/' | '#')).filter(|i| *i > 0).unwrap_or(c.len_utf8()))
        };
        out.push((part, &rest[..len]));
        rest = &rest[len..];
    }
    out
}

/// One line of a file, cut with a "…" where there is no more room.
fn code(ui: &mut Ui<Action>, kind: Kind, l: &str, x: f32, cy: f32, w: f32) {
    let th = *ui.theme;
    let one = ui.p.text_width("0", CODE, false);
    let fit = (w / one) as usize;
    let cut: String = if l.chars().count() > fit { l.chars().take(fit.saturating_sub(1)).chain(['…']).collect() } else { l.into() };
    match kind {
        // (other scripts are not to be taken apart: their letters belong together)
        Kind::Plain if l.is_ascii() => {
            let mut at = x;
            for (part, s) in parts(&cut) {
                let rgb = match part {
                    Part::Word => th.text,
                    Part::Name => th.accents.shelf,
                    Part::Text => th.accents.focus,
                    Part::Number => th.accents.water,
                    Part::Remark => th.dim,
                };
                if !s.trim().is_empty() {
                    ui.label(s.trim_start(), at + one * (s.len() - s.trim_start().len()) as f32, cy, CODE, false, rgb, None, Align::Left);
                }
                at += one * s.chars().count() as f32;
            }
        }
        _ => {
            let rgb = match kind {
                Kind::Added => th.accents.tasks,
                Kind::Removed => th.accents.calendar,
                _ => th.text,
            };
            let lead = cut.len() - cut.trim_start().len();
            let from = x + one * lead as f32;
            let tw = ui.label(cut.trim_start(), from, cy, CODE, false, rgb, None, Align::Left);
            if kind == Kind::Removed && tw > 0.0 {
                ui.p.round_rect(from, cy - 0.5, tw, 1.0, 0.0, rgb, 0.8 * ui.a);
            }
        }
    }
}

impl Agents {
    fn session<'a>(&self, cx: &'a Cx) -> Option<&'a Session> {
        cx.agents.sessions.iter().find(|s| Some(&s.id) == self.chosen.as_ref()).or(cx.agents.liveliest())
    }

    fn question(&mut self, ui: &mut Ui<Action>, a: &Ask, area: Rect) {
        let th = *ui.theme;
        let r = Rect::new(area.x, area.y + 42.0, area.w, SEEN as f32 * LINE + 14.0);
        let w = r.w - 66.0;
        if self.of != Some((a.id, w as u32)) {
            self.of = Some((a.id, w as u32));
            self.from = 0;
            self.lines.clear();
            for (kind, text) in &a.lines {
                // (letters are not to be cut anywhere: what is not seen could be what matters)
                self.lines.extend(ui.p.mono(|p| p.lines(text, w - 14.0, SMALL)).into_iter().map(|l| (*kind, l)));
            }
        }
        let last = self.lines.len().saturating_sub(SEEN);
        self.from = self.from.min(last);

        let rest = last - self.from;
        let hint = if !a.whole { t("agents.too_long").to_string() } else if rest > 0 { tn("agents.more", rest as u64) } else { String::new() };
        let size = ui.fitting(&hint, SMALL, true, area.w * 0.45);
        let hw = ui.label(&hint, area.x + area.w - 2.0, area.y + 10.0, size, true, th.accents.focus, None, Align::Right);
        let title = wants(a.tool, &a.name);
        let room = area.w - 34.0 - if hw > 0.0 { hw + 16.0 } else { 0.0 };
        ui.p.icon(Icon::Prompt, area.x + 2.0, area.y + 5.0, 20.0, th.accents.focus, ui.a);
        let size = ui.fitting(&title, 11.0, true, room);
        ui.label(&title, area.x + 32.0, area.y + 8.0, size, true, th.text, Some(room), Align::Left);
        ui.label(&a.place, area.x + 32.0, area.y + 25.0, SMALL, false, th.dim, Some(area.w - 34.0), Align::Left);

        ui.card(r, 14.0);
        let shown: Vec<_> = self.lines.iter().skip(self.from).take(SEEN).cloned().collect();
        lines(ui, &shown, does(&a.name) == Does::Runs, self.from == 0, r.x + 14.0, r.y + 7.0);
        if last > 0 {
            let x = r.x + r.w - 17.0;
            let go = |by: i32| Some(Action::Agents(Do::Lines(by)));
            ui.icon_button(Icon::ChevronUp, x, r.y + 20.0, 24.0, None, t("tasks.up"), if self.from > 0 { go(-(SEEN as i32)) } else { None });
            ui.icon_button(Icon::ChevronDown, x, r.y + r.h - 20.0, 24.0, None, t("tasks.down"), if self.from < last { go(SEEN as i32) } else { None });
        }
        answers(ui, a.id, a.always.is_some(), a.whole, true, (area.x + 6.0, area.x + area.w), area.y + area.h - BUTTON / 2.0);
    }

    /// Who it is, for how long it has worked, and how far it is.
    fn stages(&mut self, ui: &mut Ui<Action>, cx: &Cx, s: &Session, area: Rect) {
        let th = *ui.theme;
        ui.p.icon(Icon::Prompt, area.x + 2.0, area.y + 4.0, 22.0, tone(&th, s), ui.a);
        let place = if s.place.is_empty() { s.tool.name() } else { &s.place };
        ui.label(place, area.x + 34.0, area.y + 8.0, 11.0, true, th.text, Some(SIDE - 36.0), Align::Left);
        let time = s.time(cx.now);
        let sub = if time.is_zero() { s.tool.name().to_string() } else { format!("{} · {}", s.tool.name(), mmss(time.as_secs_f64())) };
        ui.name(&sub, area.x + 34.0, area.y + 25.0, 8.5, th.dim, SIDE - 36.0);
        let works = s.state == State::Working;
        for (i, key) in ["agents.read", "agents.edit", "agents.runs", "agents.finished"].into_iter().enumerate() {
            let r = Rect::new(area.x, area.y + 48.0 + STAGE * i as f32, SIDE - 6.0, STAGE - 4.0);
            let (cx, cy) = (r.x + 15.0, r.y + r.h / 2.0);
            let now = works && s.at.is_some_and(|d| d as usize == i);
            let been = if i == 3 { s.state == State::Done } else { s.been[i] };
            if now {
                ui.face(r, 11.0, false, 1.0);
                self.spins.push((cx, cy));
            } else if been {
                ui.p.icon(Icon::Done, cx - 8.0, cy - 8.0, 16.0, th.accents.tasks, ui.a);
            } else {
                ui.p.arc(cx, cy, 6.5, 0.0, 360.0, 1.4, th.dim, 0.5 * ui.a);
            }
            ui.label(t(key), r.x + 33.0, cy, 10.0, now, if now || been { th.text } else { th.dim }, Some(r.w - 38.0), Align::Left);
        }
    }

    /// Whose work is in sight, and a way to the others.
    fn tabs(&self, ui: &mut Ui<Action>, cx: &Cx, shown: &Session, r: Rect) {
        let th = *ui.theme;
        let cy = r.y + TABS / 2.0;
        ui.icon_button(Icon::Again, r.x + r.w - 13.0, cy, TABS, self.steps.then_some(th.accents.control), t("agents.steps"), Some(Action::Agents(Do::Steps)));
        // (beside it there is room for a ring: how much of the agent's limit is used)
        let end = r.x + r.w - 2.0 * (TABS + 8.0);
        let all = &cx.agents.sessions;
        let name = |s: &Session| if s.place.is_empty() { s.tool.name().to_string() } else { s.place.clone() };
        let wide = |ui: &mut Ui<Action>, s: &Session| ui.p.text_width(&name(s), SMALL, true).min(110.0) + 36.0;
        // the one in sight has a place in any case
        let own = wide(ui, shown);
        let (mut x, mut there) = (r.x, false);
        for s in all {
            let on = s.id == shown.id;
            let w = wide(ui, s);
            if x + w + if on || there { 0.0 } else { own + 6.0 } > end {
                continue;
            }
            there |= on;
            let b = Rect::new(x, r.y, w, TABS);
            if on || ui.hovered(b) {
                ui.face(b, TABS / 2.0, !on, 1.0);
            }
            ui.p.circle(x + 14.0, cy, 3.5, tone(&th, s), ui.a);
            ui.label(&name(s), x + 24.0, cy, SMALL, true, if on { th.text } else { th.dim }, Some(w - 34.0), Align::Left);
            let state = match s.state {
                State::Working => t("agents.working"),
                State::Done => t("agents.finished"),
                State::Ready => t("agents.ready"),
            };
            ui.click_is(b, &format!("{}, {}, {state}", name(s), s.tool.name()), Is::Choice(on), Action::Agents(Do::Choose(s.id.clone())));
            x += w + 6.0;
        }
    }

    /// The file it is at, with what it has changed there, and the last command.
    fn file(&mut self, ui: &mut Ui<Action>, s: &Session, c: &Change, r: Rect) {
        let th = *ui.theme;
        let (x, w) = (r.x + 14.0, r.w - 28.0);
        ui.p.circle(x + 3.0, r.y + HEAD / 2.0 + 1.0, 3.0, tone(&th, s), ui.a);
        ui.label(&c.file, x + 13.0, r.y + HEAD / 2.0 + 1.0, SMALL, true, th.text, Some(w - 16.0), Align::Left);
        ui.p.round_rect(r.x + 1.0, r.y + HEAD, r.w - 2.0, 1.0, 0.0, th.faint, 0.7 * ui.a);
        let command = s.command();
        let end = r.y + r.h - if command.is_some() { HEAD } else { 4.0 };
        ui.mono(|ui| {
            let fit = ((end - r.y - HEAD - 4.0) / LINE) as usize;
            for (i, (kind, n, l)) in c.lines.iter().take(fit).enumerate() {
                let cy = r.y + HEAD + 4.0 + LINE * (i as f32 + 0.5);
                let back = match kind {
                    Kind::Added => Some(th.accents.tasks),
                    Kind::Removed => Some(th.accents.calendar),
                    _ => None,
                };
                if let Some(rgb) = back {
                    ui.p.round_rect(r.x + 5.0, cy - LINE / 2.0, r.w - 10.0, LINE, 3.0, rgb, 0.14 * ui.a);
                }
                if let Some(n) = n {
                    ui.label(&n.to_string(), x + 22.0, cy, 8.0, false, th.dim, None, Align::Right);
                }
                code(ui, *kind, l, x + 32.0, cy, w - 32.0);
            }
        });
        let Some(step) = command else { return };
        ui.p.round_rect(r.x + 1.0, end, r.w - 2.0, 1.0, 0.0, th.faint, 0.7 * ui.a);
        let cy = end + HEAD / 2.0;
        let right = x + w;
        let mut room = w - 34.0;
        match step.went {
            Went::On => {
                self.spins.push((right - 7.0, cy));
                room -= ui.label(t("agents.running"), right - 22.0, cy, SMALL, true, th.text, None, Align::Right) + 4.0;
            }
            Went::Well => ui.p.icon(Icon::Check, right - 13.0, cy - 6.5, 13.0, th.accents.tasks, ui.a),
            Went::Badly => ui.p.icon(Icon::Close, right - 13.0, cy - 6.5, 13.0, th.accents.calendar, ui.a),
        }
        ui.mono(|ui| {
            ui.label("$", x, cy, CODE, true, th.accents.tasks, None, Align::Left);
            ui.label(&step.about, x + 12.0, cy, CODE, false, th.text, Some(room), Align::Left);
        });
    }

    /// What it was asked, and all it has done for it, or what it says in the end.
    fn told(&self, ui: &mut Ui<Action>, s: &Session, r: Rect) {
        let th = *ui.theme;
        let (x, w) = (r.x + 16.0, r.w - 32.0);
        let head = if s.prompt.is_empty() { s.tool.name() } else { &s.prompt };
        ui.label(head, x, r.y + 17.0, 10.0, true, th.text, Some(w), Align::Left);
        let top = r.y + 34.0;
        if !self.steps && s.state == State::Done && !s.said.is_empty() {
            ui.p.text_block(&s.said, x, top, w, 8, 9.5, false, th.text, ui.a);
            return;
        }
        let fit = ((r.h - 38.0) / STEP) as usize;
        for (i, step) in s.steps.iter().skip(s.steps.len().saturating_sub(fit)).enumerate() {
            let cy = top + STEP * (i as f32 + 0.5);
            let (icon, rgb) = match step.went {
                Went::On => (Icon::Play, th.accents.control),
                Went::Well => (Icon::Check, th.accents.tasks),
                Went::Badly => (Icon::Close, th.accents.calendar),
            };
            ui.p.icon(icon, x, cy - 6.0, 12.0, rgb, ui.a);
            let nw = ui.label(&step.name, x + 20.0, cy, SMALL, true, th.text, Some(w * 0.4), Align::Left);
            ui.mono(|ui| ui.label(&step.about, x + 28.0 + nw, cy, CODE, false, th.dim, Some(w - nw - 30.0), Align::Left));
        }
    }
}

impl Page for Agents {
    fn id(&self) -> PageId {
        PageId::Agents
    }

    fn size(&self, _cx: &Cx) -> (f32, f32) {
        SIZE
    }

    fn draw(&mut self, ui: &mut Ui<Action>, cx: &Cx, area: Rect) {
        self.spins.clear();
        if let Some(a) = cx.agents.front() {
            return self.question(ui, a, area);
        }
        self.of = None;
        let Some(s) = self.session(cx) else {
            return super::empty(ui, area, Icon::Prompt, ui.theme.accents.control, t("agents.none"), t("agents.none_hint"));
        };
        self.stages(ui, cx, s, area);
        let right = Rect::new(area.x + SIDE + 10.0, area.y, area.w - SIDE - 10.0, area.h);
        self.tabs(ui, cx, s, right);
        let r = Rect::new(right.x, right.y + TABS + 8.0, right.w, right.h - TABS - 8.0);
        ui.card(r, 16.0);
        match &s.change {
            Some(c) if !self.steps && (s.state != State::Done || s.said.is_empty()) => self.file(ui, s, c, r),
            _ => self.told(ui, s, r),
        }
    }

    fn act(&mut self, a: Action, _cx: &mut Cx) -> Option<Outcome> {
        match a {
            Action::Agents(Do::Choose(id)) => self.chosen = Some(id),
            Action::Agents(Do::Lines(by)) => self.from = self.from.saturating_add_signed(by as isize),
            Action::Agents(Do::Steps) => self.steps = !self.steps,
            _ => {}
        }
        None
    }

    fn scroll(&mut self, _at: (f32, f32), by: f32) -> Option<bool> {
        let last = self.lines.len().saturating_sub(SEEN);
        if self.of.is_none() || last == 0 {
            return None;
        }
        let to = self.from.saturating_add_signed((by / LINE).round() as isize).min(last);
        Some(std::mem::replace(&mut self.from, to) != to)
    }

    fn left(&mut self, _cx: &mut Cx) {
        *self = Agents::default();
    }

    /// Someone is reading what they are to allow.
    fn holds(&self, cx: &Cx) -> bool {
        cx.agents.front().is_some()
    }

    fn spinners(&self, _cx: &Cx) -> Vec<(f32, f32)> {
        self.spins.clone()
    }

    /// (The clock is the shell's: it goes on by the second in the pill, too.)
    fn frame_every(&self, cx: &Cx) -> Option<Duration> {
        (!self.spins.is_empty() && !cx.calm).then(|| Duration::from_millis(if cx.frugal { 100 } else { 33 }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn takes_a_line_apart() {
        use Part::*;
        assert_eq!(parts(r#"let a1 = "x y"; // 5"#), [(Name, "let"), (Word, " "), (Word, "a1"), (Word, " = "), (Text, "\"x y\""), (Word, "; "), (Remark, "// 5")]);
        assert_eq!(parts("don't 42 a/b"), [(Word, "don"), (Word, "'"), (Word, "t"), (Word, " "), (Number, "42"), (Word, " "), (Word, "a"), (Word, "/"), (Word, "b")]);
        for l in ["", "'", "é\"ü'", "#a", "////", "a #b", "\"\""] {
            assert_eq!(parts(l).iter().map(|p| p.1).collect::<String>(), l);
        }
    }
}
