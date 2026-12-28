//! Teleprompter: a text that scrolls by while someone reads it aloud. It lies at the top of the
//! screen, near the camera. `app/teleprompter.rs` has its window.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use winit::keyboard::{Key, ModifiersState, NamedKey};

use crate::draw::{pt, Align, Icon, Painter, TextEngine};
use crate::i18n::t;
use crate::store::Store;
use crate::ui::textfield::{Clip, TextField, Typed};
use crate::ui::theme::{self, Style, Theme};
use crate::ui::{hit_at, Hit, Rect, Ui};

/// The window (points).
pub const SIZE: (f32, f32) = (760.0, 330.0);
const AROUND: f32 = 6.0;
const PAD: f32 = 30.0;
/// The buttons at the bottom.
const BAR: f32 = 54.0;
/// Where one reads: so far down in the room for the text.
const READ: f32 = 0.36;
const SPEEDS: (f32, f32, f32) = (10.0, 200.0, 10.0); // from, to, step: points in a second
const SIZES: (f32, f32, f32) = (14.0, 44.0, 3.0);
const FRAME: Duration = Duration::from_millis(16);

/// What is kept: `teleprompter.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Script {
    pub text: String,
    pub speed: f32,
    pub size: f32,
    /// Where the window was put (pixels).
    pub at: Option<(i32, i32)>,
}

impl Default for Script {
    fn default() -> Self {
        Script { text: String::new(), speed: 40.0, size: 23.0, at: None }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Do {
    Play,
    Slower,
    Faster,
    Smaller,
    Larger,
    /// To the beginning.
    Again,
    /// Change the text, or be done with that.
    Write,
    Close,
}

/// What the plate depends on: the theme, pixels in a point, speed, size; it plays, is at the beginning,
/// has a text; and what is under the pointer.
type Back = ((Style, bool), f32, f32, f32, [bool; 3], Option<Rect>);

pub struct Prompter {
    pub file: Store<Script>,
    field: TextField,
    pub writes: bool,
    plays: bool,
    /// How far it has gone (points).
    gone: f32,
    last: Option<Instant>,
    /// The text in lines, for this size and width.
    lines: Vec<String>,
    made: Option<(f32, f32)>,
    /// The plate with the buttons, and what they looked like: it stays while the text runs.
    back: Option<(Back, Vec<u8>)>,
    /// What is behind the window, blurred, and the pixel where that begins; only glass wants it.
    glass: Option<(Arc<crate::glass::Sheet>, (i32, i32))>,
    pointer: Option<(f32, f32)>,
    pressed: Option<Rect>,
    hits: Vec<Hit<Do>>,
    pub dirty: bool,
    /// Pixels in a point, and what was drawn last.
    scale: f32,
    drawn: (i32, bool),
}

/// The theme for a sheet one writes on: one colour all over, so that the field on it has no box of its own.
pub fn written_on(th: &Theme) -> Theme {
    let c = crate::glass::tint(th).0;
    // (glass would lay its veil on the field)
    let mut one = Theme { style: Style::Matte, bg_top: c, bg_bottom: c, control: c, ..*th };
    if th.style == Style::Glass {
        // (what is marked there can be read)
        one.accents.control = theme::rgb(if th.is_dark() { 0x94979D } else { 0x5A5E68 });
    }
    one
}

/// Such a sheet; solid also in the glass theme.
fn write_plate(p: &mut Painter, th: &Theme, r: Rect, round: f32) {
    let c = written_on(th).bg_top;
    p.plate(r.x, r.y, r.w, r.h, round, (c, c), 1.0, (th.edge, if th.style == Style::Glass { 0.0 } else { th.edge_alpha }));
    if th.style == Style::Glass {
        theme::rim(p, th, (r.x, r.y, r.w, r.h), round);
    }
}

fn line_high(size: f32) -> f32 {
    pt(size) * 1.36
}

fn step(v: f32, (from, to, by): (f32, f32, f32), up: bool) -> f32 {
    (v + if up { by } else { -by }).clamp(from, to)
}

impl Prompter {
    pub fn new(file: Store<Script>, e: &mut TextEngine) -> Prompter {
        let mut field = TextField::new(t("teleprompter.hint"), true);
        field.set_text(&file.get().text, e);
        let writes = file.get().text.trim().is_empty();
        field.focus(writes);
        Prompter { file, field, writes, plays: false, gone: 0.0, last: None, lines: Vec::new(), made: None, back: None, glass: None, pointer: None, pressed: None, hits: Vec::new(), dirty: true, scale: 1.0, drawn: (0, false) }
    }

    pub fn set_glass(&mut self, g: Option<(Arc<crate::glass::Sheet>, (i32, i32))>) {
        if g.is_some() || self.glass.is_some() {
            (self.glass, self.back, self.dirty) = (g, None, true);
        }
    }

    /// The part of the window that is its own.
    pub fn plate() -> Rect {
        Rect::new(AROUND, AROUND, SIZE.0 - 2.0 * AROUND, SIZE.1 - 2.0 * AROUND)
    }

    fn room() -> Rect {
        let p = Self::plate();
        Rect::new(p.x + PAD, p.y + 14.0, p.w - 2.0 * PAD, p.h - BAR - 18.0)
    }

    /// (a file may hold anything)
    fn size(&self) -> f32 {
        self.file.get().size.clamp(SIZES.0, SIZES.1)
    }

    fn speed(&self) -> f32 {
        self.file.get().speed.clamp(SPEEDS.0, SPEEDS.1)
    }

    fn end(&self) -> f32 {
        self.lines.len() as f32 * line_high(self.size())
    }

    /// How far it is on the screen; and in what a frame differs from the one before.
    fn pixel(&self) -> (i32, bool) {
        ((self.gone * self.scale).round() as i32, self.plays)
    }

    /// Go on scrolling. Returns when to be called again.
    pub fn step(&mut self, now: Instant) -> Option<Instant> {
        if !self.plays {
            self.last = None;
            let every = self.field.frame_every().filter(|_| self.writes)?;
            self.dirty = true;
            return Some(now + every);
        }
        let passed = self.last.replace(now).map_or(0.0, |t| now.saturating_duration_since(t).as_secs_f32().min(0.25));
        self.gone += passed * self.speed();
        // (nobody knows how long it is before it was drawn)
        if self.made.is_some() && self.gone >= self.end() {
            (self.gone, self.plays) = (self.end(), false);
        }
        // (slowly, it does not go on by a pixel with each of them)
        self.dirty |= self.pixel() != self.drawn;
        Some(now + FRAME)
    }

    /// False: it is to be closed.
    pub fn act(&mut self, what: Do, now: Instant) -> bool {
        self.dirty = true;
        match what {
            Do::Play => {
                if !self.plays && self.gone >= self.end() {
                    self.gone = 0.0;
                }
                self.plays = !self.plays && !self.file.get().text.trim().is_empty();
                if self.plays && self.writes {
                    self.writing(false);
                }
            }
            Do::Slower | Do::Faster => {
                let v = step(self.speed(), SPEEDS, what == Do::Faster);
                self.file.change(now, |s| s.speed = v);
            }
            Do::Smaller | Do::Larger => {
                let (old, v) = (self.size(), step(self.size(), SIZES, what == Do::Larger));
                self.file.change(now, |s| s.size = v);
                // (about the same words stay where one reads: there are more lines now, and higher ones)
                self.gone *= (v / old).powi(2);
            }
            Do::Again => self.gone = 0.0,
            Do::Write => {
                self.plays = false;
                self.writing(!self.writes);
            }
            Do::Close => return false,
        }
        true
    }

    fn writing(&mut self, on: bool) {
        self.writes = on;
        self.field.focus(on);
        self.made = None;
    }

    fn roll(&mut self, by: f32) {
        self.gone = (self.gone + by).clamp(0.0, self.end());
        self.dirty = true;
    }

    /// The wheel, in lines: down is forward.
    pub fn wheel(&mut self, by: f32) {
        if !self.writes {
            self.roll(by * line_high(self.size()));
        }
    }

    pub fn key(&mut self, key: &Key, text: Option<&str>, m: ModifiersState, now: Instant, clip: &mut dyn Clip, e: &mut TextEngine) -> bool {
        self.dirty = true;
        if self.writes {
            if *key == Key::Named(NamedKey::Enter) {
                self.field.insert("\n", e);
            } else if self.field.key(key, text, m, clip, e) == Typed::Leave {
                return self.act(Do::Write, now);
            }
            self.written(now);
            return true;
        }
        let line = line_high(self.size());
        match key {
            Key::Named(NamedKey::Space | NamedKey::Enter) => return self.act(Do::Play, now),
            Key::Named(NamedKey::ArrowUp) => return self.act(Do::Faster, now),
            Key::Named(NamedKey::ArrowDown) => return self.act(Do::Slower, now),
            Key::Named(NamedKey::ArrowLeft | NamedKey::PageUp) => self.roll(-3.0 * line),
            Key::Named(NamedKey::ArrowRight | NamedKey::PageDown) => self.roll(3.0 * line),
            Key::Named(NamedKey::Home) => return self.act(Do::Again, now),
            Key::Named(NamedKey::Escape) => return self.act(Do::Close, now),
            Key::Character(c) if matches!(c.as_str(), "+" | "=") => return self.act(Do::Larger, now),
            Key::Character(c) if c.as_str() == "-" => return self.act(Do::Smaller, now),
            _ => {}
        }
        true
    }

    /// Text from an input method.
    pub fn input_method(&mut self, text: &str, finished: bool, now: Instant, e: &mut TextEngine) {
        if self.writes {
            if finished { self.field.insert(text, e) } else { self.field.compose(text) }
            self.written(now);
            self.dirty = true;
        }
    }

    fn written(&mut self, now: Instant) {
        let text = self.field.text();
        if text != self.file.get().text {
            self.file.change(now, |s| s.text = text);
        }
    }

    /// The caret, while someone writes.
    pub fn caret(&self) -> Option<Rect> {
        self.writes.then(|| self.field.caret())
    }

    pub fn moved(&mut self, at: Option<(f32, f32)>, held: bool, e: &mut TextEngine) {
        let over = |at: Option<(f32, f32)>, hits: &[Hit<Do>]| at.and_then(|(x, y)| hit_at(hits, x, y)).map(|h| h.rect);
        self.dirty |= over(at, &self.hits) != over(self.pointer, &self.hits);
        self.pointer = at;
        if let Some((x, y)) = at.filter(|_| held && self.writes && self.pressed.is_none()) {
            self.field.drag(x, y, e);
            self.dirty = true;
        }
    }

    /// True: nothing is there, so the window can be moved by it.
    pub fn press(&mut self, shift: bool, now: Instant, e: &mut TextEngine) -> bool {
        let Some((x, y)) = self.pointer else { return false };
        self.pressed = hit_at(&self.hits, x, y).map(|h| h.rect);
        if self.pressed.is_some() {
            return false;
        }
        if self.writes && self.field.contains(x, y) {
            self.field.press(x, y, shift, now, e);
            self.dirty = true;
            return false;
        }
        true
    }

    pub fn release(&mut self) -> Option<Do> {
        let was = self.pressed.take()?;
        let (x, y) = self.pointer?;
        hit_at(&self.hits, x, y).filter(|h| h.rect == was).map(|h| h.action(x, y))
    }

    pub fn draw(&mut self, p: &mut Painter, th: &Theme, now: Instant) {
        self.dirty = false;
        self.scale = p.scale;
        let (r, room) = (Self::plate(), Self::room());
        let over = self.pointer.and_then(|(x, y)| hit_at(&self.hits, x, y)).map(|h| h.rect);
        let s = self.file.get();
        let clear = th.style == Style::Glass && self.glass.is_some();
        let looks = (th.key(), p.scale, s.speed, s.size, [self.plays, self.gone > 0.0, s.text.trim().is_empty()], over);
        let kept = self.back.as_ref().filter(|b| !self.writes && b.0 == looks);
        if !kept.is_some_and(|b| p.put_back(&b.1)) {
            p.clear((0.0, 0.0, SIZE.0, SIZE.1));
            if self.writes && !clear {
                write_plate(p, th, r, 24.0);
            } else {
                theme::liquid(p, th, (r.x, r.y, r.w, r.h), 24.0, self.glass.as_ref().map(|g| (&*g.0, g.1)));
            }
            self.buttons(p, th, r);
            self.back = (!self.writes).then(|| (looks, p.copy()));
        }
        let size = self.size();
        if self.writes {
            let one = if clear { *th } else { written_on(th) };
            let mut ui = Ui::<Do>::new(p, &one, 1.0, self.pointer);
            self.field.draw(&mut ui, Rect::new(r.x + 14.0, room.y, r.w - 28.0, room.h), now);
        } else {
            if self.made != Some((size, room.w)) {
                self.made = Some((size, room.w));
                self.lines = self.file.get().text.lines().flat_map(|l| if l.trim().is_empty() { vec![String::new()] } else { p.wrapped(l, room.w, usize::MAX, size) }).collect();
                self.gone = self.gone.min(self.end());
            }
            let (line, read) = (line_high(size), room.y + room.h * READ);
            let first = ((self.gone - read + room.y) / line).floor().max(0.0) as usize;
            for (i, text) in self.lines.iter().enumerate().skip(first) {
                let cy = read + line * (i as f32 + 0.5) - self.gone;
                if cy > room.y + room.h {
                    break;
                }
                // (it comes and goes softly, where one does not read)
                let edge = ((cy - room.y) / line).min((room.y + room.h - cy) / line);
                let a = edge.clamp(0.0, 1.0) * if cy < read - line * 0.6 { 0.45 } else { 1.0 };
                p.text(text, room.x + room.w / 2.0, cy - line / 2.0, size, false, th.text, a, None, Align::Center);
            }
            for (x, d) in [(r.x + 9.0, 1.0), (r.x + r.w - 9.0, -1.0)] {
                let y = read + line / 2.0;
                p.polyline(&[(x, y - 7.0), (x + 7.0 * d, y), (x, y + 7.0)], 2.6, th.accents.focus, 0.95);
            }
        }
        self.drawn = self.pixel();
    }

    fn buttons(&mut self, p: &mut Painter, th: &Theme, r: Rect) {
        let mut ui = Ui::new(p, th, 1.0, self.pointer);
        let cy = r.y + r.h - BAR / 2.0;
        let (now, all) = (self.file.get(), !self.file.get().text.trim().is_empty());
        let play = if self.plays { (Icon::Pause, t("timer.pause")) } else { (Icon::Play, t("timer.start")) };
        let mid = r.x + r.w / 2.0;
        // (what matters most stands on a block in the colour theme)
        match th.blocks.map(|b| b.control).filter(|_| all) {
            Some(b) => {
                let r = Rect::new(mid - 20.0, cy - 20.0, 40.0, 40.0);
                ui.p.circle(mid, cy, 20.0, b.fill, if ui.hovered(r) { 0.88 } else { 1.0 });
                ui.p.icon(play.0, mid - 10.0, cy - 10.0, 20.0, b.text, 1.0);
                ui.click(r, play.1, Do::Play);
            }
            None => ui.icon_button(play.0, mid, cy, 40.0, None, play.1, all.then_some(Do::Play)),
        }
        ui.icon_button(Icon::Previous, mid - 48.0, cy, 32.0, None, t("teleprompter.again"), (self.gone > 0.0).then_some(Do::Again));
        ui.icon_button(if self.writes { Icon::Check } else { Icon::Pen }, mid + 48.0, cy, 32.0, None, t(if self.writes { "done" } else { "teleprompter.write" }), Some(Do::Write));
        let number = |ui: &mut Ui<Do>, x: f32, name: &str, value: String, (less, can_less): (Do, bool), (more, can_more): (Do, bool)| {
            ui.icon_button(Icon::ChevronLeft, x, cy, 28.0, None, &format!("{name} -"), can_less.then_some(less));
            ui.small(&value, x + 48.0, cy - 7.0, 10.5, ui.theme.text, 62.0);
            ui.small(name, x + 48.0, cy + 9.0, 8.0, ui.theme.dim, 64.0);
            ui.icon_button(Icon::ChevronRight, x + 96.0, cy, 28.0, None, &format!("{name} +"), can_more.then_some(more));
        };
        let (speed, size) = (now.speed.clamp(SPEEDS.0, SPEEDS.1), now.size.clamp(SIZES.0, SIZES.1));
        number(&mut ui, r.x + 34.0, t("teleprompter.speed"), format!("{}", speed.round()), (Do::Slower, speed > SPEEDS.0), (Do::Faster, speed < SPEEDS.1));
        number(&mut ui, r.x + 164.0, t("teleprompter.size"), format!("{}", size.round()), (Do::Smaller, size > SIZES.0), (Do::Larger, size < SIZES.1));
        ui.icon_button(Icon::Close, r.x + r.w - 34.0, cy, 32.0, None, t("teleprompter.close"), Some(Do::Close));
        self.hits = ui.hits;
    }
}

#[cfg(test)]
mod tests {
    use tiny_skia::Pixmap;
    use super::*;

    struct NoClip;
    impl Clip for NoClip {
        fn get(&mut self) -> Option<String> {
            None
        }
        fn set(&mut self, _: String) {}
    }

    fn paint(p: &mut Prompter, e: &mut TextEngine, now: Instant) -> Pixmap {
        let mut pm = Pixmap::new(SIZE.0 as u32, SIZE.1 as u32).unwrap();
        p.draw(&mut Painter::new(pm.as_mut(), 1.0, e), &Theme::dark(), now);
        pm
    }

    const TEXT: &str = "Good evening, and welcome to the show.\n\nTonight we talk about the sea, about the people who live beside it, and about what they found there last winter.\nStay with us.";

    #[test]
    fn it_scrolls_and_stops() {
        let (t0, mut e) = (Instant::now(), TextEngine::new());
        let mut p = Prompter::new(Store::default(), &mut e);
        assert!(p.writes, "nothing to read yet");
        assert!(p.act(Do::Play, t0) && !p.plays);
        for c in TEXT.split_inclusive('\n') {
            p.input_method(c, true, t0, &mut e);
        }
        assert_eq!(p.file.get().text, TEXT);
        p.act(Do::Play, t0);
        assert!(p.plays && !p.writes);
        paint(&mut p, &mut e, t0);
        p.step(t0);
        for i in 1..=100 {
            p.step(t0 + Duration::from_millis(20 * i));
        }
        assert!((p.gone - 80.0).abs() < 1.0, "two seconds at 40: {}", p.gone);
        p.key(&Key::Named(NamedKey::Space), None, ModifiersState::empty(), t0, &mut NoClip, &mut e);
        assert_eq!((p.plays, p.step(t0 + Duration::from_secs(9))), (false, None), "it rests, and costs nothing");
        let there = p.gone;
        p.act(Do::Play, t0);
        p.step(t0 + Duration::from_secs(20));
        assert_eq!(p.gone, there, "the pause does not count");
        for i in 0..10_000 {
            p.step(t0 + Duration::from_secs(20) + Duration::from_millis(100 * i));
        }
        assert_eq!((p.plays, p.gone), (false, p.end()), "it ends");
        p.act(Do::Play, t0);
        assert_eq!(p.gone, 0.0, "and begins again");
        assert!(!p.act(Do::Close, t0));
    }

    #[test]
    fn speed_and_size_have_ends() {
        let (t0, mut e) = (Instant::now(), TextEngine::new());
        let mut p = Prompter::new(Store::default(), &mut e);
        p.file.change(t0, |s| (s.text, s.speed, s.size) = (TEXT.into(), f32::MAX, -4.0));
        for (what, value) in [(Do::Faster, SPEEDS.1), (Do::Slower, SPEEDS.1 - SPEEDS.2)] {
            p.act(what, t0);
            assert_eq!(p.speed(), value);
        }
        for _ in 0..40 {
            p.act(Do::Larger, t0);
            paint(&mut p, &mut e, t0);
        }
        assert_eq!(p.size(), SIZES.1);
        p.writing(false);
        paint(&mut p, &mut e, t0);
        assert!(p.lines.len() > 6 && p.lines[1..].iter().any(String::is_empty), "{:?}", p.lines);
    }

    #[test]
    fn its_words_fit_in_every_language() {
        let (t0, mut e) = (Instant::now(), TextEngine::new());
        for l in crate::i18n::Lang::ALL {
            crate::i18n::choose(l.code());
            for (_, th) in theme::all() {
                let mut p = Prompter::new(Store::default(), &mut e);
                p.file.change(t0, |s| s.text = TEXT.into());
                p.writing(false);
                e.cut.clear();
                let mut pm = Pixmap::new(SIZE.0 as u32, SIZE.1 as u32).unwrap();
                p.draw(&mut Painter::new(pm.as_mut(), 1.0, &mut e), &th, t0);
                assert!(e.cut.is_empty(), "{}: {:?}", l.code(), e.cut);
            }
        }
        crate::i18n::choose("en");
    }

    /// UI_GALLERY=/some/folder cargo test teleprompter_gallery -- --ignored
    #[test]
    #[ignore]
    fn teleprompter_gallery() {
        let Some(dir) = std::env::var_os("UI_GALLERY").map(std::path::PathBuf::from) else { return };
        let (t0, mut e) = (Instant::now(), TextEngine::new());
        for (look, th) in theme::all() {
            let mut p = Prompter::new(Store::default(), &mut e);
            let mut save = |p: &mut Prompter, name: &str| {
                let (w, h) = (SIZE.0 as u32 * 2, SIZE.1 as u32 * 2);
                let mut all = crate::settings_window::paper(&mut e, w, h, th.is_dark());
                let part = crate::capture::Area { x: 0, y: 0, w: w as i32, h: h as i32 };
                p.set_glass(crate::capture::select::behind(&all, part, crate::glass::SOFT).and_then(|b| crate::glass::calm(&b, &th)).map(|g| (Arc::new(g), (0, 0))));
                let mut pm = Pixmap::new(w, h).unwrap();
                p.draw(&mut Painter::new(pm.as_mut(), 2.0, &mut e), &th, t0);
                all.draw_pixmap(0, 0, pm.as_ref(), &tiny_skia::PixmapPaint::default(), tiny_skia::Transform::identity(), None);
                all.save_png(dir.join(format!("teleprompter-{name}-{look}.png"))).unwrap();
            };
            p.file.change(t0, |s| s.text = TEXT.into());
            p.field.set_text(TEXT, &mut TextEngine::new());
            save(&mut p, "writes");
            p.writing(false);
            save(&mut p, "begins");
            p.act(Do::Play, t0);
            p.gone = 70.0;
            save(&mut p, "runs");
        }
    }
}
