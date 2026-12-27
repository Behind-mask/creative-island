//! The time in other cities: yours and those with a star on the Weather page, then some large ones.

use chrono::Timelike;

use super::{link, look, Size, Widget, PAD};
use crate::draw::{Align, Rgb};
use crate::i18n::t;
use crate::pages::{Action, Cx, PageId};
use crate::ui::theme::Theme;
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
    format!("{}{more}", crate::days::hm(minute))
}

fn face(ui: &mut Ui<Action>, x: f32, y: f32, r: f32, minute: u32) {
    let th = *ui.theme;
    // bright by day, dark by night
    let day = (6 * 60..18 * 60).contains(&minute);
    let (back, hands) = if day { ((0.95, 0.95, 0.97), (0.08, 0.08, 0.1)) } else { ((0.17, 0.18, 0.22), (1.0, 1.0, 1.0)) };
    ui.p.circle(x, y, r, back, ui.a);
    for i in 0..12 {
        let (s, c) = (i as f32 * std::f32::consts::TAU / 12.0).sin_cos();
        ui.p.circle(x + s * r * 0.84, y - c * r * 0.84, if i % 3 == 0 { 1.2 } else { 0.6 }, hands, 0.45 * ui.a);
    }
    for (turn, long, wide) in [(minute as f32 / 720.0, 0.5, 2.2), ((minute % 60) as f32 / 60.0, 0.74, 1.4)] {
        let (s, c) = (turn * std::f32::consts::TAU).sin_cos();
        ui.p.polyline(&[(x, y), (x + s * r * long, y - c * r * long)], wide, hands, ui.a);
    }
    ui.p.circle(x, y, 2.0, th.accents.shelf, ui.a);
}

fn count(size: Size) -> usize {
    if size == Size::Small { 3 } else { 4 }
}

impl Widget for World {
    fn draw(&mut self, ui: &mut Ui<Action>, cx: &Cx, r: Rect, size: Size) {
        link(ui, cx, r, PageId::Weather);
        let th = *ui.theme;
        let all = cities(cx, count(size));
        look::card(ui, look::whole(r), th.accents.shelf, 0.9);
        if size == Size::Small {
            for (i, (name, minute, ahead)) in all.into_iter().enumerate() {
                let (x, cy, w) = (r.x + PAD + 2.0, r.y + 34.0 + 43.0 * i as f32, r.w - 2.0 * PAD - 4.0);
                ui.label(&name, x, cy - 8.0, 8.5, false, th.dim, Some(w), Align::Left);
                look::number(ui, &time(minute, ahead), x, cy + 9.0, 15.0, w, Align::Left);
            }
            return;
        }
        let step = (r.w - 32.0) / all.len() as f32;
        for (i, (name, minute, ahead)) in all.into_iter().enumerate() {
            let x = r.x + 16.0 + step * (i as f32 + 0.5);
            face(ui, x, r.y + 55.0, 28.0, minute);
            ui.small(&name, x, r.y + 103.0, 9.0, th.dim, step - 6.0);
            ui.small(&time(minute, ahead), x, r.y + 123.0, 10.5, th.text, step - 6.0);
        }
    }

    fn glow(&self, _: &Cx, th: &Theme) -> Option<Rgb> {
        Some(th.accents.shelf)
    }

    fn looks(&self, cx: &Cx, size: Size) -> String {
        format!("{:?}", cities(cx, count(size)))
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
