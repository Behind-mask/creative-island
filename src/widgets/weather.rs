//! The weather where you live. A click opens the Weather page.

use chrono::Datelike;

use super::{link, look as shape, Size, Widget, RIM};
use crate::draw::{Align, Icon, Rgb};
use crate::i18n::t;
use crate::pages::weather::sky;
use crate::pages::{Action, Cx, PageId};
use crate::ui::theme::{rgb, Theme};
use crate::ui::{Rect, Ui};
use crate::weather::{degrees, look};

pub struct Weather;

/// The light on the card: that of the sky.
fn light(code: u8, day: bool) -> Rgb {
    rgb(match look(code, day).0 {
        Icon::Sun => 0x3478FF,
        Icon::Moon => 0x5B55E8,
        Icon::Storm => 0x8A4DFF,
        Icon::Rain => 0x1C93D6,
        Icon::Snow => 0x7FB4E6,
        _ => if day { 0x5C86B8 } else { 0x46608C },
    })
}

impl Widget for Weather {
    fn draw(&mut self, ui: &mut Ui<Action>, cx: &Cx, r: Rect, size: Size) {
        link(ui, cx, r, PageId::Weather);
        let th = *ui.theme;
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
        // (the present is as large as a small widget; a large one is all one card)
        let large = size == Size::Large;
        let c = if large { c } else { Rect { w: c.h, ..c } };
        shape::card(ui, c, light(f.code, f.light), 1.0);
        let (x, w) = (c.x + 13.0, c.w - 26.0);
        let name_size = ui.readable(&city.name, 10.0, false, w);
        ui.label(&city.name, x, c.y + 19.0, name_size, false, th.dim, Some(w), Align::Left);
        let big = if large { 40.0 } else { 26.0 };
        let at = c.y + if large { 63.0 } else { 57.0 };
        shape::number(ui, &degrees(f.now), x - 1.5, at, if large { 52.0 } else { 40.0 }, w - big - 6.0, Align::Left);
        sky(ui, f.code, f.light, x + w - big, at - big / 2.0, big);
        let words = look(f.code, f.light).1;
        let days: Vec<_> = f.from(today).take(if large { 5 } else { 4 }).collect();
        let word_size = ui.fitting(words, 10.5, true, w);
        ui.label(words, x, c.y + if large { 107.0 } else { 104.0 }, word_size, true, th.text, Some(w), Align::Left);
        // (a large one has today in its list)
        if let Some((_, d)) = days.first().filter(|_| !large) {
            ui.label(&format!("{} / {}", degrees(d.high), degrees(d.low)), x, c.y + 122.0, 10.0, false, th.text, None, Align::Left);
        }
        let name = |d: chrono::NaiveDate| if d == today { t("today") } else { t(&format!("weekday.{}", d.weekday().num_days_from_monday())) };
        match size {
            Size::Medium => {
                let from = c.x + c.w + 8.0;
                let step = (r.x + r.w - 10.0 - from) / days.len().max(1) as f32;
                for (i, (date, d)) in days.iter().enumerate() {
                    let x = from + step * (i as f32 + 0.5);
                    ui.small(name(*date), x, r.y + 35.0, 9.0, th.dim, step - 4.0);
                    sky(ui, d.code, true, x - 10.0, r.y + 57.0, 20.0);
                    ui.label(&degrees(d.high), x, r.y + 101.0, 10.5, false, th.text, None, Align::Center);
                    ui.label(&degrees(d.low), x, r.y + 122.0, 10.0, false, th.dim, None, Align::Center);
                }
            }
            Size::Large => {
                let (y0, line) = (c.y + 129.0, 32.5);
                ui.p.round_rect(x, y0 - 1.0, w, 0.7, 0.3, th.text, 0.12 * ui.a);
                for (i, (date, d)) in days.iter().enumerate() {
                    let cy = y0 + 3.0 + line * (i as f32 + 0.5);
                    ui.label(name(*date), x, cy, 10.5, false, th.text, Some(120.0), Align::Left);
                    sky(ui, d.code, true, c.x + c.w / 2.0 - 10.0, cy - 10.0, 20.0);
                    ui.label(&degrees(d.high), x + w - 42.0, cy, 10.5, false, th.text, None, Align::Right);
                    ui.label(&degrees(d.low), x + w, cy, 10.5, false, th.dim, None, Align::Right);
                }
            }
            _ => {}
        }
    }

    fn glow(&self, cx: &Cx, _: &Theme) -> Option<Rgb> {
        let f = cx.weather.at(cx.places.home()?, cx.time)?;
        Some(light(f.code, f.light))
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

    /// The words down in the light can be read, whatever the weather: at least 4.5 to 1.
    #[test]
    fn can_be_read_under_every_sky() {
        let bright = |c: Rgb| {
            let l = |v: f32| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
            0.2126 * l(c.0) + 0.7152 * l(c.1) + 0.0722 * l(c.2) + 0.05
        };
        let mut text = TextEngine::new();
        for th in [Theme::dark(), Theme::light()] {
            for (code, day) in [(0, true), (0, false), (3, true), (3, false), (63, true), (73, true), (95, true)] {
                let mut pm = Pixmap::new(144, 144).unwrap();
                let grey = if th.text.0 > 0.5 { 60 } else { 180 };
                pm.fill(tiny_skia::Color::from_rgba8(grey, grey, grey, 255));
                shape::card(&mut Ui::new(&mut Painter::new(pm.as_mut(), 1.0, &mut text), &th, 1.0, None), Rect::new(0.0, 0.0, 144.0, 144.0), light(code, day), 1.0);
                for y in 5..127 {
                    let p = pm.pixel(30, y).unwrap();
                    let on = bright((p.red() as f32 / 255.0, p.green() as f32 / 255.0, p.blue() as f32 / 255.0));
                    let c = bright(th.text);
                    assert!(c.max(on) / c.min(on) >= 4.5, "{code} {day} at {y}: {}", c.max(on) / c.min(on));
                    // (the quiet ones end 34 above the edge)
                    let c = bright(th.dim);
                    assert!(y > 110 || c.max(on) / c.min(on) >= 4.5, "quiet, {code} {day} at {y}: {}", c.max(on) / c.min(on));
                }
            }
        }
    }
}
