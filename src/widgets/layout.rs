//! Where widgets are: kept in points from a corner of their screen, so that another scale, another
//! resolution or a new panel leaves them where someone put them. No system code.

use serde::{Deserialize, Serialize};

use super::Size;
use crate::shell::Area;

/// Between two widgets, and between a widget and the edge of the screen's free part (points).
pub const GAP: f64 = 16.0;
/// So near (points) it snaps.
const NEAR: f64 = 8.0;
/// Pixels that rounding may cost.
const ROUNDING: i32 = 2;

/// A place as it is saved: the distance (points) of a widget's corner from the same corner of the
/// screen's free part. It is the corner that was nearest.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Spot {
    pub screen: String,
    pub right: bool,
    pub bottom: bool,
    pub dx: f64,
    pub dy: f64,
}

/// A screen, in pixels of the whole desktop.
#[derive(Clone, Debug, PartialEq)]
pub struct Screen {
    pub name: String,
    pub all: Area,
    /// What the system's panels and the Dock leave.
    pub free: Area,
    pub scale: f64,
}

impl Screen {
    fn px(&self, points: f64) -> i32 {
        (points * self.scale).round() as i32
    }

    /// A widget's size in pixels.
    pub fn size(&self, s: Size) -> (i32, i32) {
        let (w, h) = s.points();
        (self.px(w), self.px(h))
    }

    /// Where widgets may be.
    fn room(&self) -> Area {
        let (g, f) = (self.px(GAP), self.free);
        Area { x: f.x + g, y: f.y + g, w: f.w - 2 * g, h: f.h - 2 * g }
    }

    /// Moved in, so that all of it is in the room (one that is too large begins at its corner).
    pub fn moved_in(&self, a: Area) -> Area {
        let r = self.room();
        Area { x: a.x.min(r.x + r.w - a.w).max(r.x), y: a.y.min(r.y + r.h - a.h).max(r.y), ..a }
    }

    pub fn contains(&self, (x, y): (f64, f64)) -> bool {
        let a = self.all;
        (a.x as f64..(a.x + a.w) as f64).contains(&x) && (a.y as f64..(a.y + a.h) as f64).contains(&y)
    }

    /// Where a spot is. It may be outside, when the screen has become smaller.
    pub fn place(&self, s: &Spot, size: Size) -> Area {
        let ((w, h), f) = (self.size(size), self.free);
        let (dx, dy) = (self.px(s.dx), self.px(s.dy));
        Area { x: if s.right { f.x + f.w - w - dx } else { f.x + dx }, y: if s.bottom { f.y + f.h - h - dy } else { f.y + dy }, w, h }
    }

    /// The way back.
    pub fn spot(&self, a: Area) -> Spot {
        let f = self.free;
        let (left, right) = (a.x - f.x, f.x + f.w - a.x - a.w);
        let (top, bottom) = (a.y - f.y, f.y + f.h - a.y - a.h);
        let points = |v: i32| v as f64 / self.scale;
        Spot {
            screen: self.name.clone(), right: right < left, bottom: bottom < top,
            dx: points(left.min(right)), dy: points(top.min(bottom)),
        }
    }

    /// Whether they are closer to each other than widgets are.
    fn crowd(&self, a: &Area, b: &Area) -> bool {
        let g = self.px(GAP) - ROUNDING;
        Area { x: a.x - g, y: a.y - g, w: a.w + 2 * g, h: a.h + 2 * g }.meets(b)
    }

    fn is_free(&self, a: &Area, others: &[Area]) -> bool {
        self.moved_in(*a) == *a && !others.iter().any(|o| self.crowd(a, o))
    }

    /// While it is dragged: drawn to the edges of the room and to the others, each direction by
    /// itself, and never out of the room.
    pub fn snap(&self, a: Area, others: &[Area]) -> Area {
        let (r, gap) = (self.room(), self.px(GAP));
        // (the same thing for both directions: from where to where)
        let across = |o: &Area| (o.x, o.x + o.w);
        let down = |o: &Area| (o.y, o.y + o.h);
        let line = |me: (i32, i32), room: (i32, i32), all: Vec<(i32, i32)>, mut row: Vec<(i32, i32)>| {
            let long = me.1 - me.0;
            let mut to = vec![room.0, room.1 - long];
            for (from, end) in all {
                to.extend([end + gap, from - gap - long, from, end - long, (from + end - long) / 2]);
            }
            // as far from the last one in its row as that is from the one before; or in the middle
            row.sort_unstable();
            for p in row.windows(2) {
                let between = p[1].0 - p[0].1;
                if between >= gap - ROUNDING {
                    to.extend([p[1].1 + between, p[0].0 - between - long]);
                }
                if between >= long + 2 * gap {
                    to.push(p[0].1 + (between - long) / 2);
                }
            }
            to.into_iter().filter(|t| (t - me.0).abs() <= self.px(NEAR)).min_by_key(|t| (t - me.0).abs()).unwrap_or(me.0)
        };
        let beside = |o: &&Area| o.y < a.y + a.h && a.y < o.y + o.h;
        let above = |o: &&Area| o.x < a.x + a.w && a.x < o.x + o.w;
        let x = line(across(&a), across(&r), others.iter().map(across).collect(), others.iter().filter(beside).map(across).collect());
        let y = line(down(&a), down(&r), others.iter().map(down).collect(), others.iter().filter(above).map(down).collect());
        self.moved_in(Area { x, y, ..a })
    }

    /// All places worth looking at for something of this size: at the wanted one, at the edges and
    /// right beside the others.
    fn places(&self, a: Area, others: &[Area]) -> impl Iterator<Item = Area> {
        let (r, g) = (self.room(), self.px(GAP));
        let (mut xs, mut ys) = (vec![a.x, r.x, r.x + r.w - a.w], vec![a.y, r.y, r.y + r.h - a.h]);
        for o in others {
            xs.extend([o.x - g - a.w, o.x + o.w + g]);
            ys.extend([o.y - g - a.h, o.y + o.h + g]);
        }
        xs.into_iter().flat_map(move |x| ys.clone().into_iter().map(move |y| Area { x, y, ..a }))
    }

    /// The nearest place where it is on its own. None: the screen is full.
    pub fn settle(&self, a: Area, others: &[Area]) -> Option<Area> {
        let a = self.moved_in(a);
        let far = |b: &Area| ((b.x - a.x) as i64).pow(2) + ((b.y - a.y) as i64).pow(2);
        self.places(a, others).filter(|b| self.is_free(b, others)).min_by_key(far)
    }

    /// For a new one: down from the right upper corner, then the same further left.
    pub fn free_place(&self, size: Size, others: &[Area]) -> Option<Area> {
        let ((w, h), r) = (self.size(size), self.room());
        let first = Area { x: r.x + r.w - w, y: r.y, w, h };
        self.places(first, others).filter(|b| self.is_free(b, others)).min_by_key(|b| (first.x - b.x, b.y))
    }
}

/// Where all are shown now: which screen, and where on it. None: its screen is not there. Those that
/// have to be moved in make way for the others.
pub fn arrange(all: &[(&Spot, Size)], screens: &[Screen]) -> Vec<Option<(usize, Area)>> {
    let wanted: Vec<Option<(usize, Area)>> = all.iter()
        .map(|(s, size)| screens.iter().position(|c| c.name == s.screen).map(|i| (i, screens[i].place(s, *size))))
        .collect();
    let mut out: Vec<Option<(usize, Area)>> = vec![None; all.len()];
    let on = |out: &[Option<(usize, Area)>], i: usize| -> Vec<Area> { out.iter().flatten().filter(|(s, _)| *s == i).map(|(_, a)| *a).collect() };
    for (n, w) in wanted.iter().enumerate() {
        if let Some((i, a)) = w {
            if screens[*i].is_free(a, &on(&out, *i)) {
                out[n] = Some((*i, *a));
            }
        }
    }
    for (n, w) in wanted.iter().enumerate() {
        if let (Some((i, a)), None) = (w, out[n]) {
            let s = &screens[*i];
            // (no room at all: better one above the other than gone)
            out[n] = Some((*i, s.settle(*a, &on(&out, *i)).unwrap_or(s.moved_in(*a))));
        }
    }
    out
}

/// The size nearest to one that is dragged out (points).
pub fn nearest_size(sizes: &[Size], (w, h): (f64, f64)) -> Option<Size> {
    let far = |s: &Size| (s.points().0 - w).powi(2) + (s.points().1 - h).powi(2);
    sizes.iter().copied().min_by(|a, b| far(a).total_cmp(&far(b)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen(name: &str, x: i32, w: i32, h: i32, scale: f64) -> Screen {
        let all = Area { x, y: 0, w, h };
        Screen { name: name.into(), all, free: all, scale }
    }

    fn one(scale: f64) -> Screen {
        screen("A", 0, (1600.0 * scale) as i32, (900.0 * scale) as i32, scale)
    }

    /// Something that looks like chance, the same each time.
    struct Dice(u64);
    impl Dice {
        fn up_to(&mut self, n: i32) -> i32 {
            self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            ((self.0 >> 33) % n as u64) as i32
        }
    }

    #[test]
    fn a_place_and_back() {
        let mut d = Dice(1);
        for scale in [1.0, 1.1, 1.25, 1.5, 2.0] {
            let mut s = one(scale);
            (s.free.y, s.free.h) = (31, s.free.h - 31);
            for size in Size::ALL {
                for _ in 0..50 {
                    let (w, h) = s.size(size);
                    let a = s.moved_in(Area { x: d.up_to(s.all.w), y: d.up_to(s.all.h), w, h });
                    assert_eq!(s.place(&s.spot(a), size), a, "{scale} {size:?}");
                }
            }
        }
    }

    /// What changes around it leaves it as far from its corner as it was.
    #[test]
    fn it_stays_at_its_corner() {
        let before = one(1.0);
        let (w, h) = before.size(Size::Small);
        let a = Area { x: 1600 - 160 - 40, y: 900 - 160 - 24, w, h };
        let spot = before.spot(a);
        assert_eq!(spot, Spot { screen: "A".into(), right: true, bottom: true, dx: 40.0, dy: 24.0 });
        let mut others = vec![one(2.0), one(1.5), screen("A", 0, 1280, 720, 1.0), one(1.0)];
        others[3].free.h -= 50; // a new panel
        for s in others {
            let p = s.place(&spot, Size::Small);
            let f = s.free;
            assert_eq!(((f.x + f.w - p.x - p.w) as f64 / s.scale, (f.y + f.h - p.y - p.h) as f64 / s.scale), (40.0, 24.0));
            assert_eq!(p.w as f64 / s.scale, 160.0);
        }
    }

    #[test]
    fn a_smaller_screen_for_a_while() {
        let big = one(1.0);
        let (w, h) = big.size(Size::Small);
        // three beside each other in the middle, held by different corners
        let spots: Vec<Spot> = [500, 676, 852].map(|x| big.spot(Area { x, y: 300, w, h })).into();
        let all: Vec<(&Spot, Size)> = spots.iter().map(|s| (s, Size::Small)).collect();
        let before = arrange(&all, &[big.clone()]);
        let small = screen("A", 0, 640, 480, 1.0);
        let now: Vec<Area> = arrange(&all, &[small.clone()]).into_iter().map(|a| a.unwrap().1).collect();
        for (i, a) in now.iter().enumerate() {
            assert_eq!(small.moved_in(*a), *a, "{a:?} is not on the screen");
            assert!(now[..i].iter().all(|b| !a.meets(b)), "{now:?}");
        }
        assert_eq!(arrange(&all, &[big]), before, "back again");
    }

    #[test]
    fn a_screen_goes_and_comes() {
        let (a, b) = (one(1.0), screen("B", 1600, 2560, 1440, 2.0));
        let spot = b.spot(Area { x: 1700, y: 100, w: 320, h: 320 });
        let all = [(&spot, Size::Small)];
        assert_eq!(arrange(&all, &[a.clone(), b.clone()]), [Some((1, Area { x: 1700, y: 100, w: 320, h: 320 }))]);
        assert_eq!(arrange(&all, &[a.clone()]), [None]);
        // it came back at the other side, as the first one
        let b = screen("B", -2560, 2560, 1440, 2.0);
        assert_eq!(arrange(&all, &[b, a]), [Some((0, Area { x: -2460, y: 100, w: 320, h: 320 }))]);
    }

    #[test]
    fn snaps_to_edges_and_others() {
        for scale in [1.0, 1.5] {
            let s = one(scale);
            let px = |v: f64| (v * scale).round() as i32;
            let at = |x: f64, y: f64| Area { x: px(x), y: px(y), w: px(160.0), h: px(160.0) };
            assert_eq!(s.snap(at(22.0, 400.0), &[]), at(16.0, 400.0), "the left edge");
            assert_eq!(s.snap(at(1431.0, 730.0), &[]), at(1424.0, 724.0), "a corner");
            assert_eq!(s.snap(at(-300.0, 400.0), &[]), at(16.0, 400.0), "not out of the screen");
            let other = at(500.0, 300.0);
            assert_eq!(s.snap(at(670.0, 306.0), &[other]), at(676.0, 300.0), "beside it, in line");
            assert_eq!(s.snap(at(495.0, 470.0), &[other]), at(500.0, 476.0), "below it");
            assert_eq!(s.snap(at(690.0, 310.0), &[other]), at(690.0, 310.0), "too far away");
        }
    }

    #[test]
    fn the_same_gap_as_the_others() {
        let s = one(1.0);
        let at = |x: i32| Area { x, y: 300, w: 160, h: 160 };
        // 60 between the two
        let two = [at(100), at(320)];
        assert_eq!(s.snap(at(545), &two), at(540));
        assert_eq!(s.snap(at(766), &[at(320), at(540)]), at(760), "the same between all three");
        assert_eq!(s.snap(at(104), &[at(320), at(540)]), at(100), "before them, too");
        // in the middle between two that are far apart
        assert_eq!(s.snap(at(505), &[at(200), at(800)]), at(500));
    }

    #[test]
    fn let_go_on_another_one() {
        let s = one(1.0);
        let at = |x: i32, y: i32| Area { x, y, w: 160, h: 160 };
        assert_eq!(s.settle(at(620, 310), &[at(500, 300)]), Some(at(676, 310)), "to the nearer side");
        assert_eq!(s.settle(at(700, 310), &[at(500, 300)]), Some(at(700, 310)), "it is on its own there");
        let small = screen("A", 0, 200, 200, 1.0);
        assert_eq!(small.settle(at(20, 20), &[at(16, 16)]), None, "full");
    }

    #[test]
    fn whatever_happens_they_do_not_overlap() {
        let mut d = Dice(7);
        for scale in [1.0, 1.25, 2.0] {
            let s = one(scale);
            let mut all: Vec<Area> = Vec::new();
            for n in 0..200 {
                let (w, h) = s.size(Size::ALL[d.up_to(4) as usize]);
                if n % 3 == 2 {
                    all.remove(0);
                }
                let a = Area { x: d.up_to(s.all.w) - 80, y: d.up_to(s.all.h) - 80, w, h };
                let Some(p) = s.settle(s.snap(a, &all), &all) else { continue };
                assert_eq!(s.moved_in(p), p);
                assert!(all.iter().all(|o| !s.crowd(&p, o)), "{p:?} in {all:?}");
                all.push(p);
            }
            assert!(all.len() > 5);
        }
    }

    #[test]
    fn new_ones_from_the_corner_down() {
        let s = one(1.0);
        let mut all = Vec::new();
        while let Some(a) = s.free_place(Size::Small, &all) {
            all.push(a);
        }
        let at: Vec<(i32, i32)> = all.iter().map(|a| (a.x, a.y)).collect();
        assert_eq!(at[..6], [(1424, 16), (1424, 192), (1424, 368), (1424, 544), (1424, 720), (1248, 16)]);
        assert_eq!(all.len(), 9 * 5, "all there is room for");
    }

    #[test]
    fn sizes_by_dragging() {
        let all = [Size::Small, Size::Medium, Size::Large];
        assert_eq!(nearest_size(&all, (200.0, 150.0)), Some(Size::Small));
        assert_eq!(nearest_size(&all, (300.0, 200.0)), Some(Size::Medium));
        assert_eq!(nearest_size(&all, (900.0, 900.0)), Some(Size::Large));
        assert_eq!(nearest_size(&all, (160.0, 336.0)), Some(Size::Small), "there is no tall one");
    }
}
