//! The next prayer, how long until then, and the day's five times. A click opens the Prayer page.

use super::{link, look, Size, Widget, PAD};
use crate::draw::{Align, Icon, Rgb};
use crate::i18n::{duration, t, tf};
use crate::pages::{Action, Cx, PageId};
use crate::prayer::{clock, name};
use crate::ui::theme::Theme;
use crate::ui::{Rect, Ui};

pub struct Prayer;

/// Whole minutes, rounded up.
fn left(seconds: f64) -> f64 {
    (seconds / 60.0).ceil().max(0.0) * 60.0
}

impl Widget for Prayer {
    fn draw(&mut self, ui: &mut Ui<Action>, cx: &Cx, r: Rect, size: Size) {
        link(ui, cx, r, PageId::Prayer);
        let (th, blue) = (*ui.theme, ui.theme.accents.prayer);
        let Some(city) = cx.places.home() else { return super::nothing(ui, r, Icon::Moon, t("home.no_city")) };
        if !cx.prayer.on() {
            return super::nothing(ui, r, Icon::Moon, &tf("prayer.begin", &[("city", &city.name)]));
        }
        let Some(next) = cx.prayer.next(city, cx.time) else {
            return super::nothing(ui, r, Icon::Moon, cx.prayer.wrong.as_deref().unwrap_or(t("prayer.busy")));
        };
        let (mx, my) = (r.x + 80.0, r.y + 80.0);
        look::card(ui, if size == Size::Tall { look::whole(r) } else { look::square(r) }, blue, 0.8);
        look::halo(ui, (mx, my, 52.0), 4.0, ((cx.time - next.since) / (next.at - next.since).max(1.0)).clamp(0.0, 1.0) as f32, blue);
        ui.small(name(next.which), mx, my - 23.0, 10.0, th.dim, 76.0);
        look::number(ui, &clock(city.minute(next.at)), mx, my, 23.0, 84.0, Align::Center);
        ui.small(&duration(left(next.at - cx.time)), mx, my + 23.0, 9.0, th.dim, 72.0);
        let Some(times) = cx.prayer.times(city, city.day(cx.time)).filter(|_| size != Size::Small) else { return };
        let (x, y, w) = if size == Size::Tall { (r.x + PAD + 3.0, r.y + 172.0, r.w - 2.0 * PAD - 6.0) } else { (r.x + 172.0, r.y + 28.0, r.w - 172.0 - PAD) };
        let step = if size == Size::Tall { 30.0 } else { 26.0 };
        let today = city.day(next.at) == city.day(cx.time);
        for (i, at) in times.into_iter().enumerate() {
            let cy = y + step * i as f32;
            let on = today && i == next.which;
            let tw = ui.label(&clock(at), x + w, cy, 10.5, false, if on { blue } else { th.text }, None, Align::Right);
            ui.label(name(i), x, cy, 10.5, false, if on { blue } else if size == Size::Tall && i > 3 { th.text } else { th.dim }, Some(w - tw - 8.0), Align::Left);
        }
    }

    fn glow(&self, _: &Cx, th: &Theme) -> Option<Rgb> {
        Some(th.accents.prayer)
    }

    fn looks(&self, cx: &Cx, _: Size) -> String {
        let city = cx.places.home();
        let next = city.and_then(|c| cx.prayer.next(c, cx.time)).map(|n| (n.which, n.at, left(n.at - cx.time)));
        let times = city.and_then(|c| cx.prayer.times(c, c.day(cx.time)));
        format!("{:?} {} {next:?} {times:?} {:?}", city.map(|c| &c.name), cx.prayer.on(), cx.prayer.wrong)
    }

    fn refresh(&mut self, cx: &mut Cx) {
        cx.ask_prayer();
    }
}
