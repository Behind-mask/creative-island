//! When the sun rises and sets, worked out from the place and the day (the usual "sunrise
//! equation": a minute or two from what an almanac says). Nothing is asked for.

use chrono::NaiveDate;

use crate::draw::{Align, Icon};
use crate::i18n::t;
use crate::pages::{Action, Cx};
use crate::prayer::clock;
use crate::ui::{Rect, Ui};
use crate::widgets::{look, nothing, Size, Widget};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Sun {
    /// Unix times.
    Rises { up: f64, down: f64 },
    /// Near the poles: all day, or not at all.
    Always(bool),
}

pub fn of(lat: f64, lon: f64, day: NaiveDate) -> Sun {
    let sin = |deg: f64| deg.to_radians().sin();
    // days since the year 2000 began, at noon there
    let n = day.signed_duration_since(NaiveDate::from_ymd_opt(2000, 1, 1).unwrap_or_default()).num_days() as f64;
    let noon = n + 0.0008 - lon / 360.0;
    let m = (357.5291 + 0.985_600_28 * noon).rem_euclid(360.0);
    let round = (m + 1.9148 * sin(m) + 0.02 * sin(2.0 * m) + 0.0003 * sin(3.0 * m) + 282.9372).rem_euclid(360.0);
    let highest = noon + 0.0053 * sin(m) - 0.0069 * sin(2.0 * round);
    let tilt = (sin(round) * sin(23.4397)).asin();
    // (its upper edge, and the air bends the light)
    let (lat, edge) = (lat.to_radians(), sin(-0.833));
    let cos = (edge - lat.sin() * tilt.sin()) / (lat.cos() * tilt.cos()).max(1e-9);
    if cos.abs() >= 1.0 {
        return Sun::Always(cos < 0.0);
    }
    let half = cos.acos().to_degrees() / 360.0;
    let unix = |days: f64| (days + 10957.5) * 86400.0;
    Sun::Rises { up: unix(highest - half), down: unix(highest + half) }
}

/// Where you live, today. None: no city was chosen.
pub fn here(cx: &Cx) -> Option<Sun> {
    let p = cx.places.home()?;
    Some(of(p.lat, p.lon, p.day(cx.time)))
}

/// How much of the day is over (0 at sunrise, 1 at sunset); None at night.
pub fn part(s: Sun, time: f64) -> Option<f32> {
    match s {
        Sun::Rises { up, down } if (up..down).contains(&time) => Some(((time - up) / (down - up)) as f32),
        Sun::Always(true) => Some(0.5),
        _ => None,
    }
}

/// Its way over the horizon in a half circle around (x, y), and where it is now.
pub fn way(ui: &mut Ui<Action>, (x, y, r): (f32, f32, f32), width: f32, part: Option<f32>) {
    let (th, gold) = (*ui.theme, ui.theme.accents.focus);
    ui.p.arc(x, y, r, -90.0, 180.0, width, th.text, 0.14 * ui.a);
    if let Some(v) = part {
        ui.p.arc(x, y, r, -90.0, 180.0 * v, width, gold, ui.a);
        let angle = std::f32::consts::PI * (1.0 - v);
        ui.p.circle(x + r * angle.cos(), y - r * angle.sin(), width * 1.7, gold, ui.a);
    }
}

/// The card of the module.
pub struct Card;

impl Widget for Card {
    fn draw(&mut self, ui: &mut Ui<Action>, cx: &Cx, r: Rect, size: Size) {
        let (Some(city), Some(sun)) = (cx.places.home(), here(cx)) else { return nothing(ui, r, Icon::Sun, t("home.no_city")) };
        let gold = ui.theme.accents.focus;
        let on = look::Part::new(ui, look::square(r), |b| b.focus, gold);
        let words = |up: bool| t(if up { "sun.rise" } else { "sun.set" });
        // (after sunset it is about tomorrow)
        let tomorrow = of(city.lat, city.lon, crate::days::plus(city.day(cx.time), 1));
        let next = match (sun, tomorrow) {
            (Sun::Rises { up, .. }, _) if cx.time < up => Some((true, up)),
            (Sun::Rises { down, .. }, _) if cx.time < down => Some((false, down)),
            (Sun::Rises { .. }, Sun::Rises { up, .. }) => Some((true, up)),
            _ => None,
        };
        on.label(ui, next.map_or(&city.name, |n| words(n.0)), 26.0);
        ui.p.icon(Icon::Sun, on.r.x + on.r.w - look::PAD - 18.0, r.y + look::LINE - 9.0, 18.0, if on.block { on.text } else { look::SUN }, ui.a);
        let w = on.r.w - 2.0 * look::PAD;
        match (sun, next) {
            (Sun::Rises { up, down }, Some((rises, at))) => {
                let other = format!("{} {}", words(!rises), clock(city.minute(if rises { down } else { up })));
                let up = on.words(ui, "", &other);
                on.number(ui, &clock(city.minute(at)), look::LARGE, look::OVER_WORDS + up);
            }
            (sun, _) => {
                let lines = ui.p.wrapped(t(if sun == Sun::Always(true) { "sun.never_sets" } else { "sun.never_rises" }), w, 4, 10.5);
                for (i, line) in lines.iter().rev().enumerate() {
                    ui.label(line, on.r.x + look::PAD, r.y + r.h - look::LAST - 18.0 * i as f32, 10.5, false, on.text, Some(w), Align::Left);
                }
            }
        }
        if size == Size::Medium {
            // (its way over the horizon)
            let at = look::beside(r);
            let on = look::Part::plain(ui, at, gold);
            let (x, y, round) = (at.x + at.w / 2.0, r.y + 104.0, 60.0);
            way(ui, (x, y, round), 3.0, part(sun, cx.time));
            ui.p.round_rect(at.x + look::PAD, y + 6.0, at.w - 2.0 * look::PAD, 1.0, 0.5, on.text, 0.20 * ui.a);
            if let Sun::Rises { up, down } = sun {
                ui.label(&clock(city.minute(up)), at.x + look::PAD, r.y + r.h - look::LAST - 5.0, 9.5, false, on.dim, None, Align::Left);
                ui.label(&clock(city.minute(down)), at.x + at.w - look::PAD, r.y + r.h - look::LAST - 5.0, 9.5, false, on.dim, None, Align::Right);
            }
        }
    }

    fn looks(&self, cx: &Cx, _: Size) -> String {
        let steps = here(cx).map(|s| (s, part(s, cx.time).map(|v| (v * 200.0) as i32)));
        // (which of them comes next, also where no part of the day has gone)
        let next = here(cx).map(|s| matches!(s, Sun::Rises { up, .. } if cx.time < up));
        format!("{:?} {steps:?} {next:?} {}", cx.places.home().map(|c| &c.name), crate::clock::mark())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    /// Minutes of the day in UTC.
    fn utc(s: Sun) -> (f64, f64) {
        let Sun::Rises { up, down } = s else { panic!("{s:?}") };
        (up.rem_euclid(86400.0) / 60.0, down.rem_euclid(86400.0) / 60.0)
    }

    #[test]
    fn as_in_an_almanac() {
        let near = |a: f64, b: f64| (a - b).abs() < 4.0;
        // Greenwich, midsummer: 3:43 to 20:21; midwinter: 8:04 to 15:53
        let (up, down) = utc(of(51.48, 0.0, day(2024, 6, 21)));
        assert!(near(up, 223.0) && near(down, 1221.0), "{up} {down}");
        let (up, down) = utc(of(51.48, 0.0, day(2024, 12, 21)));
        assert!(near(up, 484.0) && near(down, 953.0), "{up} {down}");
        // on the equator a day is always about as long
        for m in 1..=12 {
            let Sun::Rises { up, down } = of(0.0, 100.0, day(2026, m, 5)) else { panic!() };
            assert!((down - up - 12.12 * 3600.0).abs() < 120.0);
        }
    }

    #[test]
    fn on_the_day_that_is_meant() {
        // far in the east and in the west noon is another day in UTC
        for lon in [-179.0, -90.0, 0.0, 110.0, 179.0] {
            let Sun::Rises { up, down } = of(-7.0, lon, day(2026, 12, 25)) else { panic!() };
            let noon = (up + down) / 2.0 + lon / 360.0 * 86400.0;
            let real = day(2026, 12, 25).and_hms_opt(12, 0, 0).unwrap().and_utc().timestamp() as f64;
            assert!((noon - real).abs() < 20.0 * 60.0, "{lon}");
        }
    }

    #[test]
    fn beyond_the_circle() {
        assert_eq!(of(78.0, 15.0, day(2026, 6, 21)), Sun::Always(true));
        assert_eq!(of(78.0, 15.0, day(2026, 12, 21)), Sun::Always(false));
        assert_eq!([part(Sun::Always(true), 0.0), part(Sun::Always(false), 0.0)], [Some(0.5), None]);
        let s = Sun::Rises { up: 100.0, down: 300.0 };
        assert_eq!([part(s, 99.0), part(s, 200.0), part(s, 300.0)], [None, Some(0.5), None]);
    }
}
