//! Controls shared by the notch's pages (and later the Dock, widgets and settings): they
//! draw themselves and note where they are, so a page never works out clicks on its own.
//! Nothing is remembered between frames; hovering follows from the pointer's position.

#![allow(dead_code)] // lists, upright sliders and some colours are first used by pages of phase 3

pub mod textfield;
pub mod theme;
pub mod widgets;

use std::rc::Rc;

use crate::draw::Painter;
use theme::Theme;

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

    pub fn is_drag(&self) -> bool {
        !matches!(self.kind, HitKind::Click(_))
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
}

impl<'a, 'b, A> Ui<'a, 'b, A> {
    pub fn new(p: &'a mut Painter<'b>, theme: &'a Theme, a: f32, pointer: Option<(f32, f32)>) -> Self {
        Ui { p, theme, a, pointer, hits: Vec::new() }
    }

    pub fn hovered(&self, r: Rect) -> bool {
        self.pointer.is_some_and(|(x, y)| r.contains(x, y))
    }

    /// Make a place clickable (for things a page draws itself).
    pub fn click(&mut self, rect: Rect, label: &str, act: A) {
        self.hits.push(Hit { rect, kind: HitKind::Click(act), label: label.into() });
    }

    /// Something that is carried around: `act` gets where the pointer is.
    pub fn carry(&mut self, rect: Rect, label: &str, act: impl Fn(f32, f32) -> A + 'static) {
        let at = move |u: f32, v: f32| act(rect.x + u * rect.w, rect.y + v * rect.h);
        self.hits.push(Hit { rect, kind: HitKind::Carry(Rc::new(at)), label: label.into() });
    }

    pub fn drag(&mut self, rect: Rect, axis: Axis, label: &str, act: impl Fn(f32) -> A + 'static) {
        self.hits.push(Hit { rect, kind: HitKind::Drag(axis, Rc::new(act)), label: label.into() });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn click(x: f32, y: f32, w: f32, h: f32, a: u32) -> Hit<u32> {
        Hit { rect: Rect::new(x, y, w, h), kind: HitKind::Click(a), label: String::new() }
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
        let hit = |axis| Hit { rect: Rect::new(10.0, 10.0, 100.0, 50.0), kind: HitKind::Drag(axis, Rc::new(|v| v)), label: String::new() };
        let h = hit(Axis::Horizontal);
        assert_eq!([h.action(-50.0, 0.0), h.action(60.0, 0.0), h.action(500.0, 0.0)], [0.0, 0.5, 1.0]);
        let v = hit(Axis::Vertical);
        assert_eq!([v.action(0.0, 90.0), v.action(0.0, 35.0), v.action(0.0, -9.0)], [0.0, 0.5, 1.0]);
    }
}
