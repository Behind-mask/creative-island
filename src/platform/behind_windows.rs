//! What is behind our windows of glass: the other programs' windows there, over the wallpaper. Windows draws
//! small live pictures of them on a window of ours that nobody sees, and only that one is read. So nothing is
//! asked of the programs, and ours are not hidden from someone who records the screen.

use super::*;
use windows::Win32::Graphics::Dwm::DWM_TNP_SOURCECLIENTAREAONLY;

/// The stage is this much smaller than the screen: what is read from it is then made as small as the rest.
const HALF: i32 = 2;
/// Not other programs' windows: the desktop, which the wallpaper stands for.
const DESKTOP: [&str; 2] = ["Progman", "WorkerW"];

pub struct View {
    stage: Pane,
    canvas: Canvas,
    /// What is on the stage, the lowest first, each where it is there.
    on: Vec<(u64, Area, Thumbnail)>,
    /// The stage's place.
    at: Area,
}

/// What of the windows is to be seen in `part`: the lowest first, and none that another one covers.
fn seen_in(part: Area, all: Vec<(u64, Area)>) -> Vec<(u64, Area)> {
    let mut there: Vec<_> = all.into_iter().filter(|(_, a)| a.meets(&part)).collect();
    // (a window may be see-through at its round corners)
    const ROUND: i32 = 12;
    let covers = |a: &Area| a.x + ROUND <= part.x && a.y <= part.y && a.x + a.w - ROUND >= part.x + part.w && a.y + a.h - ROUND >= part.y + part.h;
    if let Some(i) = there.iter().rposition(|(_, a)| covers(a)) {
        there.drain(..i);
    }
    there
}

impl View {
    pub fn new() -> Option<View> {
        let stage = Pane::stage()?;
        stage.cloak(true);
        Some(View { stage, canvas: Canvas::new(1, 1)?, on: Vec::new(), at: Area::default() })
    }

    /// The windows in `part` of the screen, laid over `under` (`smaller` times smaller than that part).
    /// None: none is there.
    pub fn over(&mut self, part: Area, under: &Pixmap, smaller: i32) -> Option<Pixmap> {
        let hidden = |h: HWND| {
            let mut how = 0;
            unsafe { GetWindowDisplayAffinity(h, &mut how) }.is_ok() && how != 0
        };
        // (one that covers a part only a little see-through is shown as if it were not)
        let all = behind(&[], &[]).into_iter().filter(|(h, _)| !is_ours(*h) && !is_called(*h, &DESKTOP) && !hidden(*h)).map(|(h, a)| (h.0 as u64, a)).collect();
        let there = seen_in(part, all);
        if there.is_empty() {
            self.leave();
            return None;
        }
        let place = |a: &Area| {
            let (x, y) = ((a.x - part.x).div_euclid(HALF), (a.y - part.y).div_euclid(HALF));
            Area { x, y, w: (a.x + a.w - part.x).div_euclid(HALF) - x, h: (a.y + a.h - part.y).div_euclid(HALF) - y }
        };
        let size = ((part.w + HALF - 1) / HALF, (part.h + HALF - 1) / HALF);
        // (pictures lie over each other in the order they were made)
        if self.on.len() != there.len() || self.on.iter().zip(&there).any(|(o, t)| o.0 != t.0) {
            self.on.clear();
            for (id, a) in &there {
                let Some(t) = Thumbnail::new(self.stage.0, handle(*id)) else { continue };
                t.show(place(a));
                self.on.push((*id, place(a), t));
            }
        }
        for (o, (_, a)) in self.on.iter_mut().zip(&there) {
            let a = place(a);
            if o.1 != a {
                o.2.show(a);
                o.1 = a;
            }
        }
        let at = Area { x: part.x, y: part.y, w: size.0, h: size.1 };
        if self.at != at {
            self.stage.show(&[], Some(at));
            self.at = at;
        }
        if self.canvas.size != (size.0 as u32, size.1 as u32) {
            self.canvas = Canvas::new(size.0, size.1)?;
        }
        if !unsafe { PrintWindow(self.stage.0, self.canvas.dc, EVERYTHING) }.as_bool() {
            return None;
        }
        let covered: Vec<Area> = self.on.iter().map(|o| o.1).collect();
        lay(self.canvas.picture()?, &covered, under, smaller / HALF)
    }

    /// Nothing is looked at for now.
    pub fn leave(&mut self) {
        self.on.clear();
        if self.at != Area::default() {
            self.stage.hide();
            self.at = Area::default();
        }
    }
}

/// `from` (blue first), `step` times smaller, over `under` where one of `covered` is. Where the stage is
/// see-through, as at a window's round corners, that is seen.
fn lay(from: PixmapRef, covered: &[Area], under: &Pixmap, step: i32) -> Option<Pixmap> {
    let mut to = under.clone();
    let (w, fw, fh) = (to.width() as usize, from.width() as i32, from.height() as i32);
    let data = from.data();
    for (i, c) in to.data_mut().as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (x, y) = ((i % w) as i32 * step, (i / w) as i32 * step);
        let (mx, my) = (x + step / 2, y + step / 2);
        if !covered.iter().any(|a| (a.x..a.x + a.w).contains(&mx) && (a.y..a.y + a.h).contains(&my)) {
            continue;
        }
        let (mut sum, mut n) = ([0u32; 4], 0);
        for y in y..(y + step).min(fh) {
            for x in x..(x + step).min(fw) {
                let p = &data[(y * fw + x) as usize * 4..][..4];
                (0..4).for_each(|i| sum[i] += p[i] as u32);
                n += 1;
            }
        }
        if n == 0 {
            continue;
        }
        let [b, g, r, a] = sum.map(|v| (v + n / 2) / n);
        let rest = 255 - a;
        for (c, v) in c.iter_mut().zip([r, g, b]) {
            *c = (v + (*c as u32 * rest + 127) / 255).min(255) as u8;
        }
    }
    Some(to)
}

impl Thumbnail {
    /// With its frame, there.
    fn show(&self, a: Area) {
        let how = DWM_THUMBNAIL_PROPERTIES {
            dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_VISIBLE | DWM_TNP_OPACITY | DWM_TNP_SOURCECLIENTAREAONLY,
            rcDestination: RECT { left: a.x, top: a.y, right: a.x + a.w, bottom: a.y + a.h },
            opacity: 255,
            fVisible: true.into(),
            ..Default::default()
        };
        let _ = unsafe { DwmUpdateThumbnailProperties(self.0, &how) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_is_seen() {
        let part = Area { x: 500, y: 0, w: 900, h: 300 };
        let whole = Area { x: 0, y: 0, w: 1920, h: 1200 };
        let all = vec![(1, whole), (2, whole), (3, Area { x: 0, y: 400, w: 900, h: 500 }), (4, Area { x: 600, y: 100, w: 200, h: 500 }), (5, Area { x: 510, y: 0, w: 880, h: 300 })];
        assert_eq!(seen_in(part, all).into_iter().map(|w| w.0).collect::<Vec<_>>(), [2, 4, 5]);
    }

    #[test]
    fn windows_lie_over_the_wallpaper() {
        let mut under = Pixmap::new(4, 2).unwrap();
        under.fill(tiny_skia::Color::from_rgba8(10, 20, 30, 255));
        // (blue first; the right half is not covered, one spot is see-through)
        let mut from = Pixmap::new(8, 4).unwrap();
        from.data_mut().as_chunks_mut::<4>().0.iter_mut().for_each(|c| *c = [3, 2, 1, 255]);
        for i in [0, 1, 8, 9] {
            from.data_mut().as_chunks_mut::<4>().0[i] = [0; 4];
        }
        let got = lay(from.as_ref(), &[Area { x: 0, y: 0, w: 4, h: 4 }], &under, 2).unwrap();
        let at = |x: usize, y: usize| got.data().as_chunks::<4>().0[y * 4 + x];
        assert_eq!([at(0, 0), at(1, 0), at(1, 1), at(2, 0)], [[10, 20, 30, 255], [1, 2, 3, 255], [1, 2, 3, 255], [10, 20, 30, 255]]);
    }

    /// What is behind the notch now, and how long that takes. The picture is only written where UI_GALLERY says.
    #[test]
    #[ignore]
    fn real_view() {
        let part = Area { x: 330, y: 0, w: 1260, h: 420 };
        let mut under = Pixmap::new(part.w as u32 / 4, part.h as u32 / 4).unwrap();
        under.fill(tiny_skia::Color::from_rgba8(255, 0, 255, 255));
        let mut v = View::new().unwrap();
        let mut times = Vec::new();
        for i in 0..20 {
            let t = Instant::now();
            let got = v.over(part, &under, 4);
            times.push(format!("{:.1}", t.elapsed().as_secs_f64() * 1000.0));
            if let (0 | 19, Some(p)) = (i, &got) {
                let purple = p.data().as_chunks::<4>().0.iter().filter(|c| **c == [255, 0, 255, 255]).count();
                let dark = p.data().as_chunks::<4>().0.iter().filter(|c| c[..3] == [0; 3]).count();
                println!("{i}: {} windows, {} dots, {purple} not covered, {dark} black", v.on.len(), p.width() * p.height());
                if let Some(to) = std::env::var_os("UI_GALLERY") {
                    image::save_buffer(Path::new(&to).join(format!("behind-{i}.png")), p.data(), p.width(), p.height(), image::ColorType::Rgba8).unwrap();
                }
            }
            std::thread::sleep(Duration::from_millis(60));
        }
        println!("ms: {}", times.join(" "));
    }
}
