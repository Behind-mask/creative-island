//! What is playing, on its cover, with its controls. A click opens the Music page.

use std::sync::Arc;

use tiny_skia::Pixmap;

use super::{link, look, Size, Widget, RIM, ROUND};
use crate::draw::{mmss, Align, Icon, Rgb};
use crate::i18n::t;
use crate::model::{MediaCmd, MediaInfo};
use crate::pages::{Action, Cx, PageId};
use crate::ui::theme::Theme;
use crate::ui::{Rect, Ui};

/// A cover has its own colours, in the light look too: what is on it is white, on something dark.
const WHITE: Rgb = (1.0, 1.0, 1.0);
const BLACK: Rgb = (0.0, 0.0, 0.0);
/// How dark the cover is made below white letters: they can be read on a white one as well.
const SHADE: f32 = 0.60;

#[derive(Default)]
pub struct Music {
    /// The cover as it is drawn: it is made once for each track and size, and then only copied.
    ready: Option<Ready>,
}

struct Ready {
    of: Option<Arc<Pixmap>>,
    size: (Size, u32, u32),
    picture: Pixmap,
    /// The cover's own colour, for the light round it.
    glow: Option<Rgb>,
}

/// From 0 at `from` to 1 at `to`, softly.
fn ramp(v: f32, from: f32, to: f32) -> f32 {
    let x = ((v - from) / (to - from)).clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// The cover, `w` by `h` pixels: sharp where nothing is on it, blurred and darker below the letters
/// and keys. A medium one has it on the left, and it runs out to the right.
fn backdrop(cover: Option<&Pixmap>, size: Size, w: u32, h: u32) -> Option<Pixmap> {
    let mut to = Pixmap::new(w, h)?;
    let Some(cover) = cover else {
        for (i, c) in to.data_mut().chunks_exact_mut(4).enumerate() {
            let k = (i as u32 / w) as f32 / h as f32;
            c.copy_from_slice(&[(58.0 - 34.0 * k) as u8, (60.0 - 35.0 * k) as u8, (70.0 - 40.0 * k) as u8, 255]);
        }
        return Some(to);
    };
    // (what is see-through in it is as on black)
    let mut whole = image::RgbaImage::from_raw(cover.width(), cover.height(), cover.data().to_vec())?;
    whole.pixels_mut().for_each(|p| p.0[3] = 255);
    let fit = |img: &image::RgbaImage, w, h| image::imageops::resize(img, w, h, image::imageops::FilterType::Triangle);
    let sharp = fit(&whole, h, h);
    let mut soft = Pixmap::new(48, 48)?;
    soft.data_mut().copy_from_slice(&fit(&whole, 48, 48));
    crate::glass::blur(&mut soft, 3);
    let soft = fit(&image::RgbaImage::from_raw(48, 48, soft.data().to_vec())?, w, h);
    for (i, c) in to.data_mut().chunks_exact_mut(4).enumerate() {
        let (x, y) = (i as u32 % w, i as u32 / w);
        let (u, v) = (x as f32 / h as f32, y as f32 / h as f32);
        let (blurred, dark) = match size {
            Size::Small => (ramp(v, 0.28, 0.46), SHADE * ramp(v, 0.22, 0.44)),
            Size::Large => (ramp(v, 0.54, 0.74), SHADE * ramp(v, 0.48, 0.72)),
            _ => (ramp(u, 0.66, 1.0), SHADE * ramp(u, 0.60, 1.0)),
        };
        let (a, b) = (sharp.get_pixel(x.min(h - 1), y).0, soft.get_pixel(x, y).0);
        for n in 0..3 {
            c[n] = ((a[n] as f32 * (1.0 - blurred) + b[n] as f32 * blurred) * (1.0 - dark) + 0.5) as u8;
        }
        c[3] = 255;
    }
    Some(to)
}

/// The colour a cover has most of, made bright enough to shine; None: it is grey.
fn hue(cover: &Pixmap) -> Option<Rgb> {
    let (mut sum, mut all) = ([0.0f32; 3], 0.0);
    // (some hundred pixels tell it, and the colourful ones count)
    let step = (cover.pixels().len() / 900).max(1) | 1;
    for p in cover.pixels().iter().step_by(step) {
        let c = [p.red(), p.green(), p.blue()].map(|v| v as f32 / 255.0);
        let (most, least) = (c[0].max(c[1]).max(c[2]), c[0].min(c[1]).min(c[2]));
        let k = (most - least).powi(2);
        (0..3).for_each(|i| sum[i] += c[i] * k);
        all += k;
    }
    if all / 900.0 < 0.004 {
        return None;
    }
    let c = sum.map(|v| v / all);
    let k = 1.0 / c[0].max(c[1]).max(c[2]).max(0.05);
    // (a little white in it)
    Some((0.18 + 0.82 * c[0] * k, 0.18 + 0.82 * c[1] * k, 0.18 + 0.82 * c[2] * k))
}

fn part(m: &MediaInfo, cx: &Cx) -> f32 {
    if m.length > 0.0 { (m.position_now(cx.now) / m.length).clamp(0.0, 1.0) as f32 } else { 0.0 }
}

/// Whole seconds: played, and what is left.
fn times(m: &MediaInfo, cx: &Cx) -> (f64, f64) {
    let at = m.position_now(cx.now).floor();
    (at, (m.length.floor() - at).max(0.0))
}

/// A round key, dark on the cover.
fn key(ui: &mut Ui<Action>, icon: Icon, (x, y, d): (f32, f32, f32), label: &str, act: Option<Action>) {
    let r = Rect::new(x - d / 2.0, y - d / 2.0, d, d);
    let (c, a) = if act.is_some() && ui.hovered(r) { (WHITE, 0.26) } else { (BLACK, 0.34) };
    ui.p.circle(x, y, d / 2.0, c, a * ui.a);
    let a = ui.a * if act.is_some() { 1.0 } else { 0.35 };
    match icon {
        // (an arrow up to a line)
        Icon::Previous | Icon::Next => {
            let to = if icon == Icon::Next { 1.0 } else { -1.0 };
            ui.p.polygon(&[(x - to * d * 0.17, y - d * 0.17), (x + to * d * 0.12, y), (x - to * d * 0.17, y + d * 0.17)], WHITE, a);
            ui.p.round_rect(x + to * d * 0.165 - d * 0.025, y - d * 0.17, d * 0.05, d * 0.34, d * 0.025, WHITE, a);
        }
        _ => ui.p.icon(icon, x - d * 0.25, y - d * 0.25, d * 0.5, WHITE, a),
    }
    if let Some(a) = act {
        ui.click(r, label, a);
    }
}

fn keys(ui: &mut Ui<Action>, m: &MediaInfo, mid: f32, cy: f32, apart: f32, d: f32) {
    let play = if m.playing { (Icon::Pause, t("music.pause")) } else { (Icon::Play, t("music.play")) };
    key(ui, Icon::Previous, (mid - apart, cy, d), t("music.previous"), m.can_prev.then_some(Action::Media(MediaCmd::Previous)));
    key(ui, play.0, (mid, cy, d * 1.15), play.1, Some(Action::Media(MediaCmd::PlayPause)));
    key(ui, Icon::Next, (mid + apart, cy, d), t("music.next"), m.can_next.then_some(Action::Media(MediaCmd::Next)));
}

fn bar(ui: &mut Ui<Action>, m: &MediaInfo, cx: &Cx, x: f32, y: f32, w: f32) {
    if m.length > 0.0 {
        ui.p.round_rect(x, y, w, 4.0, 2.0, WHITE, 0.28 * ui.a);
        look::shine(ui, Rect::new(x, y, (w * part(m, cx)).max(4.0), 4.0), WHITE);
    }
}

fn clock(ui: &mut Ui<Action>, m: &MediaInfo, cx: &Cx, x: f32, cy: f32, w: f32, size: f32) {
    if m.length > 0.0 {
        let (at, left) = times(m, cx);
        ui.label(&mmss(at), x, cy, size, true, WHITE, None, Align::Left);
        ui.label(&format!("-{}", mmss(left)), x + w, cy, size, true, WHITE, None, Align::Right);
    }
}

/// What it is and who plays it, on a dark pill, with a round sign for whether it can be heard.
fn pill(ui: &mut Ui<Action>, m: &MediaInfo, who: &str, x: f32, y: f32, most: f32) {
    const H: f32 = 44.0;
    const TEXT: f32 = H + 3.0;
    let room = most - TEXT - 18.0;
    let w = ui.p.text_width(&m.title, 10.5, true).max(ui.p.text_width(who, 9.0, false)).min(room).ceil() + 1.0;
    ui.p.round_rect(x, y, TEXT + w + 17.0, H, H / 2.0, BLACK, 0.58 * ui.a);
    let mid = (x + H / 2.0, y + H / 2.0);
    ui.p.circle(mid.0, mid.1, H / 2.0 - 5.0, WHITE, 0.16 * ui.a);
    if m.playing {
        look::bars(ui, mid.0 + 9.4, mid.1 + 7.4, 1.75);
    } else {
        ui.p.icon(Icon::Note, mid.0 - 8.0, mid.1 - 8.0, 16.0, WHITE, ui.a);
    }
    ui.label(&m.title, x + TEXT, y + 14.5, 10.5, true, WHITE, Some(w), Align::Left);
    ui.label(who, x + TEXT, y + 30.0, 9.0, false, (0.86, 0.86, 0.86), Some(w), Align::Left);
}

impl Music {
    fn cover(&mut self, ui: &mut Ui<Action>, m: &MediaInfo, r: Rect, size: Size) {
        let px = |v: f32| (v * ui.p.scale).round().max(1.0) as u32;
        let of = m.cover.as_ref().or(m.art.as_ref());
        let size = (size, px(r.w), px(r.h));
        let same = |k: &Ready| k.size == size && k.of.as_ref().map(Arc::as_ptr) == of.map(Arc::as_ptr);
        if !self.ready.as_ref().is_some_and(same) {
            self.ready = backdrop(of.map(|a| &**a), size.0, size.1, size.2).map(|picture| Ready { of: of.cloned(), size, picture, glow: of.and_then(|a| hue(a)) });
        }
        let round = ROUND - RIM;
        if let Some(k) = &self.ready {
            ui.p.still(&k.picture, r.x, r.y, r.w, r.h, round, ui.a);
        }
        if of.is_none() {
            let (s, x, y) = match size.0 {
                Size::Small => (32.0, r.w / 2.0, 34.0),
                Size::Large => (84.0, r.w / 2.0, r.h * 0.45),
                _ => (52.0, r.h / 2.0, r.h / 2.0),
            };
            ui.p.icon(Icon::Note, r.x + x - s / 2.0, r.y + y - s / 2.0, s, WHITE, 0.30 * ui.a);
        }
        ui.p.frame(r.x + 0.4, r.y + 0.4, r.w - 0.8, r.h - 0.8, round - 0.4, 0.8, WHITE, 0.10 * ui.a);
    }
}

impl Widget for Music {
    fn draw(&mut self, ui: &mut Ui<Action>, cx: &Cx, r: Rect, size: Size) {
        link(ui, cx, r, PageId::Music);
        let Some(m) = &cx.media else {
            self.ready = None;
            return super::nothing(ui, r, Icon::Note, t("music.none"));
        };
        let who = if m.artist.is_empty() { &m.app } else { &m.artist };
        let r = Rect::new(r.x + RIM, r.y + RIM, r.w - 2.0 * RIM, r.h - 2.0 * RIM);
        self.cover(ui, m, r, size);
        let mid = r.x + r.w / 2.0;
        let grey = (0.86, 0.86, 0.86);
        match size {
            Size::Small => {
                let (x, w) = (r.x + 12.0, r.w - 24.0);
                ui.label(&m.title, x, r.y + 70.0, 10.0, true, WHITE, Some(w), Align::Left);
                ui.label(who, x, r.y + 85.0, 8.5, false, grey, Some(w), Align::Left);
                bar(ui, m, cx, x, r.y + 97.0, w);
                keys(ui, m, mid, r.y + 122.0, 40.0, 28.0);
            }
            Size::Large => {
                pill(ui, m, who, r.x + 12.0, r.y + 12.0, r.w - 24.0);
                let (x, w) = (r.x + 22.0, r.w - 44.0);
                clock(ui, m, cx, x, r.y + 236.0, w, 10.0);
                bar(ui, m, cx, x, r.y + 249.0, w);
                keys(ui, m, mid, r.y + 284.0, 58.0, 40.0);
            }
            _ => {
                let (x, w) = (r.x + r.h + 12.0, r.w - r.h - 28.0);
                ui.label(&m.title, x, r.y + 24.0, 11.5, true, WHITE, Some(w), Align::Left);
                ui.label(who, x, r.y + 43.0, 9.0, false, grey, Some(w), Align::Left);
                clock(ui, m, cx, x, r.y + 65.0, w, 8.5);
                bar(ui, m, cx, x, r.y + 76.0, w);
                keys(ui, m, x + w / 2.0, r.y + 110.0, 48.0, 34.0);
            }
        }
    }

    fn glow(&self, _: &Cx, _: &Theme) -> Option<Rgb> {
        self.ready.as_ref()?.glow
    }

    fn looks(&self, cx: &Cx, size: Size) -> String {
        cx.media.as_ref().map_or(String::new(), |m| {
            let art = m.art.as_ref().map(|a| Arc::as_ptr(a) as usize);
            // (a small one has no clock: its bar moves by a point or two each time)
            let at = if size == Size::Small { (part(m, cx) * 100.0) as i32 } else { times(m, cx).0 as i32 };
            format!("{} {} {} {} {} {} {art:?} {} {at}", m.title, m.artist, m.app, m.playing, m.can_next, m.can_prev, m.length as i32)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::draw::{Painter, TextEngine};

    /// White letters on a white cover: at least 4.5 to 1.
    #[test]
    fn can_be_read_on_white() {
        let mut white = Pixmap::new(300, 300).unwrap();
        white.fill(tiny_skia::Color::WHITE);
        // (the first letters are here: across and down, in heights of the cover)
        for (size, w, u, v) in [(Size::Small, 144, 0.1, 64.0 / 144.0), (Size::Medium, 320, 156.0 / 144.0, 0.1), (Size::Large, 320, 0.1, 228.0 / 320.0)] {
            let h = if size == Size::Large { 320 } else { 144 };
            let p = backdrop(Some(&white), size, w, h).unwrap();
            let c = p.pixel((u * h as f32) as u32, (v * h as f32) as u32).unwrap().red() as f32 / 255.0;
            let light = ((c + 0.055) / 1.055).powf(2.4);
            assert!(1.05 / (light + 0.05) >= 4.5, "{size:?}: {c}");
        }
    }

    #[test]
    fn a_cover_is_made_once() {
        let now = std::time::Instant::now();
        let (mut cx, mut text, th) = (super::super::tests::busy(now, 1_798_230_600.0), TextEngine::new(), Theme::dark());
        let mut w = Music::default();
        let mut made = |w: &mut Music, cx: &Cx, size: Size| {
            let mut pm = Pixmap::new(336, 336).unwrap();
            let (wide, high) = size.points();
            w.draw(&mut Ui::new(&mut Painter::new(pm.as_mut(), 1.0, &mut text), &th, 1.0, None), cx, Rect::new(0.0, 0.0, wide as f32, high as f32), size);
            w.ready.as_ref().map(|k| k.picture.data().as_ptr())
        };
        let first = made(&mut w, &cx, Size::Large);
        assert!(first.is_some());
        cx.now += std::time::Duration::from_secs(5);
        assert_eq!(made(&mut w, &cx, Size::Large), first, "the clock alone");
        made(&mut w, &cx, Size::Small);
        assert_eq!(w.ready.as_ref().unwrap().size, (Size::Small, 144, 144));
        let other = Arc::new(Pixmap::new(64, 64).unwrap());
        cx.media.as_mut().unwrap().cover = Some(other.clone());
        made(&mut w, &cx, Size::Small);
        assert!(Arc::ptr_eq(w.ready.as_ref().unwrap().of.as_ref().unwrap(), &other));
        cx.media = None;
        assert_eq!(made(&mut w, &cx, Size::Small), None);
    }

    /// The clock moves once a second, and stands while nothing plays.
    #[test]
    fn looks_new_each_second() {
        let now = std::time::Instant::now();
        let mut cx = super::super::tests::busy(now, 1_798_230_600.0);
        let w = Music::default();
        let large = w.looks(&cx, Size::Large);
        cx.now += std::time::Duration::from_secs(1);
        assert_ne!(w.looks(&cx, Size::Large), large);
        assert_eq!(times(cx.media.as_ref().unwrap(), &cx), (71.0, 149.0));
        cx.media.as_mut().unwrap().playing = false;
        let still = w.looks(&cx, Size::Large);
        cx.now += std::time::Duration::from_secs(9);
        assert_eq!(w.looks(&cx, Size::Large), still);
    }
}
