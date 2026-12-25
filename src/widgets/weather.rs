//! The weather where you live. A click opens the Weather page.

use chrono::Datelike;

use super::{link, Size, Widget, PAD};
use crate::draw::{Align, Icon};
use crate::i18n::t;
use crate::pages::weather::sky;
use crate::pages::{Action, Cx, PageId};
use crate::ui::{Rect, Ui};
use crate::weather::{degrees, look};

pub struct Weather;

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
        // (the present is as large as a small widget; in a large one it has the upper half)
        let left = Rect::new(r.x, r.y, if size == Size::Large { r.w } else { 160.0 }, 160.0);
        let (x, w) = (left.x + PAD, left.w - 2.0 * PAD);
        let name_size = ui.readable(&city.name, 10.5, true, w);
        ui.label(&city.name, x, r.y + 27.0, name_size, true, th.dim, Some(w), Align::Left);
        let now = degrees(f.now);
        let large = ui.fitting(&now, 32.0, true, w - 46.0);
        ui.label(&now, x, r.y + 67.0, large, true, th.text, Some(w - 44.0), Align::Left);
        sky(ui, f.code, f.light, x + w - 42.0, r.y + 46.0, 42.0);
        let words = look(f.code, f.light).1;
        let word_size = ui.fitting(words, 10.5, true, w);
        ui.label(words, x, r.y + 108.0, word_size, true, th.text, Some(w), Align::Left);
        let days: Vec<_> = f.from(today).take(if size == Size::Large { 5 } else { 4 }).collect();
        if let Some((_, d)) = days.first() {
            ui.label(&format!("{} – {}", degrees(d.low), degrees(d.high)), x, r.y + 129.0, 9.5, false, th.dim, None, Align::Left);
        }
        let name = |d: chrono::NaiveDate| if d == today { t("today") } else { t(&format!("weekday.{}", d.weekday().num_days_from_monday())) };
        match size {
            Size::Medium => {
                let step = (r.w - 160.0 - 10.0) / days.len().max(1) as f32;
                for (i, (date, d)) in days.iter().enumerate() {
                    let x = r.x + 160.0 + step * (i as f32 + 0.5);
                    ui.small(name(*date), x, r.y + 36.0, 9.0, th.dim, step - 2.0);
                    sky(ui, d.code, true, x - 11.0, r.y + 54.0, 22.0);
                    ui.label(&degrees(d.high), x, r.y + 98.0, 10.5, true, th.text, None, Align::Center);
                    ui.label(&degrees(d.low), x, r.y + 120.0, 9.5, false, th.dim, None, Align::Center);
                }
            }
            Size::Large => {
                for (i, (date, d)) in days.iter().enumerate() {
                    let cy = r.y + 178.0 + 31.0 * i as f32;
                    ui.label(name(*date), r.x + PAD, cy, 10.5, true, th.text, Some(120.0), Align::Left);
                    sky(ui, d.code, true, r.x + 152.0, cy - 10.0, 20.0);
                    ui.label(&degrees(d.low), r.x + 244.0, cy, 10.5, false, th.dim, None, Align::Right);
                    ui.label(&degrees(d.high), r.x + r.w - PAD, cy, 10.5, true, th.text, None, Align::Right);
                }
            }
            _ => {}
        }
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
