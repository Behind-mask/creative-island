//! Standby: the whole screen as something to look at from afar. The time, the weather, the next
//! prayer and the song, with its words in one of three styles. Any key, click or movement ends it
//! (`app/standby.rs`). It does not keep the screen awake, and says nothing to the screen lock.

use std::time::Duration;

use crate::draw::{Align, Icon, Painter, Rgb};
use crate::glass::Sheet;
use crate::i18n::duration;
use crate::lyrics::{Lyrics, State};
use crate::model::MediaInfo;
use crate::pages::weather::sky;
use crate::pages::{clock_time, day, Action, Cx};
use crate::prayer;
use crate::ui::theme::{self, rgb, Theme};
use crate::ui::widgets::line_height;
use crate::ui::{theme::Style as Look, Rect, Ui};
use crate::weather::{degrees, look};

/// How the words of a song look.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Style {
    /// Large, and each word comes when it is sung.
    Kinetic,
    /// Words as wide as the sheet they stand on, in another colour for each line.
    Poster,
    /// The lines below each other, and the one that is sung is bright.
    Stacked,
}

impl Style {
    pub const KEYS: [&'static str; 3] = ["kinetic", "poster", "stacked"];

    /// From the settings.
    pub fn from_key(key: &str) -> Style {
        match key {
            "poster" => Style::Poster,
            "stacked" => Style::Stacked,
            _ => Style::Kinetic,
        }
    }
}

const BACK: Rgb = (0.02, 0.02, 0.028);
/// How long a word or a line takes to come.
const COMES: f64 = 0.24;
/// Sheets of a poster.
const SHEETS: [Rgb; 6] = [(1.0, 0.82, 0.25), (0.98, 0.45, 0.36), (0.48, 0.78, 1.0), (0.62, 0.9, 0.6), (0.95, 0.62, 0.86), (0.98, 0.95, 0.88)];
const INK: Rgb = (0.05, 0.05, 0.07);
/// Drawn for a screen of this size (points), and larger on a larger one.
const FOR: (f32, f32) = (1280.0, 720.0);

/// What it waits for next, to draw again.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Next {
    /// Something moves.
    Now,
    /// Look again whether something else is to be seen.
    In(Duration),
}

pub fn rtl(s: &str) -> bool {
    s.chars().any(|c| ('\u{590}'..='\u{8ff}').contains(&c))
}

/// The words of the song, when there are any, and where it is (seconds).
fn sung(cx: &Cx) -> Option<(&Lyrics, f64)> {
    let m = cx.media.as_ref()?;
    match cx.words()? {
        State::Found(l) => Some((l, m.position_now(cx.now))),
        _ => None,
    }
}

/// Something that is different when it has to be drawn again.
pub fn looks(cx: &Cx, style: Style) -> String {
    let words = sung(cx).map(|(l, pos)| {
        let i = l.line_at(pos);
        (i, i.map_or(0, |i| if style == Style::Stacked { l.sung(i, pos) } else { l.words_of(i).iter().filter(|w| w.0 <= pos).count() }))
    });
    let song = cx.media.as_ref().map(|m| (&m.title, &m.artist, m.playing, m.art.is_some(), (part(m, cx) * 300.0) as i32));
    let home = cx.places.home();
    let weather = home.and_then(|p| cx.weather.at(p, cx.time)).map(|f| (degrees(f.now), f.code, f.light));
    let next = home.and_then(|p| cx.prayer.next(p, cx.time)).map(|n| (n.which, minutes_to(cx, n.at) as i64));
    format!("{} {} {words:?} {song:?} {weather:?} {next:?}", clock_time(cx.time), day(cx.time))
}

/// When to look or draw again.
pub fn next(cx: &Cx, style: Style) -> Next {
    let Some((l, pos)) = sung(cx).filter(|_| cx.media.as_ref().is_some_and(|m| m.playing)) else { return Next::In(Duration::from_millis(500)) };
    let Some(i) = l.line_at(pos) else { return Next::In(Duration::from_millis(100)) };
    let last = if style == Style::Kinetic { l.words_of(i).iter().map(|w| w.0).filter(|at| *at <= pos).fold(l.lines[i].at, f64::max) } else { l.lines[i].at };
    if style != Style::Poster && pos - last < COMES { Next::Now } else { Next::In(Duration::from_millis(80)) }
}

fn minutes_to(cx: &Cx, at: f64) -> f64 {
    ((at - cx.time) / 60.0).ceil().max(0.0)
}

fn part(m: &MediaInfo, cx: &Cx) -> f32 {
    if m.length > 0.0 { (m.position_now(cx.now) / m.length).clamp(0.0, 1.0) as f32 } else { 0.0 }
}

/// 0 to 1: how far something that began at `at` has come.
fn come(pos: f64, at: f64) -> f32 {
    let k = ((pos - at) / COMES).clamp(0.0, 1.0) as f32;
    1.0 - (1.0 - k).powi(3)
}

/// Always dark, in the theme `look`; `behind`: the glass, and the pixel where its corner is.
pub fn draw(p: &mut Painter, look: Look, behind: Option<(&Sheet, (i32, i32))>, cx: &Cx, style: Style, (w, h): (f32, f32)) {
    let th = Theme::of(look, true);
    if !behind.is_some_and(|(g, at)| look.is_clear() && p.fill_with(&g.soft, at)) {
        p.clear((0.0, 0.0, w, h));
        p.round_rect(0.0, 0.0, w, h, 0.0, if look == Look::Matte { BACK } else { th.bg_top }, 1.0);
    }
    let u = (w / FOR.0).min(h / FOR.1).max(0.3);
    let mut ui = Ui::<Action>::new(p, &th, 1.0, None);
    let ui = &mut ui;
    let edge = 64.0 * u;
    let words = sung(cx).filter(|(l, _)| !l.lines.is_empty());
    match (&cx.media, words) {
        (Some(m), Some((l, pos))) if style == Style::Poster => {
            // the sheet at the right, everything else beside it
            let left = w * 0.34;
            poster(ui, l, pos, Rect::new(left, 0.0, w - left, h), u);
            let room = left - edge - 24.0 * u;
            clock(ui, cx, edge, 110.0 * u, 62.0 * u, room, Align::Left);
            facts(ui, cx, edge, 236.0 * u, room, u);
            song(ui, cx, m, Rect::new(edge, h - 128.0 * u, room, 64.0 * u), u);
        }
        (Some(m), Some((l, pos))) => {
            clock(ui, cx, edge, 82.0 * u, 50.0 * u, w * 0.4, Align::Left);
            let room = if th.blocks.is_some() { 278.0 } else { 250.0 } * u;
            facts(ui, cx, w - edge - room, 58.0 * u, room, u);
            let area = Rect::new(edge, 190.0 * u, w - 2.0 * edge, h - 360.0 * u);
            if style == Style::Kinetic { kinetic(ui, l, pos, area, u) } else { stacked(ui, l, pos, area, u) }
            song(ui, cx, m, Rect::new(edge, h - 128.0 * u, w - 2.0 * edge, 64.0 * u), u);
        }
        (media, _) => {
            let mid = h * if media.is_some() { 0.36 } else { 0.42 };
            clock(ui, cx, w / 2.0, mid, 170.0 * u, w - 2.0 * edge, Align::Center);
            let room = if th.blocks.is_some() { 278.0 } else { 250.0 } * u;
            facts(ui, cx, (w - room) / 2.0, mid + 218.0 * u, room, u);
            if let Some(m) = media {
                let long = (560.0 * u).min(w - 2.0 * edge);
                song(ui, cx, m, Rect::new((w - long) / 2.0, h - 128.0 * u, long, 64.0 * u), u);
            }
        }
    }
}

/// A few large, thin signs no wider than `w`, their middle at `cy`; as `Ui::label` has them, but in
/// the light letters of the font, where it has some. Returns their size.
#[allow(clippy::too_many_arguments)]
pub fn thin(p: &mut Painter, s: &str, x: f32, cy: f32, size: f32, rgb: Rgb, a: f32, w: f32, align: Align) -> f32 {
    p.thin(|p| {
        let wide = p.text_width(s, size, false);
        let size = if wide > w { size * w / wide * 0.99 } else { size };
        p.text(s, x, cy - line_height(size) / 2.0, size, false, rgb, a, None, align);
        size
    })
}

/// "10:39 PM": the letters small beside the number, on the same line. Returns the number's size.
#[allow(clippy::too_many_arguments)]
fn halved(ui: &mut Ui<Action>, number: &str, half: &str, x: f32, cy: f32, size: f32, w: f32, align: Align) -> f32 {
    const SMALL: f32 = 0.30;
    let (th, a) = (*ui.theme, ui.a);
    // (screen readers get it in one piece)
    let said = ui.p.text.said.take();
    let (size, at) = ui.p.thin(|p| {
        let long = |p: &mut Painter, size: f32| (p.text_width(number, size, false), size * 0.10, p.text_width(half, size * SMALL, false));
        let (n, gap, m) = long(p, size);
        let size = size * (w / (n + gap + m)).min(1.0) * if n + gap + m > w { 0.99 } else { 1.0 };
        let (n, gap, m) = long(p, size);
        let left = match align {
            Align::Left => x,
            Align::Right => x - n - gap - m,
            Align::Center => x - (n + gap + m) / 2.0,
        };
        p.text(number, left, cy - line_height(size) / 2.0, size, false, th.text, a, None, Align::Left);
        // (both stand on one line)
        let small = size * SMALL;
        p.text(half, left + n + gap, cy + (size - small) * 0.36 - line_height(small) / 2.0, small, false, th.dim, a, None, Align::Left);
        (size, (left, cy - size / 2.0, n + gap + m, size))
    });
    ui.p.text.said = said;
    ui.p.tell(&format!("{number} {half}"), at);
    size
}

/// The time, large and thin, its middle at `cy`, and the day below it.
fn clock(ui: &mut Ui<Action>, cx: &Cx, x: f32, cy: f32, size: f32, w: f32, align: Align) {
    let (th, time) = (*ui.theme, clock_time(cx.time));
    let size = match crate::clock::parts(&time) {
        Some((number, half)) => halved(ui, number, half, x, cy, size, w, align),
        None => thin(ui.p, &time, x, cy, size, th.text, ui.a, w, align),
    };
    let small = (size * 0.17).max(13.0);
    let date = day(cx.time);
    let small = ui.fitting(&date, small, false, w);
    ui.label(&date, x, cy + size * 0.86, small, false, th.dim, Some(w), align);
}

/// The weather and the next prayer, in lines of 44 below each other; those that are known.
fn facts(ui: &mut Ui<Action>, cx: &Cx, x: f32, y: f32, w: f32, u: f32) {
    let th = *ui.theme;
    let Some(home) = cx.places.home() else { return };
    let (mut cy, at, size) = (y, x + 48.0 * u, 15.0 * u);
    // (each on a block, a little apart, in the colour theme)
    let inner = if th.blocks.is_some() { 14.0 * u } else { 0.0 };
    let (x, w, at) = (x + inner, w - 2.0 * inner, at + inner);
    let step = if th.blocks.is_some() { 58.0 } else { 44.0 } * u;
    let on = |ui: &mut Ui<Action>, cy: f32, b: Option<theme::Block>| match b {
        Some(b) => {
            ui.p.round_rect(x - inner, cy - 24.0 * u, w + 2.0 * inner, 48.0 * u, 16.0 * u, b.fill, ui.a);
            (b.text, b.dim, b.text)
        }
        None => (th.text, th.dim, th.accents.prayer),
    };
    if let Some(f) = cx.weather.at(home, cx.time) {
        let (text, dim, _) = on(ui, cy, th.blocks.map(|b| b.water));
        sky(ui, f.code, f.light, x, cy - 15.0 * u, 30.0 * u);
        let n = ui.label(&degrees(f.now), at, cy, size, true, text, None, Align::Left);
        ui.label(look(f.code, f.light).1, at + n + 10.0 * u, cy, size * 0.86, false, dim, Some(w - 58.0 * u - n), Align::Left);
        cy += step;
    }
    if let Some(n) = cx.prayer.next(home, cx.time).filter(|_| cx.prayer.on()) {
        let (text_rgb, dim, sign) = on(ui, cy, th.blocks.map(|b| b.prayer));
        ui.p.icon(Icon::Moon, x + 3.0 * u, cy - 12.0 * u, 24.0 * u, sign, ui.a);
        let text = format!("{} {}", prayer::name(n.which), prayer::clock(home.minute(n.at)));
        let wide = ui.label(&text, at, cy, size, true, text_rgb, Some(w - 48.0 * u), Align::Left);
        let left = duration(minutes_to(cx, n.at) * 60.0);
        let room = (w - 58.0 * u - wide).max(1.0);
        let small = ui.fitting(&left, size * 0.86, false, room);
        ui.label(&left, at + wide + 10.0 * u, cy, small, false, dim, Some(room), Align::Left);
    }
}

/// The cover, the title, who it is by, and how far it is.
fn song(ui: &mut Ui<Action>, cx: &Cx, m: &MediaInfo, r: Rect, u: f32) {
    let th = *ui.theme;
    match &m.art {
        Some(a) => ui.p.image(a, r.x, r.y, r.h, 10.0 * u, ui.a),
        None => {
            ui.p.round_rect(r.x, r.y, r.h, r.h, 10.0 * u, th.control, ui.a);
            ui.p.icon(Icon::Note, r.x + r.h * 0.3, r.y + r.h * 0.3, r.h * 0.4, th.dim, ui.a);
        }
    }
    let (x, w) = (r.x + r.h + 16.0 * u, r.w - r.h - 16.0 * u);
    ui.label(&m.title, x, r.y + 13.0 * u, 14.0 * u, true, th.text, Some(w), Align::Left);
    let who = if m.artist.is_empty() { &m.app } else { &m.artist };
    ui.label(who, x, r.y + 36.0 * u, 11.5 * u, false, th.dim, Some(w), Align::Left);
    if m.length > 0.0 {
        let done = part(m, cx);
        if th.style == Look::Matte {
            // fine ticks, as wherever this theme tells how full something is
            let (y, high, apart) = (r.y + r.h - 9.0 * u, 8.0 * u, 7.0 * u);
            let n = (w / apart).floor().max(1.0);
            for i in 0..n as usize {
                let c = if i as f32 / n <= done { th.accents.music } else { th.faint };
                ui.p.round_rect(x + apart * i as f32, y, 2.0 * u, high, u, c, ui.a);
            }
        } else {
            let (y, high) = (r.y + r.h - 6.0 * u, 3.0 * u);
            ui.p.round_rect(x, y, w, high, high / 2.0, th.faint, ui.a);
            ui.p.round_rect(x, y, (w * done).max(high), high, high / 2.0, th.accents.music, ui.a);
        }
    }
}

/// A place in the song without words.
fn pause(ui: &mut Ui<Action>, r: Rect, c: Rgb, u: f32) {
    let size = 70.0 * u;
    ui.p.icon(Icon::Note, r.x + (r.w - size) / 2.0, r.y + (r.h - size) / 2.0, size, c, 0.8);
}

/// Bold text from `x` on, its middle at `cy`.
fn put(ui: &mut Ui<Action>, text: &str, x: f32, cy: f32, size: f32, c: Rgb, a: f32) {
    ui.p.text(text, x, cy - line_height(size) / 2.0, size, true, c, a, None, Align::Left);
}

/// Break words into rows that are at most `w` wide at this size: from which word to which, and how wide.
fn rows(ui: &mut Ui<Action>, words: &[(f64, &str)], size: f32, w: f32) -> Vec<(usize, usize, f32)> {
    let space = size * 0.36;
    let mut all: Vec<(usize, usize, f32)> = Vec::new();
    for (i, (_, word)) in words.iter().enumerate() {
        let wide = ui.p.text_width(word, size, true);
        match all.last_mut().filter(|r| r.2 + space + wide <= w) {
            Some(r) => (r.1, r.2) = (i + 1, r.2 + space + wide),
            None => all.push((i, i + 1, wide)),
        }
    }
    all
}

fn kinetic(ui: &mut Ui<Action>, l: &Lyrics, pos: f64, r: Rect, u: f32) {
    let th = *ui.theme;
    let words = l.line_at(pos).map(|i| l.words_of(i)).unwrap_or_default();
    if words.is_empty() {
        return pause(ui, r, th.accents.music, u);
    }
    // as large as all of the line fits
    let mut size = 86.0 * u;
    let all = loop {
        let all = rows(ui, &words, size, r.w);
        let fits = all.len() as f32 * size * 1.75 <= r.h && all.iter().all(|a| a.2 <= r.w);
        if fits || size < 14.0 * u {
            break all;
        }
        size *= 0.9;
    };
    let (step, space) = (size * 1.75, size * 0.36);
    let top = r.y + (r.h - step * all.len() as f32) / 2.0;
    let back = words.iter().any(|w| rtl(w.1));
    for (n, (from, to, wide)) in all.into_iter().enumerate() {
        let mut x = r.x + (r.w - wide) / 2.0;
        let cy = top + step * (n as f32 + 0.5);
        let order: Vec<usize> = if back { (from..to).rev().collect() } else { (from..to).collect() };
        for i in order {
            let (at, word) = words[i];
            let long = ui.p.text_width(word, size, true);
            if at <= pos {
                let k = come(pos, at);
                let newest = words.get(i + 1).is_none_or(|w| w.0 > pos);
                let c = if newest { th.accents.music } else { th.text };
                put(ui, word, x, cy + (1.0 - k) * 26.0 * u, size, c, k);
            }
            x += long + space;
        }
    }
}

/// The sheet of a poster, how solid it is, and the ink: another colour for each line in the colour
/// theme, one quiet sheet in the others.
fn sheet(th: &Theme, line: usize) -> (Rgb, f32, Rgb) {
    match th.style {
        Look::Colour => (SHEETS[line % SHEETS.len()], 1.0, INK),
        Look::Matte => (rgb(0xEDEBE6), 1.0, INK),
        Look::Glass | Look::Gradient => (th.text, 0.10, th.text),
    }
}

fn poster(ui: &mut Ui<Action>, l: &Lyrics, pos: f64, r: Rect, u: f32) {
    let i = l.line_at(pos);
    let (paper, solid, ink) = sheet(ui.theme, i.map_or(0, |i| i + 1));
    ui.p.round_rect(r.x, r.y, r.w, r.h, 0.0, paper, solid);
    let words = i.map(|i| l.words_of(i)).unwrap_or_default();
    if words.is_empty() {
        return pause(ui, r, ink, u);
    }
    let loud: Vec<(f64, String)> = words.iter().map(|w| (w.0, w.1.to_uppercase())).collect();
    let back = words.iter().any(|w| rtl(w.1));
    // rows of about as many letters each; the fewer there are, the larger they become
    let letters: usize = loud.iter().map(|w| w.1.chars().count() + 1).sum();
    let long = (letters as f32 / (letters as f32 / 9.0).sqrt().clamp(1.0, 5.0)).ceil() as usize;
    let mut all: Vec<Vec<&(f64, String)>> = vec![Vec::new()];
    let mut n = 0;
    for w in &loud {
        let more = w.1.chars().count() + 1;
        if n > 0 && n + more > long + 2 {
            all.push(Vec::new());
            n = 0;
        }
        n += more;
        if let Some(row) = all.last_mut() {
            row.push(w);
        }
    }
    let pad = 56.0 * u;
    let room = (r.w - 2.0 * pad, r.h - 2.0 * pad);
    let sizes: Vec<f32> = all.iter().map(|row| {
        let text = row.iter().map(|w| w.1.as_str()).collect::<Vec<_>>().join(" ");
        (100.0 * room.0 / ui.p.text_width(&text, 100.0, true).max(1.0)).min(190.0 * u)
    }).collect();
    // (a letter is about 1.4 of its size high here, points being larger than pixels)
    let k = (room.1 / sizes.iter().map(|s| s * 1.42).sum::<f32>()).min(1.0);
    let mut y = r.y + (r.h - sizes.iter().map(|s| s * k * 1.42).sum::<f32>()) / 2.0;
    for (row, size) in all.iter().zip(sizes) {
        let size = size * k;
        let cy = y + size * 0.71;
        let space = ui.p.text_width("n n", size, true) - 2.0 * ui.p.text_width("n", size, true);
        let wide: Vec<f32> = row.iter().map(|w| ui.p.text_width(&w.1, size, true)).collect();
        let mut x = r.x + pad;
        if back {
            x = r.x + r.w - pad - wide.iter().sum::<f32>() - space * (row.len() - 1) as f32;
        }
        let order: Vec<usize> = if back { (0..row.len()).rev().collect() } else { (0..row.len()).collect() };
        for j in order {
            put(ui, &row[j].1, x, cy, size, ink, if row[j].0 <= pos { 1.0 } else { 0.28 });
            x += wide[j] + space;
        }
        y += size * 1.42;
    }
}

fn stacked(ui: &mut Ui<Action>, l: &Lyrics, pos: f64, r: Rect, u: f32) {
    let th = *ui.theme;
    let now = l.line_at(pos);
    let step = 62.0 * u;
    // the lines move up when a new one begins
    let k = now.map_or(1.0, |i| come(pos, l.lines[i].at));
    let mid = r.y + r.h * 0.42 + step * (1.0 - k);
    let first = now.map_or(-1, |i| i as isize);
    for d in -3..=4isize {
        let cy = mid + step * d as f32;
        let Some(line) = usize::try_from(first + d).ok().and_then(|i| l.lines.get(i)) else { continue };
        if cy < r.y - step * 0.3 || cy > r.y + r.h + step * 0.3 {
            continue;
        }
        let here = d == 0 && now.is_some();
        let a = if here { 1.0 } else { (0.62 - 0.13 * d.unsigned_abs() as f32).max(0.1) };
        if line.text.is_empty() {
            ui.p.icon(Icon::Note, r.x + r.w / 2.0 - 14.0 * u, cy - 14.0 * u, 28.0 * u, if here { th.accents.music } else { th.dim }, a);
            continue;
        }
        let size = ui.fitting(&line.text, if here { 34.0 } else { 25.0 } * u, true, r.w);
        let wide = ui.p.text_width(&line.text, size, true).min(r.w);
        let x = r.x + (r.w - wide) / 2.0;
        put(ui, &line.text, x, cy, size, if here { th.dim } else { th.text }, a);
        if here {
            let sung = l.sung(first as usize, pos);
            let part = if rtl(&line.text) { &line.text[..] } else { &line.text[..sung] };
            put(ui, part, x, cy, size, th.text, 1.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use tiny_skia::Pixmap;

    use std::time::Instant;

    use super::*;
    use crate::draw::TextEngine;
    use crate::lyrics::Answer;

    /// 25 Dec 2026, a song at this second.
    fn with_song(now: Instant, pos: f64) -> Cx {
        let time = 1_798_230_600.0;
        let mut cx = crate::widgets::tests::busy(now, time);
        cx.lyrics.on = true;
        if let Some(m) = &mut cx.media {
            m.position = pos;
        }
        let Some(song) = cx.lyrics.due(cx.media.as_ref()) else { panic!("asks for the words") };
        let text = "[00:10.00]The first line\n[01:08.00]<01:08.00>Every <01:09.00>word <01:10.00>comes <01:11.00>in time\n[01:40.00]\n[02:00.00]And this is a much longer line, as some songs have them, with many words\n[02:20.00]The last one";
        cx.lyrics.answer(Answer(song, Ok(Lyrics::parse(text))));
        cx
    }

    #[test]
    fn it_wakes_when_something_changes() {
        let now = Instant::now();
        let cx = with_song(now, 69.1);
        assert_eq!(next(&cx, Style::Kinetic), Next::Now, "a word has just come");
        assert_ne!(next(&cx, Style::Stacked), Next::Now, "the line has been there");
        let (a, b, c) = (looks(&with_song(now, 69.5), Style::Kinetic), looks(&with_song(now, 69.52), Style::Kinetic), looks(&with_song(now, 70.1), Style::Kinetic));
        assert_eq!(a, b);
        assert_ne!(a, c, "one word more");
        let quiet = Cx::new(now, 0.0);
        assert_eq!(next(&quiet, Style::Poster), Next::In(Duration::from_millis(500)));
        for k in Style::KEYS {
            assert_eq!(format!("{:?}", Style::from_key(k)).to_lowercase(), k);
        }
    }

    /// Words can be read in every theme: over a white wallpaper, on the blocks and on the posters.
    #[test]
    fn can_be_read_in_every_theme() {
        use crate::search::view::contrast;
        let over = |a: Rgb, k: f32, b: Rgb| (a.0 * k + b.0 * (1.0 - k), a.1 * k + b.1 * (1.0 - k), a.2 * k + b.2 * (1.0 - k));
        for look in Look::ALL {
            let th = Theme::of(look, true);
            let backs = match look {
                Look::Glass | Look::Gradient => crate::glass::PLAIN.map(|c| crate::glass::over_plain(c, &th)).to_vec(),
                Look::Matte => vec![BACK],
                Look::Colour => vec![th.bg_top],
            };
            for back in backs {
                for c in [th.text, th.dim, th.accents.music, th.accents.prayer] {
                    assert!(contrast(c, back) >= 4.5, "{look:?}: {}", contrast(c, back));
                }
                for line in 0..SHEETS.len() {
                    let (paper, solid, ink) = sheet(&th, line);
                    assert!(contrast(ink, over(paper, solid, back)) >= 4.5, "{look:?} poster {line}: {}", contrast(ink, over(paper, solid, back)));
                }
            }
        }
    }

    /// UI_GALLERY=/some/folder cargo test standby_gallery -- --ignored
    #[test]
    #[ignore]
    fn standby_gallery() {
        let Some(dir) = std::env::var_os("UI_GALLERY").map(std::path::PathBuf::from) else { return };
        let (now, mut text) = (Instant::now(), TextEngine::new());
        let mut save = |look: Look, name: &str, cx: &Cx, style: Style, (w, h): (u32, u32)| {
            let mut pm = Pixmap::new(w, h).unwrap();
            let th = Theme::of(look, true);
            let part = crate::capture::Area { x: 0, y: 0, w: w as i32, h: h as i32 };
            let behind = crate::capture::select::behind(&crate::settings_window::paper(&mut text, w, h, true), part, crate::glass::SOFT).and_then(|b| crate::glass::flat(&b, &th));
            let t = Instant::now();
            draw(&mut Painter::new(pm.as_mut(), 1.0, &mut text), look, behind.as_ref().map(|b| (b, (0, 0))), cx, style, (w as f32, h as f32));
            println!("{name}: {:.1} ms", t.elapsed().as_secs_f64() * 1000.0);
            image::save_buffer(dir.join(format!("standby-{look:?}-{name}.png")), pm.data(), w, h, image::ColorType::Rgba8).unwrap();
        };
        for look in Look::ALL {
            let mut quiet = crate::widgets::tests::busy(now, 1_798_230_600.0);
            save(look, "song", &quiet, Style::Kinetic, (1366, 768));
            quiet.media = None;
            save(look, "quiet", &quiet, Style::Kinetic, (1366, 768));
            save(look, "upright", &quiet, Style::Kinetic, (768, 1366));
            for (style, name) in [(Style::Kinetic, "kinetic"), (Style::Poster, "poster"), (Style::Stacked, "stacked")] {
                save(look, name, &with_song(now, 70.5), style, (1366, 768));
                save(look, &format!("{name}-long"), &with_song(now, 124.0), style, (1366, 768));
                save(look, &format!("{name}-pause"), &with_song(now, 105.0), style, (1920, 1080));
            }
        }
    }
}
