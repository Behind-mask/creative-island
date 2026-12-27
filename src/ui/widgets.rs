//! The controls themselves.

use super::access::Is;
use super::{Axis, Rect, Ui};
use crate::draw::{Align, Icon, Rgb};

/// How strong the tone behind an icon in the same colour is under the pointer.
pub const HOVERED_TINT: f32 = 0.30;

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
        let c = if self.hovered(r) { self.theme.control_hover } else { self.theme.control };
        self.p.round_rect(r.x, r.y, r.w, r.h, radius, c, self.a);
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
        let strength = if self.hovered(r) { 0.36 } else { 0.24 };
        self.p.round_rect(r.x, r.y, r.w, r.h, r.h / 2.0, accent, self.a * strength);
        let size = if r.h > 32.0 { 10.5 } else { 9.5 };
        self.label(label, r.x + r.w / 2.0, r.y + r.h / 2.0, size, true, self.theme.text, Some(r.w - 12.0), Align::Center);
        self.click(r, label, act);
    }

    /// A button filled with `accent`: the thing to do next. None as action: not yet.
    pub fn filled_button(&mut self, r: Rect, label: &str, accent: Rgb, act: Option<A>) {
        let (back, fg, a) = match &act {
            Some(_) => (accent, self.theme.on_accent, if self.hovered(r) { 0.85 } else { 1.0 }),
            None => (self.theme.faint, self.theme.dim, 0.6),
        };
        self.p.round_rect(r.x, r.y, r.w, r.h, r.h / 2.0, back, self.a * a);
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
        self.p.round_rect(r.x, r.y, r.w, r.h, h / 2.0, accent, self.a * if self.hovered(r) { 0.36 } else { 0.24 });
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

    /// A round button with an icon, in a pale tone of `accent` or grey.
    #[allow(clippy::too_many_arguments)]
    pub fn round_button(&mut self, icon: Icon, cx: f32, cy: f32, d: f32, accent: Option<Rgb>, label: &str, act: A) {
        let r = Rect::new(cx - d / 2.0, cy - d / 2.0, d, d);
        let fg = match accent {
            Some(c) => {
                self.p.circle(cx, cy, d / 2.0, c, self.a * if self.hovered(r) { HOVERED_TINT } else { 0.24 });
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
        const W: f32 = 38.0;
        const H: f32 = 22.0;
        let r = Rect::new(right - W, cy - H / 2.0, W, H);
        let track = if on { self.theme.accents.control } else { self.theme.faint };
        let a = self.a * if act.is_some() { 1.0 } else { 0.4 };
        self.p.round_rect(r.x, r.y, W, H, H / 2.0, track, a);
        let (x, knob) = if on { (r.x + W - H / 2.0, self.theme.on_accent) } else { (r.x + H / 2.0, self.theme.dim) };
        if !on {
            // the track alone can hardly be told from what is behind it
            self.p.frame(r.x + 0.5, r.y + 0.5, W - 1.0, H - 1.0, H / 2.0 - 0.5, 1.0, self.theme.dim, a);
        }
        self.p.circle(x, cy, H / 2.0 - 3.0, knob, a);
        if let Some(act) = act {
            self.click_is(r, label, Is::Switch(on), act);
        }
    }

    /// The main button of a page, in its accent colour, as wide as its text. Returns the width.
    pub fn pill_button(&mut self, x: f32, y: f32, h: f32, icon: Option<Icon>, label: &str, accent: Rgb, act: A) -> f32 {
        let extra = if icon.is_some() { 20.0 } else { 0.0 };
        let w = self.p.text_width(label, 9.5, true) + 28.0 + extra;
        let r = Rect::new(x, y, w, h);
        let a = self.a * if self.hovered(r) { 0.85 } else { 1.0 };
        self.p.round_rect(x, y, w, h, h / 2.0, accent, a);
        let fg = self.theme.on_accent;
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
            Some(c) => {
                self.p.circle(cx, cy, d / 2.0, c, self.a);
                self.theme.on_accent
            }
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
        let faint = self.theme.faint;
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
        let (control, hover, text, dim) = (self.theme.control, self.theme.control_hover, self.theme.text, self.theme.dim);
        self.p.round_rect(r.x, r.y, r.w, r.h, r.h / 2.0, control, self.a * 0.6);
        let w = r.w / labels.len() as f32;
        for (i, l) in labels.iter().enumerate() {
            let s = Rect::new(r.x + w * i as f32, r.y, w, r.h);
            if i == chosen {
                self.p.round_rect(s.x + 2.0, s.y + 2.0, s.w - 4.0, s.h - 4.0, s.h / 2.0 - 2.0, hover, self.a);
            }
            let fg = if i == chosen || self.hovered(s) { text } else { dim };
            self.label(l, s.x + w / 2.0, s.y + s.h / 2.0, 9.0, i == chosen, fg, Some(w - 8.0), Align::Center);
            self.click_is(s, l, Is::Choice(i == chosen), act(i));
        }
    }

    /// Page dots centred on (cx, cy); the current page's is a short bar. Returns how wide they are.
    pub fn dots(&mut self, cx: f32, cy: f32, names: &[&str], current: usize, act: impl Fn(usize) -> A) -> f32 {
        const D: f32 = 5.0;
        const BAR: f32 = 20.0;
        const GAP: f32 = 7.0;
        let n = names.len() as f32;
        let total = n * D + (n - 1.0) * GAP + if current < names.len() { BAR - D } else { 0.0 };
        let mut x = cx - total / 2.0;
        for (i, name) in names.iter().enumerate() {
            let w = if i == current { BAR } else { D };
            let r = Rect::new(x, cy - D / 2.0, w, D);
            let c = if i == current { self.theme.text } else { self.theme.faint };
            self.p.round_rect(r.x, r.y, r.w, r.h, D / 2.0, c, self.a);
            self.click_is(r, name, Is::Tab(i == current), act(i));
            x += w + GAP;
        }
        total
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
            self.p.polyline(&[(at, cy), (r.x + r.w, cy)], 4.0, faint, self.a);
        }
        let height = (r.h / 2.0 - 2.0).clamp(0.0, 3.5);
        let n = ((at - r.x) / 1.5).ceil() as usize;
        if n > 0 {
            let pts: Vec<(f32, f32)> = (0..=n).map(|i| {
                let x = r.x + (at - r.x) * i as f32 / n as f32;
                // calm near both ends, so it meets the handle
                let calm = ((x - r.x).min(at - x) / 10.0).clamp(0.0, 1.0);
                (x, cy + height * calm * ((x - r.x) / LENGTH * std::f32::consts::TAU + phase).sin())
            }).collect();
            self.p.polyline(&pts, 4.0, rgb, self.a);
        }
        if let Some(act) = act {
            self.p.circle(at, cy, 7.0, rgb, self.a);
            self.drag(r, Axis::Horizontal, label, f, act);
        }
    }
}

#[cfg(test)]
mod tests {
    use tiny_skia::Pixmap;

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
        let (_, hits) = with_ui(|ui| _ = ui.dots(150.0, 50.0, &names, 1, Do::Pick));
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

    /// Everything on one picture, to look at:
    /// UI_GALLERY=/some/folder cargo test gallery -- --ignored
    #[test]
    #[ignore]
    fn gallery() {
        let Some(dir) = std::env::var_os("UI_GALLERY").map(std::path::PathBuf::from) else { return };
        let mut text = TextEngine::new();
        for (name, theme) in [("dark", Theme::dark()), ("light", Theme::light())] {
            let s = 2.0;
            let mut pm = Pixmap::new(1420, 700).unwrap();
            pm.fill(tiny_skia::Color::from_rgba8(110, 130, 160, 255));
            let mut p = Painter::new(pm.as_mut(), s, &mut text);
            p.notch_shape(10.0, 0.0, 690.0, 330.0, 0.0, 40.0, crate::draw::NotchLook {
                top: theme.bg_top, bottom: theme.bg_bottom, edge: theme.edge, edge_a: theme.edge_alpha, shadow: 0.0, a: 1.0,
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
            ui.dots(355.0, 318.0, &["a", "b", "c", "d", "e"], 1, Do::Pick);
            image::save_buffer(dir.join(format!("ui-{name}.png")), pm.data(), pm.width(), pm.height(), image::ColorType::Rgba8).unwrap();
        }
    }
}
