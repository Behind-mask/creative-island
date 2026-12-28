//! The window with what was copied: a field to search it, which kinds to show, and the list. A click or
//! Enter pastes one. No windows here: `app/clips.rs` has that.

use std::sync::Arc;
use std::time::Instant;

use winit::keyboard::{Key, ModifiersState, NamedKey};

use crate::clipboard::{colour, Copied, History, Kind, Only};
use crate::draw::{Align, Icon, Painter, Rgb, TextEngine};
use crate::i18n::t;
use crate::search::view::{draw_key, field_theme, mark_of, Moves};
use crate::ui::textfield::{Clip, TextField, Typed};
use crate::ui::theme::{self, Theme};
use crate::ui::{hit_at, Hit, Rect, Ui};

pub const AROUND: f32 = 12.0;
const WIDE: f32 = 460.0;
const HIGH: f32 = 540.0;
/// Its window (points).
pub const SIZE: (f32, f32) = (WIDE + 2.0 * AROUND, HIGH + 2.0 * AROUND);
const PLATE: Rect = Rect { x: AROUND, y: AROUND, w: WIDE, h: HIGH };
/// The field; which kinds; and the line below the list.
const HEAD: f32 = 58.0;
const KINDS: f32 = 38.0;
const FOOT: f32 = 40.0;
const PAD: f32 = 10.0;
/// How high they are: one line, two, a picture; and what is between them.
const ONE: f32 = 42.0;
const TWO: f32 = 58.0;
const PICTURE: f32 = 92.0;
const GAP: f32 = 4.0;
/// So far one line of the wheel turns the list.
pub const LINE: f32 = 30.0;
const GLIDES: f32 = 34.0;
/// A place for a star and a cross at the right.
const BUTTONS: f32 = 62.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Act {
    Paste(u64),
    Keep(u64),
    Forget(u64),
    Only(Only),
    Clear,
    TurnOn,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Out {
    Close,
    /// Into the program that was in front.
    Paste(u64),
    /// Only into the clipboard.
    Copy(u64),
    Keep(u64, bool),
    Forget(u64),
    Clear,
    TurnOn,
}

/// One in the list, from its top.
struct Row {
    id: u64,
    y: f32,
    h: f32,
}

pub struct View {
    pub field: TextField,
    only: Only,
    rows: Vec<Row>,
    at: usize,
    /// Someone goes through the list with the arrow keys: then Delete is for that, not for the field.
    by_key: bool,
    /// Where the list goes, and is.
    to: f32,
    scroll: Moves,
    stepped: Option<Instant>,
    typed: String,
    on: bool,
    can_clear: bool,
    pointer: Option<(f32, f32)>,
    pressed: Option<Act>,
    hits: Vec<Hit<Act>>,
    /// What is behind the window, blurred, and the pixel where that begins; only glass wants it.
    pub glass: Option<(Arc<crate::glass::Sheet>, (i32, i32))>,
    pub dirty: bool,
}

/// The part of a text that is shown: a long one is not laid out for two lines of it.
fn beginning(text: &str) -> String {
    text.split_whitespace().take(40).collect::<Vec<_>>().join(" ").chars().take(200).collect()
}

impl View {
    pub fn new(h: &History, e: &mut TextEngine) -> View {
        let mut field = TextField::bare(t("clip.search"), 14.0);
        field.focus(true);
        let mut v = View {
            field, only: Only::All, rows: Vec::new(), at: 0, by_key: false, to: 0.0, scroll: Moves::default(), stepped: None, typed: String::new(),
            on: false, can_clear: false, pointer: None, pressed: None, hits: Vec::new(), glass: None, dirty: true,
        };
        v.look(h, e);
        v
    }

    /// See again what there is. The chosen one stays so, if it is still there.
    pub fn look(&mut self, h: &History, e: &mut TextEngine) {
        let typed = self.field.text();
        let same = typed == self.typed;
        let was = self.rows.get(self.at).map(|r| r.id).filter(|_| same && (self.by_key || self.at > 0));
        let mut y = 0.0;
        let room = WIDE - 2.0 * PAD - 50.0 - BUTTONS;
        let mut rows = Vec::new();
        for c in h.find(&typed, self.only) {
            let high = match c.kind {
                Kind::Picture => PICTURE,
                _ if e.width(&beginning(&c.text), 10.0, false) > room => TWO,
                _ => ONE,
            };
            rows.push(Row { id: c.id, y, h: high });
            y += high + GAP;
        }
        let near = self.at.min(rows.len().saturating_sub(1));
        self.at = match was {
            Some(id) => rows.iter().position(|r| r.id == id).unwrap_or(near),
            None => 0,
        };
        self.rows = rows;
        if !same {
            (self.to, self.scroll, self.by_key) = (0.0, Moves::default(), false);
        }
        self.to = self.to.clamp(0.0, self.furthest());
        (self.typed, self.on, self.can_clear, self.dirty) = (typed, h.on, h.can_clear(), true);
    }

    fn list(&self) -> Rect {
        let top = PLATE.y + HEAD + KINDS;
        Rect::new(PLATE.x + PAD, top, PLATE.w - 2.0 * PAD, PLATE.y + PLATE.h - FOOT - top)
    }

    fn furthest(&self) -> f32 {
        (self.rows.last().map_or(0.0, |r| r.y + r.h) + GAP - self.list().h).max(0.0)
    }

    pub fn plate(&self) -> Rect {
        PLATE
    }

    /// The chosen one comes in sight.
    fn follow(&mut self) {
        let high = self.list().h;
        if let Some(r) = self.rows.get(self.at) {
            self.to = self.to.clamp((r.y + r.h + GAP - high).min(r.y), r.y).clamp(0.0, self.furthest());
        }
    }

    fn choose(&mut self, i: usize) {
        (self.at, self.by_key) = (i, true);
        self.follow();
    }

    fn chosen(&self) -> Option<u64> {
        self.rows.get(self.at).map(|r| r.id)
    }

    fn show_only(&mut self, only: Only, h: &History, e: &mut TextEngine) {
        (self.only, self.at, self.by_key, self.to, self.scroll) = (only, 0, false, 0.0, Moves::default());
        self.look(h, e);
    }

    pub fn key(&mut self, key: &Key, text: Option<&str>, m: ModifiersState, clip: &mut dyn Clip, e: &mut TextEngine, h: &History) -> Option<Out> {
        self.dirty = true;
        let n = self.rows.len();
        match key {
            Key::Named(NamedKey::Escape) if !self.typed.is_empty() => {
                self.field.set_text("", e);
                self.look(h, e);
            }
            Key::Named(NamedKey::Escape) => return Some(Out::Close),
            Key::Named(NamedKey::Enter) if !self.on => return Some(Out::TurnOn),
            Key::Named(NamedKey::Enter) => return self.chosen().map(|id| if m.shift_key() { Out::Copy(id) } else { Out::Paste(id) }),
            Key::Named(NamedKey::ArrowDown) if n > 0 => self.choose((self.at + 1) % n),
            Key::Named(NamedKey::ArrowUp) if n > 0 => self.choose((self.at + n - 1) % n),
            Key::Named(NamedKey::PageDown) if n > 0 => self.choose((self.at + 6).min(n - 1)),
            Key::Named(NamedKey::PageUp) if n > 0 => self.choose(self.at.saturating_sub(6)),
            Key::Named(NamedKey::Tab) => {
                // (the next kind, or the one before)
                let all = Only::EACH.map(|k| k.0);
                let i = all.iter().position(|k| *k == self.only).unwrap_or(0) + if m.shift_key() { all.len() - 1 } else { 1 };
                self.show_only(all[i % all.len()], h, e);
            }
            Key::Named(NamedKey::Delete) if self.by_key => return self.chosen().map(Out::Forget),
            Key::Character(c) if m.control_key() && !m.alt_key() && c.eq_ignore_ascii_case("d") => return self.chosen().and_then(|id| h.get(id)).map(|c| Out::Keep(c.id, !c.kept)),
            _ => {
                if self.field.key(key, text, m, clip, e) == Typed::Leave {
                    return Some(Out::Close);
                }
                if self.field.text() != self.typed {
                    self.look(h, e);
                }
            }
        }
        None
    }

    /// Delete takes away what is chosen now, and no letter.
    pub fn deletes(&self) -> bool {
        self.by_key
    }

    /// Text from an input method.
    pub fn insert(&mut self, text: &str, e: &mut TextEngine, h: &History) {
        self.field.insert(text, e);
        self.look(h, e);
    }

    pub fn wheel(&mut self, lines: f32) {
        self.to = (self.to + lines * LINE).clamp(0.0, self.furthest());
        self.dirty = true;
    }

    fn act_at(&self) -> Option<Act> {
        let (x, y) = self.pointer?;
        hit_at(&self.hits, x, y).map(|h| h.action(x, y))
    }

    /// The pointer chooses only when it moves: what comes to lie under it does not.
    pub fn moved(&mut self, at: Option<(f32, f32)>) {
        let was = std::mem::replace(&mut self.pointer, at);
        self.dirty |= was != at;
        if was.is_some() && was != at {
            if let Some(Act::Paste(id) | Act::Keep(id) | Act::Forget(id)) = self.act_at() {
                if let Some(i) = self.rows.iter().position(|r| r.id == id).filter(|i| *i != self.at) {
                    (self.at, self.by_key) = (i, false);
                }
            }
        }
    }

    pub fn press(&mut self) {
        self.pressed = self.act_at();
    }

    pub fn release(&mut self, shift: bool, h: &History, e: &mut TextEngine) -> Option<Out> {
        // (something else may have come to lie there meanwhile)
        let act = self.pressed.take().filter(|a| self.act_at() == Some(*a))?;
        self.dirty = true;
        match act {
            Act::Paste(id) if shift => Some(Out::Copy(id)),
            Act::Paste(id) => Some(Out::Paste(id)),
            Act::Keep(id) => h.get(id).map(|c| Out::Keep(id, !c.kept)),
            Act::Forget(id) => Some(Out::Forget(id)),
            Act::Clear => Some(Out::Clear),
            Act::TurnOn => Some(Out::TurnOn),
            Act::Only(o) => {
                self.show_only(o, h, e);
                None
            }
        }
    }

    /// True: it moves, and is to be drawn again.
    pub fn step(&mut self, now: Instant, still: bool) -> bool {
        let dt = self.stepped.map_or(1.0 / 60.0, |t| (now - t).as_secs_f32()).clamp(0.001, 0.05);
        if still {
            let news = self.scroll.0 != self.to;
            self.scroll = Moves(self.to, 0.0);
            return news;
        }
        let moves = self.scroll.step(self.to, GLIDES, dt);
        self.stepped = moves.then_some(now);
        moves
    }

    pub fn draw(&mut self, p: &mut Painter, th: &Theme, now: Instant, h: &History) -> (f32, f32, f32, f32) {
        self.dirty = false;
        let m = PLATE;
        p.clear((0.0, 0.0, SIZE.0, SIZE.1));
        theme::liquid(p, th, (m.x, m.y, m.w, m.h), 26.0, self.glass.as_ref().map(|g| (&*g.0, g.1)));
        let mut ui = Ui::new(p, th, 1.0, self.pointer);
        ui.p.icon(Icon::Search, m.x + 20.0, m.y + 20.0, 18.0, th.dim, 1.0);
        let field = Rect::new(m.x + 48.0, m.y + 11.0, m.w - 68.0, HEAD - 22.0);
        self.field.draw(&mut Ui::<Act>::new(ui.p, &field_theme(th), 1.0, None), field, now);
        ui.p.round_rect(m.x + 1.0, m.y + HEAD - 4.0, m.w - 2.0, 1.0, 0.0, th.text, 0.08);
        let list = self.list();
        if !self.on {
            self.draw_off(&mut ui, m);
        } else {
            self.draw_kinds(&mut ui, m);
            if self.rows.is_empty() {
                self.draw_nothing(&mut ui, list, h);
            }
            ui.p.push_clip(list.x, list.y, list.w, list.h, 0.0);
            for (i, row) in self.rows.iter().enumerate() {
                let r = Rect::new(list.x, list.y + row.y - self.scroll.0, list.w, row.h);
                if r.y + r.h <= list.y || r.y >= list.y + list.h {
                    continue;
                }
                if let Some(c) = h.get(row.id) {
                    draw_row(&mut ui, c, r, i == self.at, list);
                }
            }
            ui.p.pop_clip();
            let (all, far) = (list.h + self.furthest(), self.furthest());
            if far > 0.0 {
                let long = (list.h * list.h / all).max(24.0);
                ui.p.round_rect(m.x + m.w - 7.0, list.y + (list.h - long) * (self.scroll.0 / far).clamp(0.0, 1.0), 3.0, long, 1.5, th.text, 0.25);
            }
            self.draw_foot(&mut ui, m);
        }
        self.hits = ui.hits;
        (0.0, 0.0, SIZE.0, SIZE.1)
    }

    fn draw_kinds(&self, ui: &mut Ui<Act>, m: Rect) {
        let (th, cy) = (*ui.theme, m.y + HEAD + KINDS / 2.0 - 2.0);
        // (in every language all of them are to be there)
        let room = m.w - 2.0 * PAD;
        let mut size = 9.0;
        let wide = |ui: &mut Ui<Act>, size: f32| -> Vec<f32> { Only::EACH.iter().map(|k| ui.p.text_width(t(k.1), size, true) + 16.0).collect() };
        let mut ws = wide(ui, size);
        while ws.iter().sum::<f32>() > room && size > 6.5 {
            size -= 0.25;
            ws = wide(ui, size);
        }
        let mut x = m.x + PAD;
        for ((only, name), w) in Only::EACH.into_iter().zip(ws) {
            let b = Rect::new(x, cy - 13.0, w, 26.0);
            let on = self.only == only;
            if on {
                let (fill, much, _) = mark_of(&th);
                ui.p.round_rect(b.x, b.y, b.w, b.h, 13.0, fill, if th.blocks.is_some() { much } else { much.max(0.12) });
            } else if ui.hovered(b) {
                ui.p.round_rect(b.x, b.y, b.w, b.h, 13.0, th.text, 0.06);
            }
            let c = if on { mark_of(&th).2.text } else { th.dim };
            ui.label(t(name), x + w / 2.0, cy, size, true, c, None, Align::Center);
            ui.click(b, t(name), Act::Only(only));
            x += w;
        }
    }

    fn draw_nothing(&self, ui: &mut Ui<Act>, r: Rect, h: &History) {
        let (th, mid, cy) = (*ui.theme, r.x + r.w / 2.0, r.y + r.h / 2.0 - 20.0);
        let (icon, s, hint) = if !self.typed.trim().is_empty() {
            (Icon::Search, "clip.not_found", "")
        } else if self.only == Only::Kept {
            (Icon::Star(false), "clip.kept", "clip.no_kept")
        } else if h.items.is_empty() {
            (Icon::Clipboard, "clip.none", "")
        } else {
            (Icon::Clipboard, "clip.not_found", "")
        };
        ui.p.icon(icon, mid - 17.0, cy - 34.0, 34.0, th.dim, 0.8);
        ui.label(t(s), mid, cy + 22.0, 12.0, true, th.text, Some(r.w - 40.0), Align::Center);
        if !hint.is_empty() {
            let size = ui.fitting(t(hint), 9.5, false, r.w - 40.0);
            ui.label(t(hint), mid, cy + 44.0, size, false, th.dim, Some(r.w - 40.0), Align::Center);
        }
    }

    fn draw_off(&self, ui: &mut Ui<Act>, m: Rect) {
        let (th, mid, cy) = (*ui.theme, m.x + m.w / 2.0, m.y + m.h / 2.0 - 30.0);
        ui.p.icon(Icon::Clipboard, mid - 19.0, cy - 40.0, 38.0, th.dim, 0.8);
        ui.label(t("clip.off"), mid, cy + 24.0, 13.0, true, th.text, Some(m.w - 60.0), Align::Center);
        for (i, l) in ui.p.wrapped(t("clip.off_hint"), m.w - 90.0, 4, 9.5).iter().enumerate() {
            ui.label(l, mid, cy + 48.0 + 15.0 * i as f32, 9.5, false, th.dim, None, Align::Center);
        }
        let w = ui.p.text_width(t("clip.turn_on"), 9.5, true) + 48.0;
        ui.filled_button(Rect::new(mid - w / 2.0, cy + 112.0, w, 36.0), t("clip.turn_on"), th.accents.shelf, Some(Act::TurnOn));
    }

    fn draw_foot(&self, ui: &mut Ui<Act>, m: Rect) {
        let (th, cy) = (*ui.theme, m.y + m.h - FOOT / 2.0);
        ui.p.round_rect(m.x + 1.0, m.y + m.h - FOOT, m.w - 2.0, 1.0, 0.0, th.text, 0.08);
        let mut right = m.x + m.w - 18.0;
        if !self.rows.is_empty() {
            right = draw_key(ui, "Enter", t("clip.paste"), right, cy, (th.text, th.dim));
            right = draw_key(ui, "Shift+Enter", t("clip.only_copy"), right, cy, (th.text, th.dim));
        }
        if self.can_clear {
            let w = ui.p.text_width(t("shelf.clear"), 9.0, true) + 24.0;
            let r = Rect::new(m.x + PAD, cy - 13.0, w, 26.0);
            if r.x + r.w < right {
                if ui.hovered(r) {
                    ui.p.round_rect(r.x, r.y, r.w, r.h, 13.0, th.text, 0.08);
                }
                ui.label(t("shelf.clear"), r.x + w / 2.0, cy, 9.0, true, th.dim, None, Align::Center);
                ui.click(r, t("shelf.clear"), Act::Clear);
            }
        }
    }
}

/// `list`: what of it can be seen.
fn draw_row(ui: &mut Ui<Act>, c: &Copied, r: Rect, chosen: bool, list: Rect) {
    let th = *ui.theme;
    let (fill, much, on) = mark_of(&th);
    let (text, dim) = if chosen { (on.text, on.dim) } else { (th.text, th.dim) };
    if chosen {
        ui.p.round_rect(r.x, r.y, r.w, r.h, 14.0, fill, much);
    }
    let (y, end) = (r.y.max(list.y), (r.y + r.h).min(list.y + list.h));
    let seen = |b: Rect| (b.y >= list.y - 6.0 && b.y + b.h <= list.y + list.h + 6.0).then_some(b);
    let cy = r.y + r.h / 2.0;
    let name = if let Some(p) = &c.picture {
        // all of it, however wide or high it is
        let (bw, bh) = (150.0, r.h - 14.0);
        let (pw, ph) = (p.small.width() as f32, p.small.height() as f32);
        let k = (bw / pw).min(bh / ph).min(1.0);
        let (w, h) = ((pw * k).max(2.0), (ph * k).max(2.0));
        ui.p.picture(&p.small, r.x + 10.0 + (bw - w) / 2.0, cy - h / 2.0, w, h, 7.0_f32.min(w / 2.0).min(h / 2.0), 1.0);
        let x = r.x + bw + 24.0;
        let room = r.x + r.w - BUTTONS - x;
        ui.label(t("clip.picture"), x, cy - 8.0, 10.0, true, text, Some(room), Align::Left);
        ui.label(&c.text, x, cy + 9.0, 8.5, false, dim, Some(room), Align::Left);
        format!("{}, {}", t("clip.picture"), c.text)
    } else {
        let s = beginning(&c.text);
        let mark = |plain: Rgb| if chosen && th.blocks.is_some() { on.text } else { plain };
        match (c.kind, colour(&c.text)) {
            (Kind::Colour, Some(is)) => {
                ui.p.circle(r.x + 23.0, cy, 11.0, dim, 1.0);
                ui.p.circle(r.x + 23.0, cy, 10.0, is, 1.0);
            }
            (Kind::Link, _) => ui.p.icon(Icon::Expand, r.x + 15.0, cy - 8.0, 16.0, mark(th.accents.control), 1.0),
            (Kind::Code, _) => _ = ui.label("{ }", r.x + 23.0, cy, 9.5, true, mark(th.accents.expense), None, Align::Center),
            _ => ui.p.icon(Icon::Clipboard, r.x + 15.0, cy - 8.0, 16.0, mark(th.accents.shelf), 1.0),
        }
        let w = r.w - 50.0 - BUTTONS;
        let two = r.h > ONE;
        ui.p.text_block(&s, r.x + 46.0, cy - if two { 17.0 } else { 8.5 }, w, if two { 2 } else { 1 }, 10.0, false, text, 1.0);
        s
    };
    ui.click(Rect::new(r.x, y, r.w, (end - y).max(0.0)), &name, Act::Paste(c.id));
    // (the star of a favourite is always there, the others only where someone looks)
    let cx = r.x + r.w - 44.0;
    if let Some(b) = seen(Rect::new(cx - 13.0, cy - 13.0, 26.0, 26.0)).filter(|_| chosen || c.kept) {
        ui.p.icon(Icon::Star(c.kept), cx - 7.5, cy - 7.5, 15.0, if c.kept { text } else { dim }, if ui.hovered(b) { 1.0 } else { 0.8 });
        ui.of(&name, |ui| ui.click(b, t(if c.kept { "clip.unkeep" } else { "clip.keep" }), Act::Keep(c.id)));
    }
    let cx = r.x + r.w - 18.0;
    if let Some(b) = seen(Rect::new(cx - 13.0, cy - 13.0, 26.0, 26.0)).filter(|_| chosen) {
        ui.p.icon(Icon::Close, cx - 6.0, cy - 6.0, 12.0, dim, if ui.hovered(b) { 1.0 } else { 0.75 });
        ui.of(&name, |ui| ui.click(b, t("calendar.remove"), Act::Forget(c.id)));
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use tiny_skia::Pixmap;

    use super::*;
    use crate::clipboard::Picture;
    use crate::i18n::{self, Lang};

    struct NoClip;
    impl Clip for NoClip {
        fn get(&mut self) -> Option<String> {
            None
        }
        fn set(&mut self, _: String) {}
    }

    struct Run {
        v: View,
        h: History,
        e: TextEngine,
    }

    const PLAIN: ModifiersState = ModifiersState::empty();

    fn picture(w: u32, h: u32, red: f32) -> Arc<Picture> {
        let mut pm = Pixmap::new(w, h).unwrap();
        let mut e = TextEngine::new();
        Painter::new(pm.as_mut(), 1.0, &mut e).gradient_rect(0.0, 0.0, w as f32, h as f32, 0.0, (red, 0.45, 0.7), (0.95, 0.75, 0.35), 1.0);
        Arc::new(Picture::of(pm.encode_png().unwrap()).unwrap())
    }

    impl Run {
        fn new(some: bool) -> Run {
            let (mut h, mut e) = (History::default(), TextEngine::new());
            h.turn(true);
            if some {
                for s in ["fn main() {\n    println!(\"hello\");\n}", "Thank you for your message. I will look at the plan this afternoon and write to you before the end of the day, so that we can begin on Monday.", "#ff8800"] {
                    h.add(s.into());
                }
                h.add_picture(picture(640, 400, 0.2));
                h.add("https://example.com/a/page?that=is&quite=long".into());
                h.add("Buy bread and milk".into());
                let id = h.items[3].id;
                assert!(h.keep(id, true));
            }
            Run { v: View::new(&h, &mut e), h, e }
        }

        fn key(&mut self, k: NamedKey, m: ModifiersState) -> Option<Out> {
            self.v.key(&Key::Named(k), None, m, &mut NoClip, &mut self.e, &self.h)
        }

        fn typed(&mut self, s: &str) {
            self.v.field.set_text(s, &mut self.e);
            self.v.look(&self.h, &mut self.e);
        }

        fn draw(&mut self, name: &str, th: &Theme) {
            self.v.step(Instant::now(), true);
            let mut pm = Pixmap::new(SIZE.0 as u32 * 2, SIZE.1 as u32 * 2).unwrap();
            self.v.draw(&mut Painter::new(pm.as_mut(), 2.0, &mut self.e), th, Instant::now(), &self.h);
            if let Some(d) = std::env::var_os("UI_GALLERY").map(PathBuf::from) {
                pm.save_png(d.join(format!("clips-{name}.png"))).unwrap();
            }
        }

        fn click(&mut self, label: &str) -> Option<Out> {
            self.draw("click", &Theme::dark());
            let r = self.v.hits.iter().find(|h| h.label == label || h.name() == label).unwrap_or_else(|| panic!("no {label}: {:?}", self.v.hits.iter().map(|h| h.name()).collect::<Vec<_>>())).rect;
            let p = (r.x + r.w / 2.0, r.y + r.h / 2.0);
            self.v.moved(Some((p.0 - 1.0, p.1)));
            self.v.moved(Some(p));
            self.v.press();
            self.v.release(false, &self.h, &mut self.e)
        }

        fn ids(&self) -> Vec<u64> {
            self.v.rows.iter().map(|r| r.id).collect()
        }
    }

    #[test]
    fn with_the_keys_alone() {
        let mut r = Run::new(true);
        let ids = r.ids();
        assert_eq!(ids, r.h.items.iter().map(|c| c.id).collect::<Vec<_>>(), "the latest first");
        assert_eq!(r.key(NamedKey::Enter, PLAIN), Some(Out::Paste(ids[0])), "Win+V and Enter: the last one");
        r.key(NamedKey::Delete, PLAIN);
        assert_eq!(r.ids().len(), 6, "that is for the field");
        r.key(NamedKey::ArrowDown, PLAIN);
        assert_eq!([r.key(NamedKey::Enter, PLAIN), r.key(NamedKey::Enter, ModifiersState::SHIFT)], [Some(Out::Paste(ids[1])), Some(Out::Copy(ids[1]))]);
        assert_eq!(r.key(NamedKey::Delete, PLAIN), Some(Out::Forget(ids[1])));
        r.h.remove(ids[1]);
        r.v.look(&r.h, &mut r.e);
        assert_eq!(r.v.chosen(), Some(ids[2]), "the next one, and not the first");
        for _ in 0..2 {
            r.key(NamedKey::ArrowUp, PLAIN);
            r.key(NamedKey::ArrowUp, PLAIN);
        }
        assert_eq!(r.v.at, 2, "round and round");
        // something is copied meanwhile: the chosen one stays so
        let was = r.v.chosen();
        r.h.add("new".into());
        r.v.look(&r.h, &mut r.e);
        assert_eq!((r.v.chosen(), r.v.at), (was, 3));
        // a favourite, and Esc: first what is typed, then the window
        assert_eq!(r.v.key(&Key::Character("d".into()), None, ModifiersState::CONTROL, &mut NoClip, &mut r.e, &r.h), Some(Out::Keep(was.unwrap(), !r.h.get(was.unwrap()).unwrap().kept)));
        r.typed("milk");
        assert_eq!((r.key(NamedKey::Escape, PLAIN), r.v.typed.as_str()), (None, ""));
        assert_eq!(r.key(NamedKey::Escape, PLAIN), Some(Out::Close));
    }

    #[test]
    fn found_and_sorted_by_kind() {
        let mut r = Run::new(true);
        for (s, n) in [("MILK bread", 1), ("example", 1), ("picture", 1), ("640", 1), ("nothing like it", 0), ("", 6)] {
            r.typed(s);
            assert_eq!(r.v.rows.len(), n, "{s}");
        }
        r.typed("nothing like it");
        assert_eq!(r.key(NamedKey::Enter, PLAIN), None, "there is nothing to paste");
        r.typed("");
        assert_eq!(r.click("Colours"), None);
        assert_eq!(r.v.rows.len(), 1);
        r.click("Favourites");
        assert_eq!(r.h.get(r.v.rows[0].id).unwrap().text, "#ff8800");
        r.v.show_only(Only::All, &r.h, &mut r.e);
        r.key(NamedKey::Tab, PLAIN);
        assert_eq!(r.v.only, Only::Kept);
        r.key(NamedKey::Tab, ModifiersState::SHIFT);
        r.key(NamedKey::Tab, ModifiersState::SHIFT);
        assert_eq!(r.v.only, Only::Of(Kind::Code));
    }

    #[test]
    fn with_the_pointer() {
        let mut r = Run::new(true);
        let ids = r.ids();
        assert_eq!(r.click("Buy bread and milk"), Some(Out::Paste(ids[0])));
        assert_eq!(r.click("Picture, 640 × 400"), Some(Out::Paste(ids[2])));
        // (now that one is chosen, and has a star and a cross)
        let star = r.v.hits.iter().position(|h| h.action(0.0, 0.0) == Act::Keep(ids[2]));
        r.draw("chosen", &Theme::dark());
        assert!(star.is_none() && r.v.hits.iter().any(|h| h.action(0.0, 0.0) == Act::Keep(ids[2])) && r.v.hits.iter().any(|h| h.action(0.0, 0.0) == Act::Forget(ids[2])));
        assert_eq!(r.click("Clear"), Some(Out::Clear));
        r.h.clear();
        r.v.look(&r.h, &mut r.e);
        assert_eq!((r.v.rows.len(), r.v.can_clear), (1, false), "the favourite stays");
        // it is off
        r.h.turn(false);
        r.v.look(&r.h, &mut r.e);
        assert_eq!([r.click("Turn on"), r.key(NamedKey::Enter, PLAIN)], [Some(Out::TurnOn), Some(Out::TurnOn)]);
    }

    /// The chosen one is always to be seen, and only what can be seen can be pressed.
    #[test]
    fn a_long_list() {
        let mut r = Run::new(false);
        for i in 0..30 {
            r.h.add(format!("line {i} {}", "word ".repeat(i)));
        }
        r.v.look(&r.h, &mut r.e);
        let l = r.v.list();
        for k in [NamedKey::ArrowDown, NamedKey::PageDown, NamedKey::PageDown, NamedKey::PageDown, NamedKey::ArrowUp, NamedKey::PageDown, NamedKey::PageDown, NamedKey::PageDown, NamedKey::ArrowDown, NamedKey::ArrowUp, NamedKey::PageUp] {
            r.key(k, PLAIN);
            r.draw("long", &Theme::dark());
            let row = &r.v.rows[r.v.at];
            assert!(row.y >= r.v.scroll.0 - 0.01 && row.y + row.h <= r.v.scroll.0 + l.h + 0.01, "{k:?}: {}", r.v.at);
            assert!(r.v.hits.iter().filter(|h| matches!(h.action(0.0, 0.0), Act::Paste(_))).all(|h| h.rect.y >= l.y && h.rect.y + h.rect.h <= l.y + l.h + 0.01));
        }
        r.v.wheel(-900.0);
        assert_eq!(r.v.to, 0.0);
        r.v.wheel(900.0);
        assert_eq!(r.v.to, r.v.furthest());
        r.typed("line 29");
        assert_eq!((r.v.to, r.v.rows.len()), (0.0, 1));
    }

    #[test]
    fn it_looks_like_this() {
        for (name, th) in theme::all() {
            let mut r = Run::new(true);
            r.key(NamedKey::ArrowDown, PLAIN);
            r.draw(name, &th);
        }
        let th = Theme::dark();
        let mut r = Run::new(false);
        r.draw("empty", &th);
        r.v.show_only(Only::Kept, &r.h, &mut r.e);
        r.draw("no-favourites", &th);
        r.h.turn(false);
        r.v.look(&r.h, &mut r.e);
        r.draw("off", &th);
    }

    /// The kinds fit side by side in every language, and what is below them, too.
    #[test]
    fn it_fits_in_every_language() {
        for l in Lang::ALL {
            i18n::choose(l.code());
            let mut r = Run::new(true);
            r.draw(&format!("lang-{l:?}"), &Theme::dark());
            let kinds: Vec<Rect> = r.v.hits.iter().filter(|h| matches!(h.action(0.0, 0.0), Act::Only(_))).map(|h| h.rect).collect();
            assert!(kinds.len() == 7 && kinds.iter().all(|k| k.x + k.w <= PLATE.x + PLATE.w - PAD + 0.5), "{l:?}: {:?}", kinds.last());
            assert!(r.v.hits.iter().any(|h| h.action(0.0, 0.0) == Act::Clear), "{l:?}");
        }
        i18n::choose("en");
    }
}
