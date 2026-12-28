//! The Music page as a cassette: two reels that wind the tape from left to right, a bar of
//! blocks and keys to press, all in a colour from the cover.

use std::sync::Arc;

use tiny_skia::Pixmap;

use super::Action;
use crate::draw::{mmss, Align, Icon, Painter, Rgb, TextEngine};
use crate::i18n::t;
use crate::model::{MediaCmd, MediaInfo};
use crate::ui::theme::{rgb, Style};
use crate::ui::{Axis, Rect, Ui};

/// The cassette, as wide and high as on the page.
pub const SIZE: (f32, f32) = (222.0, 142.0);
const BLOCKS: usize = 28;
/// Seconds for one turn of an empty reel.
const TURN: f32 = 3.2;
/// Radius of the hub, of the full reel, and how far the hubs are from the middle.
const HUB: f32 = 9.0;
const FULL: f32 = 27.0;
const APART: f32 = 40.0;

#[derive(Default)]
pub struct Cassette {
    /// How far each reel has turned, in degrees.
    turned: [f32; 2],
    /// The teeth of a hub, as a picture.
    teeth: Option<Pixmap>,
    /// The colour of this cover.
    colour: Option<(Option<Arc<Pixmap>>, Rgb)>,
}

/// The cover's strongest colour, as light as the others of the app. Grey covers have none.
pub fn colour_of(art: &Pixmap) -> Option<Rgb> {
    // strong and light pixels count most, in twelve parts of the colour circle
    let mut parts = [(0.0f32, [0.0f32; 3]); 12];
    let mut all = 0.0;
    for p in art.pixels().iter().step_by(7) {
        let c = p.demultiply();
        let v = [c.red(), c.green(), c.blue()].map(|x| x as f32 / 255.0);
        let (hi, lo) = (v[0].max(v[1]).max(v[2]), v[0].min(v[1]).min(v[2]));
        all += 1.0;
        let d = hi - lo;
        if d < 0.12 {
            continue;
        }
        let hue = if hi == v[0] { (v[1] - v[2]) / d } else if hi == v[1] { 2.0 + (v[2] - v[0]) / d } else { 4.0 + (v[0] - v[1]) / d };
        let part = &mut parts[((hue.rem_euclid(6.0) * 2.0) as usize).min(11)];
        let much = d * d;
        part.0 += much;
        (0..3).for_each(|i| part.1[i] += v[i] * much);
    }
    let (much, sum) = parts.into_iter().max_by(|a, b| a.0.total_cmp(&b.0))?;
    if much < all * 0.004 {
        return None;
    }
    let c = sum.map(|x| x / much);
    let hi = c[0].max(c[1]).max(c[2]);
    let lo = c[0].min(c[1]).min(c[2]);
    // the hue as it is, with a set strength
    let set = |x: f32| 0.42 + (x - lo) / (hi - lo).max(0.01) * 0.52;
    Some((set(c[0]), set(c[1]), set(c[2])))
}

/// How far the tape is wound: the radius of the left and the right reel.
fn reels(part: f32) -> (f32, f32) {
    // the tape has the same area on both together
    let r = |f: f32| (HUB * HUB + (FULL * FULL - HUB * HUB) * f.clamp(0.0, 1.0)).sqrt() + 2.0;
    (r(1.0 - part), r(part))
}

/// The tape goes on in steps: the outer edge of a reel moves by a third of a point at most.
/// The step it is at, and how much of the song is over there.
pub fn wound(part: f32) -> (u32, f32) {
    const STEPS: f32 = 120.0;
    let step = (part.clamp(0.0, 1.0) * STEPS).floor();
    (step as u32, step / STEPS)
}

/// The label on a cassette at `r`.
fn label(r: Rect) -> Rect {
    Rect::new(r.x + 16.0, r.y + 12.0, r.w - 32.0, 90.0)
}

/// The window with the reels: they grow and shrink in steps (see `wound`).
pub fn window(r: Rect) -> Rect {
    let l = label(r);
    Rect::new(l.x + 18.0, l.y + 36.0, l.w - 36.0, 46.0)
}

/// Around both hubs: all that moves in every frame.
pub fn hubs(r: Rect) -> Rect {
    let w = window(r);
    let half = TEETH / 2.0;
    Rect::new(w.x + w.w / 2.0 - APART - half, w.y + w.h / 2.0 - half, 2.0 * (APART + half), TEETH)
}

/// So wide is the picture of the teeth, with an empty rim.
const TEETH: f32 = 2.0 * HUB + 5.0;

fn teeth(px: u32, text: &mut TextEngine) -> Option<Pixmap> {
    let mut all = Pixmap::new(px, px)?;
    let mut p = Painter::new(all.as_mut(), px as f32 / TEETH, text);
    let c = TEETH / 2.0;
    for k in 0..6 {
        let (s, co) = (60.0 * k as f32).to_radians().sin_cos();
        p.polyline(&[(c + co * (HUB - 4.0), c + s * (HUB - 4.0)), (c + co * HUB, c + s * HUB)], 2.4, rgb(0xF6F1E4), 1.0);
    }
    Some(all)
}

/// How many blocks are full, in eighths: smaller steps are not to be seen.
pub fn filled(pos: f64, length: f64) -> u32 {
    ((pos / length).clamp(0.0, 1.0) * BLOCKS as f64 * 8.0) as u32
}

impl Cassette {
    pub fn colour(&mut self, m: Option<&MediaInfo>) -> Rgb {
        let art = m.and_then(|m| m.art.clone());
        let same = |a: &Option<Arc<Pixmap>>| match (a, &art) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (a, b) => a.is_none() && b.is_none(),
        };
        if let Some((_, c)) = self.colour.as_ref().filter(|(a, _)| same(a)) {
            return *c;
        }
        let c = art.as_deref().and_then(colour_of).unwrap_or(rgb(0xF2B45C));
        self.colour = Some((art, c));
        c
    }

    /// All but what `turn` draws. `part`: how much of the song is over.
    pub fn draw(&mut self, ui: &mut Ui<Action>, m: &MediaInfo, part: f32, r: Rect) {
        let (c, a) = (self.colour(Some(m)), ui.a);
        let dark = rgb(0x17181D);
        let shade = |f: f32| (c.0 * f, c.1 * f, c.2 * f);
        // the case
        ui.p.round_rect(r.x, r.y, r.w, r.h, 14.0, shade(0.55), a);
        ui.p.gradient_rect(r.x + 1.5, r.y + 1.5, r.w - 3.0, r.h - 3.0, 13.0, shade(1.0), shade(0.78), a);
        for (dx, dy) in [(9.0, 9.0), (r.w - 9.0, 9.0), (9.0, r.h - 9.0), (r.w - 9.0, r.h - 9.0)] {
            ui.p.circle(r.x + dx, r.y + dy, 2.6, shade(0.45), a);
        }
        // the label with the song's name
        let l = label(r);
        ui.p.round_rect(l.x, l.y, l.w, l.h, 7.0, rgb(0xF6F1E4), a);
        ui.p.round_rect(l.x, l.y + 24.0, l.w, 3.0, 0.0, shade(0.9), a);
        ui.p.round_rect(l.x, l.y + 29.0, l.w, 1.5, 0.0, shade(0.9), a);
        ui.label(&m.title, l.x + 10.0, l.y + 12.0, 8.5, true, dark, Some(l.w - 20.0), Align::Left);
        // the thicker edge at the bottom
        let b = r.y + r.h - 1.5;
        let (x0, x1) = (r.x + 38.0, r.x + r.w - 38.0);
        ui.p.polyline(&[(x0, b), (x0 + 8.0, b - 26.0), (x1 - 8.0, b - 26.0), (x1, b)], 1.4, shade(0.45), a);
        for x in [x0 + 26.0, x1 - 26.0] {
            ui.p.circle(x, b - 12.0, 4.0, shade(0.35), a);
        }
        // the window with the reels
        let w = window(r);
        ui.p.round_rect(w.x, w.y, w.w, w.h, w.h / 2.0, dark, a);
        let (mid, cy) = (w.x + w.w / 2.0, w.y + w.h / 2.0);
        let (left, right) = reels(wound(part).1);
        ui.p.push_clip(w.x + 2.0, w.y + 2.0, w.w - 4.0, w.h - 4.0, w.h / 2.0 - 2.0);
        for (x, radius) in [(mid - APART, left), (mid + APART, right)] {
            ui.p.circle(x, cy, radius, rgb(0x4A3A31), a);
            ui.p.arc(x, cy, radius - 3.0, 0.0, 360.0, 0.7, rgb(0x6B5648), a);
        }
        ui.p.pop_clip();
        for x in [mid - APART, mid + APART] {
            ui.p.circle(x, cy, HUB + 2.5, rgb(0xF6F1E4), a);
            ui.p.circle(x, cy, HUB - 1.5, dark, a);
        }
    }

    /// The teeth in the hubs. `seconds` since the last frame while it plays.
    pub fn turn(&mut self, ui: &mut Ui<Action>, part: f32, seconds: f32, r: Rect) {
        let w = window(r);
        let (mid, cy) = (w.x + w.w / 2.0, w.y + w.h / 2.0);
        let (left, right) = reels(part);
        // (as one picture: a dozen short lines take ten times as long)
        let px = (TEETH * ui.p.scale).round().max(1.0) as u32;
        if self.teeth.as_ref().is_none_or(|t| t.width() != px) {
            self.teeth = teeth(px, ui.p.text);
        }
        for (i, (x, radius)) in [(mid - APART, left), (mid + APART, right)].into_iter().enumerate() {
            // the tape runs at one speed: a full reel turns more slowly
            self.turned[i] = (self.turned[i] - seconds * 360.0 / TURN * HUB / radius * 1.8) % 360.0;
            if let Some(t) = &self.teeth {
                ui.p.turned(t, x, cy, TEETH, self.turned[i], ui.a);
            }
        }
    }

    /// The song's progress in blocks, with its times.
    pub fn blocks(ui: &mut Ui<Action>, r: Rect, pos: f64, length: f64, c: Rgb, can_seek: bool) {
        let th = *ui.theme;
        let part = filled(pos, length) as f32 / 8.0;
        let step = r.w / BLOCKS as f32;
        for i in 0..BLOCKS {
            // the block the song is in fills up
            let full = (part - i as f32).clamp(0.0, 1.0);
            let x = r.x + step * i as f32;
            ui.p.round_rect(x, r.y, step - 2.5, r.h, 2.0, th.faint, 0.8 * ui.a);
            if full > 0.0 {
                ui.p.round_rect(x, r.y, step - 2.5, r.h, 2.0, c, full * ui.a);
            }
        }
        let y = r.y + r.h + 11.0;
        ui.label(&mmss(pos), r.x, y, 8.5, false, th.dim, None, Align::Left);
        ui.label(&format!("-{}", mmss(length - pos)), r.x + r.w - 2.5, y, 8.5, false, th.dim, None, Align::Right);
        if can_seek {
            ui.drag(r, Axis::Horizontal, t("music.progress"), part / BLOCKS as f32, Action::Seek);
        }
    }

    /// Keys as on a recorder; the one that plays stays down.
    pub fn keys(ui: &mut Ui<Action>, m: &MediaInfo, x: f32, y: f32, w: f32) {
        let play = if m.playing { (Icon::Pause, t("music.pause")) } else { (Icon::Play, t("music.play")) };
        // (on glass as the other players' keys)
        let (back, on) = if ui.theme.style == Style::Glass { (Icon::Backward, Icon::Forward) } else { (Icon::Previous, Icon::Next) };
        let keys = [
            (back, t("music.previous"), m.can_prev, MediaCmd::Previous, false),
            (play.0, play.1, true, MediaCmd::PlayPause, m.playing),
            (on, t("music.next"), m.can_next, MediaCmd::Next, false),
        ];
        let th = *ui.theme;
        let kw = (w - 8.0) / 3.0;
        for (i, (icon, name, can, cmd, down)) in keys.into_iter().enumerate() {
            let r = Rect::new(x + (kw + 4.0) * i as f32, y, kw, 34.0);
            let sunk = if down { 3.0 } else { 0.0 };
            ui.p.round_rect(r.x, r.y + 4.0, r.w, r.h, 7.0, th.faint, ui.a);
            let top = if can && ui.hovered(r) { th.control_hover } else { th.control };
            ui.p.round_rect(r.x, r.y + sunk, r.w, r.h, 7.0, top, ui.a);
            ui.p.icon(icon, r.x + r.w / 2.0 - 8.0, r.y + sunk + r.h / 2.0 - 8.0, 16.0, th.text, ui.a * if can { 1.0 } else { 0.35 });
            if can {
                ui.click(r, name, Action::Media(cmd));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tape_goes_from_left_to_right() {
        let area = |r: f32| (r - 2.0) * (r - 2.0) - HUB * HUB;
        let whole = area(reels(0.0).0);
        for p in [0.0, 0.25, 0.5, 1.0] {
            let (l, r) = reels(p);
            assert!((area(l) + area(r) - whole).abs() < 0.1, "none is lost");
        }
        let (l, r) = reels(0.5);
        assert!((l - r).abs() < 0.01 && reels(0.0).1 < reels(0.1).1 && reels(1.0).0 == reels(0.0).1);
        // full reels do not run into each other's hub, nor each other
        assert!(FULL + 2.0 + HUB + 2.5 < 2.0 * APART);
    }

    #[test]
    fn colours() {
        let fill = |f: &dyn Fn(u32) -> (u8, u8, u8)| {
            let mut p = Pixmap::new(64, 64).unwrap();
            for (i, x) in p.pixels_mut().iter_mut().enumerate() {
                let (r, g, b) = f(i as u32 / 64);
                *x = tiny_skia::ColorU8::from_rgba(r, g, b, 255).premultiply();
            }
            colour_of(&p)
        };
        let red = fill(&|y| if y < 20 { (200, 30, 40) } else { (240, 240, 240) }).unwrap();
        assert!(red.0 > 0.9 && red.1 < 0.5 && red.2 < 0.55, "{red:?}");
        let dark = fill(&|_| (10, 20, 70)).unwrap();
        assert!(dark.2 > 0.9 && dark.0 < 0.5, "as light as the others: {dark:?}");
        assert_eq!([fill(&|_| (0, 0, 0)), fill(&|y| (y as u8, y as u8, y as u8))], [None, None], "grey has none");
    }
}
