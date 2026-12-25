//! How a widget looks in a Dock that lies at the bottom: as high as that, and as wide as it needs.
//! (Where the Dock stands at a side there is only room for the small face in `mod.rs`.)

use chrono::Datelike;

use super::{currency, next_prayer, sun, weather, Module};
use crate::days;
use crate::draw::{Align, Icon};
use crate::i18n::{t, tf};
use crate::model::MediaCmd;
use crate::pages::weather::sky;
use crate::pages::{clock_time, Action, Cx};
use crate::prayer::{clock, name};
use crate::ui::{Rect, Ui};
use crate::weather::{degrees, look};
use crate::widgets::look as shared;

/// How high a tile is, and how round.
pub const HIGH: f32 = 56.0;
pub const ROUND: f32 = 15.0;
/// From its side to what is on it.
const PAD: f32 = 13.0;
const MID: f32 = HIGH / 2.0;

/// How wide it is. (Always the same: the others must not jump when a song ends.)
pub fn width(key: &str) -> f32 {
    match key {
        "clock" => 150.0,
        "music" => 250.0,
        "system" => 162.0,
        "weather" => 128.0,
        "agenda" => 158.0,
        "tasks" => 146.0,
        "prayer" => 124.0,
        "water" => 142.0,
        "sun" => 128.0,
        "currency" => 122.0,
        "notes" => 152.0,
        _ => HIGH,
    }
}

pub fn is_wide(key: &str) -> bool {
    width(key) > HIGH
}

/// Two lines: what it is, and what comes with that.
fn two(ui: &mut Ui<Action>, x: f32, w: f32, first: &str, second: &str) {
    let th = *ui.theme;
    let size = ui.readable(first, 9.5, true, w);
    ui.label(first, x, MID - 8.0, size, true, th.text, Some(w), Align::Left);
    let size = ui.readable(second, 8.0, false, w);
    ui.label(second, x, MID + 9.0, size, false, th.dim, Some(w), Align::Left);
}

/// Words on one line or two, around the middle.
fn words(ui: &mut Ui<Action>, x: f32, w: f32, s: &str) {
    let c = ui.theme.dim;
    let all = ui.p.wrapped(s, w, 2, 8.5);
    // (another system's letters may be wider: a long word then gets smaller ones)
    let size = all.iter().map(|l| ui.fitting(l, 8.5, false, w)).fold(8.5, f32::min);
    for (i, line) in all.iter().enumerate() {
        ui.label(line, x, MID + 13.0 * (i as f32 - (all.len() as f32 - 1.0) / 2.0), size, false, c, Some(w), Align::Left);
    }
}

/// A sign in a pale circle at the left, for where there is nothing else to show.
fn sign(ui: &mut Ui<Action>, icon: Icon, c: crate::draw::Rgb) {
    ui.p.circle(PAD + 14.0, MID, 16.0, c, 0.16 * ui.a);
    ui.p.icon(icon, PAD + 5.0, MID - 9.0, 18.0, c, ui.a);
}

/// Only the wide ones.
pub fn draw(m: &Module, ui: &mut Ui<Action>, cx: &Cx) {
    let (th, a, wide) = (*ui.theme, ui.theme.accents, width(m.key));
    shared::tile(ui, Rect::new(0.0, 0.0, wide, HIGH), ROUND);
    let (x, w) = (PAD + 38.0, wide - PAD - 38.0 - 10.0);
    match m.key {
        "clock" => {
            let (s, apart) = (clock_time(cx.time), 4.9);
            let long = shared::columns(&s).unwrap_or(0.0) * apart;
            if !shared::dots(ui, &s, (wide - long) / 2.0, MID - shared::ROWS * apart / 2.0, apart, th.text) {
                ui.label(&s, wide / 2.0, MID, 20.0, true, th.text, None, Align::Center);
            }
        }
        "music" => music(ui, cx, wide),
        "system" => {
            let w = (wide - 2.0 * PAD - 14.0) / 2.0;
            shared::load(ui, (PAD, 5.0, w), 1.0, "CPU", cx.load.processor, shared::busy(cx.load.processor), shared::processor(ui));
            shared::load(ui, (PAD + w + 14.0, 5.0, w), 1.0, "RAM", cx.load.memory, shared::busy(cx.load.memory), shared::memory(ui));
        }
        "weather" => match (weather(cx), cx.places.home()) {
            (Some((code, light, now)), Some(city)) => {
                sky(ui, code, light, 11.0, MID - 16.0, 32.0);
                ui.label(&now, x + 2.0, MID - 7.0, 15.0, true, th.text, Some(w), Align::Left);
                let range = cx.weather.at(city, cx.time).and_then(|f| f.from(city.day(cx.time)).next().map(|(_, d)| format!("{} – {}", degrees(d.low), degrees(d.high))));
                let below = range.unwrap_or_else(|| look(code, light).1.into());
                let size = ui.readable(&below, 8.0, false, w);
                ui.label(&below, x + 2.0, MID + 12.0, size, false, th.dim, Some(w), Align::Left);
            }
            (_, city) => {
                sign(ui, Icon::Cloud, a.water);
                words(ui, x, w, if city.is_none() { t("home.no_city") } else { m.name() });
            }
        },
        "agenda" => {
            let d = days::date(cx.time);
            ui.p.round_rect(8.0, 8.0, 40.0, 40.0, 10.0, th.control, 0.7 * ui.a);
            ui.small(t(&format!("weekday.{}", d.weekday().num_days_from_monday())), 28.0, 17.0, 7.5, a.calendar, 36.0);
            ui.label(&d.day().to_string(), 28.0, 34.0, 14.0, true, th.text, None, Align::Center);
            let (x, w) = (57.0, wide - 57.0 - 10.0);
            match next(cx) {
                Some((at, what)) => two(ui, x, w, &what, &clock_time(at)),
                None => words(ui, x, w, t("calendar.nothing")),
            }
        }
        "tasks" => {
            let (done, all) = cx.tasks.count(cx.time);
            ui.ring(PAD + 14.0, MID, 16.0, 4.5, done as f32 / all.max(1) as f32, a.tasks);
            ui.small(&(all - done).to_string(), PAD + 14.0, MID, 10.0, th.text, 22.0);
            match cx.tasks.list(cx.time).into_iter().find(|t| t.done.is_none()) {
                Some(one) => two(ui, x, w, &one.text, &format!("{done}/{all}")),
                None => two(ui, x, w, m.name(), t("tasks.none")),
            }
        }
        "prayer" => {
            sign(ui, Icon::Moon, a.prayer);
            let n = cx.places.home().filter(|_| cx.prayer.on()).and_then(|c| Some((c, cx.prayer.next(c, cx.time)?)));
            match n {
                Some((city, n)) => two(ui, x, w, &clock(city.minute(n.at)), name(n.which)),
                None => two(ui, x, w, m.name(), "…"),
            }
        }
        "water" => {
            let v = cx.water.part(cx.time);
            sign(ui, Icon::Drop, a.water);
            let (x, w) = (x, w - 30.0);
            let ml = cx.water.litres(cx.water.today(cx.time));
            ui.label(&ml, x, MID - 7.0, 11.0, true, th.text, Some(w), Align::Left);
            shared::segments(ui, Rect::new(x, MID + 8.0, w - 6.0, 5.0), 8, v, a.water);
            let label = tf("water.add", &[("n", &cx.water.glass.to_string())]);
            shared::key(ui, Icon::Plus, (wide - 23.0, MID, 26.0), false, &label, Some(Action::Drink));
        }
        "sun" => match (sun::here(cx), cx.places.home()) {
            (Some(s), Some(city)) => {
                sun::way(ui, (31.0, 37.0, 18.0), 3.0, sun::part(s, cx.time));
                ui.p.round_rect(8.0, 41.0, 46.0, 1.6, 0.8, th.dim, 0.7 * ui.a);
                let (x, w) = (64.0, wide - 64.0 - 8.0);
                match s {
                    sun::Sun::Rises { up, down } => {
                        for (y, at, c) in [(MID - 9.0, up, a.focus), (MID + 9.0, down, th.dim)] {
                            let rises = at == up;
                            let d = if rises { -2.5 } else { 2.5 };
                            ui.p.polyline(&[(x, y - d), (x + 3.5, y + d), (x + 7.0, y - d)], 1.8, c, ui.a);
                            ui.label(&clock(city.minute(at)), x + 11.0, y, 9.0, rises, if rises { th.text } else { th.dim }, Some(w - 11.0), Align::Left);
                        }
                    }
                    sun::Sun::Always(_) => _ = ui.label("24 h", x, MID, 10.0, true, th.text, Some(w), Align::Left),
                }
            }
            _ => {
                sign(ui, Icon::Sun, a.focus);
                words(ui, x, w, t("home.no_city"));
            }
        },
        "currency" => {
            let (from, to, one) = currency::rate(cx);
            sign(ui, Icon::Exchange, a.tasks);
            two(ui, x, w, one.as_deref().unwrap_or("–"), &format!("{from} → {to}"));
        }
        "notes" => {
            sign(ui, Icon::Pen, a.shelf);
            let all = &cx.tools.saved().notes;
            let first = all.iter().flat_map(|n| n.text.lines()).find(|l| !l.trim().is_empty());
            match first {
                Some(l) => two(ui, x, w, l.trim(), &format!("{} · {}", m.name(), all.len())),
                None => words(ui, x, w, t("widget.notes_hint")),
            }
        }
        _ => {}
    }
}

fn music(ui: &mut Ui<Action>, cx: &Cx, wide: f32) {
    let (th, c) = (*ui.theme, ui.theme.accents.music);
    let Some(m) = &cx.media else {
        ui.p.round_rect(8.0, 8.0, 40.0, 40.0, 10.0, th.control, 0.7 * ui.a);
        ui.p.icon(Icon::Note, 18.0, 18.0, 20.0, c, ui.a);
        return words(ui, 60.0, wide - 74.0, t("music.none"));
    };
    match &m.art {
        Some(img) => ui.p.image(img, 7.0, 7.0, 42.0, 9.5, ui.a),
        None => {
            ui.p.round_rect(8.0, 8.0, 40.0, 40.0, 10.0, th.control, ui.a);
            ui.p.icon(Icon::Note, 18.0, 18.0, 20.0, c, ui.a);
        }
    }
    if m.playing && m.art.is_some() {
        shared::bars(ui, 47.0, 46.0, 1.0);
    }
    let (x, keys) = (59.0, 98.0);
    let w = wide - x - keys - 12.0;
    let size = ui.readable(&m.title, 9.5, true, w);
    shared::heavy(ui, &m.title, x, 15.0, size, th.text, w, Align::Left);
    ui.label(if m.artist.is_empty() { &m.app } else { &m.artist }, x, 30.0, 8.0, false, th.dim, Some(w), Align::Left);
    let part = if m.length > 0.0 { (m.position_now(cx.now) / m.length).clamp(0.0, 1.0) as f32 } else { 0.0 };
    ui.p.round_rect(x, 42.0, w, 3.5, 1.75, th.faint, 0.8 * ui.a);
    ui.p.round_rect(x, 42.0, (w * part).max(3.5), 3.5, 1.75, th.text, ui.a);
    let mid = wide - 10.0 - keys / 2.0;
    shared::key(ui, Icon::Previous, (mid - 34.0, MID, 25.0), false, t("music.previous"), m.can_prev.then_some(Action::Media(MediaCmd::Previous)));
    let play = if m.playing { (Icon::Pause, t("music.pause")) } else { (Icon::Play, t("music.play")) };
    shared::key(ui, play.0, (mid, MID, 34.0), true, play.1, Some(Action::Media(MediaCmd::PlayPause)));
    shared::key(ui, Icon::Next, (mid + 34.0, MID, 25.0), false, t("music.next"), m.can_next.then_some(Action::Media(MediaCmd::Next)));
}

/// What begins next in the coming hours: when, and what.
fn next(cx: &Cx) -> Option<(f64, String)> {
    let today = days::date(cx.time);
    let tasks = cx.tasks.on(today).filter(|(t, at)| t.done.is_none() && *at > cx.time).map(|(t, at)| (at, t.text.clone()));
    cx.upcoming().filter(|m| m.end > cx.time).map(|m| (m.start, m.title_shown().to_string())).chain(tasks).min_by(|a, b| a.0.total_cmp(&b.0))
}

/// What is different when a wide one has to be drawn again.
pub fn looks(m: &Module, cx: &Cx) -> String {
    match m.key {
        "clock" => clock_time(cx.time),
        "music" => cx.media.as_ref().map_or(String::new(), |m| {
            let part = if m.length > 0.0 { (m.position_now(cx.now) / m.length * 60.0) as i32 } else { 0 };
            format!("{} {} {} {} {} {} {part} {:?}", m.title, m.artist, m.app, m.playing, m.can_next, m.can_prev, m.art.as_ref().map(|a| std::sync::Arc::as_ptr(a) as usize))
        }),
        "weather" => format!("{:?} {:?}", weather(cx), cx.places.home().map(|p| (&p.name, p.day(cx.time)))),
        "agenda" => format!("{} {:?} {}", days::date(cx.time), next(cx), t("language")),
        "tasks" => format!("{:?} {:?}", cx.tasks.count(cx.time), cx.tasks.list(cx.time).into_iter().find(|t| t.done.is_none()).map(|t| &t.text)),
        "prayer" => format!("{:?}", next_prayer(cx)),
        "water" => format!("{} {}", cx.water.today(cx.time), cx.water.goal),
        "currency" => format!("{:?}", currency::rate(cx)),
        "system" => format!("{:?}", [cx.load.processor, cx.load.memory].map(|v| v.map(|v| (v * 100.0).round() as i32))),
        "sun" => {
            let s = sun::here(cx);
            format!("{s:?} {:?} {:?}", s.and_then(|s| sun::part(s, cx.time)).map(|v| (v * 100.0) as i32), cx.places.home().map(|p| &p.name))
        }
        "notes" => format!("{:?}", cx.tools.saved().notes.iter().map(|n| &n.text).collect::<Vec<_>>()),
        _ => String::new(),
    }
}
