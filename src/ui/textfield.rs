//! A field to type in, on one line or several: caret, selection, words, undo, clipboard and
//! input methods. The page keeps it; the shell passes keys and the pointer on while it has
//! the keyboard (`focused`).

use std::time::{Duration, Instant};

use cosmic_text::{Action, AttrsList, Buffer, Change, Cursor, Edit, Editor, Metrics, Motion, Selection, Wrap};
use unicode_segmentation::UnicodeSegmentation;
use winit::keyboard::{Key, ModifiersState, NamedKey};

use super::access::{Field, Written};
use super::widgets::line_height;
use super::{Rect, Ui};
use crate::draw::{marked, pt, Align, TextEngine};

const SIZE: f32 = 10.5;
const PAD: (f32, f32) = (12.0, 7.0);
const BLINK: Duration = Duration::from_millis(500);
const DOUBLE_CLICK: Duration = Duration::from_millis(400);
const UNDO_KEPT: usize = 200;

/// The system's clipboard, or a stand-in for tests.
pub trait Clip {
    fn get(&mut self) -> Option<String>;
    fn set(&mut self, text: String);
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Typed {
    /// Not for a text field.
    No,
    Yes,
    /// Enter (in a field of several lines Shift+Enter is a new line).
    Submit,
    /// Esc.
    Leave,
}

struct Edited {
    change: Change,
    before: (Cursor, Selection),
    after: Cursor,
    /// Typed letters: more of them join this step.
    typing: bool,
}

pub struct TextField {
    ed: Editor<'static>,
    pub placeholder: String,
    multi: bool,
    /// It has the keyboard.
    pub focused: bool,
    /// For a password: only dots are shown, and nothing is copied out of it.
    pub hidden: bool,
    undo: Vec<Edited>,
    redo: Vec<Edited>,
    preedit: String,
    scroll: f32, // pixels, on one line
    /// Where it was drawn last, in the page's points, and the pixels in one of them.
    rect: Rect,
    caret: Rect,
    scale: f32,
    blink: Option<Instant>,
    click: Option<(Instant, f32, f32, u32)>,
    /// How large its letters are (points); and it has no box of its own, but lies on something.
    size: f32,
    bare: bool,
}

impl TextField {
    pub fn new(placeholder: &str, multi: bool) -> TextField {
        let mut buf = Buffer::new_empty(Metrics::new(14.0, 18.0));
        buf.set_wrap(if multi { Wrap::WordOrGlyph } else { Wrap::None });
        TextField {
            ed: Editor::new(buf),
            placeholder: placeholder.into(),
            multi,
            focused: false,
            hidden: false,
            undo: Vec::new(),
            redo: Vec::new(),
            preedit: String::new(),
            scroll: 0.0,
            rect: Rect::new(0.0, 0.0, 0.0, 0.0),
            caret: Rect::new(0.0, 0.0, 0.0, 0.0),
            scale: 1.0,
            blink: None,
            click: None,
            size: SIZE,
            bare: false,
        }
    }

    /// One line with letters of this size, straight on what is there already.
    pub fn bare(placeholder: &str, size: f32) -> TextField {
        TextField { size, bare: true, ..TextField::new(placeholder, false) }
    }

    /// The caret is behind the last letter, and nothing is marked.
    pub fn at_end(&self) -> bool {
        self.preedit.is_empty() && self.ed.selection() == Selection::None && self.ed.cursor().index == self.ed.with_buffer(|b| b.lines.last().map_or(0, |l| l.text().len()))
    }

    pub fn many_lines(&self) -> bool {
        self.multi
    }

    pub fn text(&self) -> String {
        self.ed.with_buffer(|b| b.lines.iter().map(|l| l.text()).collect::<Vec<_>>().join("\n"))
    }

    pub fn set_text(&mut self, text: &str, e: &mut TextEngine) {
        self.ready(e);
        let end = self.end();
        self.ed.set_selection(Selection::None);
        self.ed.delete_range(Cursor::new(0, 0), end);
        self.ed.set_cursor(Cursor::new(0, 0));
        self.put(text, e);
        self.undo.clear();
        self.redo.clear();
    }

    pub fn focus(&mut self, on: bool) {
        self.focused = on;
        self.blink = None;
        if !on {
            self.preedit.clear();
            self.ed.set_selection(Selection::None);
            self.click = None;
        }
    }

    pub fn contains(&self, x: f32, y: f32) -> bool {
        self.rect.contains(x, y)
    }

    /// The caret, for the window of an input method.
    pub fn caret(&self) -> Rect {
        self.caret
    }

    /// The caret blinks while it has the keyboard; else nothing moves.
    pub fn frame_every(&self) -> Option<Duration> {
        self.focused.then_some(BLINK)
    }

    /// An empty buffer has no line yet; the editor needs one.
    fn ready(&mut self, e: &mut TextEngine) {
        if self.ed.with_buffer(|b| b.lines.is_empty()) {
            let (fonts, attrs) = e.for_editing();
            self.ed.with_buffer_mut(|b| b.set_text("", &attrs, cosmic_text::Shaping::Advanced, None));
            self.ed.shape_as_needed(fonts, false);
        }
    }

    fn end(&self) -> Cursor {
        self.ed.with_buffer(|b| {
            let line = b.lines.len().saturating_sub(1);
            Cursor::new(line, b.lines.get(line).map_or(0, |l| l.text().len()))
        })
    }

    /// Insert at the caret, in place of what is selected.
    fn put(&mut self, text: &str, e: &mut TextEngine) {
        let text: String = text.replace("\r\n", "\n").chars()
            .map(|c| if matches!(c, '\n' | '\r') { if self.multi { '\n' } else { ' ' } } else { c })
            .filter(|c| !c.is_control() || matches!(c, '\n' | '\t'))
            .collect();
        let attrs = AttrsList::new(&e.for_editing().1);
        self.ed.insert_string(&text, Some(attrs));
    }

    /// Do something that changes the text, so that it can be undone.
    fn edit(&mut self, typing: bool, f: impl FnOnce(&mut Self)) {
        let before = (self.ed.cursor(), self.ed.selection());
        self.ed.start_change();
        f(self);
        let Some(change) = self.ed.finish_change().filter(|c| !c.items.is_empty()) else { return };
        let after = self.ed.cursor();
        self.redo.clear();
        if let Some(last) = self.undo.last_mut().filter(|l| typing && l.typing && l.after == before.0 && before.1 == Selection::None) {
            last.change.items.extend(change.items);
            last.after = after;
            return;
        }
        if self.undo.len() >= UNDO_KEPT {
            self.undo.remove(0);
        }
        self.undo.push(Edited { change, before, after, typing });
    }

    fn step_back(&mut self) {
        let Some(e) = self.undo.pop() else { return };
        let mut c = e.change.clone();
        c.reverse();
        self.ed.apply_change(&c);
        self.ed.set_cursor(e.before.0);
        self.ed.set_selection(e.before.1);
        self.redo.push(e);
    }

    fn step_forward(&mut self) {
        let Some(e) = self.redo.pop() else { return };
        self.ed.apply_change(&e.change);
        self.ed.set_cursor(e.after);
        self.ed.set_selection(Selection::None);
        self.undo.push(e);
    }

    fn go(&mut self, m: Motion, select: bool, e: &mut TextEngine) {
        let old = self.ed.selection();
        if !select {
            // the arrows leave a selection at its near end
            if let (Motion::Left | Motion::Right, Some((a, b))) = (m, self.ed.selection_bounds()) {
                if a != b {
                    self.ed.set_selection(Selection::None);
                    self.ed.set_cursor(if (m == Motion::Left) != self.runs_left() { a } else { b });
                    return;
                }
            }
            self.ed.set_selection(Selection::None);
        } else if old == Selection::None {
            self.ed.set_selection(Selection::Normal(self.ed.cursor()));
        } else if let Selection::Word(_) | Selection::Line(_) = old {
            // from here on by letters: keep what is selected now
            if let Some((a, b)) = self.ed.selection_bounds() {
                self.ed.set_selection(Selection::Normal(a));
                self.ed.set_cursor(b);
            }
        }
        self.ed.action(e.for_editing().0, Action::Motion(m));
        self.whole_letter(m);
        if let Selection::Normal(at) = self.ed.selection() {
            if (at.line, at.index) == (self.ed.cursor().line, self.ed.cursor().index) {
                self.ed.set_selection(Selection::None);
            }
        }
    }

    /// The caret's line runs from right to left.
    pub fn runs_left(&self) -> bool {
        let line = self.ed.cursor().line;
        self.ed.with_buffer(|b| b.layout_runs().find(|r| r.line_i == line).is_some_and(|r| r.rtl))
    }

    /// The caret never stops inside a letter made of several characters.
    fn whole_letter(&mut self, m: Motion) {
        let mut c = self.ed.cursor();
        let line = self.line(c.line);
        if line.grapheme_indices(true).any(|(i, _)| i == c.index) || c.index >= line.len() {
            return;
        }
        let back = matches!(m, Motion::Left | Motion::LeftWord) != self.runs_left();
        c.index = if back { before(&line, c.index) } else { after(&line, c.index) };
        self.ed.set_cursor(c);
    }

    fn line(&self, i: usize) -> String {
        self.ed.with_buffer(|b| b.lines.get(i).map(|l| l.text().to_string()).unwrap_or_default())
    }

    /// Backspace and Delete: what is selected, else one letter (or word).
    fn delete(&mut self, back: bool, word: bool, e: &mut TextEngine) {
        if self.ed.selection_bounds().is_some_and(|(a, b)| a != b) {
            self.edit(false, |f| {
                f.ed.delete_selection();
            });
            return;
        }
        self.ed.set_selection(Selection::None);
        let at = self.ed.cursor();
        let mut to = at;
        if word {
            self.ed.action(e.for_editing().0, Action::Motion(if back { Motion::PreviousWord } else { Motion::NextWord }));
            to = self.ed.cursor();
            self.ed.set_cursor(at);
        } else {
            let line = self.line(at.line);
            match back {
                true if at.index > 0 => to.index = before(&line, at.index),
                true if at.line > 0 => to = Cursor::new(at.line - 1, self.line(at.line - 1).len()),
                false if at.index < line.len() => to.index = after(&line, at.index),
                false if at.line < self.end().line => to = Cursor::new(at.line + 1, 0),
                _ => return,
            }
        }
        let (a, b) = if (to.line, to.index) < (at.line, at.index) { (to, at) } else { (at, to) };
        self.edit(false, |f| {
            f.ed.set_cursor(a);
            f.ed.delete_range(a, b);
        });
        // undoing puts the caret back where it was
        if let Some(l) = self.undo.last_mut() {
            l.before.0 = at;
        }
    }

    /// Text from the keyboard or an input method.
    pub fn insert(&mut self, text: &str, e: &mut TextEngine) {
        self.ready(e);
        self.preedit.clear();
        self.blink = None;
        let letters = !text.contains(char::is_whitespace);
        self.edit(letters, |f| f.put(text, e));
    }

    /// Text an input method is still working on: shown, but not part of the text yet.
    pub fn compose(&mut self, text: &str) {
        self.preedit = text.into();
        self.blink = None;
    }

    pub fn key(&mut self, key: &Key, text: Option<&str>, m: ModifiersState, clip: &mut dyn Clip, e: &mut TextEngine) -> Typed {
        self.ready(e);
        let (ctrl, alt, shift, cmd) = (m.control_key(), m.alt_key(), m.shift_key(), m.super_key());
        let main = ctrl && !alt; // Ctrl with Alt is AltGr on some keyboards
        self.blink = None;
        let Key::Named(named) = key else {
            if main {
                let Key::Character(c) = key else { return Typed::No };
                match (c.to_lowercase().as_str(), shift) {
                    ("a", _) => {
                        self.ed.set_selection(Selection::Normal(Cursor::new(0, 0)));
                        self.ed.set_cursor(self.end());
                    }
                    ("c" | "x", _) if self.hidden => {}
                    ("c", _) => {
                        if let Some(t) = self.ed.copy_selection().filter(|t| !t.is_empty()) {
                            clip.set(t);
                        }
                    }
                    ("x", _) => {
                        if let Some(t) = self.ed.copy_selection().filter(|t| !t.is_empty()) {
                            clip.set(t);
                            self.delete(true, false, e);
                        }
                    }
                    ("v", _) => {
                        if let Some(t) = clip.get() {
                            self.edit(false, |f| f.put(&t, e));
                        }
                    }
                    ("z", false) => self.step_back(),
                    ("z", true) | ("y", _) => self.step_forward(),
                    _ => return Typed::No,
                }
                return Typed::Yes;
            }
            if cmd || main {
                return Typed::No;
            }
            return match text.filter(|t| !t.is_empty() && !t.contains(char::is_control)) {
                Some(t) => {
                    self.insert(t, e);
                    Typed::Yes
                }
                None => Typed::No,
            };
        };
        // (where the words end is part of the secret)
        let ctrl = ctrl && !self.hidden;
        let motion = match named {
            NamedKey::ArrowLeft => if ctrl { Motion::LeftWord } else { Motion::Left },
            NamedKey::ArrowRight => if ctrl { Motion::RightWord } else { Motion::Right },
            NamedKey::ArrowUp if self.multi => Motion::Up,
            NamedKey::ArrowDown if self.multi => Motion::Down,
            NamedKey::ArrowUp => Motion::BufferStart,
            NamedKey::ArrowDown => Motion::BufferEnd,
            NamedKey::Home => if main { Motion::BufferStart } else { Motion::Home },
            NamedKey::End => if main { Motion::BufferEnd } else { Motion::End },
            NamedKey::Backspace | NamedKey::Delete => {
                self.delete(*named == NamedKey::Backspace, ctrl, e);
                return Typed::Yes;
            }
            NamedKey::Space if !main => {
                self.insert(" ", e);
                return Typed::Yes;
            }
            NamedKey::Enter if self.multi && shift => {
                self.edit(false, |f| f.put("\n", e));
                return Typed::Yes;
            }
            NamedKey::Enter => return Typed::Submit,
            NamedKey::Escape => return Typed::Leave,
            _ => return Typed::No,
        };
        self.go(motion, shift, e);
        Typed::Yes
    }

    /// Pixels in the text at (x, y), the page's points.
    fn inside(&self, x: f32, y: f32) -> (i32, i32) {
        let s = self.scale;
        (((x - self.rect.x - self.side()) * s + self.scroll) as i32, ((y - self.text_top()) * s) as i32)
    }

    fn text_top(&self) -> f32 {
        if self.multi { self.rect.y + PAD.1 } else { self.rect.y + (self.rect.h - line_height(self.size)) / 2.0 }
    }

    /// Do something with the picture of the text while the lines that need it begin with
    /// the mark of `draw::marked`. The text itself never has it.
    fn with_marks(&mut self, f: impl FnOnce(&mut Self)) {
        let lines: Vec<(usize, usize)> = self.ed.with_buffer(|b| {
            b.lines.iter().enumerate().map(|(i, l)| (i, marked(l.text()).len() - l.text().len())).filter(|(_, n)| *n > 0).collect()
        });
        if self.hidden {
            return self.with_dots(f);
        }
        if lines.is_empty() {
            return f(self);
        }
        let shift = |f: &mut Self, on: bool| {
            let to = |mut c: Cursor| {
                if let Some((_, n)) = lines.iter().find(|(i, _)| *i == c.line) {
                    c.index = if on { c.index + n } else { c.index.saturating_sub(*n) };
                }
                c
            };
            f.ed.set_cursor(to(f.ed.cursor()));
            f.ed.set_selection(match f.ed.selection() {
                Selection::None => Selection::None,
                Selection::Normal(c) => Selection::Normal(to(c)),
                Selection::Line(c) => Selection::Line(to(c)),
                Selection::Word(c) => Selection::Word(to(c)),
            });
        };
        let (cursor, selection) = (self.ed.cursor(), self.ed.selection());
        for (i, _) in &lines {
            let text = self.line(*i);
            let mark = &marked(&text)[..marked(&text).len() - text.len()];
            self.ed.insert_at(Cursor::new(*i, 0), mark, None);
        }
        self.ed.set_cursor(cursor);
        self.ed.set_selection(selection);
        shift(self, true);
        f(self);
        shift(self, false);
        for (i, n) in &lines {
            self.ed.delete_range(Cursor::new(*i, 0), Cursor::new(*i, *n));
        }
    }

    /// The same with a dot in place of every letter.
    fn with_dots(&mut self, f: impl FnOnce(&mut Self)) {
        const DOT: char = '•';
        let text = self.line(0);
        let starts: Vec<usize> = text.grapheme_indices(true).map(|(i, _)| i).chain([text.len()]).collect();
        let dot = |c: Cursor| Cursor::new(0, starts.partition_point(|s| *s < c.index) * DOT.len_utf8());
        let letter = |c: Cursor| Cursor::new(0, starts[(c.index / DOT.len_utf8()).min(starts.len() - 1)]);
        let place = |f: &mut Self, to: &dyn Fn(Cursor) -> Cursor| {
            f.ed.set_cursor(to(f.ed.cursor()));
            f.ed.set_selection(match f.ed.selection() {
                Selection::None => Selection::None,
                Selection::Normal(c) => Selection::Normal(to(c)),
                Selection::Line(c) => Selection::Line(to(c)),
                Selection::Word(c) => Selection::Word(to(c)),
            });
        };
        let put = |f: &mut Self, s: &str| {
            let (cursor, selection) = (f.ed.cursor(), f.ed.selection());
            f.ed.set_selection(Selection::None);
            f.ed.delete_range(Cursor::new(0, 0), f.end());
            f.ed.insert_at(Cursor::new(0, 0), s, None);
            f.ed.set_cursor(cursor);
            f.ed.set_selection(selection);
        };
        put(self, &DOT.to_string().repeat(starts.len() - 1));
        place(self, &dot);
        f(self);
        put(self, &text);
        place(self, &letter);
    }

    /// The button goes down on it: twice for a word, three times for a line.
    pub fn press(&mut self, x: f32, y: f32, shift: bool, now: Instant, e: &mut TextEngine) {
        self.ready(e);
        self.focused = true;
        self.blink = None;
        let count = match self.click {
            Some((t, px, py, n)) if now < t + DOUBLE_CLICK && (px - x).abs() < 4.0 && (py - y).abs() < 4.0 => n % 3 + 1,
            _ => 1,
        };
        self.click = Some((now, x, y, count));
        if self.hidden && count > 1 {
            // (the dots have no words)
            self.ed.set_selection(Selection::Normal(Cursor::new(0, 0)));
            self.ed.set_cursor(self.end());
            return;
        }
        let (x, y) = self.inside(x, y);
        let act = match count {
            2 => Action::DoubleClick { x, y },
            3 => Action::TripleClick { x, y },
            _ if shift => Action::Drag { x, y },
            _ => Action::Click { x, y },
        };
        self.with_marks(|f| {
            f.ed.shape_as_needed(e.for_editing().0, false);
            f.ed.action(e.for_editing().0, act);
        });
        self.whole_letter(Motion::Left);
    }

    /// The pointer moves with the button down.
    pub fn drag(&mut self, x: f32, y: f32, e: &mut TextEngine) {
        let (x, y) = self.inside(x, y);
        self.with_marks(|f| {
            f.ed.shape_as_needed(e.for_editing().0, false);
            f.ed.action(e.for_editing().0, Action::Drag { x, y });
        });
        self.whole_letter(Motion::Left);
        self.blink = None;
    }

    fn side(&self) -> f32 {
        if self.bare { 0.0 } else { PAD.0 }
    }

    /// Note where it is, and for those who listen what is in it.
    fn tell<A>(&self, ui: &mut Ui<A>, rect: Rect) {
        let place = |c: Cursor| (c.line, c.index);
        let written = ui.p.text.said.is_some().then(|| {
            let caret = place(self.ed.cursor());
            // (a word or a line that is selected has its caret at one end)
            let anchor = self.ed.selection_bounds().map(|(a, b)| if place(a) == caret { place(b) } else { place(a) });
            Written { text: self.text(), caret, anchor: anchor.unwrap_or(caret) }
        });
        ui.fields.push(Field {
            rect, name: if ui.of.is_empty() { self.placeholder.clone() } else { ui.of.clone() }, focused: self.focused, multi: self.multi, hidden: self.hidden,
            hits: ui.hits.len(), texts: ui.p.text.said.as_ref().map_or(0, Vec::len), written,
        });
    }

    pub fn draw<A>(&mut self, ui: &mut Ui<A>, r: Rect, now: Instant) {
        self.ready(ui.p.text);
        self.tell(ui, r);
        let s = ui.p.scale;
        (self.rect, self.scale) = (r, s);
        if !self.bare {
            ui.face(r, (r.h / 2.0).min(10.0), false, 1.0);
        }
        let side = self.side();
        let (w, h) = (r.w - 2.0 * side, if self.multi { r.h - 2.0 * PAD.1 } else { line_height(self.size) });
        let (x, y) = (r.x + side, self.text_top());

        let px = pt(self.size) * s;
        let metrics = Metrics::new(px, line_height(self.size) * s);
        let size = if self.multi { (Some(w * s), Some(h * s)) } else { (None, Some(h * s)) };
        self.ed.with_buffer_mut(|b| b.set_metrics_and_size(metrics, size.0, size.1));

        // text still being composed is only put in for the picture
        let real = (self.ed.cursor(), self.ed.selection());
        let composing = (!self.preedit.is_empty()).then(|| {
            let e = &mut *ui.p.text;
            self.ed.set_selection(Selection::None);
            let attrs = AttrsList::new(&e.for_editing().1);
            let end = self.ed.insert_at(real.0, &self.preedit, Some(attrs));
            self.ed.set_cursor(end);
            end
        });
        let hidden = self.hidden;
        self.with_marks(|f| f.picture(ui, (x, y, w, h), now, composing.map(|_| real.0).filter(|_| !hidden)));
        if let Some(end) = composing {
            self.ed.delete_range(real.0, end);
            self.ed.set_cursor(real.0);
            self.ed.set_selection(real.1);
        }
    }

    /// `composing`: where the text from an input method begins.
    fn picture<A>(&mut self, ui: &mut Ui<A>, (x, y, w, h): (f32, f32, f32, f32), now: Instant, composing: Option<Cursor>) {
        let (s, t) = (self.scale, *ui.theme);
        self.ed.shape_as_needed(ui.p.text.for_editing().0, false);

        // on one line the caret is always in view
        let caret = self.ed.cursor_position().unwrap_or((0, 0));
        if !self.multi {
            let (room, at) = (w * s, caret.0 as f32);
            let long = self.ed.with_buffer(|b| b.layout_runs().map(|r| r.line_w).fold(0.0, f32::max));
            self.scroll = self.scroll.clamp((at + 2.0 * s - room).max(0.0), at.max(0.0));
            self.scroll = self.scroll.min((long + 2.0 * s - room).max(0.0));
        }
        self.caret = Rect::new(x + (caret.0 as f32 - self.scroll) / s, y + caret.1 as f32 / s, if self.bare { 2.0 } else { 1.5 }, line_height(self.size));

        if self.text().is_empty() {
            ui.p.text(&self.placeholder, x, y, self.size, false, t.dim, ui.a, Some(w), Align::Left);
        }
        // (on glass that accent is nearly the text's own colour)
        let marked = crate::ui::theme::mark(&t);
        ui.p.editor(&mut self.ed, (x, y, w, h), self.scroll, t.text, marked, ui.a);
        if let Some(from) = composing {
            // a line under it
            let from = self.at(from);
            if from.1 == caret.1 {
                let (a, b) = (from.0.min(caret.0) as f32, from.0.max(caret.0) as f32);
                let left = (x + (a - self.scroll) / s).max(x);
                ui.p.round_rect(left, self.caret.y + self.caret.h - 2.0, (x + (b - self.scroll) / s - left).max(0.0), 1.0, 0.0, t.text, ui.a);
            }
        }
        if self.focused {
            let since = *self.blink.get_or_insert(now);
            let on = now.saturating_duration_since(since).as_millis() / BLINK.as_millis() % 2 == 0;
            let c = self.caret;
            if on && c.y + c.h <= y + h + 1.0 {
                let (rgb, r) = if self.bare { (t.accents.control, 1.0) } else { (t.text, 0.0) };
                ui.p.round_rect(c.x, c.y + 2.0, c.w, c.h - 4.0, r, rgb, ui.a);
            }
        }
    }

    /// Where a place in the text is, in pixels.
    fn at(&mut self, c: Cursor) -> (i32, i32) {
        let now = self.ed.cursor();
        self.ed.set_cursor(c);
        let at = self.ed.cursor_position().unwrap_or((0, 0));
        self.ed.set_cursor(now);
        at
    }
}

/// The start of the letter before `i`.
fn before(line: &str, i: usize) -> usize {
    line.grapheme_indices(true).map(|(at, _)| at).take_while(|at| *at < i).last().unwrap_or(0)
}

/// The end of the letter at `i`.
fn after(line: &str, i: usize) -> usize {
    line.grapheme_indices(true).map(|(at, g)| at + g.len()).find(|end| *end > i).unwrap_or(line.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Board(String);
    impl Clip for Board {
        fn get(&mut self) -> Option<String> {
            Some(self.0.clone())
        }
        fn set(&mut self, text: String) {
            self.0 = text;
        }
    }

    struct T {
        f: TextField,
        e: TextEngine,
        clip: Board,
    }

    const NONE: ModifiersState = ModifiersState::empty();
    const SHIFT: ModifiersState = ModifiersState::SHIFT;
    const MAIN: ModifiersState = ModifiersState::CONTROL;
    const WORD: ModifiersState = ModifiersState::CONTROL;

    impl T {
        fn new(multi: bool) -> T {
            T { f: TextField::new("", multi), e: TextEngine::new(), clip: Board::default() }
        }
        fn typed(&mut self, s: &str) -> &mut T {
            for c in s.graphemes(true) {
                assert_eq!(self.f.key(&Key::Character(c.into()), Some(c), NONE, &mut self.clip, &mut self.e), Typed::Yes);
            }
            self
        }
        fn key(&mut self, k: NamedKey, m: ModifiersState) -> &mut T {
            self.f.key(&Key::Named(k), None, m, &mut self.clip, &mut self.e);
            self
        }
        fn main(&mut self, c: &str, m: ModifiersState) -> &mut T {
            assert_eq!(self.f.key(&Key::Character(c.into()), Some(c), MAIN | m, &mut self.clip, &mut self.e), Typed::Yes);
            self
        }
        fn index(&self) -> usize {
            self.f.ed.cursor().index
        }
    }

    use NamedKey::{ArrowLeft as Left, ArrowRight as Right, Backspace, Delete, End, Enter, Home};

    #[test]
    fn moves_and_deletes_by_whole_letters() {
        // a family emoji, a flag, e with a combining accent
        for g in ["👩‍👩‍👧", "🇮🇩", "e\u{301}"] {
            let mut t = T::new(false);
            t.typed(&format!("a{g}b"));
            t.key(Left, NONE).key(Left, NONE);
            assert_eq!(t.index(), 1, "{g}");
            t.key(Right, NONE);
            assert_eq!(t.index(), 1 + g.len(), "{g}");
            t.key(Backspace, NONE);
            assert_eq!(t.f.text(), "ab", "{g}");
            t.main("z", NONE);
            t.key(Left, NONE).key(Delete, NONE);
            assert_eq!(t.f.text(), "ab", "{g}");
        }
    }

    #[test]
    fn arabic_runs_the_other_way() {
        let mut t = T::new(false);
        let word = "سلام";
        t.typed(word);
        assert_eq!(t.index(), word.len());
        t.key(Right, NONE); // to the right is back
        assert_eq!(t.index(), word.len() - 2);
        t.key(Left, NONE).key(Backspace, NONE);
        assert_eq!(t.f.text(), "سلا");
    }

    /// cosmic-text 0.19 loses the number at the beginning of such a line.
    #[test]
    fn a_number_before_arabic_is_drawn() {
        use tiny_skia::Pixmap;
        let ink = |s: &str, press: Option<f32>| {
            let mut t = T::new(false);
            t.typed(s);
            t.f.focus(false);
            let (mut pm, th) = (Pixmap::new(300, 40).unwrap(), crate::ui::theme::Theme::dark());
            let r = Rect::new(0.0, 0.0, 300.0, 40.0);
            let mut p = crate::draw::Painter::new(pm.as_mut(), 1.0, &mut t.e);
            t.f.draw(&mut Ui::<()>::new(&mut p, &th, 1.0, None), r, Instant::now());
            assert_eq!((t.f.text().as_str(), t.index()), (s, s.len()), "unchanged");
            if let Some(x) = press {
                t.f.press(x, 20.0, false, Instant::now(), &mut t.e);
            }
            let wide = (0..300).rev().find(|x| (12..28).any(|y| pm.pixel(*x, y).unwrap().red() > 150)).unwrap_or(0);
            (wide, t.index())
        };
        let (short, _) = ink("دقائق", None);
        let (long, at) = ink("57 دقائق", Some(290.0));
        assert!(long > short + 12, "{short} {long}");
        assert_eq!(at, 0, "the line begins at the right");
    }

    #[test]
    fn selection_and_clipboard() {
        let mut t = T::new(false);
        t.typed("one two three");
        t.key(Left, WORD | SHIFT).main("x", NONE);
        assert_eq!((t.f.text().as_str(), t.clip.0.as_str()), ("one two ", "three"));
        t.key(Home, NONE).main("v", NONE);
        assert_eq!(t.f.text(), "threeone two ");
        t.key(Home, SHIFT).typed("X");
        assert_eq!(t.f.text(), "Xone two ", "typing replaces the selection");
        t.main("a", NONE).main("c", NONE);
        assert_eq!(t.clip.0, "Xone two ");
        t.key(Left, NONE);
        assert_eq!(t.index(), 0, "an arrow leaves the selection at its end");
        t.main("a", NONE).key(Right, NONE);
        assert_eq!(t.index(), 9);
        t.key(Backspace, WORD);
        assert_eq!(t.f.text(), "Xone ");
        t.clip.0 = "a\r\nb\u{7}".into();
        t.main("a", NONE).main("v", NONE);
        assert_eq!(t.f.text(), "a b", "one line stays one line");
    }

    #[test]
    fn a_password_is_dots_and_stays_in_the_field() {
        let mut t = T::new(false);
        t.f.hidden = true;
        t.clip.0 = "before".into();
        t.typed("sé👩‍👩‍👧 x");
        let word = t.f.text();
        t.main("a", NONE).main("c", NONE).main("x", NONE);
        assert_eq!((t.clip.0.as_str(), t.f.text()), ("before", word.clone()));
        let (mut pm, th) = (tiny_skia::Pixmap::new(300, 40).unwrap(), crate::ui::theme::Theme::dark());
        let r = Rect::new(0.0, 0.0, 300.0, 40.0);
        let mut picture = |t: &mut T| {
            pm.fill(tiny_skia::Color::TRANSPARENT);
            let mut p = crate::draw::Painter::new(pm.as_mut(), 1.0, &mut t.e);
            t.f.draw(&mut Ui::<()>::new(&mut p, &th, 1.0, None), r, Instant::now());
            pm.data().to_vec()
        };
        t.key(End, NONE);
        let one = picture(&mut t);
        assert_eq!((t.f.text(), t.index()), (word.clone(), word.len()), "unchanged");
        let mut other = T::new(false);
        other.f.hidden = true;
        other.typed("12345");
        assert!(one == picture(&mut other), "only their number can be seen");
        t.f.hidden = false;
        assert!(one != picture(&mut t));
        // the pointer finds whole letters
        t.f.hidden = true;
        picture(&mut t);
        t.f.press(PAD.0 + 1.0, 20.0, false, Instant::now(), &mut t.e);
        assert_eq!(t.index(), 0);
        t.key(End, SHIFT).key(Backspace, NONE);
        assert_eq!(t.f.text(), "");
        t.key(Left, WORD).main("z", NONE);
        assert_eq!(t.f.text(), word);
        t.key(End, NONE).key(Backspace, WORD);
        assert_eq!(t.f.text(), "sé👩‍👩‍👧 ", "one letter, not a word");
    }

    #[test]
    fn undo_and_redo() {
        let mut t = T::new(false);
        t.typed("hello world");
        t.main("z", NONE);
        assert_eq!(t.f.text(), "hello ", "a word at a time");
        t.main("z", SHIFT);
        assert_eq!(t.f.text(), "hello world");
        t.main("a", NONE).typed("x");
        t.main("z", NONE);
        assert_eq!(t.f.text(), "hello world");
        t.typed("y"); // over the selection that came back
        assert_eq!(t.f.text(), "y");
        t.main("y", NONE);
        assert_eq!(t.f.text(), "y", "nothing to redo after typing");
        for _ in 0..9 {
            t.main("z", NONE);
        }
        assert_eq!(t.f.text(), "");
    }

    #[test]
    fn several_lines() {
        let mut t = T::new(true);
        t.typed("ab").key(Enter, SHIFT).typed("cd");
        assert_eq!(t.f.text(), "ab\ncd");
        t.key(NamedKey::ArrowUp, NONE).typed("X");
        assert_eq!(t.f.text(), "abX\ncd");
        t.key(End, MAIN).key(Home, NONE).key(Backspace, NONE);
        assert_eq!(t.f.text(), "abXcd");
        t.main("z", NONE);
        assert_eq!(t.f.text(), "abX\ncd");
        assert_eq!(t.f.key(&Key::Named(Enter), None, NONE, &mut t.clip, &mut t.e), Typed::Submit);
        assert_eq!(t.f.key(&Key::Named(NamedKey::Escape), None, NONE, &mut t.clip, &mut t.e), Typed::Leave);
    }

    #[test]
    fn other_shortcuts_type_nothing() {
        let mut t = T::new(false);
        assert_eq!(t.f.key(&Key::Character("q".into()), Some("q"), MAIN, &mut t.clip, &mut t.e), Typed::No);
        assert_eq!(t.f.key(&Key::Named(NamedKey::F5), None, NONE, &mut t.clip, &mut t.e), Typed::No);
        // AltGr
        t.f.key(&Key::Character("@".into()), Some("@"), ModifiersState::CONTROL | ModifiersState::ALT, &mut t.clip, &mut t.e);
        assert_eq!(t.f.text(), "@");
    }

    #[test]
    fn drawing_composing_and_the_pointer() {
        let mut t = T::new(false);
        let theme = crate::ui::theme::Theme::dark();
        let mut pm = tiny_skia::Pixmap::new(400, 100).unwrap();
        let now = Instant::now();
        let r = Rect::new(10.0, 10.0, 150.0, 34.0);
        t.typed("a long text that does not fit in here at all");
        t.f.focus(true);
        t.f.compose("にほん");
        {
            let mut p = crate::draw::Painter::new(pm.as_mut(), 2.0, &mut t.e);
            t.f.draw::<()>(&mut Ui::new(&mut p, &theme, 1.0, None), r, now);
        }
        assert_eq!(t.f.text(), "a long text that does not fit in here at all", "composing is not text yet");
        let c = t.f.caret();
        assert!(r.contains(c.x, c.y + 5.0) && c.x > 100.0, "the end is in view: {c:?}");
        for (i, px) in pm.pixels().iter().enumerate() {
            let (x, y) = ((i % 400) as f32 / 2.0, (i / 400) as f32 / 2.0);
            assert!(px.alpha() == 0 || r.contains(x, y), "outside at {x} {y}");
        }
        t.f.insert("日本", &mut t.e);
        assert!(t.f.text().ends_with("日本"));

        // the pointer: a click, a double click on a word, a drag
        t.f.set_text("one two", &mut t.e);
        let mut draw = |t: &mut T| {
            let mut p = crate::draw::Painter::new(pm.as_mut(), 1.0, &mut t.e);
            t.f.draw::<()>(&mut Ui::new(&mut p, &theme, 1.0, None), r, now);
        };
        draw(&mut t);
        t.f.press(r.x + 14.0, 27.0, false, now, &mut t.e);
        assert_eq!(t.index(), 0);
        t.f.press(r.x + 16.0, 27.0, false, now, &mut t.e);
        t.main("c", NONE);
        assert_eq!(t.clip.0, "one");
        t.f.press(r.x + 13.0, 27.0, false, now + Duration::from_secs(1), &mut t.e);
        t.f.drag(r.x + 149.0, 27.0, &mut t.e);
        t.main("c", NONE);
        assert_eq!(t.clip.0, "one two");
    }
}
