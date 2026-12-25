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
    fn places(&self, a: Area, others: &[Area], spare: Option<Area>) -> impl Iterator<Item = Area> {
        let (r, g) = (self.room(), self.px(GAP));
        let (mut xs, mut ys) = (vec![a.x, r.x, r.x + r.w - a.w], vec![a.y, r.y, r.y + r.h - a.h]);
        for o in others {
            xs.extend([o.x - g - a.w, o.x + o.w + g]);
            ys.extend([o.y - g - a.h, o.y + o.h + g]);
        }
        if let Some(o) = spare {
            xs.extend([o.x, o.x + o.w - a.w]);
            ys.extend([o.y, o.y + o.h - a.h]);
        }
        for v in [&mut xs, &mut ys] {
            v.sort_unstable();
            v.dedup();
        }
        xs.into_iter().flat_map(move |x| ys.clone().into_iter().map(move |y| Area { x, y, ..a }))
    }

    /// The nearest place where it is on its own. None: the screen is full.
    pub fn settle(&self, a: Area, others: &[Area]) -> Option<Area> {
        self.settle_with(a, others, None)
    }

    fn settle_with(&self, a: Area, others: &[Area], spare: Option<Area>) -> Option<Area> {
        let a = self.moved_in(a);
        let far = |b: &Area| ((b.x - a.x) as i64).pow(2) + ((b.y - a.y) as i64).pow(2);
        // (whether it is free takes longest: only for those that are nearer than the best so far)
        let mut best: Option<(i64, Area)> = None;
        for b in self.places(a, others, spare) {
            let d = far(&b);
            if best.is_none_or(|(least, _)| d < least) && self.is_free(&b, others) {
                best = Some((d, b));
            }
        }
        best.map(|(_, b)| b)
    }

    /// One is let go around `a`, or held there. Where it lands, and where the others are then. It
    /// goes beside another one it only touches, and takes the place of one it lies on; that one
    /// gets out of its way. `home`: its place before, which is free now. None: there is no room.
    pub fn land(&self, a: Area, others: &[Area], home: Option<Area>) -> Option<(Area, Vec<Area>)> {
        let a = self.snap(a, others);
        let near = self.settle(a, others);
        if let Some(n) = near.filter(|n| self.far(&a, n) <= BESIDE) {
            return Some((n, others.to_vec()));
        }
        // (in line with one it lies on, or just there)
        let mut seats: Vec<Area> = others.iter().filter(|o| o.meets(&a))
            .flat_map(|o| [o.x, o.x + o.w - a.w].into_iter().flat_map(|x| [o.y, o.y + o.h - a.h].map(|y| (x, y))))
            .map(|(x, y)| self.moved_in(Area { x, y, ..a }))
            .chain([a]).collect();
        seats.sort_by(|p, q| self.far(&a, p).total_cmp(&self.far(&a, q)));
        seats.dedup();
        // the nearest one, but not if that is much trouble for the others
        let trouble = |s: &Area, way: &[Area]| self.far(&a, s) + if *s == a { BESIDE } else { 0.0 } + way.iter().zip(others).map(|(b, o)| self.far(b, o) * self.weight(o)).sum::<f64>() / 3.0;
        seats.into_iter().take(SEATS)
            .filter_map(|s| self.make_way(s, others, home).map(|w| (trouble(&s, &w), s, w)))
            .min_by(|p, q| p.0.total_cmp(&q.0)).map(|(_, s, w)| (s, w))
            .or_else(|| Some((near?, others.to_vec())))
    }

    /// Something large is moved less gladly.
    fn weight(&self, a: &Area) -> f64 {
        ((a.w as f64 * a.h as f64).sqrt() / self.px(Size::Small.points().0) as f64).max(1.0)
    }

    /// Where the others go when one of them has this place now: as few as possible, and as little
    /// as possible. They push each other along, or go where there is room. None: there is none.
    pub fn make_way(&self, mine: Area, others: &[Area], spare: Option<Area>) -> Option<Vec<Area>> {
        if self.moved_in(mine) != mine {
            return None;
        }
        let mut w = Way { screen: self, mine, from: others, spare, best: None, tries: 0 };
        w.go(&mut vec![None; others.len()], 0.0);
        w.best.map(|(_, all)| all)
    }

    /// Points from one place to the other.
    fn far(&self, a: &Area, b: &Area) -> f64 {
        ((a.x - b.x) as f64).hypot((a.y - b.y) as f64) / self.scale
    }

    /// For a new one: down from the right upper corner, then the same further left.
    pub fn free_place(&self, size: Size, others: &[Area]) -> Option<Area> {
        let ((w, h), r) = (self.size(size), self.room());
        let first = Area { x: r.x + r.w - w, y: r.y, w, h };
        self.places(first, others, None).filter(|b| self.is_free(b, others)).min_by_key(|b| (first.x - b.x, b.y))
    }
}

/// So near (points) to a free place one is put there, and no other has to move.
const BESIDE: f64 = 40.0;
/// With many widgets there are more ways than anyone wants to wait for.
const TRIES: u32 = 150;
/// So many places are looked at for one that is let go on others.
const SEATS: usize = 6;

/// The search for the way that moves the others least.
struct Way<'a> {
    screen: &'a Screen,
    mine: Area,
    from: &'a [Area],
    spare: Option<Area>,
    best: Option<(f64, Vec<Area>)>,
    tries: u32,
}

impl Way<'_> {
    /// `new`: those that have their new place.
    fn go(&mut self, new: &mut Vec<Option<Area>>, cost: f64) {
        self.tries += 1;
        if self.best.as_ref().is_some_and(|(b, _)| cost >= *b) || self.tries > TRIES {
            return;
        }
        let s = self.screen;
        let fixed: Vec<Area> = std::iter::once(self.mine).chain(new.iter().flatten().copied()).collect();
        // (who is nearest to the one that began it goes first)
        let next = (0..new.len()).filter(|i| new[*i].is_none() && fixed.iter().any(|f| s.crowd(&self.from[*i], f)))
            .min_by(|a, b| s.far(&self.mine, &self.from[*a]).total_cmp(&s.far(&self.mine, &self.from[*b])));
        let Some(i) = next else {
            self.best = Some((cost, new.iter().zip(self.from).map(|(n, f)| n.unwrap_or(*f)).collect()));
            return;
        };
        let (me, g, spare) = (self.from[i], s.px(GAP), self.spare);
        let mut to: Vec<Area> = fixed.iter().filter(|f| s.crowd(&me, f))
            .flat_map(|f| [Area { x: f.x + f.w + g, ..me }, Area { y: f.y + f.h + g, ..me }, Area { x: f.x - g - me.w, ..me }, Area { y: f.y - g - me.h, ..me }])
            .filter(|t| s.is_free(t, &fixed))
            .collect();
        let rest: Vec<Area> = fixed.iter().copied().chain((0..new.len()).filter(|n| *n != i && new[*n].is_none()).map(|n| self.from[n])).collect();
        to.extend(s.settle_with(me, &rest, self.spare));
        let weight = s.weight(&me);
        let price = |t: &Area| {
            let d = s.far(&me, t);
            // (rather two that move a little than one that goes far away; and best they change places)
            let swaps = spare.is_some_and(|s| t.x >= s.x && t.y >= s.y && t.x + t.w <= s.x + s.w && t.y + t.h <= s.y + s.h);
            (d + d * d / 1500.0) * weight * if swaps { 0.8 } else { 1.0 }
        };
        to.sort_by(|a, b| price(a).total_cmp(&price(b)));
        to.dedup();
        for t in to {
            new[i] = Some(t);
            self.go(new, cost + price(&t));
        }
        new[i] = None;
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

/// The size nearest to one that is dragged out (points). `now`: the one it has, which it keeps
/// until another one is clearly nearer: a hand is never quite still.
pub fn nearest_size(sizes: &[Size], (w, h): (f64, f64), now: Size) -> Option<Size> {
    let far = |s: &Size| (s.points().0 - w).hypot(s.points().1 - h) - if *s == now { 16.0 } else { 0.0 };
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

    /// A place on the grid of small ones, from the left upper corner.
    fn cell(column: i32, row: i32, size: Size) -> Area {
        let (w, h) = one(1.0).size(size);
        Area { x: 16 + 176 * column, y: 16 + 176 * row, w, h }
    }

    /// The clock between the date and the weather grows: the weather moves on, the clock stays.
    #[test]
    fn a_neighbour_moves_for_one_that_grows() {
        let s = one(1.0);
        use Size::{Large, Medium, Small, Tall};
        let (date, weather, music, battery) = (cell(0, 0, Small), cell(2, 0, Small), cell(0, 1, Large), cell(2, 1, Small));
        let way = s.make_way(cell(1, 0, Medium), &[date, weather, music, battery], None).unwrap();
        assert_eq!(way, [date, cell(3, 0, Small), music, battery]);
        // the next one in the row is pushed along by it
        let wall: Vec<Area> = (0..9).map(|x| cell(x, 1, Tall)).collect();
        let mut row = vec![cell(2, 0, Small), cell(3, 0, Small)];
        row.extend(&wall);
        let way = s.make_way(cell(1, 0, Medium), &row, None).unwrap();
        assert_eq!(way[..2], [cell(3, 0, Small), cell(4, 0, Small)]);
        assert_eq!(way[2..], wall);
        // to both sides
        let way = s.make_way(cell(3, 1, Large), &[cell(4, 1, Small), cell(3, 2, Small)], None).unwrap();
        assert_eq!(way, [cell(5, 1, Small), cell(3, 3, Small)], "the short way for each");
        // full
        let all: Vec<Area> = (0..9).flat_map(|x| (0..5).map(move |y| cell(x, y, Small))).filter(|a| *a != cell(1, 0, Small)).collect();
        assert_eq!(s.make_way(cell(1, 0, Medium), &all, None), None);
    }

    #[test]
    fn let_go_on_another_one_they_change_places() {
        let s = one(1.0);
        use Size::Small;
        let row = [cell(0, 0, Small), cell(1, 0, Small), cell(2, 0, Small)];
        // the first one is dropped a little beside the middle of the third
        let to = Area { x: row[2].x + 22, y: row[2].y - 9, ..row[2] };
        let (at, others) = s.land(to, &row[1..], Some(row[0])).unwrap();
        assert_eq!(at, row[2], "it takes that place");
        assert!(others[1] != row[2] && !others[1].meets(&at) && others[0] == row[1], "{others:?}");
        // the one beside it goes where it came from
        let (at, others) = s.land(Area { x: row[1].x + 12, ..row[1] }, &row[1..], Some(row[0])).unwrap();
        assert_eq!((at, others[0], others[1]), (row[1], cell(0, 0, Small), row[2]));
        // it only touches one
        let (at, others) = s.land(Area { x: row[0].x + 140, y: 300, ..row[0] }, &row[1..], None).unwrap();
        assert_eq!((others.as_slice(), at.y), (&row[1..], 300));
        let small = screen("A", 0, 200, 200, 1.0);
        assert_eq!(small.land(Area { x: 20, y: 20, w: 160, h: 160 }, &[Area { x: 16, y: 16, w: 160, h: 160 }], None), None);
    }

    /// Between a small one and a large one, the small one moves.
    #[test]
    fn the_large_ones_stay() {
        let s = one(1.0);
        use Size::{Large, Medium, Small};
        let others = [cell(1, 0, Medium), cell(3, 0, Small), cell(0, 1, Large), cell(2, 1, Small)];
        let (at, way) = s.land(Area { x: 16 + 176 + 100, y: 16 + 130, w: 160, h: 160 }, &others, Some(cell(0, 0, Small))).unwrap();
        assert_eq!((at, way[2]), (cell(2, 1, Small), others[2]), "{way:?}");
    }

    /// Someone drags one across a full desktop: this is worked out for each step.
    #[test]
    #[ignore]
    fn what_it_takes_to_land() {
        let s = one(1.5);
        let mut d = Dice(5);
        let mut all: Vec<Area> = Vec::new();
        for _ in 0..24 {
            let (w, h) = s.size(Size::ALL[d.up_to(4) as usize]);
            all.extend(s.settle(Area { x: d.up_to(s.all.w), y: d.up_to(s.all.h), w, h }, &all));
        }
        let mut took = Vec::new();
        for _ in 0..200 {
            let (w, h) = s.size(Size::ALL[d.up_to(4) as usize]);
            let a = Area { x: d.up_to(s.all.w), y: d.up_to(s.all.h), w, h };
            let t = std::time::Instant::now();
            let _ = s.land(a, &all[1..], Some(all[0]));
            took.push(t.elapsed());
        }
        took.sort();
        println!("{} widgets: {:?} usually, {:?} at most", all.len(), took[100], took[199]);
    }

    #[test]
    fn whoever_makes_way_ends_in_a_free_place() {
        let mut d = Dice(3);
        let (mut moved, mut most) = (0, 0);
        for n in 0..300 {
            let s = one([1.0, 1.25, 1.5][n % 3]);
            let mut all: Vec<Area> = Vec::new();
            for _ in 0..d.up_to(16) + 1 {
                let (w, h) = s.size(Size::ALL[d.up_to(4) as usize]);
                all.extend(s.settle(Area { x: d.up_to(s.all.w), y: d.up_to(s.all.h), w, h }, &all));
            }
            let (w, h) = s.size(Size::ALL[d.up_to(4) as usize]);
            let mine = s.moved_in(Area { x: d.up_to(s.all.w), y: d.up_to(s.all.h), w, h });
            let Some(way) = s.make_way(mine, &all, None) else { continue };
            for (i, a) in way.iter().enumerate() {
                assert!(s.is_free(a, &[mine]) && !way[..i].iter().any(|b| s.crowd(a, b)), "{mine:?} {all:?} {way:?}");
                assert_eq!((a.w, a.h), (all[i].w, all[i].h));
            }
            let n = way.iter().zip(&all).filter(|(a, b)| a != b).count();
            if n == 0 {
                assert!(!all.iter().any(|a| s.crowd(a, &mine)));
            }
            (moved, most) = (moved + 1, most.max(n));
        }
        assert!(moved > 100 && most > 1, "{moved} {most}");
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
        let near = |to, now| nearest_size(&all, to, now).unwrap();
        assert_eq!(near((200.0, 150.0), Size::Small), Size::Small);
        assert_eq!(near((300.0, 200.0), Size::Small), Size::Medium);
        assert_eq!(near((900.0, 900.0), Size::Small), Size::Large);
        assert_eq!(near((160.0, 336.0), Size::Small), Size::Small, "there is no tall one");
        // half way it stays what it is
        assert_eq!([near((250.0, 160.0), Size::Small), near((250.0, 160.0), Size::Medium)], [Size::Small, Size::Medium]);
    }
}
