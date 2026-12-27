//! The weather where you live. A click opens the Weather page.

use chrono::Datelike;

use super::{link, look as shape, Size, Widget, PAD, RIM, ROUND};
use crate::draw::{Align, Icon, Rgb};
use crate::i18n::t;
use crate::pages::{Action, Cx, PageId};
use crate::ui::theme::{rgb, Theme};
use crate::ui::{Rect, Ui};
use crate::weather::{degrees, look};

pub struct Weather;

/// The card is the sky, in the light look too: what is on it is white.
const WHITE: Rgb = (1.0, 1.0, 1.0);
const PALE: Rgb = rgb(0xE6EEF8);
const SUN: Rgb = rgb(0xFFC93C);
const MOON: Rgb = rgb(0xE8EDFF);
const DROP: Rgb = rgb(0x9FD8FF);

/// The sky's colours from top to bottom, and that of the light it throws on the plate's edge. Each
/// is dark enough for white letters.
fn colours(code: u8, light: bool) -> (Rgb, Rgb, Rgb) {
    let (top, bottom, glow) = match (look(code, light).0, light) {
        (Icon::Sun, _) => (0x124398, 0x2867AE, 0xFFD27A),
        (Icon::Moon, _) => (0x070B22, 0x222A5C, 0xA9B6FF),
        (Icon::Storm, _) => (0x1A1836, 0x3C3764, 0xC2A4FF),
        (Icon::Rain, true) => (0x23405F, 0x3D6786, 0x8FCBFF),
        (Icon::Rain, false) => (0x0C1626, 0x243E57, 0x7DB8EE),
        (Icon::Snow, true) => (0x34557E, 0x4F6E90, 0xDDF0FF),
        (_, true) => (0x28548A, 0x476A8C, 0xBFE0FF),
        (_, false) => (0x0E1526, 0x2C3850, 0xA7B8D8),
    };
    (rgb(top), rgb(bottom), rgb(glow))
}

/// The sky on a card: its light, and what is in it.
fn heaven(ui: &mut Ui<Action>, code: u8, light: bool, r: Rect, sun: (f32, f32)) {
    let (top, bottom, glow) = colours(code, light);
    let (round, a) = (ROUND - RIM, ui.a);
    ui.p.gradient_rect(r.x, r.y, r.w, r.h, round, top, bottom, a);
    ui.p.push_clip(r.x, r.y, r.w, r.h, round);
    let icon = look(code, light).0;
    let clear = matches!(icon, Icon::Sun | Icon::Moon);
    ui.p.glow(sun.0, sun.1, if clear { 104.0 } else { 84.0 }, glow, a * if clear && light { 0.44 } else { 0.24 });
    if !light {
        // (some stars, always the same; fewer where there are clouds)
        for i in 0..if clear { 26u32 } else { 9 } {
            let (u, v) = ((i * 73 % 101) as f32 / 101.0, (i * 47 % 89) as f32 / 89.0);
            let bright = 0.25 + 0.5 * ((i * 31 % 17) as f32 / 17.0);
            ui.p.circle(r.x + r.w * u, r.y + r.h * v * 0.9, 0.5 + 0.35 * (i % 3) as f32, WHITE, a * bright * 0.7);
        }
    }
    if matches!(icon, Icon::Rain | Icon::Storm) {
        for i in 0..(r.w / 9.0) as u32 {
            let (u, v) = ((i * 61 % 97) as f32 / 97.0, (i * 37 % 83) as f32 / 83.0);
            let (x, y, long) = (r.x + r.w * u, r.y + r.h * v, 9.0 + (i % 4) as f32 * 3.0);
            ui.p.polyline(&[(x, y), (x - long * 0.22, y + long)], 1.0, DROP, 0.17 * a);
        }
    }
    ui.p.pop_clip();
    ui.p.frame(r.x + 0.4, r.y + 0.4, r.w - 0.8, r.h - 0.8, round - 0.4, 0.8, WHITE, 0.16 * a);
}

/// The sky's sign, in colours that are seen on it.
fn sign(ui: &mut Ui<Action>, code: u8, light: bool, x: f32, y: f32, size: f32) {
    let icon = look(code, light).0;
    let partly = matches!(code, 1 | 2);
    if partly {
        let (behind, c) = if light { (Icon::Sun, SUN) } else { (Icon::Moon, MOON) };
        ui.p.icon(behind, x + size * 0.38, y, size * 0.62, c, ui.a);
    }
    let c = match icon {
        Icon::Sun | Icon::Storm => SUN,
        Icon::Moon => MOON,
        Icon::Rain => DROP,
        _ => PALE,
    };
    ui.p.icon(icon, x, y + if partly { size * 0.12 } else { 0.0 }, size, c, ui.a);
}

/// From cold to hot.
fn warmth(v: f64) -> Rgb {
    const AT: [(f32, u32); 5] = [(-5.0, 0x9CC8FF), (8.0, 0x7FE3E8), (18.0, 0xA6EE8F), (27.0, 0xFFD75E), (38.0, 0xFF8A5C)];
    let v = v as f32;
    let i = AT.iter().rposition(|a| a.0 <= v).unwrap_or(0).min(AT.len() - 2);
    let (a, b) = (AT[i], AT[i + 1]);
    let (k, p, q) = (((v - a.0) / (b.0 - a.0)).clamp(0.0, 1.0), rgb(a.1), rgb(b.1));
    (p.0 + (q.0 - p.0) * k, p.1 + (q.1 - p.1) * k, p.2 + (q.2 - p.2) * k)
}

impl Widget for Weather {
    fn draw(&mut self, ui: &mut Ui<Action>, cx: &Cx, r: Rect, size: Size) {
        link(ui, cx, r, PageId::Weather);
        let city = cx.places.home();
        let Some((city, f)) = city.and_then(|c| Some((c, cx.weather.at(c, cx.time)?))) else {
            let text = match city {
                None => t("home.no_city"),
                Some(_) if cx.weather.wrong.is_some() => t("home.no_weather"),
                Some(_) => t("weather.busy"),
            };
            return super::nothing(ui, r, Icon::Cloud, text);
        };
        let today = city.day(cx.time);
        let c = Rect::new(r.x + RIM, r.y + RIM, r.w - 2.0 * RIM, r.h - 2.0 * RIM);
        // (the present is as large as a small widget; in a large one it has the upper half)
        let large = size == Size::Large;
        let left = Rect::new(r.x, r.y, if large { r.w } else { 160.0 }, 160.0);
        let (x, w) = (left.x + PAD + 2.0, left.w - 2.0 * PAD - 4.0);
        let big = if large { 66.0 } else { 44.0 };
        let at = (x + w - big + 2.0, r.y + if large { 34.0 } else { 44.0 });
        heaven(ui, f.code, f.light, c, (at.0 + big / 2.0, at.1 + big / 2.0));
        sign(ui, f.code, f.light, at.0, at.1, big);
        let name_size = ui.readable(&city.name, 10.5, true, w);
        ui.label(&city.name, x, r.y + 29.0, name_size, true, WHITE, Some(w), Align::Left);
        let now = degrees(f.now);
        let most = ui.fitting(&now, if large { 46.0 } else { 34.0 }, true, w - big - 2.0);
        shape::heavy(ui, &now, x, r.y + if large { 76.0 } else { 67.0 }, most, WHITE, w - big, Align::Left);
        let words = look(f.code, f.light).1;
        let word_size = ui.fitting(words, 10.5, true, w);
        ui.label(words, x, r.y + if large { 118.0 } else { 106.0 }, word_size, true, WHITE, Some(w), Align::Left);
        let days: Vec<_> = f.from(today).take(if large { 5 } else { 4 }).collect();
        if let Some((_, d)) = days.first() {
            let y = r.y + if large { 137.0 } else { 126.0 };
            ui.label(&format!("{} – {}", degrees(d.low), degrees(d.high)), x, y, 9.5, false, PALE, None, Align::Left);
        }
        let name = |d: chrono::NaiveDate| if d == today { t("today") } else { t(&format!("weekday.{}", d.weekday().num_days_from_monday())) };
        match size {
            Size::Medium => {
                let step = (r.w - 160.0 - 18.0) / days.len().max(1) as f32;
                for (i, (date, d)) in days.iter().enumerate() {
                    let x = r.x + 162.0 + step * (i as f32 + 0.5);
                    // (a pane of glass for each day)
                    ui.p.round_rect(x - step / 2.0 + 1.5, r.y + 18.0, step - 3.0, r.h - 36.0, 11.0, (0.0, 0.0, 0.0), 0.16 * ui.a);
                    ui.small(name(*date), x, r.y + 35.0, 9.0, PALE, step - 6.0);
                    sign(ui, d.code, true, x - 11.0, r.y + 52.0, 22.0);
                    ui.label(&degrees(d.high), x, r.y + 95.0, 10.5, true, WHITE, None, Align::Center);
                    ui.p.round_rect(x - 7.0, r.y + 106.5, 14.0, 2.0, 1.0, warmth(d.high), ui.a);
                    ui.label(&degrees(d.low), x, r.y + 120.0, 9.5, false, PALE, None, Align::Center);
                }
            }
            Size::Large => {
                let (y0, line) = (r.y + 156.0, 32.0);
                ui.p.round_rect(c.x + 8.0, y0 - 1.0, c.w - 16.0, line * days.len() as f32 + 4.0, 12.0, (0.0, 0.0, 0.0), 0.16 * ui.a);
                let least = days.iter().map(|d| d.1.low).fold(f64::MAX, f64::min);
                let most = days.iter().map(|d| d.1.high).fold(f64::MIN, f64::max);
                let part = |v: f64| if most > least { ((v - least) / (most - least)) as f32 } else { 0.0 };
                for (i, (date, d)) in days.iter().enumerate() {
                    let cy = y0 + 1.0 + line * (i as f32 + 0.5);
                    ui.label(name(*date), x + 6.0, cy, 10.5, true, WHITE, Some(94.0), Align::Left);
                    sign(ui, d.code, true, r.x + 124.0, cy - 10.0, 20.0);
                    ui.label(&degrees(d.low), r.x + 188.0, cy, 10.0, false, PALE, None, Align::Right);
                    // (where this day lies between the coldest and the hottest of them)
                    let (from, wide) = (r.x + 197.0, r.w - 197.0 - 60.0);
                    ui.p.round_rect(from, cy - 2.0, wide, 4.0, 2.0, WHITE, 0.18 * ui.a);
                    let (a, b) = (part(d.low), part(d.high));
                    shape::shine(ui, Rect::new(from + wide * a, cy - 2.0, (wide * (b - a)).max(4.0), 4.0), warmth(d.high));
                    ui.label(&degrees(d.high), r.x + r.w - PAD - 8.0, cy, 10.5, true, WHITE, None, Align::Right);
                }
            }
            _ => {}
        }
    }

    fn glow(&self, cx: &Cx, _: &Theme) -> Option<Rgb> {
        let f = cx.weather.at(cx.places.home()?, cx.time)?;
        Some(colours(f.code, f.light).2)
    }

    fn looks(&self, cx: &Cx, _: Size) -> String {
        let city = cx.places.home();
        let f = city.and_then(|c| cx.weather.at(c, cx.time));
        format!("{:?} {:?} {:?} {}", city.map(|c| (&c.name, c.day(cx.time))), f.map(|f| (f.read, f.now, f.code, f.light)), cx.weather.wrong, cx.pages.contains(&PageId::Weather))
    }

    fn refresh(&mut self, cx: &mut Cx) {
        if let Some(p) = cx.places.home().cloned() {
            cx.ask_weather(p);
        }
    }
}

#[cfg(test)]
mod tests {
    use tiny_skia::Pixmap;

    use super::*;
    use crate::draw::{Painter, TextEngine};

    /// Every kind of sky.
    const SKIES: [(u8, bool); 12] = [(0, true), (0, false), (2, true), (2, false), (3, true), (3, false), (45, true), (63, true), (63, false), (73, true), (73, false), (95, true)];

    /// The letters on every sky, at least 4.5 to 1, also where its light is.
    #[test]
    fn can_be_read_on_every_sky() {
        let light = |c: Rgb| {
            let l = |v: f32| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
            0.2126 * l(c.0) + 0.7152 * l(c.1) + 0.0722 * l(c.2)
        };
        let mut text = TextEngine::new();
        for (code, day) in SKIES {
            let mut pm = Pixmap::new(160, 160).unwrap();
            heaven(&mut Ui::new(&mut Painter::new(pm.as_mut(), 1.0, &mut text), &Theme::light(), 1.0, None), code, day, Rect::new(8.0, 8.0, 144.0, 144.0), (120.0, 66.0));
            // (the name goes all the way; the rest ends at the sign)
            for (lines, right, on) in [(22..37, 140, WHITE), (50..85, 90, WHITE), (99..113, 140, WHITE), (119..133, 90, PALE)] {
                let all: Vec<f32> = lines.flat_map(|y| (20..right).map(move |x| (x, y))).map(|(x, y)| {
                    let p = pm.pixel(x, y).unwrap();
                    (light(on) + 0.05) / (light((p.red() as f32 / 255.0, p.green() as f32 / 255.0, p.blue() as f32 / 255.0)) + 0.05)
                }).collect();
                // (a star or a drop may be there)
                let few = all.iter().filter(|c| **c < 4.5).count();
                assert!(few * 25 < all.len(), "{code} {day}, {right}: {few} of {}, least {:?}", all.len(), all.iter().copied().fold(f32::MAX, f32::min));
            }
        }
    }

    /// UI_GALLERY=/some/folder cargo test widget_skies -- --ignored
    #[test]
    #[ignore]
    fn widget_skies() {
        let Some(dir) = std::env::var_os("UI_GALLERY").map(std::path::PathBuf::from) else { return };
        let (mut text, th) = (TextEngine::new(), Theme::dark());
        let mut pm = Pixmap::new(6 * 330, 2 * 330).unwrap();
        for (i, (code, day)) in SKIES.into_iter().enumerate() {
            let r = Rect::new(2.0 + 165.0 * (i % 6) as f32, 2.0 + 165.0 * (i / 6) as f32, 160.0, 160.0);
            let mut p = Painter::new(pm.as_mut(), 2.0, &mut text);
            p.plate(r.x, r.y, r.w, r.h, ROUND, (th.bg_top, th.bg_bottom), 0.92, (th.edge, th.edge_alpha));
            let mut ui = Ui::new(&mut p, &th, 1.0, None);
            heaven(&mut ui, code, day, Rect::new(r.x + RIM, r.y + RIM, 144.0, 144.0), (r.x + 120.0, r.y + 66.0));
            sign(&mut ui, code, day, r.x + 98.0, r.y + 44.0, 44.0);
            shape::heavy(&mut ui, "17°", r.x + 20.0, r.y + 67.0, 34.0, WHITE, 90.0, Align::Left);
            ui.label(look(code, day).1, r.x + 20.0, r.y + 106.0, 10.5, true, WHITE, Some(120.0), Align::Left);
            super::super::rim(&mut p, &th, r, ROUND, Some(colours(code, day).2));
        }
        image::save_buffer(dir.join("skies.png"), pm.data(), pm.width(), pm.height(), image::ColorType::Rgba8).unwrap();
    }
}
