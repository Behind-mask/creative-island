//! The weather where you live. A click opens the Weather page.

use chrono::Datelike;

use super::{link, look as shape, Size, Widget};
use crate::draw::{Align, Icon};
use crate::i18n::t;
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
        // (the present is as large as a small widget, or the upper half of a large one)
        let large = size == Size::Large;
        let on = shape::Part::new(ui, if large { Rect { h: super::HALF, ..r } } else { shape::square(r) }, |b| b.control, ui.theme.accents.control);
        let big = if large { 30.0 } else { 20.0 };
        on.label(ui, &city.name, big + 6.0);
        shape::sky(ui, &on, f.code, f.light, on.r.x + on.r.w - shape::PAD - big, r.y + shape::LINE - 10.0, big);
        let days: Vec<_> = f.from(today).take(if large { 5 } else { 4 }).collect();
        let range = days.first().map_or(String::new(), |(_, d)| format!("{} / {}", degrees(d.high), degrees(d.low)));
        let up = on.words(ui, look(f.code, f.light).1, &range);
        on.number(ui, &degrees(f.now), if large { 58.0 } else { shape::LARGE }, shape::OVER_WORDS + up);
        let name = |d: chrono::NaiveDate| if d == today { t("today") } else { t(&format!("weekday.{}", d.weekday().num_days_from_monday())) };
        match size {
            Size::Medium => {
                let on = shape::Part::plain(ui, shape::beside(r), th.accents.control);
                let step = (on.r.w - 14.0) / days.len().max(1) as f32;
                for (i, (date, d)) in days.iter().enumerate() {
                    let x = on.r.x + 7.0 + step * (i as f32 + 0.5);
                    ui.small(name(*date), x, r.y + shape::LINE, 9.0, th.dim, step - 3.0);
                    shape::sky(ui, &on, d.code, true, x - 10.0, r.y + 56.0, 20.0);
                    ui.label(&degrees(d.high), x + 1.5, r.y + 111.0, 10.0, false, th.text, None, Align::Center);
                    ui.label(&degrees(d.low), x + 1.5, r.y + r.h - shape::LAST - 5.0, 10.0, false, th.dim, None, Align::Center);
                }
            }
            Size::Large => {
                let on = shape::Part::plain(ui, r, th.accents.control);
                let (x, w) = (r.x + shape::PAD, r.w - 2.0 * shape::PAD);
                for (i, (date, d)) in days.iter().enumerate() {
                    let cy = r.y + 181.0 + 33.5 * i as f32;
                    ui.label(name(*date), x, cy, 10.0, false, th.text, Some(120.0), Align::Left);
                    shape::sky(ui, &on, d.code, true, r.x + r.w / 2.0 - 10.0, cy - 10.0, 20.0);
                    ui.label(&degrees(d.high), x + w - 40.0, cy, 10.0, false, th.text, None, Align::Right);
                    ui.label(&degrees(d.low), x + w, cy, 10.0, false, th.dim, None, Align::Right);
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
