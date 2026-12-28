//! The time in other cities: yours and those with a star on the Weather page, then some large ones.

use chrono::Timelike;

use super::{link, look, Size, Widget};
use crate::draw::Align;
use crate::i18n::t;
use crate::pages::{Action, Cx, PageId};
use crate::ui::{Rect, Ui};

const OTHERS: [(&str, &str); 4] = [("city.london", "Europe/London"), ("city.new_york", "America/New_York"), ("city.tokyo", "Asia/Tokyo"), ("city.dubai", "Asia/Dubai")];

pub struct World;

/// Name, minute of the day, and how many days it is ahead of here.
fn cities(cx: &Cx, n: usize) -> Vec<(String, u32, i64)> {
    let here = crate::days::date(cx.time);
    let mut all: Vec<_> = cx.places.all().into_iter().map(|p| (p.name.clone(), p.zone.clone(), p.minute(cx.time), (p.day(cx.time) - here).num_days())).collect();
    for (name, zone) in OTHERS {
        // (not the same time twice)
        let Ok(z) = zone.parse::<chrono_tz::Tz>() else { continue };
        let Some(d) = chrono::DateTime::from_timestamp(cx.time as i64, 0).map(|d| d.with_timezone(&z)) else { continue };
        if !all.iter().any(|a| a.1 == zone) {
            all.push((t(name).into(), zone.into(), d.hour() * 60 + d.minute(), (d.date_naive() - here).num_days()));
        }
    }
    all.into_iter().take(n).map(|(name, _, minute, ahead)| (name, minute, ahead)).collect()
}

fn time(minute: u32, ahead: i64) -> String {
    let more = if ahead == 0 { String::new() } else { format!(" {ahead:+}") };
    format!("{}{more}", crate::clock::show(minute))
}

/// A small clock, bright by day and dark by night.
fn face(ui: &mut Ui<Action>, x: f32, y: f32, r: f32, minute: u32) {
    let day = (6 * 60..18 * 60).contains(&minute);
    let (back, hands) = if day { ((0.95, 0.95, 0.96), (0.08, 0.08, 0.1)) } else { ((0.20, 0.21, 0.24), (1.0, 1.0, 1.0)) };
    ui.p.circle(x, y, r, back, ui.a);
    for (turn, long, wide) in [(minute as f32 / 720.0, 0.48, 1.8), ((minute % 60) as f32 / 60.0, 0.72, 1.2)] {
        let (s, c) = (turn * std::f32::consts::TAU).sin_cos();
        ui.p.polyline(&[(x, y), (x + s * r * long, y - c * r * long)], wide, hands, ui.a);
    }
}

fn count(size: Size) -> usize {
    if size == Size::Small { 3 } else { 4 }
}

impl Widget for World {
    fn draw(&mut self, ui: &mut Ui<Action>, cx: &Cx, r: Rect, size: Size) {
        link(ui, cx, r, PageId::Weather);
        let accent = ui.theme.accents.shelf;
        let mut all = cities(cx, count(size)).into_iter();
        let on = look::Part::new(ui, look::square(r), |b| b.shelf, accent);
        if size == Size::Small {
            let (x, w) = (r.x + look::PAD, r.w - 2.0 * look::PAD);
            for (i, (name, minute, ahead)) in all.enumerate() {
                let y = r.y + look::LINE + 46.0 * i as f32;
                let size = ui.readable(&name, 8.5, false, w);
                ui.label(&name, x, y - 3.0, size, false, on.dim, Some(w), Align::Left);
                let long = look::figure(ui, &time(minute, 0), x, y + 25.0, 17.0, w - 30.0, (on.text, on.dim), Align::Left);
                if ahead != 0 {
                    ui.label(&format!("{ahead:+}"), x + long + 5.0, y + 20.0, 8.5, false, on.dim, None, Align::Left);
                }
            }
            return;
        }
        // (the first one large, the others beside it)
        if let Some((name, minute, ahead)) = all.next() {
            let side = if ahead != 0 { on.side(ui, &format!("{ahead:+}")) } else { 0.0 };
            on.label(ui, &name, side);
            on.number(ui, &time(minute, 0), look::LARGE, look::ALONE);
        }
        let at = look::beside(r);
        let on = look::Part::plain(ui, at, accent);
        for (i, (name, minute, ahead)) in all.enumerate() {
            let (x, cy, w) = (at.x + look::PAD, r.y + 30.0 + 50.0 * i as f32, at.w - 2.0 * look::PAD - 38.0);
            face(ui, x + 14.0, cy, 14.0, minute);
            let size = ui.readable(&name, 9.5, false, w);
            ui.label(&name, x + 38.0, cy - 8.0, size, false, on.text, Some(w), Align::Left);
            ui.label(&time(minute, ahead), x + 38.0, cy + 8.5, 8.5, false, on.dim, None, Align::Left);
        }
    }

    fn looks(&self, cx: &Cx, size: Size) -> String {
        format!("{:?} {}", cities(cx, count(size)), crate::clock::mark())
    }

    fn wake(&self, cx: &Cx) -> Option<f64> {
        Some((cx.time / 60.0).floor() * 60.0 + 60.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_elsewhere() {
        // 25 Dec 2026, 20:30 in London
        let cx = Cx::new(std::time::Instant::now(), 1_798_230_600.0);
        let all = cities(&cx, 4);
        assert_eq!(all.iter().map(|c| c.1).collect::<Vec<_>>(), [20 * 60 + 30, 15 * 60 + 30, 5 * 60 + 30, 30]);
        assert_eq!(all[2].2 - all[0].2, 1, "in Tokyo it is tomorrow");
        assert_eq!((time(65, 1), time(65, 0), time(65, -1)), ("01:05 +1".into(), "01:05".into(), "01:05 -1".into()));
    }
}
