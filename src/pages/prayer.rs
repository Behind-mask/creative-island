//! The next prayer with its countdown, and the day's five times.

use std::time::Duration;

use super::place::{self, Picker};
use super::{Action, Cx, Outcome, Page, PageId};
use crate::draw::{Align, Icon, Rgb};
use crate::i18n::{t, tf};
use crate::place::Place;
use crate::prayer::{clock, name, parse_hand, source, zone_name, Source};
use crate::settings_window::Section;
use crate::ui::textfield::TextField;
use crate::ui::theme::rgb;
use crate::ui::{Rect, Ui};

const SUN: Rgb = rgb(0xFFC60A);

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Do {
    /// Show the times for the city there is already.
    Begin,
    /// Write the times oneself.
    Hand,
    Save,
    /// The service's times again.
    Online,
    Cancel,
    /// Another zone of the state.
    Zone(i32),
}

struct Form {
    field: TextField,
    fresh: bool,
    wrong: bool,
}

pub struct Prayer {
    picker: Picker,
    form: Option<Form>,
}

/// "1:05:09", "05:09"
fn countdown(s: f64) -> String {
    let s = s.max(0.0).ceil() as u64;
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{:02}:{:02}", s / 60, s % 60) }
}

impl Prayer {
    pub fn new() -> Prayer {
        Prayer { picker: Picker::new(), form: None }
    }

    fn save(&mut self, cx: &mut Cx) {
        if let Some(f) = &mut self.form {
            match parse_hand(&f.field.text()) {
                Some(times) => {
                    cx.prayer.set_hand(cx.now, cx.time, Some(times));
                    self.form = None;
                }
                None => f.wrong = true,
            }
        }
    }

    fn write(ui: &mut Ui<Action>, cx: &Cx, area: Rect, f: &mut Form, city: &Place) {
        let th = *ui.theme;
        if std::mem::take(&mut f.fresh) {
            let now = cx.prayer.times(city, city.day(cx.time));
            f.field.set_text(&now.map(|t| t.map(clock).join(" ")).unwrap_or_default(), ui.p.text);
            f.field.focus(true);
        }
        let names: Vec<&str> = (0..5).map(name).collect();
        ui.label(&names.join(" · "), area.x + 10.0, area.y + 14.0, 10.5, true, th.text, Some(area.w - 20.0), Align::Left);
        f.field.draw(ui, Rect::new(area.x + 6.0, area.y + 32.0, area.w - 12.0, 36.0), cx.now);
        let (text, c) = if f.wrong { (t("prayer.hand_wrong"), th.accents.calendar) } else { (t("prayer.hand_hint"), th.dim) };
        ui.p.text_block(text, area.x + 10.0, area.y + 78.0, area.w - 20.0, 2, 9.5, false, c, ui.a);
        let y = area.y + 134.0;
        let mut right = area.x + area.w - 6.0;
        let wide = |ui: &mut Ui<Action>, s: &str| (ui.p.text_width(s, 9.5, true) + 28.0).max(90.0);
        let w = wide(ui, t("tasks.save"));
        ui.tint_button(Rect::new(right - w, y, w, 32.0), t("tasks.save"), th.accents.prayer, Action::Prayer(Do::Save));
        right -= w + 10.0;
        let w = wide(ui, t("tasks.cancel"));
        ui.button(Rect::new(right - w, y, w, 32.0), t("tasks.cancel"), Action::Prayer(Do::Cancel));
        if cx.prayer.hand().is_some() {
            let label = if source(city) == Source::Hand { t("prayer.no_hand") } else { t("prayer.online") };
            let w = wide(ui, label);
            ui.button(Rect::new(area.x + 6.0, y, w, 32.0), label, Action::Prayer(Do::Online));
        }
    }

    fn place_column(ui: &mut Ui<Action>, cx: &Cx, x: f32, area: Rect, city: &Place) {
        let th = *ui.theme;
        let w = area.x + area.w - x;
        ui.label(t("prayer.location"), x, area.y + 12.0, 9.0, false, th.dim, Some(w - 66.0), Align::Left);
        let end = area.x + area.w;
        ui.icon_button(Icon::Bell, end - 14.0, area.y + 13.0, 26.0, None, t("prayer.settings"), Some(Action::Settings(Section::Prayer)));
        ui.icon_button(Icon::Pen, end - 44.0, area.y + 13.0, 26.0, None, t("prayer.by_hand"), Some(Action::Prayer(Do::Hand)));
        ui.p.icon(Icon::Location, x, area.y + 31.0, 14.0, th.accents.prayer, ui.a);
        ui.label(&city.name, x + 19.0, area.y + 38.0, 11.0, true, th.text, Some(w - 19.0), Align::Left);
        let zone = cx.prayer.zone(city);
        if cx.prayer.hand().is_some() {
            ui.label(t("prayer.by_hand"), x, area.y + 60.0, 9.0, false, th.dim, Some(w), Align::Left);
        } else if !zone.is_empty() {
            let turn = |by| Some(Action::Prayer(Do::Zone(by)));
            let main = zone_name(&zone).and_then(|n| n.split(", ").next()).unwrap_or(&zone);
            let cy = area.y + 62.0;
            ui.icon_button(Icon::ChevronLeft, x + 12.0, cy, 24.0, None, t("prayer.zone_less"), turn(-1));
            ui.icon_button(Icon::ChevronRight, x + w - 12.0, cy, 24.0, None, t("prayer.zone_more"), turn(1));
            ui.small(main, x + w / 2.0, cy, 9.5, th.text, w - 52.0);
        } else if let Some(a) = cx.prayer.area(city) {
            ui.label(a, x, area.y + 60.0, 9.0, false, th.dim, Some(w), Align::Left);
        }
        let label = t("prayer.set_location");
        let y = area.y + 88.0;
        let lw = ui.label(label, x, y, 9.5, true, th.accents.prayer, Some(w - 14.0), Align::Left);
        ui.p.icon(Icon::ChevronRight, x + lw + 2.0, y - 5.0, 10.0, th.accents.prayer, ui.a);
        ui.click(Rect::new(x - 4.0, y - 11.0, lw + 20.0, 22.0), label, Action::Place(place::Do::Open));
    }
}

impl Page for Prayer {
    fn id(&self) -> PageId {
        PageId::Prayer
    }

    fn draw(&mut self, ui: &mut Ui<Action>, cx: &Cx, area: Rect) {
        if self.picker.shown(cx) {
            return self.picker.draw(ui, cx, area);
        }
        let Some(city) = cx.places.home() else { return };
        if let Some(f) = &mut self.form {
            return Prayer::write(ui, cx, area, f, city);
        }
        let (th, blue) = (*ui.theme, ui.theme.accents.prayer);
        let mid = area.x + area.w / 2.0;
        if !cx.prayer.on() {
            ui.p.icon(Icon::Moon, mid - 14.0, area.y + 16.0, 28.0, blue, ui.a);
            ui.label(&tf("prayer.begin", &[("city", &city.name)]), mid, area.y + 66.0, 11.5, true, th.text, Some(area.w - 20.0), Align::Center);
            ui.label(t("prayer.begin_hint"), mid, area.y + 90.0, 9.5, false, th.dim, Some(area.w - 20.0), Align::Center);
            let (a, b) = (t("prayer.show"), t("place.change"));
            let (aw, bw) = (ui.p.text_width(a, 9.5, true) + 32.0, ui.p.text_width(b, 9.5, true) + 32.0);
            let x = mid - (aw + bw + 10.0) / 2.0;
            ui.button(Rect::new(x, area.y + 114.0, bw, 32.0), b, Action::Place(place::Do::Open));
            ui.tint_button(Rect::new(x + bw + 10.0, area.y + 114.0, aw, 32.0), a, blue, Action::Prayer(Do::Begin));
            return;
        }
        let px = area.x + 458.0;
        ui.p.round_rect(area.x + 442.0, area.y + 6.0, 1.0, 92.0, 0.0, th.faint, ui.a);
        Prayer::place_column(ui, cx, px, area, city);

        let (mx, my, r) = (area.x + 84.0, area.y + 86.0, 68.0);
        ui.p.arc(mx, my, r, 0.0, 360.0, 8.0, th.faint, 0.7 * ui.a);
        for i in 0..36 {
            ui.p.arc(mx, my, r - 11.0, i as f32 * 10.0, 4.0, 1.4, th.faint, ui.a);
        }
        let x = area.x + 188.0;
        let today = cx.prayer.times(city, city.day(cx.time));
        let (Some(next), Some(times)) = (cx.prayer.next(city, cx.time), today) else {
            ui.label("–", mx, my, 21.0, true, th.dim, None, Align::Center);
            let hand = source(city) == Source::Hand;
            let text = match &cx.prayer.wrong {
                _ if hand => t("prayer.only_hand"),
                Some(e) => e,
                None => t("prayer.busy"),
            };
            ui.p.text_block(text, x, area.y + 16.0, 236.0, 4, 10.0, false, th.dim, ui.a);
            let label = if hand { t("prayer.write") } else { t("weather.again") };
            if hand || cx.prayer.wrong.is_some() {
                let w = ui.p.text_width(label, 9.5, true) + 28.0;
                let act = if hand { Action::Prayer(Do::Hand) } else { Action::Place(place::Do::Again) };
                ui.tint_button(Rect::new(x, area.y + 118.0, w, 32.0), label, blue, act);
            }
            return;
        };
        let part = ((cx.time - next.since) / (next.at - next.since).max(1.0)).clamp(0.0, 1.0) as f32;
        ui.p.arc(mx, my, r, 0.0, 360.0 * part, 8.0, blue, ui.a);
        let (sin, cos) = (part * std::f32::consts::TAU).sin_cos();
        let (kx, ky) = (mx + r * sin, my - r * cos);
        for (size, a) in [(15.0, 0.12), (11.5, 0.22), (8.0, 1.0)] {
            ui.p.circle(kx, ky, size, SUN, a * ui.a);
        }
        ui.p.icon(if matches!(next.which, 0 | 4) { Icon::Moon } else { Icon::Sun }, mx - 9.0, my - 40.0, 18.0, SUN, ui.a);
        ui.small(name(next.which), mx, my - 7.0, 10.0, th.text, 92.0);
        ui.label(&clock(city.minute(next.at)), mx, my + 13.0, 15.0, true, blue, None, Align::Center);

        ui.label(name(next.which), x, area.y + 22.0, 17.0, true, th.text, Some(238.0), Align::Left);
        let left = countdown(next.at - cx.time);
        let lw = ui.label(&left, x, area.y + 54.0, 14.0, true, blue, None, Align::Left);
        ui.label(t("prayer.left"), x + lw + 8.0, area.y + 55.0, 9.5, false, th.dim, Some(230.0 - lw), Align::Left);
        let wide = 236.0;
        ui.p.round_rect(x, area.y + 79.0, wide, 6.0, 3.0, th.faint, 0.8 * ui.a);
        ui.p.round_rect(x, area.y + 79.0, (wide * part).max(6.0), 6.0, 3.0, blue, ui.a);
        ui.p.circle(x + wide * part, area.y + 82.0, 6.0, (1.0, 1.0, 1.0), ui.a);
        if cx.prayer.sounding {
            ui.icon_button(Icon::Stop, x + 222.0, area.y + 22.0, 30.0, Some(blue), t("prayer.stop"), Some(Action::Silence));
        }

        let (w, step) = (77.0, (area.w - 185.0 - 77.0) / 4.0);
        for (i, at) in times.into_iter().enumerate() {
            let r = Rect::new(area.x + 185.0 + step * i as f32, area.y + 113.0, w, 54.0);
            let on = i == next.which;
            if on {
                ui.p.round_rect(r.x - 1.0, r.y - 1.0, r.w + 2.0, r.h + 2.0, 13.0, blue, 0.6 * ui.a);
                ui.p.round_rect(r.x, r.y, r.w, r.h, 12.0, th.bg_bottom, ui.a);
            }
            ui.p.round_rect(r.x, r.y, r.w, r.h, 12.0, if on { blue } else { th.control }, if on { 0.28 } else { 0.55 } * ui.a);
            ui.small(name(i), r.x + w / 2.0, r.y + 18.0, 9.0, if on { th.text } else { th.dim }, w - 6.0);
            ui.label(&clock(at), r.x + w / 2.0, r.y + 37.0, 11.5, true, if on { blue } else { th.text }, None, Align::Center);
        }
    }

    fn act(&mut self, a: Action, cx: &mut Cx) -> Option<Outcome> {
        match a {
            Action::Settings(s) => return Some(Outcome::Settings(s)),
            Action::Place(what) => {
                if what == place::Do::Again {
                    cx.prayer.again();
                }
                if let Some(p) = self.picker.act(what, cx) {
                    cx.places.set_home(cx.now, p);
                    cx.prayer.again();
                    cx.prayer.turn_on(cx.now, cx.time);
                }
            }
            Action::Prayer(what) => match what {
                Do::Begin => cx.prayer.turn_on(cx.now, cx.time),
                Do::Hand => self.form = Some(Form { field: TextField::new("04:35 12:01 15:25 18:10 19:25", false), fresh: true, wrong: false }),
                Do::Save => self.save(cx),
                Do::Cancel => self.form = None,
                Do::Online => {
                    cx.prayer.set_hand(cx.now, cx.time, None);
                    cx.prayer.again();
                    self.form = None;
                }
                Do::Zone(by) => {
                    if let Some(p) = cx.places.home() {
                        cx.prayer.turn_zone(cx.now, p, by);
                        cx.prayer.wrong = None;
                    }
                }
            },
            _ => {}
        }
        None
    }

    fn fields(&mut self, cx: &Cx) -> Vec<&mut TextField> {
        if self.picker.shown(cx) { self.picker.fields(cx) } else { self.form.iter_mut().map(|f| &mut f.field).collect() }
    }

    fn submitted(&mut self, cx: &mut Cx) -> Option<Outcome> {
        if self.picker.shown(cx) { self.picker.search(cx) } else { self.save(cx) }
        None
    }

    fn left(&mut self, cx: &mut Cx) {
        self.picker.close(cx);
        self.form = None;
    }

    fn moving_parts(&self, cx: &Cx, area: Rect) -> Vec<Rect> {
        if self.picker.shown(cx) {
            return vec![Picker::field_part(area)];
        }
        if self.form.is_some() {
            return vec![Rect::new(area.x, area.y + 30.0, area.w, 42.0)];
        }
        vec![Rect::new(area.x, area.y, 440.0, 100.0), Rect::new(area.x, area.y + 100.0, 176.0, area.h - 100.0)]
    }

    fn frame_every(&self, cx: &Cx) -> Option<Duration> {
        if self.picker.shown(cx) {
            return self.picker.frame_every(cx);
        }
        match &self.form {
            Some(f) => f.field.frame_every(),
            None => cx.prayer.on().then_some(crate::focus::TICK),
        }
    }
}
