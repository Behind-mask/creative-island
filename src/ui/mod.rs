//! Controls shared by the notch's pages (and later the Dock, widgets and settings): they
//! draw themselves and note where they are, so a page never works out clicks on its own.
//! Nothing is remembered between frames; hovering follows from the pointer's position.

#![allow(dead_code)] // lists, upright sliders and some colours are first used by pages of phase 3

pub mod access;
pub mod textfield;
pub mod theme;
pub mod glide;
pub mod widgets;

use std::rc::Rc;

use crate::draw::{Painter, Rgb, BLACK, WHITE};
use access::Field;
pub use access::Is;
use theme::{Accents, Block, Theme};

/// Where something is after `dt` seconds on its way to `to`, and how fast then: it starts and ends
/// gently, and never goes too far. It is there after about 7 / `stiff` seconds.
pub fn spring(at: f32, speed: f32, to: f32, stiff: f32, dt: f32) -> (f32, f32) {
    let (d, e) = (at - to, (-stiff * dt).exp());
    let more = (speed + stiff * d) * dt;
    (to + (d + more) * e, (speed - stiff * more) * e)
}

/// Targets smaller than this (points) can be hit a little outside their edges.
pub const MIN_TARGET: f32 = 28.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect { x, y, w, h }
    }

    pub fn contains(&self, x: f32, y: f32) -> bool {
        self.x <= x && x < self.x + self.w && self.y <= y && y < self.y + self.h
    }

    /// The smallest one with both in it.
    pub fn union(self, o: Rect) -> Rect {
        let (x, y) = (self.x.min(o.x), self.y.min(o.y));
        Rect::new(x, y, (self.x + self.w).max(o.x + o.w) - x, (self.y + self.h).max(o.y + o.h) - y)
    }

    /// Grown around its centre to at least MIN_TARGET each way.
    fn target(&self) -> Rect {
        let (w, h) = (self.w.max(MIN_TARGET), self.h.max(MIN_TARGET));
        Rect::new(self.x - (w - self.w) / 2.0, self.y - (h - self.h) / 2.0, w, h)
    }

    /// How far (x, y) is outside, squared.
    fn distance2(&self, x: f32, y: f32) -> f32 {
        let dx = (self.x - x).max(x - self.x - self.w).max(0.0);
        let dy = (self.y - y).max(y - self.y - self.h).max(0.0);
        dx * dx + dy * dy
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Axis {
    /// 0 at the left, 1 at the right.
    Horizontal,
    /// 0 at the bottom, 1 at the top.
    Vertical,
}

/// What a control does with a press.
#[derive(Clone)]
pub enum HitKind<A> {
    Click(A),
    /// Follows the pointer while it is held: the action for a place from 0 to 1.
    Drag(Axis, Rc<dyn Fn(f32) -> A>),
    /// The same in both directions, also outside of it: 0 to 1 is across and down the control.
    Carry(Rc<dyn Fn(f32, f32) -> A>),
}

/// A control on screen.
#[derive(Clone)]
pub struct Hit<A> {
    pub rect: Rect,
    pub kind: HitKind<A>,
    /// What it is, in words.
    pub label: String,
    pub is: Is,
    /// What it belongs to, where its own name does not say that: "Remove" of what?
    pub of: String,
    /// More about it, for screen readers.
    pub about: String,
    /// So many texts were drawn before it, while someone listens.
    pub texts: usize,
}

impl<A> Hit<A> {
    pub fn is_drag(&self) -> bool {
        !matches!(self.kind, HitKind::Click(_))
    }

    pub fn new(rect: Rect, kind: HitKind<A>, label: &str) -> Hit<A> {
        let is = match kind {
            HitKind::Click(_) => Is::Button,
            HitKind::Drag(..) => Is::Slider { at: 0.0, steps: 20, most: 100.0 },
            HitKind::Carry(_) => Is::Thing,
        };
        Hit { rect, kind, label: label.into(), is, of: String::new(), about: String::new(), texts: 0 }
    }

    /// Its whole name, for someone who does not see what is beside it.
    pub fn name(&self) -> String {
        if self.of.is_empty() || self.of == self.label { self.label.clone() } else { format!("{}: {}", self.of, self.label) }
    }

    /// A slider's action for this place, from 0 to 1.
    pub fn to(&self, v: f32) -> Option<A> {
        match &self.kind {
            // (what goes in whole steps does not take the next one)
            HitKind::Drag(_, f) => Some(f((v - 1e-4).clamp(0.0, 1.0))),
            _ => None,
        }
    }

    /// Where a slider goes with so many steps on or back.
    pub fn stepped(&self, by: i32) -> Option<f32> {
        let Is::Slider { at, steps, .. } = self.is else { return None };
        let steps = steps.max(1) as f32;
        Some((((at * steps).round() + by as f32) / steps).clamp(0.0, 1.0))
    }
}

impl<A: Clone> Hit<A> {
    /// The action for the pointer at (x, y); a drag may go on outside the control.
    pub fn action(&self, x: f32, y: f32) -> A {
        match &self.kind {
            HitKind::Click(a) => a.clone(),
            HitKind::Drag(axis, f) => {
                let r = &self.rect;
                let v = match axis {
                    Axis::Horizontal => (x - r.x) / r.w.max(1.0),
                    Axis::Vertical => 1.0 - (y - r.y) / r.h.max(1.0),
                };
                f(v.clamp(0.0, 1.0))
            }
            HitKind::Carry(f) => f((x - self.rect.x) / self.rect.w.max(1.0), (y - self.rect.y) / self.rect.h.max(1.0)),
        }
    }
}

/// The control at (x, y): the last one drawn there, else the nearest small one whose
/// enlarged target reaches that far. So a small control never takes a neighbour's place.
pub fn hit_at<A>(hits: &[Hit<A>], x: f32, y: f32) -> Option<&Hit<A>> {
    hits.iter().rev().find(|h| h.rect.contains(x, y)).or_else(|| {
        hits.iter().rev()
            .filter(|h| h.rect.target().contains(x, y))
            .min_by(|a, b| a.rect.distance2(x, y).total_cmp(&b.rect.distance2(x, y)))
    })
}

/// Draws controls for one frame. `A` is what the caller's controls do.
pub struct Ui<'a, 'b, A> {
    pub p: &'a mut Painter<'b>,
    pub theme: &'a Theme,
    /// Opacity of everything drawn.
    pub a: f32,
    /// Where the pointer is, when it is over the window.
    pub pointer: Option<(f32, f32)>,
    pub hits: Vec<Hit<A>>,
    pub fields: Vec<Field>,
    /// What the controls drawn from now on belong to, and more about them.
    pub of: String,
    pub about: String,
    /// The page's colour, for what is chosen on it. None: the controls' own.
    pub tone: Option<Rgb>,
    /// A light in the glass under the pointer: where, and how strong (0 to 1).
    pub spot: Option<(f32, f32, f32)>,
    /// What is held down, and how far it gives way (0 to 1).
    pub push: Option<(Rect, f32)>,
    /// Controls are flat, as on paper: for a window with much on it, where glass on glass would be too much.
    pub flat: bool,
}

/// `a` with so much of `b` in it.
pub fn blend(a: Rgb, b: Rgb, k: f32) -> Rgb {
    (a.0 + (b.0 - a.0) * k, a.1 + (b.1 - a.1) * k, a.2 + (b.2 - a.2) * k)
}

/// `back`, a step away from what is written on it: that stays as readable.
pub fn away(back: Rgb, text: Rgb, k: f32) -> Rgb {
    blend(back, if text.1 > 0.5 { BLACK } else { WHITE }, k)
}

/// The theme for what stands on a block: all of it in the block's two colours.
pub fn on_block(b: &Block, th: &Theme) -> Theme {
    let t = b.text;
    Theme {
        blocks: None, bg_top: b.fill, bg_bottom: b.fill, edge: t, text: t, dim: b.dim, faint: blend(b.fill, t, 0.32), control: away(b.fill, t, 0.2), control_hover: away(b.fill, t, 0.32),
        level: t, on_level: b.fill, on_accent: b.fill, alarm: t, good: t, info: t,
        accents: Accents { music: t, focus: t, water: t, prayer: t, tasks: t, calendar: t, shelf: t, income: t, expense: t, control: t },
        ..*th
    }
}

impl<'a, 'b, A> Ui<'a, 'b, A> {
    pub fn new(p: &'a mut Painter<'b>, theme: &'a Theme, a: f32, pointer: Option<(f32, f32)>) -> Self {
        Ui { p, theme, a, pointer, hits: Vec::new(), fields: Vec::new(), of: String::new(), about: String::new(), tone: None, spot: None, push: None, flat: false }
    }

    /// In the colour theme: the block for one of its accents (or for its own colour).
    pub fn block(&self, accent: Rgb) -> Option<Block> {
        let (b, a) = (self.theme.blocks.as_ref()?, &self.theme.accents);
        let all = [
            (a.control, b.control), (a.music, b.music), (a.focus, b.focus), (a.water, b.water), (a.prayer, b.prayer),
            (a.tasks, b.tasks), (a.calendar, b.calendar), (a.shelf, b.shelf), (a.income, b.income), (a.expense, b.expense),
        ];
        all.iter().find(|(_, b)| b.fill == accent).or(all.iter().find(|(a, _)| *a == accent)).map(|(_, b)| *b)
    }

    /// The one main thing of a page. In the colour theme it stands on a block at `r`, and `f` draws
    /// it in the colours for that; in the others it stands on the page itself.
    pub fn main<R>(&mut self, r: Rect, accent: Rgb, f: impl FnOnce(&mut Ui<'_, 'b, A>) -> R) -> R {
        let Some(b) = self.block(accent) else { return f(self) };
        self.p.round_rect(r.x, r.y, r.w, r.h, 22.0, b.fill, self.a);
        let th = on_block(&b, self.theme);
        let mut ui = Ui::new(&mut *self.p, &th, self.a, self.pointer);
        (ui.hits, ui.fields, ui.of, ui.about) = (std::mem::take(&mut self.hits), std::mem::take(&mut self.fields), self.of.clone(), self.about.clone());
        let out = f(&mut ui);
        (self.hits, self.fields) = (ui.hits, ui.fields);
        out
    }

    /// As `Painter::mono`.
    pub fn mono<R>(&mut self, f: impl FnOnce(&mut Self) -> R) -> R {
        let was = self.p.set_mono(true);
        let r = f(self);
        self.p.set_mono(was);
        r
    }

    pub fn hovered(&self, r: Rect) -> bool {
        self.pointer.is_some_and(|(x, y)| r.contains(x, y))
    }

    fn push(&mut self, rect: Rect, kind: HitKind<A>, label: &str, is: Is) {
        let texts = self.p.text.said.as_ref().map_or(0, Vec::len);
        self.hits.push(Hit { is, of: self.of.clone(), about: self.about.clone(), texts, ..Hit::new(rect, kind, label) });
    }

    /// Make a place clickable (for things a page draws itself).
    pub fn click(&mut self, rect: Rect, label: &str, act: A) {
        self.click_is(rect, label, Is::Button, act);
    }

    /// ... that is on or off, or one of several.
    pub fn click_is(&mut self, rect: Rect, label: &str, is: Is, act: A) {
        self.push(rect, HitKind::Click(act), label, is);
    }

    /// The control drawn last is this.
    pub fn is(&mut self, is: Is) {
        if let Some(h) = self.hits.last_mut() {
            h.is = is;
        }
    }

    /// Draw some controls that belong to `of`.
    pub fn of<R>(&mut self, of: &str, f: impl FnOnce(&mut Self) -> R) -> R {
        let was = std::mem::replace(&mut self.of, of.into());
        let r = f(self);
        self.of = was;
        r
    }

    /// Something that is carried around: `act` gets where the pointer is.
    pub fn carry(&mut self, rect: Rect, label: &str, act: impl Fn(f32, f32) -> A + 'static) {
        let at = move |u: f32, v: f32| act(rect.x + u * rect.w, rect.y + v * rect.h);
        self.push(rect, HitKind::Carry(Rc::new(at)), label, Is::Thing);
    }

    /// Something that follows the pointer; it is at `at` now, from 0 to 1.
    pub fn drag(&mut self, rect: Rect, axis: Axis, label: &str, at: f32, act: impl Fn(f32) -> A + 'static) {
        let at = if at.is_finite() { at.clamp(0.0, 1.0) } else { 0.0 };
        self.push(rect, HitKind::Drag(axis, Rc::new(act)), label, Is::Slider { at, steps: 20, most: 100.0 });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn click(x: f32, y: f32, w: f32, h: f32, a: u32) -> Hit<u32> {
        Hit::new(Rect::new(x, y, w, h), HitKind::Click(a), "")
    }

    fn at(hits: &[Hit<u32>], x: f32, y: f32) -> Option<u32> {
        hit_at(hits, x, y).map(|h| h.action(x, y))
    }

    #[test]
    fn topmost_wins() {
        let hits = [click(0.0, 0.0, 100.0, 100.0, 1), click(40.0, 40.0, 30.0, 30.0, 2)];
        assert_eq!(at(&hits, 50.0, 50.0), Some(2));
        assert_eq!(at(&hits, 10.0, 10.0), Some(1));
        assert_eq!(at(&hits, 150.0, 50.0), None);
    }

    #[test]
    fn small_targets_reach_28_points() {
        let hits = [click(100.0, 100.0, 10.0, 10.0, 1)];
        assert_eq!(at(&hits, 91.5, 105.0), Some(1));
        assert_eq!(at(&hits, 118.5, 118.5), Some(1));
        assert_eq!(at(&hits, 90.5, 105.0), None);
        assert_eq!(at(&hits, 105.0, 119.5), None);
    }

    #[test]
    fn enlarged_targets_leave_neighbours_alone() {
        // two dots 12 apart, and a big button right above them
        let hits = [click(0.0, 0.0, 60.0, 20.0, 9), click(10.0, 24.0, 6.0, 6.0, 1), click(22.0, 24.0, 6.0, 6.0, 2)];
        assert_eq!(at(&hits, 13.0, 18.0), Some(9), "the button keeps its whole area");
        assert_eq!(at(&hits, 18.0, 27.0), Some(1), "nearer to the first dot");
        assert_eq!(at(&hits, 20.0, 27.0), Some(2), "nearer to the second dot");
        assert_eq!(at(&hits, 23.0, 27.0), Some(2));
    }

    #[test]
    fn drags_stay_between_0_and_1() {
        let hit = |axis| Hit::new(Rect::new(10.0, 10.0, 100.0, 50.0), HitKind::Drag(axis, Rc::new(|v| v)), "");
        let h = hit(Axis::Horizontal);
        assert_eq!([h.action(-50.0, 0.0), h.action(60.0, 0.0), h.action(500.0, 0.0)], [0.0, 0.5, 1.0]);
        let v = hit(Axis::Vertical);
        assert_eq!([v.action(0.0, 90.0), v.action(0.0, 35.0), v.action(0.0, -9.0)], [0.0, 0.5, 1.0]);
    }
}
