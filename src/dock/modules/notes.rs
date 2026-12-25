//! Notes in the Dock: a few of them, one at a time. A click opens one to write: `app/writing.rs` has
//! the field, since the Dock's window never has the keyboard.

use std::time::Instant;

use serde::{Deserialize, Serialize};

use super::tools::{self, Ask, Tools};
use crate::draw::{pt, Icon};
use crate::i18n::t;
use crate::pages::{Action, Cx};
use crate::ui::{Rect, Ui};
use crate::widgets::{Size, Widget};

const SIZE: f32 = 10.5;
const PAD: f32 = 18.0;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Note {
    pub id: u64,
    pub text: String,
}

#[derive(Default)]
pub struct State {
    /// Which one is shown.
    at: usize,
    /// Someone wants to delete it, and is asked once more.
    sure: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Do {
    Write,
    New,
    Turn(i32),
    /// Asks once more.
    Delete,
    Sure,
}

pub fn act(tools: &mut Tools, now: Instant, d: &Do) {
    let n = tools.saved().notes.len();
    let at = tools.notes.at.min(n.saturating_sub(1));
    (tools.notes.at, tools.notes.sure) = (at, *d == Do::Delete);
    match d {
        Do::Write if n > 0 => {
            let id = tools.saved().notes[at].id;
            tools.asks.push(Ask::Write(id));
        }
        Do::Write | Do::New => {
            let id = tools.change(now, |s| {
                // (one that was left empty is as good as a new one)
                s.notes.retain(|n| !n.text.trim().is_empty());
                let id = s.notes.iter().map(|n| n.id).max().unwrap_or(0) + 1;
                s.notes.push(Note { id, text: String::new() });
                id
            });
            tools.notes.at = tools.saved().notes.len() - 1;
            tools.asks.push(Ask::Write(id));
        }
        Do::Turn(by) if n > 0 => tools.notes.at = (at as i32 + by).rem_euclid(n as i32) as usize,
        Do::Sure if n > 0 => {
            tools.change(now, |s| s.notes.remove(at));
            tools.notes.at = at.min(n.saturating_sub(2));
        }
        _ => {}
    }
}

pub fn text(tools: &Tools, id: u64) -> Option<&str> {
    tools.saved().notes.iter().find(|n| n.id == id).map(|n| n.text.as_str())
}

/// Someone writes.
pub fn set(tools: &mut Tools, now: Instant, id: u64, text: String) {
    if self::text(tools, id).is_some_and(|old| old != text) {
        tools.change(now, |s| s.notes.iter_mut().filter(|n| n.id == id).for_each(|n| n.text = text.clone()));
    }
}

fn act_of(d: Do) -> Action {
    Action::Tool(tools::Do::Notes(d))
}

pub struct Card;

impl Widget for Card {
    fn draw(&mut self, ui: &mut Ui<Action>, cx: &Cx, r: Rect, _: Size) {
        let (th, all) = (*ui.theme, &cx.tools.saved().notes);
        let at = cx.tools.notes.at.min(all.len().saturating_sub(1));
        let foot = r.y + r.h - PAD - 14.0;
        ui.click(Rect::new(r.x, r.y, r.w, foot - 20.0 - r.y), t("widget.notes"), act_of(Do::Write));
        let written = all.get(at).map_or("", |n| n.text.as_str());
        let (text, c) = if written.trim().is_empty() { (t("widget.notes_hint"), th.dim) } else { (written, th.text) };
        let (mut y, end, line) = (r.y + PAD, foot - 24.0, pt(SIZE) * 1.3);
        for part in text.lines() {
            let room = ((end - y) / line) as usize;
            if room == 0 {
                break;
            }
            y += ui.p.text_block(part, r.x + PAD, y, r.w - 2.0 * PAD, room, SIZE, false, c, ui.a).max(line * 0.8);
        }
        let (x, right) = (r.x + PAD, r.x + r.w - PAD);
        if all.len() > 1 {
            ui.stepper(x, foot, 112.0, &format!("{} / {}", at + 1, all.len()), (t("notes.before"), Some(act_of(Do::Turn(-1)))), (t("notes.next"), Some(act_of(Do::Turn(1)))));
        }
        ui.icon_button(Icon::Plus, right - 14.0, foot, 28.0, Some(th.accents.control), t("notes.new"), Some(act_of(Do::New)));
        if cx.tools.notes.sure && !all.is_empty() {
            ui.tint_button(Rect::new(right - 34.0 - 104.0, foot - 14.0, 104.0, 28.0), t("notes.sure"), th.accents.calendar, act_of(Do::Sure));
        } else if !all.is_empty() {
            ui.icon_button(Icon::Close, right - 50.0, foot, 28.0, None, t("tasks.delete"), Some(act_of(Do::Delete)));
        }
    }

    fn looks(&self, cx: &Cx, _: Size) -> String {
        let (n, all) = (&cx.tools.notes, &cx.tools.saved().notes);
        format!("{} {} {} {:?}", n.at, n.sure, all.len(), all.get(n.at))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn written_turned_and_deleted() {
        let (mut t, now) = (Tools::default(), Instant::now());
        let texts = |t: &Tools| t.saved().notes.iter().map(|n| n.text.clone()).collect::<Vec<_>>().join(",");
        act(&mut t, now, &Do::Write);
        assert_eq!(t.asks, [Ask::Write(1)], "the first one is made by writing");
        set(&mut t, now, 1, "a".into());
        for s in ["b", "c"] {
            act(&mut t, now, &Do::New);
            let Some(Ask::Write(id)) = t.asks.last().cloned() else { panic!() };
            set(&mut t, now, id, s.into());
        }
        act(&mut t, now, &Do::New);
        act(&mut t, now, &Do::New);
        assert_eq!((texts(&t).as_str(), t.notes.at), ("a,b,c,", 3), "one empty note, not two");
        act(&mut t, now, &Do::Turn(1));
        act(&mut t, now, &Do::Turn(1));
        assert_eq!(t.notes.at, 1);
        act(&mut t, now, &Do::Delete);
        assert!(t.notes.sure && texts(&t) == "a,b,c,", "it asks first");
        act(&mut t, now, &Do::Turn(0));
        assert!(!t.notes.sure, "anything else is a no");
        act(&mut t, now, &Do::Sure);
        assert_eq!(texts(&t), "a,c,");
        set(&mut t, now, 2, "gone".into());
        assert_eq!((texts(&t).as_str(), text(&t, 2)), ("a,c,", None), "one that is gone stays away");
        for _ in 0..5 {
            act(&mut t, now, &Do::Sure);
        }
        assert_eq!(texts(&t), "");
    }
}
