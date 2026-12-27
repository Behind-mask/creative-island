//! Where the Dock's icons are. In points, along the Dock, from its middle at rest.

use crate::shell::Area;
use crate::ui::Rect;

/// Which edge of the screen the Dock is at. Everything is worked out as if it were at the bottom:
/// along the Dock, and from the far side of its window towards the edge.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Edge {
    #[default]
    Bottom,
    Left,
    Right,
}

impl Edge {
    /// The outermost `thick` pixels of a screen at this edge.
    pub fn strip(self, screen: Area, thick: i32) -> Area {
        match self {
            Edge::Bottom => Area { y: screen.y + screen.h - thick, h: thick, ..screen },
            Edge::Left => Area { w: thick, ..screen },
            Edge::Right => Area { x: screen.x + screen.w - thick, w: thick, ..screen },
        }
    }

    pub fn named(name: &str) -> Edge {
        match name {
            "left" => Edge::Left,
            "right" => Edge::Right,
            _ => Edge::Bottom,
        }
    }

    /// The arrow key that points away from the edge.
    pub fn away(self) -> (f32, f32) {
        match self {
            Edge::Bottom => (0.0, -1.0),
            Edge::Left => (1.0, 0.0),
            Edge::Right => (-1.0, 0.0),
        }
    }

    /// The Dock stands beside the screen, its icons above each other.
    pub fn stands(self) -> bool {
        self != Edge::Bottom
    }

    /// Where a part of it is on its window; `high`: from the far side to the edge.
    pub fn out(self, r: Rect, high: f32) -> Rect {
        match self {
            Edge::Bottom => r,
            Edge::Left => Rect::new(high - r.y - r.h, r.x, r.h, r.w),
            Edge::Right => Rect::new(r.y, r.x, r.h, r.w),
        }
    }

    /// The way back, for a point.
    pub fn back(self, (x, y): (f32, f32), high: f32) -> (f32, f32) {
        match self {
            Edge::Bottom => (x, y),
            Edge::Left => (y, high - x),
            Edge::Right => (y, x),
        }
    }
}

/// An icon at rest, the gap between two, and between the first or last one and the edge.
pub const ICON: f32 = 46.0;
pub const GAP: f32 = 8.0;
pub const EDGE: f32 = 10.0;
/// How much larger the icon under the pointer gets.
pub const GROWS: f32 = 0.6;
/// Icons this far from the pointer grow, too.
const REACH: f32 = 2.6 * (ICON + GAP);

/// Something in the Dock: how much room it has now, from 0 (it comes or goes) to 1, and how wide it
/// is with all of that. None: an icon, which grows under the pointer; the others don't.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cell {
    pub room: f32,
    pub wide: Option<f32>,
}

impl Cell {
    #[cfg(test)]
    pub const ICON: Cell = Cell { room: 1.0, wide: None };

    pub fn full(self) -> f32 {
        self.wide.unwrap_or(ICON)
    }
}

/// A place on the Dock: its middle, and how wide what is there is now.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot {
    pub x: f32,
    pub size: f32,
}

/// `pointer`: where it is, and how far the icons have grown for it (0 to 1). Returns where all are,
/// and the Dock's two ends.
///
/// What is under the pointer stays there while the rest makes way, so it never runs away from it.
pub fn spots(all: &[Cell], pointer: Option<(f32, f32)>) -> (Vec<Spot>, (f32, f32)) {
    let rooms = all;
    let all: f32 = rooms.iter().map(|c| c.room * (c.full() + GAP)).sum();
    let (from, to) = (-all / 2.0, all / 2.0);
    let (at, grown) = pointer.map_or((0.0, 0.0), |(x, g)| (x.clamp(from, to), g.clamp(0.0, 1.0)));
    let mut x = from;
    // (each cell's width now, and how much of that is left of the pointer)
    let (mut cells, mut before) = (Vec::with_capacity(rooms.len()), 0.0);
    for c in rooms {
        let w = c.room * (c.full() + GAP);
        let far = ((x + w / 2.0 - at) / REACH).clamp(-1.0, 1.0);
        let k = if c.wide.is_some() { 1.0 } else { 1.0 + GROWS * grown * (far * std::f32::consts::FRAC_PI_2).cos().powi(2) };
        if w > 0.0 {
            before += ((at - x) / w).clamp(0.0, 1.0) * w * k;
        }
        cells.push((w * k, c.room * c.full() * k));
        x += w;
    }
    let start = at - before;
    let mut x = start;
    let icons = cells.iter().map(|(w, size)| {
        x += w;
        Spot { x: x - w / 2.0, size: *size }
    }).collect();
    (icons, (start - EDGE + GAP / 2.0, x + EDGE - GAP / 2.0))
}

/// The widest that these ever get, from end to end.
pub fn widest(cells: &[Cell]) -> f32 {
    // (a pointer at one end pushes everything to the other side)
    let rooms: Vec<Cell> = cells.iter().map(|c| Cell { room: 1.0, ..*c }).collect();
    let all: f32 = rooms.iter().map(|c| c.full() + GAP).sum();
    let n = (all / (ICON + GAP) * 4.0).ceil().max(1.0);
    (0..=n as usize).map(|i| spots(&rooms, Some((-all / 2.0 + all * i as f32 / n, 1.0))).1)
        .map(|(a, b)| a.abs().max(b.abs()) * 2.0).fold(0.0, f32::max)
}

/// Where along the Dock at rest `x` is: over which one, and how far across it (0 to 1).
pub fn under(cells: &[Cell], x: f32) -> (usize, f32) {
    let wide = |c: &Cell| c.full() + GAP;
    let mut at = x + cells.iter().map(wide).sum::<f32>() / 2.0;
    for (i, c) in cells.iter().enumerate() {
        if at < wide(c) || i + 1 == cells.len() {
            return (i, at / wide(c));
        }
        at -= wide(c);
    }
    (0, 0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips() {
        let s = Area { x: -100, y: 0, w: 1000, h: 800 };
        assert_eq!(Edge::Bottom.strip(s, 90), Area { x: -100, y: 710, w: 1000, h: 90 });
        assert_eq!(Edge::Left.strip(s, 90), Area { x: -100, y: 0, w: 90, h: 800 });
        assert_eq!(Edge::Right.strip(s, 90), Area { x: 810, y: 0, w: 90, h: 800 });
    }

    fn places() -> impl Iterator<Item = (usize, f32)> {
        (1..=14).flat_map(|n| (0..=60).map(move |i| (n, (i as f32 / 60.0 - 0.5) * (n as f32 * 54.0 + 40.0))))
    }

    #[test]
    fn edges() {
        let r = Rect::new(10.0, 90.0, 40.0, 5.0); // near the edge of a window 100 high
        assert_eq!(Edge::Bottom.out(r, 100.0), r);
        assert_eq!(Edge::Left.out(r, 100.0), Rect::new(5.0, 10.0, 5.0, 40.0));
        assert_eq!(Edge::Right.out(r, 100.0), Rect::new(90.0, 10.0, 5.0, 40.0));
        for e in [Edge::Bottom, Edge::Left, Edge::Right] {
            let p = e.out(Rect::new(12.0, 34.0, 0.0, 0.0), 100.0);
            assert_eq!(e.back((p.x, p.y), 100.0), (12.0, 34.0));
        }
        assert_eq!([Edge::named("left"), Edge::named("right"), Edge::named("up")], [Edge::Left, Edge::Right, Edge::Bottom]);
    }

    #[test]
    fn icons_never_overlap() {
        for (n, x) in places() {
            for grown in [0.0, 0.3, 1.0] {
                let (all, (from, to)) = spots(&vec![Cell::ICON; n], Some((x, grown)));
                for p in all.windows(2) {
                    assert!(p[1].x - p[1].size / 2.0 - (p[0].x + p[0].size / 2.0) >= GAP - 0.01, "{n} icons, {x}");
                }
                assert!(all[0].x - all[0].size / 2.0 >= from + EDGE - 0.01 && all[n - 1].x + all[n - 1].size / 2.0 <= to - EDGE + 0.01);
                assert!(to - from <= widest(&vec![Cell::ICON; n]) + 0.1 && from.abs().max(to.abs()) <= widest(&vec![Cell::ICON; n]) / 2.0 + 0.5, "{n} icons, {x}");
            }
        }
    }

    #[test]
    fn what_is_under_the_pointer_stays_there() {
        for (n, x) in places().filter(|(n, x)| x.abs() < *n as f32 * 27.0 - 1.0) {
            let which = |grown| {
                let (all, _) = spots(&vec![Cell::ICON; n], Some((x, grown)));
                (0..n).min_by(|a, b| {
                    let far = |i: &usize| (all[*i].x - x).abs() / all[*i].size;
                    far(a).total_cmp(&far(b))
                })
            };
            // (between two icons it may be either)
            let edge = ((x + n as f32 * 27.0) / 54.0).fract();
            if (0.03..0.97).contains(&edge) {
                assert_eq!([which(0.0), which(0.5)], [which(1.0); 2], "{n} icons, {x}");
            }
        }
    }

    #[test]
    fn moves_smoothly_and_rests_in_the_middle() {
        let (rest, (a, b)) = spots(&[Cell::ICON; 5], None);
        assert!((a + b).abs() < 0.01 && rest[2].x.abs() < 0.01 && rest.iter().all(|s| s.size == ICON));
        // a small step of the pointer never makes a jump
        let mut last: Option<Vec<Spot>> = None;
        for i in 0..1000 {
            let (now, _) = spots(&[Cell::ICON; 9], Some((i as f32 * 0.7 - 350.0, 1.0)));
            if let Some(l) = &last {
                assert!(l.iter().zip(&now).all(|(a, b)| (a.x - b.x).abs() < 2.0 && (a.size - b.size).abs() < 2.0), "step {i}");
            }
            last = Some(now);
        }
        // the largest is under the pointer
        let (all, _) = spots(&[Cell::ICON; 7], Some((0.0, 1.0)));
        assert!((all[3].size - ICON * (1.0 + GROWS)).abs() < 0.01 && all[3].x.abs() < 0.01);
        assert!(all[2].size > all[1].size && all[1].size > all[0].size);
        // one without room yet takes none
        let (all, (a, b)) = spots(&[Cell::ICON, Cell { room: 0.0, wide: None }, Cell::ICON], None);
        assert_eq!((all.len(), all[1].size), (3, 0.0));
        assert!((b - a - (spots(&[Cell::ICON; 2], None).1.1 * 2.0)).abs() < 0.01);
    }

    /// Wide ones keep their size, and nothing overlaps them.
    #[test]
    fn wide_ones_stay_as_they_are() {
        let all = [Cell::ICON, Cell { room: 1.0, wide: Some(150.0) }, Cell::ICON, Cell { room: 1.0, wide: Some(56.0) }];
        let long: f32 = all.iter().map(|c| c.full() + GAP).sum();
        for i in 0..=100 {
            let x = long * (i as f32 / 100.0 - 0.5);
            let (s, (a, b)) = spots(&all, Some((x, 1.0)));
            assert_eq!((s[1].size, s[3].size), (150.0, 56.0));
            assert!(s.windows(2).all(|p| p[1].x - p[1].size / 2.0 - p[0].x - p[0].size / 2.0 >= GAP - 0.01));
            assert!(b - a <= widest(&all) + 0.1);
        }
        let at = |x: f32| under(&all, x - long / 2.0);
        assert_eq!((at(27.0), at(54.0 + 79.0), at(-5.0).0, at(9999.0).0), ((0, 0.5), (1, 0.5), 0, 3));
    }
}
