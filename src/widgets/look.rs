//! What widgets have in common, on the desktop and in the Dock: numbers made of dots, bars of
//! segments, how busy something is, a battery's ring.

use crate::draw::{Align, Icon, Rgb};
use crate::i18n::{t, tf};
use crate::pages::Action;
use crate::ui::theme::{rgb, Theme};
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

/// Light on something dark is stronger than colour on something bright.
fn dark(ui: &Ui<Action>) -> bool {
    ui.theme.bg_top.1 < 0.5
}

/// A bar that shines: itself, and a soft light round it.
pub fn shine(ui: &mut Ui<Action>, r: Rect, rgb: Rgb) {
    let k = r.w.min(r.h) / 4.0;
    for i in 0..9 {
        let by = (5.0 - 0.55 * i as f32) * k;
        let a = 0.012 + 0.006 * i as f32;
        ui.p.round_rect(r.x - by, r.y - by, r.w + 2.0 * by, r.h + 2.0 * by, r.w.min(r.h) / 2.0 + by, rgb, a * ui.a);
    }
    ui.p.round_rect(r.x, r.y, r.w, r.h, r.w.min(r.h) / 2.0, rgb, ui.a);
}

/// The card that is all of a widget.
pub fn whole(r: Rect) -> Rect {
    Rect::new(r.x + super::RIM, r.y + super::RIM, r.w - 2.0 * super::RIM, r.h - 2.0 * super::RIM)
}

/// The one at its left, as wide as it is high: all of a small one.
pub fn square(r: Rect) -> Rect {
    let c = whole(r);
    Rect { w: c.w.min(c.h), h: c.w.min(c.h), ..c }
}

/// A button in the light: of the card's own colour, so that its words can be read there.
pub fn pill(ui: &mut Ui<Action>, r: Rect, label: &str, act: Action) {
    let (c, a) = if dark(ui) { (0.0, 0.42) } else { (1.0, 0.62) };
    let a = if ui.hovered(r) { a + 0.22 } else { a };
    ui.p.round_rect(r.x, r.y, r.w, r.h, r.h / 2.0, (c, c, c), a * ui.a);
    let text = ui.theme.text;
    ui.p.frame(r.x + 0.4, r.y + 0.4, r.w - 0.8, r.h - 0.8, r.h / 2.0, 0.7, text, 0.14 * ui.a);
    ui.small(label, r.x + r.w / 2.0, r.y + r.h / 2.0, 10.0, text, r.w - 16.0);
    ui.click(r, label, act);
}

/// A thin bar with what of it is full.
pub fn level(ui: &mut Ui<Action>, x: f32, y: f32, w: f32, v: f32, rgb: Rgb) {
    let text = ui.theme.text;
    ui.p.round_rect(x, y, w, 4.0, 2.0, text, 0.10 * ui.a);
    if v > 0.0 {
        shine(ui, Rect::new(x, y, (w * v.min(1.0)).max(4.0), 4.0), rgb);
    }
}

/// A dark colour as light on something white: as bright as it can be, with some white in it. As it
/// is, it would only look dirty.
pub fn pastel(c: Rgb, white: f32) -> Rgb {
    let most = c.0.max(c.1).max(c.2).max(0.05);
    let part = |v: f32| v / most + (1.0 - v / most) * white;
    (part(c.0), part(c.1), part(c.2))
}

/// The card on a widget's plate, `RIM` inside of its edge: black above (white in the light look),
/// and light in the widget's one colour rises from its lower edge. `much`: 1, or less where
/// something is written down there.
pub fn card(ui: &mut Ui<Action>, r: Rect, rgb: Rgb, much: f32) {
    let round = super::ROUND - super::RIM;
    if dark(ui) {
        ui.p.lit(r.x, r.y, r.w, r.h, round, (0.018, 0.020, 0.030), (0.97, 0.88), rgb, much, ui.a);
        ui.p.frame(r.x + 0.4, r.y + 0.4, r.w - 0.8, r.h - 0.8, round - 0.4, 0.7, (1.0, 1.0, 1.0), 0.06 * ui.a);
    } else {
        let pale = pastel(rgb, 0.42);
        ui.p.lit(r.x, r.y, r.w, r.h, round, (1.0, 1.0, 1.0), (0.97, 0.94), pale, 0.62 * much, ui.a);
    }
}

/// A large number, thin.
pub fn number(ui: &mut Ui<Action>, s: &str, x: f32, cy: f32, size: f32, w: f32, align: Align) {
    let size = ui.fitting(s, size, false, w);
    let c = ui.theme.text;
    ui.label(s, x, cy, size, false, c, Some(w + 2.0), align);
}

/// A thin ring that shines, up to `v` (0 to 1).
pub fn halo(ui: &mut Ui<Action>, (x, y, r): (f32, f32, f32), wide: f32, v: f32, rgb: Rgb) {
    let (v, k) = (v.clamp(0.0, 1.0), if dark(ui) { 1.0 } else { 0.5 });
    let text = ui.theme.text;
    ui.p.arc(x, y, r, 0.0, 360.0, wide, text, 0.09 * ui.a);
    if v <= 0.0 {
        return;
    }
    for i in 0..8 {
        let (by, a) = (3.0 - 0.36 * i as f32, 0.012 + 0.006 * i as f32);
        ui.p.arc(x, y, r, 0.0, 360.0 * v, wide * (1.0 + by), rgb, a * k * ui.a);
    }
    ui.p.arc(x, y, r, 0.0, 360.0 * v, wide, rgb, ui.a);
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

/// A share as a large number, with its sign small beside it, in the middle of `x` and `y`.
pub fn share(ui: &mut Ui<Action>, v: f32, x: f32, y: f32, size: f32, rgb: Rgb) {
    let number = ((v * 100.0).round() as i32).to_string();
    let sign = size * 0.42;
    let (wide, small) = (ui.p.text_width(&number, size, false), ui.p.text_width("%", sign, false));
    let from = x - (wide + small + 1.0) / 2.0;
    ui.label(&number, from, y, size, false, rgb, None, Align::Left);
    let dim = ui.theme.dim;
    ui.label("%", from + wide + 2.0, y + size * 0.15, sign, false, dim, None, Align::Left);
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

    /// What is on a card can be read, on the glass of the worst wallpaper: a white one in the dark
    /// look, a black one in the light look.
    #[test]
    fn can_be_read_on_a_card() {
        use crate::draw::{Painter, TextEngine};
        let light = |c: Rgb| {
            let l = |v: f32| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
            0.2126 * l(c.0) + 0.7152 * l(c.1) + 0.0722 * l(c.2) + 0.05
        };
        let mut text = TextEngine::new();
        for (th, paper) in [(Theme::dark(), 1.0), (Theme::light(), 0.0)] {
            let (over, share) = super::super::tint(&th);
            let glass = [over.0, over.1, over.2].map(|v| ((v * share + paper * (1.0 - share)) * 255.0) as u8);
            let a = th.accents;
            // (beside the card, on the plate)
            let on = light((glass[0] as f32 / 255.0, glass[1] as f32 / 255.0, glass[2] as f32 / 255.0));
            for c in [th.text, th.dim] {
                assert!(light(c).max(on) / light(c).min(on) >= 4.5, "plate, {paper}: {}", light(c).max(on) / light(c).min(on));
            }
            // (with little light there may be words down to the edge)
            for tint in [a.focus, a.control, a.calendar, a.tasks, th.dim] {
                let mut pm = tiny_skia::Pixmap::new(40, 144).unwrap();
                pm.fill(tiny_skia::Color::from_rgba8(glass[0], glass[1], glass[2], 255));
                card(&mut Ui::new(&mut Painter::new(pm.as_mut(), 1.0, &mut text), &th, 1.0, None), Rect::new(0.0, 0.0, 40.0, 144.0), tint, 0.45);
                for (y, c) in [(134, th.text), (124, th.dim)] {
                    let p = pm.pixel(20, y).unwrap();
                    let on = light((p.red() as f32 / 255.0, p.green() as f32 / 255.0, p.blue() as f32 / 255.0));
                    let c = light(c);
                    assert!(c.max(on) / c.min(on) >= 4.5, "little light, {paper} {tint:?} at {y}: {}", c.max(on) / c.min(on));
                }
            }
            for tint in [a.calendar, a.focus, a.water, a.prayer, a.tasks, a.shelf, a.control, processor_of(&th), charge_of(&th, (0.6, false))] {
                let mut pm = tiny_skia::Pixmap::new(40, 144).unwrap();
                pm.fill(tiny_skia::Color::from_rgba8(glass[0], glass[1], glass[2], 255));
                card(&mut Ui::new(&mut Painter::new(pm.as_mut(), 1.0, &mut text), &th, 1.0, None), Rect::new(0.0, 0.0, 40.0, 144.0), tint, 1.0);
                // (the lowest letters end 17 above the edge)
                for y in [3, 20, 72, 110, 118, 127] {
                    let p = pm.pixel(20, y).unwrap();
                    let on = light((p.red() as f32 / 255.0, p.green() as f32 / 255.0, p.blue() as f32 / 255.0));
                    // (down in the light there is only the text's own colour)
                    for c in if y > 100 { vec![th.text] } else { vec![th.text, th.dim, tint] } {
                        let c = light(c);
                        assert!(c.max(on) / c.min(on) >= 4.5, "{paper} {tint:?} at {y}: {}", c.max(on) / c.min(on));
                    }
                }
            }
        }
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
