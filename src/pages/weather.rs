//! The weather in your city or another one: now, and the next days.

use std::time::Duration;

use super::place::{self, Picker};
use super::{Action, Cx, Outcome, Page, PageId};
use crate::draw::{Align, Icon, Rgb};
use crate::i18n::{near_day, t, tf};
use crate::ui::textfield::TextField;
use crate::ui::theme::rgb;
use crate::ui::{Rect, Ui};
use crate::weather::{degrees, look, Forecast};

const DAYS: usize = 4;
/// Its licence (CC BY 4.0) wants a link beside the data.
const SOURCE: &str = "https://open-meteo.com/";
const OLD: f64 = 3600.0; // then it says from when it is
const SUN: Rgb = rgb(0xFFC60A);
const ARC: f32 = 137.0; // degrees to each side of the top

/// From cool to warm, 0 to 1.
fn warmth(v: f32) -> Rgb {
    let (a, b, c) = (rgb(0x6AD6B0), rgb(0xA8D94A), SUN);
    let (from, to, k) = if v < 0.5 { (a, b, v * 2.0) } else { (b, c, v * 2.0 - 1.0) };
    let mix = |x: f32, y: f32| x + (y - x) * k.clamp(0.0, 1.0);
    (mix(from.0, to.0), mix(from.1, to.1), mix(from.2, to.2))
}

/// The picture for a weather code in its colours.
pub fn sky(ui: &mut Ui<Action>, code: u8, light: bool, x: f32, y: f32, size: f32) {
    let icon = look(code, light).0;
    if matches!(code, 1 | 2) {
        let (behind, c) = if light { (Icon::Sun, SUN) } else { (Icon::Moon, rgb(0xC9CEDD)) };
        ui.p.icon(behind, x + size * 0.38, y, size * 0.62, c, ui.a);
    }
    let c = match icon {
        Icon::Sun | Icon::Storm => SUN,
        Icon::Rain => ui.theme.accents.control,
        Icon::Moon => rgb(0xC9CEDD),
        _ => ui.theme.dim,
    };
    ui.p.icon(icon, x, y + if matches!(code, 1 | 2) { size * 0.12 } else { 0.0 }, size, c, ui.a);
}

pub struct Weather {
    picker: Picker,
}

impl Weather {
    pub fn new() -> Weather {
        Weather { picker: Picker::new() }
    }
}

fn arc(ui: &mut Ui<Action>, f: &Forecast, x: f32, y: f32, today: chrono::NaiveDate) {
    let th = *ui.theme;
    let r = 60.0;
    let steps = 40;
    let step = 2.0 * ARC / steps as f32;
    for i in 0..steps {
        ui.p.arc(x, y, r, i as f32 * step - ARC, step, 8.0, warmth((i as f32 + 0.5) / steps as f32), ui.a);
    }
    let Some((_, d)) = f.from(today).next() else { return };
    let part = ((f.now - d.low) / (d.high - d.low).max(1.0)).clamp(0.0, 1.0) as f32;
    let at = ((part * 2.0 - 1.0) * ARC).to_radians();
    let (kx, ky) = (x + r * at.sin(), y - r * at.cos());
    ui.p.circle(kx, ky, 8.5, th.bg_top, ui.a);
    ui.p.circle(kx, ky, 6.0, (1.0, 1.0, 1.0), ui.a);
    let words = look(f.code, f.light).1;
    sky(ui, f.code, f.light, x - 12.0, y - 41.0, 24.0);
    ui.label(&degrees(f.now), x + 3.0, y + 3.0, 21.0, true, th.text, None, Align::Center);
    ui.small(words, x, y + 26.0, 9.0, th.dim, 88.0);
    ui.label(&degrees(d.low), x - 34.0, y + 58.0, 9.0, false, th.dim, None, Align::Center);
    ui.label(&degrees(d.high), x + 36.0, y + 58.0, 9.0, false, th.dim, None, Align::Center);
}

impl Page for Weather {
    fn id(&self) -> PageId {
        PageId::Weather
    }

    fn draw(&mut self, ui: &mut Ui<Action>, cx: &Cx, area: Rect) {
        if self.picker.shown(cx) {
            return self.picker.draw(ui, cx, area);
        }
        let Some(city) = cx.places.shown() else { return };
        let th = *ui.theme;
        let today = city.day(cx.time);
        let f = cx.weather.at(city, cx.time);
        let x = area.x + 114.0;

        // the city, with a pin: another one
        let extra = match f {
            Some(f) if cx.time - f.read > OLD => {
                let same = crate::days::date(f.read) == crate::days::date(cx.time);
                let time = if same { super::clock_time(f.read) } else { super::tasks::when(f.read, cx.time) };
                tf("weather.from", &[("time", &time)])
            },
            Some(f) => tf("weather.feels", &[("t", &degrees(f.feels))]),
            None => String::new(),
        };
        let cy = area.y + 162.0;
        let all = 208.0;
        let ew = if extra.is_empty() { 0.0 } else { ui.p.text_width(&extra, 9.0, false) + 14.0 };
        let nw = ui.p.text_width(&city.name, 9.5, true).min(all - 20.0 - ew);
        let left = x - (nw + ew + 18.0) / 2.0;
        let r = Rect::new(left - 8.0, cy - 13.0, nw + ew + 34.0, 26.0);
        if ui.hovered(r) {
            ui.p.round_rect(r.x, r.y, r.w, r.h, 13.0, th.control, ui.a);
        }
        ui.p.icon(Icon::Location, left, cy - 7.0, 14.0, th.accents.control, ui.a);
        ui.label(&city.name, left + 18.0, cy, 9.5, true, th.text, Some(nw + 1.0), Align::Left);
        ui.label(&extra, left + 18.0 + nw + 8.0, cy, 9.0, false, th.dim, None, Align::Left);
        ui.click(r, t("place.change"), Action::Place(place::Do::Open));

        ui.p.round_rect(area.x + 230.0, area.y + 4.0, 1.0, area.h - 8.0, 0.0, th.faint, ui.a);
        let x0 = area.x + 250.0;
        let Some(f) = f else {
            let w = area.x + area.w - x0;
            let text = cx.weather.wrong.as_deref().unwrap_or(t("weather.busy"));
            ui.p.text_block(text, x0, area.y + 50.0, w, 3, 10.0, false, th.dim, ui.a);
            if cx.weather.wrong.is_some() {
                let label = t("weather.again");
                let bw = ui.p.text_width(label, 9.5, true) + 28.0;
                ui.button(Rect::new(x0, area.y + 110.0, bw, 30.0), label, Action::Place(place::Do::Again));
            }
            ui.p.arc(x, area.y + 76.0, 60.0, -ARC, 2.0 * ARC, 8.0, th.faint, ui.a);
            ui.label("–", x, area.y + 76.0, 21.0, true, th.dim, None, Align::Center);
            return;
        };
        arc(ui, f, x, area.y + 76.0, today);
        let source = tf("weather.source", &[("name", "Open-Meteo.com")]);
        let (right, cy) = (area.x + area.w - 8.0, area.y + area.h - 7.0);
        let w = ui.p.text_width(&source, 8.0, false);
        let r = Rect::new(right - w, cy - 7.0, w, 14.0);
        let rgb = if ui.hovered(r) { th.text } else { th.dim };
        ui.label(&source, right, cy, 8.0, false, rgb, None, Align::Right);
        ui.click(r, &source, Action::WeatherSource);

        let days: Vec<_> = f.from(today).take(DAYS).collect();
        let low = days.iter().map(|(_, d)| d.low).fold(f64::MAX, f64::min);
        let high = days.iter().map(|(_, d)| d.high).fold(f64::MIN, f64::max);
        let (bar, wide) = (area.x + 390.0, 150.0);
        let place = |v: f64| ((v - low) / (high - low).max(1.0)) as f32;
        for (i, (date, d)) in days.into_iter().enumerate() {
            let cy = area.y + 27.0 + 41.0 * i as f32;
            let name = if (date - today).num_days() < 2 { near_day(date, today) } else { weekday(date) };
            ui.name(&name, x0, cy, 10.5, th.text, 72.0);
            sky(ui, d.code, true, area.x + 326.0, cy - 9.0, 18.0);
            ui.label(&degrees(d.low), bar - 10.0, cy, 9.5, false, th.dim, None, Align::Right);
            ui.label(&degrees(d.high), area.x + area.w - 8.0, cy, 9.5, true, th.text, None, Align::Right);
            ui.p.round_rect(bar, cy - 3.0, wide, 6.0, 3.0, th.faint, 0.7 * ui.a);
            let (a, b) = (place(d.low), place(d.high));
            let n = 24;
            let step = ((b - a) * wide - 6.0).max(0.0) / n as f32;
            for k in 0..n {
                let from = bar + a * wide + 3.0 + step * k as f32;
                ui.p.polyline(&[(from, cy), (from + step.max(0.1), cy)], 6.0, warmth(a + (b - a) * k as f32 / n as f32), ui.a);
            }
        }
    }

    fn act(&mut self, a: Action, cx: &mut Cx) -> Option<Outcome> {
        let what = match a {
            Action::Place(what) => what,
            Action::WeatherSource => return Some(Outcome::OpenUrl(SOURCE.into())),
            _ => return None,
        };
        if what == place::Do::Again {
            cx.weather.again();
        }
        if let Some(p) = self.picker.act(what, cx) {
            cx.places.other = Some(p).filter(|p| !cx.places.is_home(p));
            cx.weather.wrong = None;
        }
        None
    }

    fn fields(&mut self, cx: &Cx) -> Vec<&mut TextField> {
        self.picker.fields(cx)
    }

    fn submitted(&mut self, cx: &mut Cx) -> Option<Outcome> {
        self.picker.search(cx);
        None
    }

    fn left(&mut self, cx: &mut Cx) {
        self.picker.close(cx);
    }

    fn moving_parts(&self, _cx: &Cx, area: Rect) -> Vec<Rect> {
        vec![Picker::field_part(area)]
    }

    fn frame_every(&self, cx: &Cx) -> Option<Duration> {
        self.picker.frame_every(cx)
    }
}

/// "Thu"
fn weekday(d: chrono::NaiveDate) -> String {
    use chrono::Datelike;
    t(&format!("weekday.{}", d.weekday().num_days_from_monday())).into()
}
