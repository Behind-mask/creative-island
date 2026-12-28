//! The next prayer, how long until then, and the day's five times. A click opens the Prayer page.

use super::{link, look, Size, Widget};
use crate::draw::{Align, Icon};
use crate::i18n::{duration, t, tf};
use crate::pages::{Action, Cx, PageId};
use crate::prayer::{clock, name};
use crate::ui::{Rect, Ui};

pub struct Prayer;

/// Whole minutes, rounded up.
fn left(seconds: f64) -> f64 {
    (seconds / 60.0).ceil().max(0.0) * 60.0
}

impl Widget for Prayer {
    fn draw(&mut self, ui: &mut Ui<Action>, cx: &Cx, r: Rect, size: Size) {
        link(ui, cx, r, PageId::Prayer);
        let blue = ui.theme.accents.prayer;
        let Some(city) = cx.places.home() else { return super::nothing(ui, r, Icon::Moon, t("home.no_city")) };
        if !cx.prayer.on() {
            return super::nothing(ui, r, Icon::Moon, &tf("prayer.begin", &[("city", &city.name)]));
        }
        let Some(next) = cx.prayer.next(city, cx.time) else {
            return super::nothing(ui, r, Icon::Moon, cx.prayer.wrong.as_deref().unwrap_or(t("prayer.busy")));
        };
        let on = look::Part::new(ui, look::square(r), |b| b.prayer, blue);
        on.label(ui, name(next.which), 24.0);
        ui.p.icon(Icon::Moon, on.r.x + on.r.w - look::PAD - 16.0, r.y + look::LINE - 8.0, 16.0, if on.block { on.text } else { on.mark }, ui.a);
        let up = on.words(ui, "", &duration(left(next.at - cx.time)));
        on.number(ui, &clock(city.minute(next.at)), look::LARGE, look::OVER_WORDS + up);
        let Some(times) = cx.prayer.times(city, city.day(cx.time)).filter(|_| size != Size::Small) else { return };
        let on = look::Part::plain(ui, r, blue);
        let (x, y, step) = if size == Size::Tall { (r.x + look::PAD, r.y + 183.0, 33.0) } else { (r.x + r.h + look::PAD, r.y + look::LINE, 28.0) };
        let w = r.x + r.w - look::PAD - x;
        let today = city.day(next.at) == city.day(cx.time);
        for (i, at) in times.into_iter().enumerate() {
            let (cy, now) = (y + step * i as f32, today && i == next.which);
            let c = if now { on.mark } else { on.dim };
            let tw = ui.label(&clock(at), x + w, cy, 9.5, now, if now { c } else { on.text }, None, Align::Right);
            let size = ui.fitting(name(i), 9.5, now, w - tw - 8.0);
            ui.label(name(i), x, cy, size, now, c, Some(w - tw - 8.0), Align::Left);
        }
    }

    fn looks(&self, cx: &Cx, _: Size) -> String {
        let city = cx.places.home();
        let next = city.and_then(|c| cx.prayer.next(c, cx.time)).map(|n| (n.which, n.at, left(n.at - cx.time)));
        let times = city.and_then(|c| cx.prayer.times(c, c.day(cx.time)));
        format!("{:?} {} {next:?} {times:?} {:?} {}", city.map(|c| &c.name), cx.prayer.on(), cx.prayer.wrong, crate::clock::mark())
    }

    fn refresh(&mut self, cx: &mut Cx) {
        cx.ask_prayer();
    }
}
