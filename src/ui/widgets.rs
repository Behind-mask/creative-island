//! The controls themselves.

use super::access::Is;
use super::theme::{Style, Theme};
use super::{away, Axis, Rect, Ui};
use crate::draw::{Align, Icon, Rgb};

/// How strong the tone behind an icon in the same colour is under the pointer.
pub const HOVERED_TINT: f32 = 0.30;
/// Rings are drawn finer than they are asked for: so much of it.
const FINE: f32 = 0.6;
/// How far a filled button goes from its text under the pointer.
const OVER: f32 = 0.16;

/// Controls on glass are a veil of white: how much of it.
pub fn veil(th: &Theme, over: bool) -> f32 {
    if th.style == Style::Gradient {
        return if over { 0.15 } else { 0.085 };
    }
    match (th.is_dark(), over) {
        (true, false) => 0.03,
        (true, true) => 0.10,
        (false, false) => 0.16,
        (false, true) => 0.42,
    }
}

/// The same where controls are flat: a little of the letters' colour.
pub fn ink(th: &Theme, over: bool) -> f32 {
    match (th.night || th.style == Style::Gradient, over) {
        (true, false) => 0.09,
        (true, true) => 0.16,
        (false, false) => 0.065,
        (false, true) => 0.11,
    }
}

/// How much of an accent there is in a pale tone of it, where the other themes have `k`: white is read on that,
/// and in the gradient theme what is below is not dark.
pub fn paler(th: &Theme, k: f32) -> f32 {
    if th.style == Style::Gradient { k * 0.4 } else { k }
}

/// Height in window points of a line of text of `size` typographic points.
pub fn line_height(size: f32) -> f32 {
    (size * 4.0 / 3.0 * 1.25).ceil()
}

impl<A> Ui<'_, '_, A> {
    /// One line of text, centred on `cy`. Returns its width.
    #[allow(clippy::too_many_arguments)]
    pub fn label(&mut self, s: &str, x: f32, cy: f32, size: f32, bold: bool, rgb: Rgb, max_w: Option<f32>, align: Align) -> f32 {
        self.p.text(s, x, cy - line_height(size) / 2.0, size, bold, rgb, self.a, max_w, align)
    }

    fn surface(&mut self, r: Rect, radius: f32) {
        let over = self.hovered(r);
        self.face(r, radius, over, 1.0);
    }

    /// Paint in `r` and nowhere else; what can be pressed or written in is there as far as it is in sight.
    pub fn inside(&mut self, r: Rect, f: impl FnOnce(&mut Ui<A>)) {
        if r.w <= 1.0 || r.h <= 1.0 {
            return;
        }
        let (th, a, at) = (*self.theme, self.a, self.pointer.filter(|(x, y)| r.contains(*x, *y)));
        let (spot, tone, flat, of) = (self.spot, self.tone, self.flat, self.of.clone());
        let (mut hits, mut fields) = (Vec::new(), Vec::new());
        self.p.below(r.x, r.y, r.w, r.h, r.y, |p| {
            let mut inner = Ui::new(p, &th, a, at);
            (inner.spot, inner.tone, inner.flat, inner.of) = (spot, tone, flat, of);
            f(&mut inner);
            (hits, fields) = (std::mem::take(&mut inner.hits), std::mem::take(&mut inner.fields));
        });
        let seen = |b: &mut Rect| {
            let (x0, y0) = (b.x.max(r.x), b.y.max(r.y));
            let (x1, y1) = ((b.x + b.w).min(r.x + r.w), (b.y + b.h).min(r.y + r.h));
            *b = Rect::new(x0, y0, x1 - x0, y1 - y0);
            b.w > 4.0 && b.h > 4.0
        };
        hits.retain_mut(|h| seen(&mut h.rect));
        fields.retain_mut(|f| seen(&mut f.rect));
        self.hits.append(&mut hits);
        self.fields.append(&mut fields);
    }

    /// What a control is on, `much` of it: flat, or on glass a veil with a hairline.
    pub fn face(&mut self, r: Rect, radius: f32, over: bool, much: f32) {
        let th = self.theme;
        if self.flat && th.style.is_clear() {
            return self.p.round_rect(r.x, r.y, r.w, r.h, radius, th.text, crate::ui::widgets::ink(th, over) * much * self.a);
        }
        if th.style.is_clear() {
            // (the light comes from above: stronger there, and so is the line round it)
            let v = veil(th, over) * much;
            return self.glass(r, radius, (v * 1.25, v * 0.75), much.min(1.0));
        }
        self.p.round_rect(r.x, r.y, r.w, r.h, radius, if over { th.control_hover } else { th.control }, much * self.a);
    }

    /// A piece of glass, `much` of it: it has a light in it under the pointer, and gives way when it is pressed.
    fn glass(&mut self, r: Rect, radius: f32, veil: (f32, f32), much: f32) {
        let th = self.theme;
        let by = self.push.filter(|(p, _)| r.x >= p.x - 3.0 && r.y >= p.y - 3.0 && r.x + r.w <= p.x + p.w + 3.0 && r.y + r.h <= p.y + p.h + 3.0).map_or(0.0, |(_, k)| k * 2.0);
        let r = Rect::new(r.x + by, r.y + by, r.w - 2.0 * by, r.h - 2.0 * by);
        if th.style == Style::Gradient {
            // (a veil that flows from pale to nearly nothing, and no edge)
            return self.p.sheen(r.x, r.y, r.w, r.h, radius, (veil.0 * 1.15, veil.1 * 0.80), crate::draw::WHITE, 0.0, None, self.a);
        }
        let spot = self.spot.filter(|(x, y, _)| r.contains(*x, *y)).map(|(x, y, k)| (x, y, k * if th.is_dark() { 0.16 } else { 0.5 }));
        // (in the light look the edge is white, too: it is light, not a line)
        let line = if th.is_dark() { 0.85 } else { 1.0 };
        self.p.sheen(r.x, r.y, r.w, r.h, radius, veil, crate::draw::WHITE, line * much, spot, self.a);
    }

    /// Between two parts of a page. On glass it fades away at its ends.
    pub fn divider(&mut self, x: f32, y: f32, h: f32) {
        let th = self.theme;
        match th.style {
            Style::Glass | Style::Gradient => self.p.divider(x, y, h, th.edge, 0.16 * self.a),
            _ => self.p.round_rect(x, y, 1.0, h, 0.0, th.faint, self.a),
        }
    }

    /// The thin line round what is on glass; nothing in the other themes.
    pub fn hairline(&mut self, r: Rect, radius: f32, much: f32) {
        let th = self.theme;
        if th.style == Style::Glass {
            let a = if th.is_dark() { 0.13 } else { 0.10 };
            self.p.hairline(r.x + 0.4, r.y + 0.4, r.w - 0.8, r.h - 0.8, (radius - 0.4).max(0.0), 0.8, th.edge, a * much.min(1.0) * self.a);
        }
    }

    /// A quiet surface for a list or a message.
    pub fn card(&mut self, r: Rect, radius: f32) {
        self.face(r, radius, false, 0.55);
    }

    /// What is on, chosen or to be done next: its colour, and that of what is written on it.
    pub fn active(&self, accent: Rgb) -> (Rgb, Rgb) {
        self.block(accent).map_or((accent, self.theme.on_accent), |b| (b.fill, b.text))
    }

    /// The same as a plate. Returns the colour for what is written on it.
    pub fn filled(&mut self, r: Rect, radius: f32, accent: Rgb) -> Rgb {
        let (back, text) = self.active(accent);
        let back = if self.hovered(r) { away(back, text, OVER) } else { back };
        self.p.round_rect(r.x, r.y, r.w, r.h, radius, back, self.a);
        text
    }

    /// A plate in a pale tone of `accent`.
    fn pale(&mut self, r: Rect, radius: f32, accent: Rgb, over: f32) {
        // (on a block all colours are that of the text: a tone of it would take the text's contrast)
        if accent == self.theme.text {
            return self.surface(r, radius);
        }
        // (the light glass theme's colours are dark: less of them is enough)
        let k = paler(self.theme, if self.theme.style == Style::Glass && !self.theme.is_dark() { 0.6 } else { 1.0 });
        let clear = self.theme.style == Style::Glass && self.theme.is_dark();
        if clear {
            self.glass(r, radius, (0.0, 0.0), 1.0);
        }
        self.p.round_rect(r.x, r.y, r.w, r.h, radius, accent, self.a * k * if self.hovered(r) { over } else { 0.24 });
        if !clear {
            self.hairline(r, radius, 1.0);
        }
    }

    /// How full something is: a thin bar around `cy`, in the matte theme a row of fine upright ticks.
    pub fn meter(&mut self, x: f32, cy: f32, w: f32, part: f32, rgb: Rgb) {
        let (part, faint) = (if part.is_finite() { part.clamp(0.0, 1.0) } else { 0.0 }, self.theme.faint);
        if self.theme.style == Style::Matte {
            return self.ticks(Rect::new(x, cy - 5.0, w, 10.0), (w / 5.0).round().max(2.0) as usize, part, rgb);
        }
        self.p.round_rect(x, cy - 2.0, w, 4.0, 2.0, faint, 0.8 * self.a);
        if part > 0.0 {
            self.p.round_rect(x, cy - 2.0, (w * part).max(4.0), 4.0, 2.0, rgb, self.a);
        }
    }

    /// `n` upright ticks over all of `r`, `part` of them bright.
    pub fn ticks(&mut self, r: Rect, n: usize, part: f32, rgb: Rgb) {
        const W: f32 = 2.0;
        let (step, lit) = ((r.w - W) / (n.max(2) - 1) as f32, part * n as f32);
        for i in 0..n {
            // (a little is to be seen, too)
            let on = (i as f32) + 0.5 <= lit || i == 0 && part > 0.0;
            self.p.round_rect(r.x + step * i as f32, r.y, W, r.h, W / 2.0, if on { rgb } else { self.theme.faint }, self.a);
        }
    }

    /// The size at which a text fits into `w`: `size`, or a little smaller.
    pub fn fitting(&mut self, s: &str, size: f32, bold: bool, w: f32) -> f32 {
        (size * (w - 1.0) / self.p.text_width(s, size, bold).max(1.0)).clamp(size.min(6.5), size)
    }

    /// The same for a name that is not ours: where even the smallest letters don't help, it is cut
    /// off at a size one can read.
    pub fn readable(&mut self, s: &str, size: f32, bold: bool, w: f32) -> f32 {
        let small = self.fitting(s, size, bold, w);
        if self.p.text_width(s, small, bold) > w { size.min(8.0) } else { small }
    }

    /// Bold text from `x` on, a little smaller where it would not fit.
    #[allow(clippy::too_many_arguments)]
    pub fn name(&mut self, s: &str, x: f32, cy: f32, size: f32, rgb: Rgb, w: f32) -> f32 {
        let size = (size * (w - 1.0) / self.p.text_width(s, size, true).max(1.0)).clamp(7.0, size);
        self.label(s, x, cy, size, true, rgb, Some(w), Align::Left)
    }

    /// Text in the middle of `cx`, smaller where it would not fit.
    #[allow(clippy::too_many_arguments)]
    pub fn small(&mut self, s: &str, cx: f32, cy: f32, size: f32, rgb: Rgb, w: f32) -> f32 {
        let size = (size * (w - 1.0) / self.p.text_width(s, size, false).max(1.0)).clamp(6.0, size);
        self.label(s, cx, cy, size, false, rgb, Some(w), Align::Center)
    }

    /// A plain button.
    pub fn button(&mut self, r: Rect, label: &str, act: A) {
        self.surface(r, (r.h / 2.0).min(10.0));
        let text = self.theme.text;
        self.label(label, r.x + r.w / 2.0, r.y + r.h / 2.0, 9.5, true, text, Some(r.w - 12.0), Align::Center);
        self.click(r, label, act);
    }

    /// A button in a pale tone of `accent`. (Its text is not in that colour: too little contrast.)
    pub fn tint_button(&mut self, r: Rect, label: &str, accent: Rgb, act: A) {
        self.pale(r, r.h / 2.0, accent, 0.36);
        let size = if r.h > 32.0 { 10.5 } else { 9.5 };
        self.label(label, r.x + r.w / 2.0, r.y + r.h / 2.0, size, true, self.theme.text, Some(r.w - 12.0), Align::Center);
        self.click(r, label, act);
    }

    /// A button filled with `accent`: the thing to do next. None as action: not yet.
    pub fn filled_button(&mut self, r: Rect, label: &str, accent: Rgb, act: Option<A>) {
        let fg = match &act {
            Some(_) => self.filled(r, r.h / 2.0, accent),
            None => {
                self.p.round_rect(r.x, r.y, r.w, r.h, r.h / 2.0, self.theme.faint, self.a * 0.6);
                self.theme.dim
            }
        };
        self.label(label, r.x + r.w / 2.0, r.y + r.h / 2.0, 9.5, true, fg, Some(r.w - 12.0), Align::Center);
        if let Some(act) = act {
            self.click(r, label, act);
        }
    }

    /// A button in a pale tone with an icon before its text, as wide as that. Returns the width.
    #[allow(clippy::too_many_arguments)]
    pub fn tint_icon_button(&mut self, x: f32, cy: f32, h: f32, icon: Icon, label: &str, accent: Rgb, act: A) -> f32 {
        let w = self.p.text_width(label, 10.0, true) + h + 14.0;
        let r = Rect::new(x, cy - h / 2.0, w, h);
        self.pale(r, h / 2.0, accent, 0.36);
        self.p.icon(icon, x + h / 2.0 - 5.0, cy - 8.0, 16.0, accent, self.a);
        let text = self.theme.text;
        self.label(label, x + h / 2.0 + 17.0, cy, 10.0, true, text, None, Align::Left);
        self.click(r, label, act);
        w
    }

    /// A value between a button for less and one for more, `w` wide in all. Each has its
    /// name and what it does (None: no further).
    pub fn stepper(&mut self, x: f32, cy: f32, w: f32, value: &str, less: (&str, Option<A>), more: (&str, Option<A>)) {
        let of = if self.of.is_empty() { value.to_string() } else { format!("{}, {value}", self.of) };
        self.of(&of, |ui| {
            ui.icon_button(Icon::ChevronLeft, x + 13.0, cy, 26.0, None, less.0, less.1);
            ui.icon_button(Icon::ChevronRight, x + w - 13.0, cy, 26.0, None, more.0, more.1);
        });
        let c = self.theme.text;
        self.label(value, x + w / 2.0, cy, 9.5, true, c, Some(w - 56.0), Align::Center);
    }

    /// A round button with an icon, in a pale tone of `accent` or grey; in the colour theme on its block.
    #[allow(clippy::too_many_arguments)]
    pub fn round_button(&mut self, icon: Icon, cx: f32, cy: f32, d: f32, accent: Option<Rgb>, label: &str, act: A) {
        let r = Rect::new(cx - d / 2.0, cy - d / 2.0, d, d);
        let fg = match accent {
            // (what deletes or warns stays pale: there may be one in every row)
            Some(c) if c != self.theme.accents.calendar && self.block(c).is_some() => self.filled(r, d / 2.0, c),
            Some(c) => {
                self.pale(r, d / 2.0, c, HOVERED_TINT);
                c
            }
            None => {
                self.surface(r, d / 2.0);
                self.theme.text
            }
        };
        let s = d * 0.42;
        self.p.icon(icon, cx - s / 2.0, cy - s / 2.0, s, fg, self.a);
        self.click(r, label, act);
    }

    /// On or off, its right end at `right`. None as action: it can't be changed now.
    pub fn switch(&mut self, right: f32, cy: f32, on: bool, label: &str, act: Option<A>) {
        let glass = self.theme.style.is_clear();
        let (w, h) = if glass { (40.0, 24.0) } else { (38.0, 22.0) };
        let r = Rect::new(right - w, cy - h / 2.0, w, h);
        let (lit, on_it) = self.active(self.theme.accents.control);
        let a = self.a * if act.is_some() { 1.0 } else { 0.4 };
        if glass {
            // (no line round it: where the knob is tells what it is, and off is a quiet grey)
            let (track, much) = if on { (lit, 1.0) } else { (self.theme.text, 0.25) };
            self.p.round_rect(r.x, r.y, w, h, h / 2.0, track, a * much);
            let (x, knob) = if on { (r.x + w - h / 2.0, if self.flat { crate::draw::WHITE } else { on_it }) } else { (r.x + h / 2.0, crate::draw::WHITE) };
            self.p.circle(x, cy + 0.8, h / 2.0 - 1.8, crate::draw::BLACK, a * 0.14);
            self.p.circle(x, cy, h / 2.0 - 2.4, knob, a);
        } else {
            let track = if on { lit } else { self.theme.faint };
            self.p.round_rect(r.x, r.y, w, h, h / 2.0, track, a);
            let (x, knob) = if on { (r.x + w - h / 2.0, on_it) } else { (r.x + h / 2.0, self.theme.dim) };
            if !on {
                // the track alone can hardly be told from what is behind it
                self.p.frame(r.x + 0.5, r.y + 0.5, w - 1.0, h - 1.0, h / 2.0 - 0.5, 1.0, self.theme.dim, a);
            }
            self.p.circle(x, cy, h / 2.0 - 3.0, knob, a);
        }
        if let Some(act) = act {
            self.click_is(r, label, Is::Switch(on), act);
        }
    }

    /// The main button of a page, in its accent colour, as wide as its text. Returns the width.
    pub fn pill_button(&mut self, x: f32, y: f32, h: f32, icon: Option<Icon>, label: &str, accent: Rgb, act: A) -> f32 {
        let extra = if icon.is_some() { 20.0 } else { 0.0 };
        let w = self.p.text_width(label, 9.5, true) + 28.0 + extra;
        let r = Rect::new(x, y, w, h);
        let fg = self.filled(r, h / 2.0, accent);
        if let Some(i) = icon {
            self.p.icon(i, x + 12.0, y + h / 2.0 - 7.0, 14.0, fg, self.a);
        }
        self.label(label, x + 14.0 + extra, y + h / 2.0, 9.5, true, fg, None, Align::Left);
        self.click(r, label, act);
        w
    }

    /// An icon in a round button `d` across; `on`: filled with this colour.
    /// None as action: greyed out.
    #[allow(clippy::too_many_arguments)]
    pub fn icon_button(&mut self, icon: Icon, cx: f32, cy: f32, d: f32, on: Option<Rgb>, label: &str, act: Option<A>) {
        let r = Rect::new(cx - d / 2.0, cy - d / 2.0, d, d);
        let fg = match on {
            Some(c) => self.filled(r, d / 2.0, c),
            None => {
                if act.is_some() {
                    self.surface(r, d / 2.0);
                }
                self.theme.text
            }
        };
        let s = d * 0.5;
        let a = self.a * if act.is_some() { 1.0 } else { 0.35 };
        self.p.icon(icon, cx - s / 2.0, cy - s / 2.0, s, fg, a);
        if let Some(act) = act {
            self.click(r, label, act);
        }
    }

    /// Progress around a circle, from the top.
    pub fn ring(&mut self, cx: f32, cy: f32, r: f32, width: f32, fraction: f32, rgb: Rgb) {
        let (faint, width) = (self.theme.faint, width * FINE);
        self.p.arc(cx, cy, r, 0.0, 360.0, width, faint, self.a * 0.7);
        self.p.arc(cx, cy, r, 0.0, 360.0 * fraction.clamp(0.0, 1.0), width, rgb, self.a);
    }

    /// A bar filled up to `value` (0..1) that follows the pointer. Upright ones carry an
    /// icon at the bottom.
    #[allow(clippy::too_many_arguments)]
    pub fn slider(&mut self, r: Rect, axis: Axis, value: f32, icon: Option<Icon>, rgb: Rgb, label: &str, act: impl Fn(f32) -> A + 'static) {
        let v = value.clamp(0.0, 1.0);
        let radius = r.w.min(r.h) / 2.0;
        let faint = self.theme.faint;
        self.p.round_rect(r.x, r.y, r.w, r.h, radius, faint, self.a * 0.7);
        if v > 0.0 {
            self.p.push_clip(r.x, r.y, r.w, r.h, radius);
            match axis {
                Axis::Horizontal => self.p.round_rect(r.x, r.y, r.w * v, r.h, 0.0, rgb, self.a),
                Axis::Vertical => self.p.round_rect(r.x, r.y + r.h * (1.0 - v), r.w, r.h * v, 0.0, rgb, self.a),
            }
            self.p.pop_clip();
        }
        if let Some(i) = icon {
            let s = 16.0;
            let (cx, cy) = match axis {
                Axis::Horizontal => (r.x + radius, r.y + r.h / 2.0),
                Axis::Vertical => (r.x + r.w / 2.0, r.y + r.h - radius),
            };
            // readable on the filled part and on the empty one
            let covered = match axis {
                Axis::Horizontal => r.w * v > radius,
                Axis::Vertical => r.h * v > radius,
            };
            let fg = if covered { self.theme.bg_bottom } else { self.theme.text };
            self.p.icon(i, cx - s / 2.0, cy - s / 2.0, s, fg, self.a);
        }
        self.drag(r, axis, label, value, act);
    }

    /// Several choices side by side, one of them chosen.
    pub fn segmented(&mut self, r: Rect, labels: &[&str], chosen: usize, act: impl Fn(usize) -> A) {
        if labels.is_empty() {
            return;
        }
        let (text, dim) = (self.theme.text, self.theme.dim);
        self.face(r, r.h / 2.0, false, 0.6);
        let w = r.w / labels.len() as f32;
        for (i, l) in labels.iter().enumerate() {
            let s = Rect::new(r.x + w * i as f32, r.y, w, r.h);
            let mut fg = if i == chosen || self.hovered(s) { text } else { dim };
            if i == chosen {
                let (on, round) = (Rect::new(s.x + 2.0, s.y + 2.0, s.w - 4.0, s.h - 4.0), s.h / 2.0 - 2.0);
                match self.block(self.tone.unwrap_or(self.theme.accents.control)) {
                    Some(b) => {
                        self.p.round_rect(on.x, on.y, on.w, on.h, round, b.fill, self.a);
                        fg = b.text;
                    }
                    None if self.flat && self.theme.style.is_clear() => {
                        let light = !self.theme.night && self.theme.style != Style::Gradient;
                        if light {
                            self.p.round_rect(on.x, on.y + 0.8, on.w, on.h, round, crate::draw::BLACK, 0.13 * self.a);
                        }
                        self.p.round_rect(on.x, on.y, on.w, on.h, round, crate::draw::WHITE, self.a * if light { 1.0 } else { 0.20 });
                    }
                    None => self.face(on, round, true, 1.0),
                }
            }
            let size = (9.0 * (w - 9.0) / self.p.text_width(l, 9.0, i == chosen).max(1.0)).clamp(7.0, 9.0);
            self.label(l, s.x + w / 2.0, s.y + s.h / 2.0, size, i == chosen, fg, Some(w - 8.0), Align::Center);
            self.click_is(s, l, Is::Choice(i == chosen), act(i));
        }
    }

    /// A sign for each page around `cx`, between `from` and `to`; the current page's is a pill with its
    /// name. `open`: how much each of them is that (all together 1), so the pill glides from one to the
    /// other. Returns where they begin and end.
    #[allow(clippy::too_many_arguments)]
    pub fn tabs(&mut self, cx: f32, cy: f32, (from, to): (f32, f32), items: &[(Icon, &str)], open: &[f32], current: usize, act: impl Fn(usize) -> A) -> (f32, f32) {
        const STEP: f32 = 31.0;
        const LEAST: f32 = 20.0;
        const H: f32 = 28.0;
        const SIGN: f32 = 14.0;
        const SIZE: f32 = 9.5;
        let n = items.len() as f32;
        let open = |i: usize| open.get(i).copied().unwrap_or(0.0).clamp(0.0, 1.0);
        // (a very long name must leave room for the signs)
        let most = (to - from - n * LEAST - 16.0).max(20.0);
        let names: Vec<f32> = items.iter().map(|(_, name)| self.p.text_width(name, SIZE, true).min(most)).collect();
        let more: f32 = names.iter().enumerate().map(|(i, w)| open(i) * (w + 14.0)).sum();
        let step = ((to - from - more) / n.max(1.0)).clamp(LEAST, STEP);
        let all = step * n + more;
        let left = (cx - all / 2.0).min(to - all).max(from);
        let (mut x, mut pill, mut sum) = (left, (0.0, 0.0), 0.0);
        let places: Vec<Rect> = names.iter().enumerate().map(|(i, name)| {
            let w = step + open(i) * (name + 14.0);
            (pill, sum) = ((pill.0 + open(i) * x, pill.1 + open(i) * (step + name + 14.0)), sum + open(i));
            x += w;
            Rect::new(x - w, cy - H / 2.0, w, H)
        }).collect();
        let pill = if sum > 0.0 { Rect::new(pill.0 / sum, cy - H / 2.0, pill.1 / sum, H) } else { Rect::new(0.0, 0.0, 0.0, 0.0) };
        if sum > 0.0 {
            // (between two pages it is a drop: longer and a little higher, until it has arrived)
            let on_its_way = (4.0 * (0..items.len()).map(|i| open(i) * (1.0 - open(i))).sum::<f32>() / 2.0).min(1.0);
            let (dx, dy) = if self.theme.style.is_clear() { (9.0 * on_its_way, 2.5 * on_its_way) } else { (0.0, 0.0) };
            let drop = Rect::new(pill.x - dx, pill.y - dy, pill.w + 2.0 * dx, pill.h + 2.0 * dy);
            self.face(drop, drop.h / 2.0, true, 1.0);
        }
        let text = self.theme.text;
        for (i, ((icon, name), r)) in items.iter().zip(&places).enumerate() {
            let (on, over) = (open(i), self.hovered(*r));
            if over && i != current {
                self.face(Rect::new(r.x + 1.0, r.y, r.w - 2.0, r.h), H / 2.0, false, 0.7 * (1.0 - on));
            }
            // (the sign moves to the left end of the pill)
            let x = r.x + (step - SIGN) / 2.0 + 3.0 * on;
            let strong = if over { 1.0 } else { 0.70 + 0.30 * on };
            self.p.icon(*icon, x, cy - SIGN / 2.0, SIGN, text, self.a * strong);
            // (a name is only to be seen where the pill is)
            let there = 1.0 - (pill.x - r.x).abs().max((pill.x + pill.w - r.x - r.w).abs()) / 24.0;
            if on > 0.6 && there > 0.0 {
                let a = self.a;
                self.a *= there;
                self.label(name, x + SIGN + 7.0, cy, SIZE, true, text, Some(names[i] + 1.0), Align::Left);
                self.a = a;
            }
            self.click_is(*r, name, Is::Tab(i == current), act(i));
        }
        (left, left + all)
    }

    /// A button that is only its sign until the pointer is on it.
    pub fn quiet_button(&mut self, icon: Icon, cx: f32, cy: f32, d: f32, label: &str, act: A) {
        let r = Rect::new(cx - d / 2.0, cy - d / 2.0, d, d);
        let over = self.hovered(r);
        if over {
            self.surface(r, d / 2.0);
        }
        let (s, c) = (d * 0.5, if over { self.theme.text } else { self.theme.dim });
        self.p.icon(icon, cx - s / 2.0, cy - s / 2.0, s, c, self.a);
        self.click(r, label, act);
    }

    /// A row of a list: an icon in the accent colour, a title and a dim text at the right.
    #[allow(clippy::too_many_arguments)]
    pub fn list_row(&mut self, r: Rect, icon: Icon, accent: Rgb, title: &str, side: &str, act: A) {
        self.surface(r, (r.h / 2.0).min(10.0));
        let cy = r.y + r.h / 2.0;
        self.p.icon(icon, r.x + 10.0, cy - 7.0, 14.0, accent, self.a);
        let (text, dim) = (self.theme.text, self.theme.dim);
        let side_w = if side.is_empty() {
            0.0
        } else {
            self.label(side, r.x + r.w - 12.0, cy, 8.5, false, dim, None, Align::Right) + 10.0
        };
        self.label(title, r.x + 32.0, cy, 9.5, true, text, Some((r.w - 44.0 - side_w).max(0.0)), Align::Left);
        self.click(r, title, act);
    }

    /// Playback progress: a wave up to the position, a straight line after it. `phase`
    /// (radians) moves the wave. With an action there is a round handle to drag.
    pub fn progress_wave(&mut self, r: Rect, fraction: f32, phase: f32, rgb: Rgb, label: &str, act: Option<Box<dyn Fn(f32) -> A>>)
    where
        A: 'static,
    {
        const LENGTH: f32 = 27.0; // of one wave
        let f = fraction.clamp(0.0, 1.0);
        let (cy, at) = (r.y + r.h / 2.0, r.x + r.w * f);
        let faint = self.theme.faint;
        if at < r.x + r.w {
            self.p.polyline(&[(at, cy), (r.x + r.w, cy)], 3.0, faint, self.a);
        }
        let height = (r.h / 2.0 - 2.0).clamp(0.0, 3.5);
        if at > r.x {
            self.p.wavy(r.x, at, 3.0, rgb, self.a, |x| {
                // calm near both ends, so it meets the handle
                let calm = ((x - r.x).min(at - x) / 10.0).clamp(0.0, 1.0);
                cy + height * calm * ((x - r.x) / LENGTH * std::f32::consts::TAU + phase).sin()
            });
        }
        if let Some(act) = act {
            self.p.circle(at, cy, 6.0, rgb, self.a);
            self.drag(r, Axis::Horizontal, label, f, act);
        }
    }
}

#[cfg(test)]
mod tests {
    use tiny_skia::Pixmap;
    use crate::draw::WHITE;

    use super::*;
    use crate::draw::{Painter, TextEngine};
    use crate::ui::theme::Theme;
    use crate::ui::{hit_at, Hit};

    #[derive(Clone, Debug, PartialEq)]
    enum Do {
        Tap,
        Pick(usize),
        Set(f32),
    }

    fn with_ui(f: impl FnOnce(&mut Ui<Do>)) -> (Pixmap, Vec<Hit<Do>>) {
        let (mut pm, mut text, theme) = (Pixmap::new(300, 100).unwrap(), TextEngine::new(), Theme::dark());
        let mut p = Painter::new(pm.as_mut(), 1.0, &mut text);
        let mut ui = Ui::new(&mut p, &theme, 1.0, None);
        f(&mut ui);
        let hits = std::mem::take(&mut ui.hits);
        (pm, hits)
    }

    fn act(hits: &[Hit<Do>], x: f32, y: f32) -> Option<Do> {
        hit_at(hits, x, y).map(|h| h.action(x, y))
    }

    #[test]
    fn controls_note_what_they_do() {
        let (_, hits) = with_ui(|ui| {
            ui.button(Rect::new(0.0, 0.0, 80.0, 28.0), "OK", Do::Tap);
            ui.segmented(Rect::new(100.0, 0.0, 90.0, 28.0), &["A", "B", "C"], 0, Do::Pick);
            ui.slider(Rect::new(200.0, 0.0, 30.0, 100.0), Axis::Vertical, 0.5, Some(Icon::Sun), (1.0, 1.0, 1.0), "Brightness", Do::Set);
            ui.icon_button(Icon::Next, 270.0, 50.0, 30.0, None, "Next", None);
        });
        assert_eq!(act(&hits, 40.0, 14.0), Some(Do::Tap));
        assert_eq!(act(&hits, 175.0, 14.0), Some(Do::Pick(2)));
        assert_eq!(act(&hits, 215.0, 25.0), Some(Do::Set(0.75)));
        assert_eq!(act(&hits, 270.0, 50.0), None, "greyed out");
        assert_eq!(hits.iter().map(|h| h.label.as_str()).collect::<Vec<_>>(), ["OK", "A", "B", "C", "Brightness"]);
    }

    #[test]
    fn every_dot_can_be_hit() {
        let names = ["1", "2", "3", "4", "5"];
        let (_, hits) = with_ui(|ui| _ = ui.tabs(150.0, 50.0, (0.0, 300.0), &names.map(|n| (Icon::Note, n)), &[0.0, 1.0, 0.0], 1, Do::Pick));
        for (i, h) in hits.iter().enumerate() {
            let x = h.rect.x + h.rect.w / 2.0;
            assert_eq!(act(&hits, x, 50.0), Some(Do::Pick(i)));
            assert_eq!(act(&hits, x, 60.0), Some(Do::Pick(i)), "a little below");
        }
        let (first, last) = (hits[0].rect, hits[4].rect);
        assert!((first.x + last.x + last.w - 300.0).abs() < 0.01, "centred");
    }

    #[test]
    fn slider_fills_to_its_value() {
        let (pm, _) = with_ui(|ui| {
            ui.slider(Rect::new(10.0, 40.0, 200.0, 10.0), Axis::Horizontal, 0.5, None, (1.0, 0.0, 0.0), "Volume", Do::Set)
        });
        let red = |x: u32, y: u32| pm.pixel(x, y).unwrap().red();
        assert_eq!(red(100, 45), 255);
        assert!(red(120, 45) < 100);
        assert_eq!(pm.pixel(10, 40).unwrap().alpha(), 0, "round ends");
    }

    #[test]
    fn progress_can_be_out_of_range() {
        for f in [-1.0, 0.0, 0.001, 1.0, 7.0, f32::NAN] {
            let (_, hits) = with_ui(|ui| {
                ui.progress_wave(Rect::new(10.0, 40.0, 200.0, 12.0), f, 0.0, (1.0, 1.0, 1.0), "Seek", Some(Box::new(Do::Set)));
                ui.ring(250.0, 50.0, 20.0, 4.0, f, (1.0, 1.0, 1.0));
            });
            assert_eq!(act(&hits, 110.0, 46.0), Some(Do::Set(0.5)));
        }
    }

    /// WCAG contrast of two colours, 1 to 21.
    fn contrast(a: Rgb, b: Rgb) -> f32 {
        let lum = |c: Rgb| {
            let f = |v: f32| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
            0.2126 * f(c.0) + 0.7152 * f(c.1) + 0.0722 * f(c.2)
        };
        let (x, y) = (lum(a), lum(b));
        (x.max(y) + 0.05) / (x.min(y) + 0.05)
    }

    #[test]
    fn letters_are_readable_on_every_part() {
        use crate::ui::{blend, on_block};
        for (name, th) in crate::ui::theme::all() {
            let is = |what: &str, a: Rgb, b: Rgb, least: f32| assert!(contrast(a, b) >= least, "{name} {what}: {}", contrast(a, b));
            let c = th.accents;
            let accents = [c.music, c.focus, c.water, c.prayer, c.tasks, c.calendar, c.shelf, c.income, c.expense, c.control];
            for bg in [th.bg_top, th.bg_bottom] {
                let face = |over: bool| if th.style.is_clear() { blend(bg, WHITE, veil(&th, over)) } else if over { th.control_hover } else { th.control };
                is("button", th.text, face(false), 4.5);
                is("button under the pointer", th.text, face(true), 4.5);
                is("hint on a card", th.dim, blend(bg, face(false), if th.style.is_clear() { 1.0 } else { 0.55 }), 4.5);
                for a in accents {
                    is("text on a pale button", th.text, blend(bg, a, paler(&th, 0.36)), 4.5);
                }
            }
            let (mut pm, mut text) = (Pixmap::new(4, 4).unwrap(), TextEngine::new());
            let mut p = Painter::new(pm.as_mut(), 1.0, &mut text);
            let ui: Ui<Do> = Ui::new(&mut p, &th, 1.0, None);
            for a in accents {
                let (back, fg) = ui.active(a);
                is("what is on", fg, back, 4.5);
                is("the same under the pointer", fg, away(back, fg, OVER), 4.5);
                let Some(b) = ui.block(a) else { continue };
                let on = on_block(&b, &th);
                for back in [on.bg_top, on.control, on.control_hover] {
                    is("text on a block", on.text, back, 4.5);
                }
                is("hint on a block", on.dim, on.bg_top, 4.5);
                is("button on a block", on.on_accent, on.accents.control, 4.5);
            }
            assert_eq!(ui.block(c.control).is_some(), th.style == Style::Colour);
        }
    }

    #[test]
    fn a_block_keeps_what_was_drawn_before() {
        let th = Theme::of(Style::Colour, true);
        let (mut pm, mut text) = (Pixmap::new(300, 100).unwrap(), TextEngine::new());
        let mut p = Painter::new(pm.as_mut(), 1.0, &mut text);
        let mut ui = Ui::new(&mut p, &th, 1.0, None);
        ui.button(Rect::new(0.0, 0.0, 80.0, 28.0), "Before", Do::Tap);
        ui.main(Rect::new(100.0, 0.0, 90.0, 60.0), th.accents.water, |ui| ui.button(Rect::new(110.0, 10.0, 60.0, 28.0), "On it", Do::Tap));
        ui.button(Rect::new(200.0, 0.0, 80.0, 28.0), "After", Do::Tap);
        assert_eq!(ui.hits.iter().map(|h| h.label.as_str()).collect::<Vec<_>>(), ["Before", "On it", "After"]);
        let fill = th.blocks.unwrap().water.fill;
        assert!((pm.pixel(145, 50).unwrap().blue() as f32 - fill.2 * 255.0).abs() < 2.0);
    }

    /// Everything on one picture, to look at:
    /// UI_GALLERY=/some/folder cargo test gallery -- --ignored
    #[test]
    #[ignore]
    fn gallery() {
        let Some(dir) = std::env::var_os("UI_GALLERY").map(std::path::PathBuf::from) else { return };
        let mut text = TextEngine::new();
        for (name, theme) in crate::ui::theme::all() {
            let s = 2.0;
            let mut pm = Pixmap::new(1420, 700).unwrap();
            pm.fill(tiny_skia::Color::from_rgba8(110, 130, 160, 255));
            let mut p = Painter::new(pm.as_mut(), s, &mut text);
            p.notch_shape(10.0, 0.0, 690.0, 330.0, 0.0, 40.0, crate::draw::NotchLook {
                glass: None, top: theme.bg_top, bottom: theme.bg_bottom, edge: theme.edge, edge_a: theme.edge_alpha, shadow: 0.0, a: 1.0,
            }, crate::draw::NotchPart::All);
            let mut ui: Ui<Do> = Ui::new(&mut p, &theme, 1.0, Some((60.0, 65.0)));
            let c = theme.accents;
            ui.label("Gallery", 40.0, 24.0, 10.0, true, theme.text, None, Align::Left);
            ui.label("Tue 22 Dec 2026", 355.0, 24.0, 9.5, false, theme.dim, None, Align::Center);
            ui.button(Rect::new(40.0, 50.0, 90.0, 30.0), "Hovered", Do::Tap);
            ui.button(Rect::new(140.0, 50.0, 90.0, 30.0), "Button", Do::Tap);
            ui.pill_button(240.0, 50.0, 30.0, Some(Icon::Drop), "+200 ml", c.water, Do::Tap);
            ui.pill_button(355.0, 50.0, 30.0, None, "Start", c.focus, Do::Tap);
            ui.icon_button(Icon::Bell, 455.0, 65.0, 30.0, Some(c.control), "On", Some(Do::Tap));
            ui.icon_button(Icon::Sliders, 495.0, 65.0, 30.0, None, "Options", Some(Do::Tap));
            ui.icon_button(Icon::Next, 535.0, 65.0, 30.0, None, "Next", None);
            ui.segmented(Rect::new(40.0, 95.0, 240.0, 28.0), &["Timer", "Pomodoro", "Stopwatch"], 1, Do::Pick);
            ui.progress_wave(Rect::new(300.0, 100.0, 260.0, 16.0), 0.6, 0.0, theme.text, "Seek", None);
            ui.list_row(Rect::new(40.0, 135.0, 240.0, 30.0), Icon::Check, c.tasks, "Reply to client about the December report", "Today", Do::Tap);
            ui.slider(Rect::new(300.0, 143.0, 260.0, 8.0), Axis::Horizontal, 0.4, None, c.control, "Volume", Do::Set);
            ui.slider(Rect::new(580.0, 50.0, 38.0, 115.0), Axis::Vertical, 0.75, Some(Icon::Sun), theme.text, "Brightness", Do::Set);
            ui.slider(Rect::new(628.0, 50.0, 38.0, 115.0), Axis::Vertical, 0.08, Some(Icon::Speaker(1)), theme.text, "Sound", Do::Set);
            for (i, (rgb, f)) in [(c.water, 0.6), (c.tasks, 0.33), (c.prayer, 0.85), (c.focus, 1.0)].into_iter().enumerate() {
                ui.ring(70.0 + 75.0 * i as f32, 210.0, 28.0, 6.0, f, rgb);
            }
            ui.p.text_block("Meeting moved to 10:30, please bring the December report and the slides we prepared last week", 360.0, 180.0, 200.0, 3, 9.5, false, theme.text, 1.0);
            use Icon::*;
            let icons = [Drop, Folder, Clipboard, Check, Plus, Close, ChevronLeft, ChevronRight, Pin, Gear, Search, Mic, Lock, Power,
                Crop, Airplane, Moon, Phone, Heart, Bell, Sliders, Expand, Translate, Location, Cloud, Rain, Snow, Storm, Fog];
            for (i, ic) in icons.into_iter().enumerate() {
                let (x, y) = (40.0 + 42.0 * (i % 15) as f32, 250.0 + 32.0 * (i / 15) as f32);
                ui.p.icon(ic, x, y, 22.0, theme.text, 1.0);
            }
            ui.tabs(355.0, 310.0, (40.0, 670.0), &["a", "Music", "c", "d", "e"].map(|n| (Icon::Note, n)), &[0.0, 1.0, 0.0, 0.0, 0.0], 1, Do::Pick);
            image::save_buffer(dir.join(format!("ui-{name}.png")), pm.data(), pm.width(), pm.height(), image::ColorType::Rgba8).unwrap();
        }
    }
}
