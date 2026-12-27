//! What widgets have in common: on the desktop a quiet label, a large thin number, and how full
//! something is, each in the theme's own way; in the Dock numbers made of dots, bars of segments, how
//! busy something is, a battery's ring.

use crate::draw::{Align, Icon, Rgb};
use crate::i18n::{t, tf};
use crate::pages::Action;
use crate::ui::theme::{rgb, Block, Blocks, Style, Theme};
use crate::ui::{Rect, Ui};

/// Rows of five dots, the left one is the highest bit.
const DIGITS: [[u8; 7]; 10] = [
    [0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
    [0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
    [0b11110, 0b00001, 0b00001, 0b01110, 0b10000, 0b10000, 0b11111],
    [0b11110, 0b00001, 0b00001, 0b01110, 0b00001, 0b00001, 0b11110],
    [0b10010, 0b10010, 0b10010, 0b11111, 0b00010, 0b00010, 0b00010],
    [0b11111, 0b10000, 0b10000, 0b11110, 0b00001, 0b00001, 0b11110],
    [0b01110, 0b10000, 0b10000, 0b11110, 0b10001, 0b10001, 0b01110],
    [0b11111, 0b00001, 0b00010, 0b00100, 0b00100, 0b01000, 0b01000],
    [0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110],
    [0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00001, 0b01110],
];
pub const ROWS: f32 = 7.0;

/// Each sign, how many dots it is wide, and which are lit. None: one of them is no digit.
fn signs(s: &str) -> Option<Vec<(usize, [u8; 7])>> {
    s.chars().map(|c| match c {
        ':' => Some((1, [0, 0, 1, 0, 1, 0, 0])),
        c => c.to_digit(10).map(|d| (5, DIGITS[d as usize])),
    }).collect()
}

/// How many dots a time is wide, with one between two signs.
pub fn columns(s: &str) -> Option<f32> {
    let all = signs(s)?;
    Some(all.iter().map(|(w, _)| w + 1).sum::<usize>() as f32 - 1.0)
}

/// A time made of dots; those that are not lit can be guessed. `apart`: from one dot to the next.
/// Returns false when it has a sign there are no dots for.
pub fn dots(ui: &mut Ui<Action>, s: &str, mut x: f32, y: f32, apart: f32, rgb: Rgb) -> bool {
    let Some(all) = signs(s) else { return false };
    for (wide, rows) in all {
        for (j, row) in rows.iter().enumerate() {
            for i in 0..wide {
                let lit = row >> (wide - 1 - i) & 1 == 1;
                if lit || wide > 1 {
                    let (cx, cy) = (x + apart * (i as f32 + 0.5), y + apart * (j as f32 + 0.5));
                    // (what is between the hours and the minutes stays in the background)
                    ui.p.circle(cx, cy, apart * 0.40, rgb, ui.a * if !lit { 0.09 } else if wide > 1 { 1.0 } else { 0.32 });
                }
            }
        }
        x += apart * (wide + 1) as f32;
    }
    true
}

/// A number or title, a little bolder than bold: two of them, less than a pixel apart.
#[allow(clippy::too_many_arguments)]
pub fn heavy(ui: &mut Ui<Action>, s: &str, x: f32, cy: f32, size: f32, rgb: Rgb, w: f32, align: Align) {
    let by = size * 0.035;
    ui.label(s, x - by / 2.0, cy, size, true, rgb, Some(w), align);
    ui.label(s, x + by / 2.0, cy, size, true, rgb, Some(w), align);
}

/// As the sun is on the Weather page.
pub const SUN: Rgb = rgb(0xFFC60A);
/// From a widget's edge to what is on it.
pub const PAD: f32 = 15.0;
/// How large a number is that says what a widget is about.
pub const LARGE: f32 = 39.0;
/// The middle of the topmost line, and of the lowest one, from the edge.
pub const LINE: f32 = 24.0;
pub const LAST: f32 = 21.0;
/// Where a large number stands, above the edge: alone, over a line of words, over the ticks.
pub const ALONE: f32 = 17.0;
pub const OVER_WORDS: f32 = 40.0;
pub const OVER_TICKS: f32 = 45.0;
const TICKS: f32 = 17.0;

/// The left of a widget, as wide as a small one.
pub fn square(r: Rect) -> Rect {
    Rect { w: r.w.min(r.h), h: r.w.min(r.h), ..r }
}

/// What is right of that.
pub fn beside(r: Rect) -> Rect {
    Rect { x: r.x + r.h, w: r.w - r.h, ..r }
}

/// In the dark look white with dark letters, in the light one the other way round: for what has no
/// colour of its own.
pub fn paper(th: &Theme) -> Block {
    if th.is_dark() { Block { fill: rgb(0xF4F4F2), text: rgb(0x14151A), dim: rgb(0x55575E) } } else { Block { fill: rgb(0x1C1D21), text: rgb(0xFFFFFF), dim: rgb(0xB4B6BD) } }
}

/// What is not full of a block: a tone further from its letters.
pub fn empty(b: Block) -> Rgb {
    let on = |v: f32| if b.text.1 > 0.5 { v * 0.56 } else { v + (1.0 - v) * 0.5 };
    (on(b.fill.0), on(b.fill.1), on(b.fill.2))
}

/// Large numbers are thin, and what is measured (%, L) is small beside them. The number stands on
/// `base`. Returns how wide it is.
#[allow(clippy::too_many_arguments)]
pub fn figure(ui: &mut Ui<Action>, s: &str, x: f32, base: f32, size: f32, w: f32, (rgb, dim): (Rgb, Rgb), align: Align) -> f32 {
    let end = s.find(|c: char| !(c.is_ascii_digit() || " .,:°–+-/".contains(c))).unwrap_or(s.len());
    let (number, unit) = (s[..end].trim(), s[end..].trim());
    if number.is_empty() {
        let size = ui.fitting(unit, size * 0.6, false, w);
        return ui.label(unit, x, base - size * 0.4, size, false, rgb, Some(w), align);
    }
    ui.p.thin(|p| {
        let measure = |p: &mut crate::draw::Painter, size: f32| {
            let small = size * 0.45;
            let gap = if unit.is_empty() { 0.0 } else { size * 0.08 };
            (p.text_width(number, size, false), gap, p.text_width(unit, small, false))
        };
        let (a, b, c) = measure(p, size);
        let size = size * ((w - 1.0) / (a + b + c).max(1.0)).min(1.0);
        let (a, b, c) = measure(p, size);
        let left = match align {
            Align::Left => x - size * 0.06,
            Align::Right => x - a - b - c,
            Align::Center => x - (a + b + c) / 2.0,
        };
        // (from right to left the unit comes after the number, too)
        let rtl = unit.starts_with(|c: char| ('\u{590}'..'\u{900}').contains(&c));
        let (at, unit_at) = if rtl { (left + c + b, left) } else { (left, left + a + b) };
        let mut write = |s: &str, x: f32, size: f32, rgb: Rgb| _ = p.text(s, x, base - size * 0.54 - crate::ui::widgets::line_height(size) / 2.0, size, false, rgb, ui.a, None, Align::Left);
        write(number, at, size, rgb);
        write(unit, unit_at, size * 0.45, dim);
        a + b + c
    })
}

/// A part of a widget, and the colours for what is on it: the plate itself, or a block of colour.
#[derive(Clone, Copy)]
pub struct Part {
    pub r: Rect,
    pub text: Rgb,
    pub dim: Rgb,
    /// The one colour for marks.
    pub mark: Rgb,
    pub block: bool,
}

impl Part {
    /// On the plate. On glass marks are as white as the letters.
    pub fn plain(ui: &Ui<Action>, r: Rect, accent: Rgb) -> Part {
        let th = ui.theme;
        Part { r, text: th.text, dim: th.dim, mark: if th.style == Style::Glass { th.text } else { accent }, block: false }
    }

    /// In the colour theme on a block of this colour.
    pub fn new(ui: &mut Ui<Action>, r: Rect, of: impl FnOnce(&Blocks) -> Block, accent: Rgb) -> Part {
        Part::filled(ui, r, of, accent, 1.0)
    }

    /// The same, and only as much of it as `v` says is in the full colour.
    pub fn filled(ui: &mut Ui<Action>, r: Rect, of: impl FnOnce(&Blocks) -> Block, accent: Rgb, v: f32) -> Part {
        let Some(b) = ui.theme.blocks.as_ref().map(of) else { return Part::plain(ui, r, accent) };
        // (a little beyond the plate: it ends there where the plate does. At the right the plate may go on.)
        let px = |v: f32| (v * ui.p.scale) as u32;
        let on = ui.p.pm.as_ref().pixel(px(r.x + r.w + 2.0), px(r.y + r.h / 2.0)).is_some_and(|c| c.alpha() == 255);
        ui.p.patch(r.x - 1.0, r.y - 1.0, r.w + if on { 1.0 } else { 2.0 }, r.h + 2.0, super::ROUND + 1.0, if v < 1.0 { empty(b) } else { b.fill }, ui.a);
        if v > 0.0 && v < 1.0 {
            let a = ui.a;
            ui.p.below(r.x, r.y, r.w, r.h, r.y + r.h * (1.0 - v), |p| p.round_rect(r.x, r.y, r.w, r.h, super::ROUND, b.fill, a));
        }
        Part { r, text: b.text, dim: b.dim, mark: b.text, block: true }
    }

    /// What it is, quietly at the top; `side`: so much is taken at the right.
    pub fn label(&self, ui: &mut Ui<Action>, s: &str, side: f32) {
        let w = self.r.w - 2.0 * PAD - side;
        let size = ui.readable(s, 9.5, false, w);
        ui.label(s, self.r.x + PAD, self.r.y + LINE, size, false, self.dim, Some(w), Align::Left);
    }

    /// A few letters in the upper right corner. Returns how much they take from the label.
    pub fn side(&self, ui: &mut Ui<Action>, s: &str) -> f32 {
        ui.label(s, self.r.x + self.r.w - PAD, self.r.y + LINE, 9.5, false, self.dim, None, Align::Right) + 8.0
    }

    /// The large number, so far `above` the lower edge.
    pub fn number(&self, ui: &mut Ui<Action>, s: &str, size: f32, above: f32) {
        figure(ui, s, self.r.x + PAD, self.r.y + self.r.h - above, size, self.r.w - 2.0 * PAD, (self.text, self.dim), Align::Left);
    }

    /// The words below it: what matters, and more about it. On two lines where one is too short:
    /// then the number has to stand higher, by what this returns. (So it is called first.)
    pub fn words(&self, ui: &mut Ui<Action>, strong: &str, more: &str) -> f32 {
        let (x, w, cy) = (self.r.x + PAD, self.r.w - 2.0 * PAD, self.r.y + self.r.h - LAST);
        let gap = if strong.is_empty() || more.is_empty() { 0.0 } else { 6.0 };
        let long = |ui: &mut Ui<Action>, size: f32| ui.p.text_width(strong, size, true) + gap + ui.p.text_width(more, size, false);
        let size = 9.5 * ((w - 1.0) / long(ui, 9.5).max(1.0)).min(1.0);
        if size >= 8.0 || gap == 0.0 {
            let size = size.max(6.5);
            let at = ui.label(strong, x, cy, size, true, self.text, Some(w), Align::Left);
            ui.label(more, x + at + gap, cy, size, false, self.dim, Some(w - at - gap + 1.0), Align::Left);
            return 0.0;
        }
        for (s, bold, c, cy) in [(strong, true, self.text, cy - 16.0), (more, false, self.dim, cy)] {
            let size = ui.fitting(s, 9.5, bold, w);
            ui.label(s, x, cy, size, bold, c, Some(w), Align::Left);
        }
        16.0
    }

    /// How full something is, along the lower edge.
    pub fn full(&self, ui: &mut Ui<Action>, v: f32) {
        self.full_at(ui, Rect::new(self.r.x + PAD, self.r.y + self.r.h - PAD - TICKS, self.r.w - 2.0 * PAD, TICKS), v);
    }

    /// The matte theme has a row of fine ticks for that, the others a thin line at the bottom of `r`.
    pub fn full_at(&self, ui: &mut Ui<Action>, r: Rect, v: f32) {
        let (v, faint) = (v.max(0.0).min(1.0), if self.block { self.text } else { ui.theme.faint });
        let rest = ui.a * if self.block { 0.28 } else { 1.0 };
        if ui.theme.style != Style::Matte {
            let high = if self.block || ui.theme.blocks.is_none() { 3.0 } else { 4.0 };
            let y = r.y + r.h - high;
            ui.p.round_rect(r.x, y, r.w, high, high / 2.0, faint, rest);
            if v > 0.0 {
                ui.p.round_rect(r.x, y, (r.w * v).max(high), high, high / 2.0, self.mark, ui.a);
            }
            return;
        }
        // (each on whole pixels, or some would look thicker)
        let s = ui.p.scale;
        let (wide, step) = ((2.8 * s).round().max(1.0) / s, (5.0 * s).round() / s);
        let n = ((r.w - wide) / step + 0.05).floor() as usize + 1;
        // (a little is not nothing, and nearly all is not all)
        let lit = if v <= 0.005 { 0 } else if v >= 0.995 { n } else { ((v * n as f32).round() as usize).clamp(1, n - 1) };
        let (x, y, high) = ((r.x * s).round() / s, (r.y * s).round() / s, (r.h * s).round() / s);
        for i in 0..n {
            ui.p.round_rect(x + step * i as f32, y, wide, high, 0.9, if i < lit { self.mark } else { faint }, if i < lit { ui.a } else { rest });
        }
    }

    /// A round button in the upper right corner.
    pub fn corner_button(&self, ui: &mut Ui<Action>, icon: Icon, label: &str, act: Action) {
        const D: f32 = 28.0;
        let r = Rect::new(self.r.x + self.r.w - PAD + 3.0 - D, self.r.y + LINE - D / 2.0, D, D);
        ui.p.circle(r.x + D / 2.0, r.y + D / 2.0, D / 2.0, self.text, ui.a * if ui.hovered(r) { 0.18 } else { 0.10 });
        ui.p.icon(icon, r.x + 7.5, r.y + 7.5, 13.0, self.text, ui.a);
        ui.click(r, label, act);
    }

    /// A button as quiet as that.
    pub fn button(&self, ui: &mut Ui<Action>, r: Rect, label: &str, act: Action) {
        ui.p.round_rect(r.x, r.y, r.w, r.h, r.h / 2.0, self.text, ui.a * if ui.hovered(r) { 0.18 } else { 0.10 });
        let size = ui.fitting(label, 9.5, true, r.w - 18.0);
        ui.label(label, r.x + r.w / 2.0, r.y + r.h / 2.0, size, true, self.text, Some(r.w - 14.0), Align::Center);
        ui.click(r, label, act);
    }
}

/// What it is, how much, and how full that is: on glass a thin ring round the number, in the matte
/// theme a row of ticks below it, and a block of colour is filled up to there.
#[allow(clippy::too_many_arguments)]
pub fn gauge(ui: &mut Ui<Action>, r: Rect, of: impl FnOnce(&Blocks) -> Block, accent: Rgb, label: (&str, f32), number: &str, v: f32) -> Part {
    let part = Part::filled(ui, r, of, accent, v);
    part.label(ui, label.0, label.1);
    match ui.theme.style {
        Style::Glass => {
            let (x, y, round) = (r.x + r.w / 2.0, r.y + 91.0, 45.0);
            ring(ui, (x, y, round), 3.0, v, part.mark);
            figure(ui, number, x, y + 8.5, 24.0, 2.0 * round - 20.0, (part.text, part.dim), Align::Center);
        }
        Style::Matte => {
            part.number(ui, number, LARGE, OVER_TICKS);
            part.full(ui, v);
        }
        Style::Colour => part.number(ui, number, LARGE, ALONE),
    }
    part
}

/// A thin ring, up to `v` (0 to 1).
pub fn ring(ui: &mut Ui<Action>, (x, y, r): (f32, f32, f32), wide: f32, v: f32, rgb: Rgb) {
    let text = ui.theme.text;
    ui.p.arc(x, y, r, 0.0, 360.0, wide, text, 0.16 * ui.a);
    ui.p.arc(x, y, r, 0.0, 360.0 * v.clamp(0.0, 1.0), wide, rgb, ui.a);
}

/// The sky's sign, on a block in colours that can be told from it.
pub fn sky(ui: &mut Ui<Action>, on: &Part, code: u8, light: bool, x: f32, y: f32, size: f32) {
    let mut th = *ui.theme;
    if on.block {
        (th.dim, th.accents.control) = (on.dim, on.dim);
    }
    crate::pages::weather::sky(&mut Ui::new(ui.p, &th, ui.a, None), code, light, x, y, size);
}

/// A bar of so many pieces, lit up to `v` (0 to 1).
pub fn segments(ui: &mut Ui<Action>, r: Rect, n: usize, v: f32, rgb: Rgb) {
    let gap = (r.w / n as f32 * 0.22).min(3.0);
    let w = (r.w - gap * (n - 1) as f32) / n as f32;
    let lit = (v.clamp(0.0, 1.0) * n as f32).round() as usize;
    // (a little is not nothing)
    let lit = if v > 0.005 { lit.max(1) } else { lit };
    let faint = ui.theme.faint;
    for i in 0..n {
        let on = i < lit;
        ui.p.round_rect(r.x + (w + gap) * i as f32, r.y, w, r.h, (w.min(r.h) * 0.36).min(2.5), if on { rgb } else { faint }, ui.a * if on { 1.0 } else { 0.65 });
    }
}

pub fn percent(v: Option<f32>) -> String {
    v.map_or("–".into(), |v| tf("percent", &[("n", &(v * 100.0).round().to_string())]))
}

/// In a word.
pub fn busy(v: Option<f32>) -> Option<&'static str> {
    v.map(|v| t(if v < 0.25 { "load.low" } else if v < 0.75 { "load.some" } else { "load.high" }))
}

#[allow(clippy::too_many_arguments)]
/// How busy something is: its name, how much, that in a word, and a bar; `k` times the size it has
/// in the Dock, 46 high there.
pub fn load(ui: &mut Ui<Action>, (x, y, w): (f32, f32, f32), k: f32, name: &str, v: Option<f32>, word: Option<&str>, rgb: Rgb) {
    let th = *ui.theme;
    ui.p.circle(x + 3.0 * k, y + 5.0 * k, 2.6 * k, rgb, ui.a);
    let size = ui.fitting(name, 7.0 * k, false, w - 10.0 * k);
    ui.label(name, x + 9.5 * k, y + 5.0 * k, size, false, th.dim, Some(w - 9.5 * k), Align::Left);
    heavy(ui, &percent(v), x, y + 18.5 * k, 11.5 * k, th.text, w, Align::Left);
    if let Some(word) = word {
        let size = ui.fitting(word, 6.5 * k, true, w);
        ui.label(word, x, y + 31.5 * k, size, true, rgb, Some(w), Align::Left);
    }
    segments(ui, Rect::new(x, y + 40.0 * k, w, 5.0 * k), 10, v.unwrap_or(0.0), rgb);
}

/// The colours of these: bright on the dark plate, dark enough on the light one.
fn on(ui: &Ui<Action>, dark: u32, light: u32) -> Rgb {
    rgb(if ui.theme.bg_top.1 < 0.5 { dark } else { light })
}

pub fn processor(ui: &Ui<Action>) -> Rgb {
    processor_of(ui.theme)
}

pub fn processor_of(th: &Theme) -> Rgb {
    rgb(if th.bg_top.1 < 0.5 { 0x4FC3F7 } else { 0x0A6FB5 })
}

pub fn memory(ui: &Ui<Action>) -> Rgb {
    on(ui, 0x8B7CF8, 0x5B3FD6)
}

pub fn charge_colour(ui: &Ui<Action>, b: (f32, bool)) -> Rgb {
    charge_of(ui.theme, b)
}

pub fn charge_of(th: &Theme, (level, charging): (f32, bool)) -> Rgb {
    if level <= 0.2 && !charging { th.accents.calendar } else { rgb(if th.bg_top.1 < 0.5 { 0x47DC63 } else { 0x177A45 }) }
}

/// A battery's ring around its number, with a small battery below that.
pub fn charge(ui: &mut Ui<Action>, (x, y, r): (f32, f32, f32), b: (f32, bool)) {
    let (th, c) = (*ui.theme, charge_colour(ui, b));
    ui.ring(x, y, r, r * 0.2, b.0, c);
    heavy(ui, &((b.0 * 100.0).round() as i32).to_string(), x, y - r * 0.04, r * 0.58, th.text, r * 1.6, Align::Center);
    if b.1 {
        let s = r * 0.6;
        return ui.p.icon(Icon::Battery(true), x - s / 2.0, y + r * 0.26, s, c, ui.a);
    }
    let (w, h, y) = (r * 0.27, r * 0.17, y + r * 0.46);
    ui.p.round_rect(x - w / 2.0, y, w, h, h * 0.35, c, ui.a);
    ui.p.round_rect(x + w / 2.0 + r * 0.02, y + h * 0.28, r * 0.05, h * 0.44, r * 0.02, c, ui.a);
}

/// The dark plate of a widget in the Dock.
pub fn tile(ui: &mut Ui<Action>, r: Rect, round: f32) {
    let th = *ui.theme;
    ui.p.gradient_rect(r.x, r.y, r.w, r.h, round, th.bg_top, th.bg_top, 0.86 * ui.a);
    ui.p.frame(r.x + 0.4, r.y + 0.4, r.w - 0.8, r.h - 0.8, round - 0.4, 0.8, th.edge, th.edge_alpha * ui.a);
}

/// Small bars on the corner of a cover, while there is something to be heard.
pub fn bars(ui: &mut Ui<Action>, right: f32, bottom: f32, k: f32) {
    for (i, h) in [3.0, 8.0, 8.5].into_iter().enumerate() {
        let x = right - k * (10.5 - 3.8 * i as f32);
        ui.p.round_rect(x, bottom - h * k, 2.7 * k, h * k, 1.1 * k, (1.0, 1.0, 1.0), 0.95 * ui.a);
    }
}

/// A round key: in the middle the brighter one.
pub fn key(ui: &mut Ui<Action>, icon: Icon, (x, y, d): (f32, f32, f32), main: bool, label: &str, act: Option<Action>) {
    let th = *ui.theme;
    let r = Rect::new(x - d / 2.0, y - d / 2.0, d, d);
    let c = if main || ui.hovered(r) && act.is_some() { th.control_hover } else { th.control };
    ui.p.circle(x, y, d / 2.0, c, ui.a);
    let s = d * if main { 0.5 } else { 0.46 };
    let a = ui.a * if act.is_some() { 1.0 } else { 0.35 };
    match icon {
        // (two arrows, one after the other)
        Icon::Previous | Icon::Next => {
            let to = if icon == Icon::Next { 1.0 } else { -1.0 };
            for from in [-0.24, 0.0] {
                let x = x + to * from * d;
                ui.p.polygon(&[(x, y - d * 0.14), (x + to * d * 0.24, y), (x, y + d * 0.14)], th.text, a);
            }
        }
        _ => ui.p.icon(icon, x - s / 2.0, y - s / 2.0, s, th.text, a),
    }
    if let Some(a) = act {
        ui.click(r, label, a);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn light(c: Rgb) -> f32 {
        let l = |v: f32| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
        0.2126 * l(c.0) + 0.7152 * l(c.1) + 0.0722 * l(c.2) + 0.05
    }

    /// Whatever is written can be read: on the plate, on glass over the worst wallpaper (a white one
    /// in the dark look, a black one in the light look), on each block, and on what is not full of it.
    #[test]
    fn can_be_read_everywhere() {
        use crate::draw::{Painter, TextEngine};
        let mut text = TextEngine::new();
        for (name, th) in crate::ui::theme::all() {
            let paper = if th.is_dark() { 255 } else { 0 };
            let (over, share) = crate::glass::tint(&th);
            let mut small = tiny_skia::Pixmap::new(50, 50).unwrap();
            small.fill(tiny_skia::Color::from_rgba8(paper, paper, paper, 255));
            let glass = crate::glass::pane(&crate::glass::Behind { part: crate::shell::Area { x: 0, y: 0, w: 200, h: 200 }, picture: std::sync::Arc::new(small) }, over, share).unwrap();
            let blocks: [fn(&Blocks) -> Block; 10] = [|b| b.music, |b| b.focus, |b| b.water, |b| b.prayer, |b| b.tasks, |b| b.calendar, |b| b.shelf, |b| b.expense, |b| b.control, |_| Block { fill: (0.0, 0.0, 0.0), text: (1.0, 1.0, 1.0), dim: (1.0, 1.0, 1.0) }];
            for (i, of) in blocks.into_iter().enumerate() {
                let of = |b: &Blocks| if i == 9 { super::paper(&th) } else { of(b) };
                for behind in [None, Some((&glass, (0, 0)))] {
                    let mut pm = tiny_skia::Pixmap::new(200, 200).unwrap();
                    let mut p = Painter::new(pm.as_mut(), 1.0, &mut text);
                    crate::ui::theme::plate(&mut p, &th, (20.0, 20.0, 160.0, 160.0), 22.0, behind);
                    let part = Part::filled(&mut Ui::new(&mut p, &th, 1.0, None), Rect::new(20.0, 20.0, 160.0, 160.0), of, th.accents.water, 0.5);
                    assert_eq!(part.block, th.style == Style::Colour);
                    for y in [30, 60, 98, 102, 150, 170] {
                        let p = pm.pixel(100, y).unwrap().demultiply();
                        assert!(p.alpha() > 240, "{name} {y}");
                        let on = light((p.red() as f32 / 255.0, p.green() as f32 / 255.0, p.blue() as f32 / 255.0));
                        for (what, c) in [("text", part.text), ("dim", part.dim), ("mark", part.mark)] {
                            let c = light(c);
                            assert!(c.max(on) / c.min(on) >= 4.5, "{name} block {i} at {y}, {what}: {}", c.max(on) / c.min(on));
                        }
                    }
                }
            }
        }
    }

    /// A little is not nothing, and nearly all is not all.
    #[test]
    fn ticks() {
        use crate::draw::{Painter, TextEngine};
        let (mut text, th) = (TextEngine::new(), Theme::dark());
        let mut lit = |v: f32| {
            let mut pm = tiny_skia::Pixmap::new(160, 160).unwrap();
            let mut p = Painter::new(pm.as_mut(), 1.0, &mut text);
            let mut ui = Ui::new(&mut p, &th, 1.0, None);
            Part::plain(&ui, Rect::new(0.0, 0.0, 160.0, 160.0), (1.0, 0.0, 0.0)).full(&mut ui, v);
            let row: Vec<_> = (0..160).map(|x| pm.pixel(x, 136).unwrap()).collect();
            assert!(row[..15].iter().chain(&row[145..]).all(|p| p.alpha() == 0), "within the margins");
            row.windows(2).filter(|p| p[0].alpha() == 0 && p[1].red() > 200 && p[1].green() == 0).count()
        };
        let all = lit(1.0);
        assert!((24..=28).contains(&all), "{all}");
        assert_eq!([lit(0.0), lit(0.01), lit(0.99), lit(f32::NAN)], [0, 1, all - 1, 0]);
    }

    #[test]
    fn times_have_dots() {
        assert_eq!(columns("18:33"), Some(25.0));
        assert_eq!(columns("6 pm"), None);
        // no two digits look the same, and each has something in every row
        for (i, a) in DIGITS.iter().enumerate() {
            assert!(a.iter().all(|r| *r > 0 && *r < 32) && !DIGITS[..i].contains(a), "{i}");
        }
    }
}
