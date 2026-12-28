//! How a widget looks in a Dock that lies at the bottom: as high as that, and as wide as it needs.
//! (Where the Dock stands at a side there is only room for the small face in `mod.rs`.)

use chrono::Datelike;

use super::{currency, next_prayer, sun, weather, Module};
use crate::days;
use crate::draw::{Align, Icon, Painter, Rgb};
use crate::i18n::{t, tf};
use crate::model::MediaCmd;
use crate::pages::weather::sky;
use crate::pages::{clock_time, Action, Cx};
use crate::prayer::{clock, name};
use crate::ui::theme::{Accents, Block, Style, Theme};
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
        "clock" => 112.0,
        "music" => 250.0,
        "system" => 162.0,
        "weather" => 128.0,
        "agenda" => 158.0,
        "tasks" => 146.0,
        "prayer" => 124.0,
        "water" => 142.0,
        "sun" => 138.0,
        "currency" => 122.0,
        "notes" => 152.0,
        _ => HIGH,
    }
}

pub fn is_wide(key: &str) -> bool {
    width(key) > HIGH
}

pub(super) fn mix(a: Rgb, b: Rgb, k: f32) -> Rgb {
    (a.0 + (b.0 - a.0) * k, a.1 + (b.1 - a.1) * k, a.2 + (b.2 - a.2) * k)
}

/// A tile without a colour of its own, and how solid it is.
pub(super) fn surface(th: &Theme) -> (Rgb, f32) {
    match th.style {
        // (away from the letters: they are read more easily on it than on the plate)
        Style::Glass if th.is_dark() => ((0.0, 0.0, 0.0), 0.24),
        Style::Glass => ((1.0, 1.0, 1.0), 0.45),
        Style::Gradient => ((1.0, 1.0, 1.0), crate::ui::widgets::veil(th, false)),
        _ => (mix(th.bg_top, th.control, 0.55), 1.0),
    }
}

/// The colour of its page, in the colour theme. None: it has no page, or nothing is going on.
fn block(m: &Module, cx: &Cx, th: &Theme) -> Option<Block> {
    let b = th.blocks?;
    Some(match m.key {
        "music" => b.music,
        "weather" => b.control,
        "battery" => if cx.battery.is_some_and(low) { b.calendar } else { b.tasks },
        "tasks" => b.tasks,
        "agenda" => b.calendar,
        "prayer" => b.prayer,
        "water" => b.water,
        "sun" | "pomodoro" => b.focus,
        "currency" => b.income,
        "notes" => b.shelf,
        "mic" if cx.control.sound.state.mic == Some(true) => b.calendar,
        "memo" if cx.tools.memo.since.is_some() => b.calendar,
        "repeat" if cx.tools.saved().repeat.left(cx.time).is_some() => b.focus,
        _ => return None,
    })
}

/// The theme as it is on this module's tile: on a block everything is in the block's own colours.
pub(super) fn dressed(m: &Module, cx: &Cx, th: &Theme) -> Theme {
    let Some(Block { fill, text, dim }) = block(m, cx, th) else {
        return if th.style.is_clear() { *th } else { Theme { bg_top: surface(th).0, bg_bottom: surface(th).0, control: th.control_hover, ..*th } };
    };
    // (away from what is written on it)
    let far = if text.1 < 0.5 { (1.0, 1.0, 1.0) } else { (0.0, 0.0, 0.0) };
    Theme {
        bg_top: fill, bg_bottom: fill, text, dim, faint: mix(fill, text, 0.40), control: mix(fill, far, 0.20), control_hover: mix(fill, far, 0.38), on_accent: fill,
        accents: Accents { music: text, focus: text, water: text, prayer: text, tasks: text, calendar: text, shelf: text, income: text, expense: text, control: text },
        ..*th
    }
}

/// What everything on a tile stands on. `th`: as `dressed` has made it.
pub(super) fn back(p: &mut Painter, th: &Theme, r: Rect, round: f32) {
    let (c, a) = if th.style.is_clear() { surface(th) } else { (th.bg_top, 1.0) };
    p.round_rect(r.x, r.y, r.w, r.h, round, c, a);
    if th.style == Style::Glass {
        p.frame(r.x + 0.4, r.y + 0.4, r.w - 0.8, r.h - 0.8, round - 0.4, 0.8, th.edge, 0.6 * th.edge_alpha);
    }
}

/// The Calendar's red; on glass that is only for what warns.
pub(super) fn red(th: &Theme) -> Rgb {
    if th.style.is_clear() { th.dim } else { th.accents.calendar }
}

pub(super) fn low((level, charging): (f32, bool)) -> bool {
    level <= 0.2 && !charging
}

/// How full something is (0 to 1): fine upright ticks in the matte theme, or else a thin bar.
pub(super) fn meter(ui: &mut Ui<Action>, r: Rect, v: f32, rgb: Rgb) {
    let (v, faint) = (v.clamp(0.0, 1.0), ui.theme.faint);
    if ui.theme.style != Style::Matte {
        let (y, h) = (r.y + r.h / 2.0 - 1.5, 3.0);
        ui.p.round_rect(r.x, y, r.w, h, h / 2.0, faint, ui.a);
        if v > 0.0 {
            ui.p.round_rect(r.x, y, (r.w * v).max(h), h, h / 2.0, rgb, ui.a);
        }
        return;
    }
    const WIDE: f32 = 1.6;
    let n = ((r.w - WIDE) / 3.4).floor().max(1.0);
    // (a little is not nothing)
    let lit = ((v * (n + 1.0)).round()).max(if v > 0.005 { 1.0 } else { 0.0 });
    for i in 0..=n as usize {
        let on = (i as f32) < lit;
        ui.p.round_rect(r.x + (r.w - WIDE) / n * i as f32, r.y, WIDE, r.h, WIDE / 2.0, if on { rgb } else { faint }, ui.a);
    }
}

/// Two lines: what it is, and what comes with that.
fn two(ui: &mut Ui<Action>, x: f32, w: f32, first: &str, second: &str) {
    let th = *ui.theme;
    let size = ui.readable(first, 9.5, true, w);
    ui.label(first, x, MID - 8.0, size, true, th.text, Some(w), Align::Left);
    let size = ui.readable(second, 8.0, false, w);
    ui.label(second, x, MID + 8.5, size, false, th.dim, Some(w), Align::Left);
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

/// A sign at the left, for where there is nothing else to show.
fn sign(ui: &mut Ui<Action>, icon: Icon, c: Rgb) {
    ui.p.icon(icon, PAD, MID - 11.0, 22.0, c, ui.a);
}

/// How busy something is: its name, how much, and a bar.
fn load(ui: &mut Ui<Action>, x: f32, w: f32, name: &str, v: Option<f32>, c: Rgb) {
    let th = *ui.theme;
    ui.label(name, x, 12.0, 7.5, false, th.dim, Some(w), Align::Left);
    let s = shared::percent(v);
    let size = ui.fitting(&s, 13.0, false, w);
    ui.label(&s, x, 27.5, size, false, th.text, Some(w), Align::Left);
    meter(ui, Rect::new(x, 41.0, w, 6.0), v.unwrap_or(0.0), c);
}

/// Only the wide ones.
pub fn draw(m: &Module, ui: &mut Ui<Action>, cx: &Cx) {
    let (th, a, wide) = (*ui.theme, ui.theme.accents, width(m.key));
    back(ui.p, &th, Rect::new(0.0, 0.0, wide, HIGH), ROUND);
    // (beside a ring, and beside a sign)
    let [(x, w), (sx, sw)] = [PAD + 41.0, PAD + 32.0].map(|x| (x, wide - x - 10.0));
    match m.key {
        "clock" => {
            let s = clock_time(cx.time);
            let size = ui.fitting(&s, 25.0, false, wide - 2.0 * PAD);
            ui.label(&s, wide / 2.0, MID, size, false, th.text, None, Align::Center);
        }
        "music" => music(ui, cx, wide),
        "system" => {
            let w = (wide - 2.0 * PAD - 18.0) / 2.0;
            load(ui, PAD, w, "CPU", cx.load.processor, a.control);
            load(ui, PAD + w + 18.0, w, "RAM", cx.load.memory, if th.style == Style::Matte { th.text } else { a.control });
        }
        "weather" => match (weather(cx), cx.places.home()) {
            (Some((code, light, now)), Some(city)) => {
                sky(ui, code, light, PAD, MID - 14.0, 28.0);
                ui.label(&now, x, MID - 8.0, 16.0, false, th.text, Some(w), Align::Left);
                let range = cx.weather.at(city, cx.time).and_then(|f| f.from(city.day(cx.time)).next().map(|(_, d)| format!("{} / {}", degrees(d.high), degrees(d.low))));
                let below = range.unwrap_or_else(|| look(code, light).1.into());
                let size = ui.readable(&below, 8.0, false, w);
                ui.label(&below, x, MID + 12.0, size, false, th.dim, Some(w), Align::Left);
            }
            (_, city) => {
                sign(ui, Icon::Cloud, a.water);
                words(ui, sx, sw, if city.is_none() { t("home.no_city") } else { m.name() });
            }
        },
        "agenda" => {
            let d = days::date(cx.time);
            ui.small(t(&format!("weekday.{}", d.weekday().num_days_from_monday())), 28.0, 15.5, 8.0, red(&th), 34.0);
            ui.label(&d.day().to_string(), 28.0, 34.0, 19.0, false, th.text, None, Align::Center);
            match next(cx) {
                Some((at, what)) => two(ui, x, w, &what, &clock_time(at)),
                None => words(ui, x, w, t("calendar.nothing")),
            }
        }
        "tasks" => {
            let (done, all) = cx.tasks.count(cx.time);
            ui.ring(PAD + 15.0, MID, 15.0, 4.2, done as f32 / all.max(1) as f32, a.tasks);
            ui.small(&(all - done).to_string(), PAD + 15.0, MID, 11.0, th.text, 22.0);
            match cx.tasks.list(cx.time).into_iter().find(|t| t.done.is_none()) {
                Some(one) => two(ui, x, w, &one.text, &format!("{done}/{all}")),
                None => two(ui, x, w, m.name(), t("tasks.none")),
            }
        }
        "prayer" => {
            sign(ui, Icon::Moon, a.prayer);
            let n = cx.places.home().filter(|_| cx.prayer.on()).and_then(|c| Some((c, cx.prayer.next(c, cx.time)?)));
            match n {
                Some((city, n)) => two(ui, sx, sw, &clock(city.minute(n.at)), name(n.which)),
                None => two(ui, sx, sw, m.name(), "…"),
            }
        }
        "water" => {
            let v = cx.water.part(cx.time);
            sign(ui, Icon::Drop, a.water);
            let (x, w) = (sx, sw - 34.0);
            let ml = cx.water.litres(cx.water.today(cx.time));
            let size = ui.fitting(&ml, 11.0, true, w);
            ui.label(&ml, x, MID - 7.0, size, true, th.text, Some(w), Align::Left);
            meter(ui, Rect::new(x, MID + 6.0, w, 6.0), v, a.water);
            let label = tf("water.add", &[("n", &cx.water.glass.to_string())]);
            shared::key(ui, Icon::Plus, (wide - PAD - 13.0, MID, 26.0), false, &label, Some(Action::Drink));
        }
        "sun" => match (sun::here(cx), cx.places.home()) {
            (Some(s), Some(city)) => {
                sun::way(ui, (32.0, 37.0, 17.0), 2.6, sun::part(s, cx.time));
                ui.p.round_rect(PAD - 2.0, 41.0, 42.0, 1.2, 0.6, th.dim, 0.5 * ui.a);
                let (x, w) = (64.0, wide - 64.0 - 10.0);
                match s {
                    sun::Sun::Rises { up, down } => {
                        for (y, at, c) in [(MID - 8.5, up, a.focus), (MID + 8.5, down, th.dim)] {
                            let rises = at == up;
                            let d = if rises { -2.5 } else { 2.5 };
                            ui.p.polyline(&[(x, y - d), (x + 3.5, y + d), (x + 7.0, y - d)], 1.6, c, ui.a);
                            let s = clock(city.minute(at));
                            let size = ui.fitting(&s, 9.0, rises, w - 12.0);
                            ui.label(&s, x + 12.0, y, size, rises, if rises { th.text } else { th.dim }, Some(w - 12.0), Align::Left);
                        }
                    }
                    sun::Sun::Always(_) => _ = ui.label("24 h", x, MID, 10.0, true, th.text, Some(w), Align::Left),
                }
            }
            _ => {
                sign(ui, Icon::Sun, a.focus);
                words(ui, sx, sw, t("home.no_city"));
            }
        },
        "currency" => {
            let (from, to, one) = currency::rate(cx);
            sign(ui, Icon::Exchange, a.income);
            two(ui, sx, sw, one.as_deref().unwrap_or("–"), &format!("{from} → {to}"));
        }
        "notes" => {
            sign(ui, Icon::Pen, a.shelf);
            let all = &cx.tools.saved().notes;
            let first = all.iter().flat_map(|n| n.text.lines()).find(|l| !l.trim().is_empty());
            match first {
                Some(l) => two(ui, sx, sw, l.trim(), &format!("{} · {}", m.name(), all.len())),
                None => words(ui, sx, sw, t("widget.notes_hint")),
            }
        }
        _ => {}
    }
}

fn music(ui: &mut Ui<Action>, cx: &Cx, wide: f32) {
    let (th, c) = (*ui.theme, ui.theme.accents.music);
    let Some(m) = &cx.media else {
        sign(ui, Icon::Note, c);
        return words(ui, PAD + 32.0, wide - 2.0 * PAD - 32.0, t("music.none"));
    };
    match &m.art {
        Some(img) => ui.p.image(img, 7.0, 7.0, 42.0, 9.0, ui.a),
        None => ui.p.icon(Icon::Note, 17.0, MID - 11.0, 22.0, c, ui.a),
    }
    if m.playing && m.art.is_some() {
        shared::bars(ui, 47.0, 46.0, 1.0);
    }
    let (x, keys) = (59.0, 96.0);
    let w = wide - x - keys - 18.0;
    let size = ui.readable(&m.title, 9.5, true, w);
    ui.label(&m.title, x, 14.0, size, true, th.text, Some(w), Align::Left);
    ui.label(if m.artist.is_empty() { &m.app } else { &m.artist }, x, 28.5, 8.0, false, th.dim, Some(w), Align::Left);
    let part = if m.length > 0.0 { (m.position_now(cx.now) / m.length).clamp(0.0, 1.0) as f32 } else { 0.0 };
    meter(ui, Rect::new(x, 40.0, w, 5.0), part, c);
    let mid = wide - 9.0 - keys / 2.0;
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
        "agenda" => format!("{} {:?} {} {}", days::date(cx.time), next(cx), t("language"), crate::clock::mark()),
        "tasks" => format!("{:?} {:?}", cx.tasks.count(cx.time), cx.tasks.list(cx.time).into_iter().find(|t| t.done.is_none()).map(|t| &t.text)),
        "prayer" => format!("{:?}", next_prayer(cx)),
        "water" => format!("{} {}", cx.water.today(cx.time), cx.water.goal),
        "currency" => format!("{:?}", currency::rate(cx)),
        "system" => format!("{:?}", [cx.load.processor, cx.load.memory].map(|v| v.map(|v| (v * 100.0).round() as i32))),
        "sun" => {
            let s = sun::here(cx);
            format!("{s:?} {:?} {:?} {}", s.and_then(|s| sun::part(s, cx.time)).map(|v| (v * 100.0) as i32), cx.places.home().map(|p| &p.name), crate::clock::mark())
        }
        "notes" => format!("{:?}", cx.tools.saved().notes.iter().map(|n| &n.text).collect::<Vec<_>>()),
        _ => String::new(),
    }
}
