//! What is playing: cover, title, progress and the controls.

use std::sync::Arc;
use std::time::{Duration, Instant};

use tiny_skia::Pixmap;

use super::cassette::{self, Cassette};
use super::{empty, Action, Cx, Outcome, Page, PageId, PAGE};
use crate::draw::{mmss, Align, Icon, Painter, Rgb, TextEngine};
use crate::i18n::t;
use crate::lyrics::{Lyrics, State};
use crate::model::{MediaCmd, MediaInfo};
use crate::ui::theme::rgb;
use crate::ui::{Axis, Rect, Ui};

const COVER: f32 = 132.0;
/// The record, across, and the round cover in its middle.
const RECORD: f32 = 182.0;
const LABEL: f32 = 83.0;
/// The label's picture, with an empty rim: that makes its edge soft.
const OUTER: f32 = LABEL + 3.0;
/// The grooves were measured on a record 133 across.
const GROOVE: f32 = RECORD / 133.0;
const SHINE: Rgb = (1.0, 1.0, 1.0);
/// Seconds for one turn.
const TURN: f32 = 9.0;
/// With a cassette and the song's words at its right.
const WIDE: (f32, f32) = (805.0, 247.0);
const WORDS: f32 = 226.0;
const LINES: usize = 5;

#[derive(Default)]
pub struct Music {
    /// Where the handle is held (0 to 1), and in which song.
    held: Option<(f32, String, String)>,
    record: Option<Record>,
    /// How far the record has turned (degrees), and when it was last drawn turning.
    angle: f32,
    turning: Option<Instant>,
    cassette: Cassette,
    shown: Shown,
}

/// What a frame shows of the parts that change now and then, to paint them only when they do.
#[derive(Default, PartialEq)]
struct Shown {
    /// The two times and the blocks.
    row: Option<(String, String, u32)>,
    /// The line of the words, and how much of it has been sung.
    words: Option<(Option<usize>, usize)>,
    /// The step the wave is at.
    wave: i64,
    /// The step the tape on the reels is at.
    wound: u32,
}

impl Shown {
    fn of(cx: &Cx, m: &MediaInfo, pos: f64) -> Shown {
        let row = (m.length > 0.0).then(|| (mmss(pos), mmss(m.length - pos), cassette::filled(pos, m.length)));
        let words = match cx.words() {
            Some(State::Found(l)) => {
                let i = l.line_at(pos);
                Some((i, i.map_or(0, |i| l.sung(i, pos))))
            }
            _ => None,
        };
        let wound = if m.length > 0.0 { cassette::wound((pos / m.length) as f32).0 } else { 0 };
        Shown { row, words, wave: (m.position_now(cx.now) * WAVES).floor() as i64, wound }
    }
}

/// The light on the grooves is seen twice, at opposite sides. Its picture is so wide...
const GLEAM: f32 = 64.0;

/// ... and its middle is there, seen from the record's, when that has turned so far.
fn gleam(turned: f32) -> (f32, f32) {
    let (s, c) = (310.0 + turned).to_radians().sin_cos();
    (71.0 * s, -71.0 * c)
}

/// So often in a second the wave goes on: it moves by about a point.
const WAVES: f64 = 7.5;

/// The record as pictures, for one size and cover: the disc, which looks the same however far it has
/// turned, and its label. Only that and the shine turn, which is a fifth of the work.
struct Record {
    disc: Pixmap,
    label: Pixmap,
    shine: Pixmap,
    art: Option<Arc<Pixmap>>,
}

impl Record {
    fn draw(px: u32, art: Option<Arc<Pixmap>>, text: &mut TextEngine) -> Option<Record> {
        let mut disc = Pixmap::new(px, px)?;
        let scale = px as f32 / RECORD;
        let mut p = Painter::new(disc.as_mut(), scale, text);
        let (c, k) = (RECORD / 2.0, GROOVE);
        p.circle(c, c, c - 0.5, rgb(0x494A50), 1.0);
        p.circle(c, c, c - 0.5 - k, rgb(0x2B2C32), 1.0);
        for r in [62.0, 58.0, 54.0, 50.0, 46.0, 42.0, 38.0, 34.0] {
            p.arc(c, c, r * k, 0.0, 360.0, 0.8 * k, SHINE, 0.075);
        }
        let side = (OUTER * scale).round().max(1.0);
        let mut label = Pixmap::new(side as u32, side as u32)?;
        let mut p = Painter::new(label.as_mut(), side / OUTER, text);
        let c = OUTER / 2.0;
        match &art {
            Some(img) => p.image(img, c - LABEL / 2.0, c - LABEL / 2.0, LABEL, LABEL / 2.0, 1.0),
            None => {
                p.circle(c, c, LABEL / 2.0, rgb(0x494A50), 1.0);
                p.icon(Icon::Note, c - 20.0, c - 20.0, 40.0, rgb(0xC9CCD4), 1.0);
            }
        }
        let side = (GLEAM * scale).round().max(1.0);
        let mut shine = Pixmap::new(side as u32, side as u32)?;
        let mut p = Painter::new(shine.as_mut(), side / GLEAM, text);
        // (the record's middle, seen from the middle of this picture)
        let (x, y) = gleam(180.0);
        for (r, from, sweep) in [(60.0, 290.0, 40.0), (53.0, 292.0, 34.0), (46.0, 295.0, 30.0)] {
            p.arc(GLEAM / 2.0 + x, GLEAM / 2.0 + y, r * GROOVE, from, sweep, GROOVE, SHINE, 0.3);
        }
        Some(Record { disc, label, shine, art })
    }

    fn fits(&self, px: u32, art: &Option<Arc<Pixmap>>) -> bool {
        self.disc.width() == px
            && match (&self.art, art) {
                (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                (None, None) => true,
                _ => false,
            }
    }
}

/// Where things are on the page.
struct Places {
    /// The left end of the texts, and the top of the plain cover.
    left: f32,
    top: f32,
    /// The middle of the record.
    record: (f32, f32),
}

fn places(cx: &Cx, area: Rect) -> Places {
    let left = area.x + if cx.vinyl { RECORD } else { COVER + 24.0 };
    // 16 from the notch's left and top edges, the top one 44 from the page's own; nearer where there
    // is less room at the side: the title is to have some air, too. Below the row of pages, if there is one
    let side = if cx.side < 40.0 { 13.0 } else { 16.0 };
    let half = RECORD / 2.0;
    Places { left, top: area.y + (area.h - COVER) / 2.0, record: (area.x + side - cx.side + half, area.y + if cx.tabs { 0.0 } else { 16.0 - 44.0 } + half) }
}

/// The cassette, and what is at its right: the texts and, perhaps, the words.
struct Parts {
    tape: Rect,
    left: Rect,
    words: Option<Rect>,
}

fn parts(cx: &Cx, area: Rect) -> Parts {
    let tape = Rect::new(area.x - 8.0, area.y + (area.h - cassette::SIZE.1) / 2.0, cassette::SIZE.0, cassette::SIZE.1);
    let x = tape.x + tape.w + 22.0;
    let words = cx.lyrics.on.then(|| Rect::new(area.x + area.w - WORDS, area.y, WORDS, area.h));
    let right = words.map_or(area.x + area.w, |w| w.x - 20.0);
    Parts { tape, left: Rect::new(x, tape.y, right - x, tape.h), words }
}

/// The song's words on a line: what has been sung is bright.
fn line(ui: &mut Ui<Action>, l: &Lyrics, i: usize, pos: f64, x: f32, cy: f32, size: f32, w: f32) {
    let th = *ui.theme;
    let (text, sung) = (&l.lines[i].text, l.sung(i, pos));
    let rtl = text.chars().any(|c| ('\u{590}'..='\u{8ff}').contains(&c));
    if sung >= text.len() || rtl || ui.p.text_width(text, size, true) > w {
        ui.label(text, x, cy, size, true, th.text, Some(w), Align::Left);
        return;
    }
    ui.label(text, x, cy, size, true, th.dim, Some(w), Align::Left);
    ui.label(&text[..sung], x, cy, size, true, th.text, Some(w), Align::Left);
}

/// What there is to say when there are no words.
fn no_words(s: Option<&State>) -> &'static str {
    match s {
        Some(State::Busy) => t("lyrics.busy"),
        Some(State::Failed(_)) => t("lyrics.failed"),
        _ => t("lyrics.none"),
    }
}

impl Music {
    /// Seconds since the last frame, while it plays.
    fn passed(&mut self, m: &MediaInfo, now: Instant) -> f32 {
        let since = self.turning.filter(|_| m.playing).map_or(0.0, |t| now.saturating_duration_since(t).as_secs_f32());
        self.turning = m.playing.then_some(now);
        since.min(1.0)
    }

    fn draw_cassette(&mut self, ui: &mut Ui<Action>, cx: &Cx, m: &MediaInfo, area: Rect) {
        let th = *ui.theme;
        let at = parts(cx, area);
        let part = if m.length > 0.0 { (self.place(cx, m) / m.length) as f32 } else { 0.0 };
        self.cassette.draw(ui, m, part, at.tape);
        let r = at.left;
        ui.label(&m.title, r.x, r.y + 12.0, 13.0, true, th.text, Some(r.w), Align::Left);
        ui.label(&artist(m), r.x, r.y + 34.0, 10.0, false, th.dim, Some(r.w), Align::Left);
        let sound = cx.volume.filter(|_| at.words.is_none());
        let w = if sound.is_some() { r.w - 118.0 } else { r.w };
        Cassette::keys(ui, m, r.x, r.y + 98.0, w);
        if let Some(v) = sound {
            volume(ui, v, r.x + r.w, r.y + 116.0);
        }
        let Some(r) = at.words else { return };
        ui.divider(r.x - 10.0, r.y + 10.0, r.h - 20.0);
        if !matches!(cx.words(), Some(State::Found(_))) {
            ui.p.text_block(no_words(cx.words()), r.x + 6.0, r.y + r.h / 2.0 - 16.0, r.w - 8.0, 3, 9.5, false, th.dim, ui.a);
        }
    }

    /// The reels, the times and the words.
    fn move_cassette(&mut self, ui: &mut Ui<Action>, cx: &Cx, m: &MediaInfo, area: Rect) {
        let th = *ui.theme;
        let at = parts(cx, area);
        let pos = self.place(cx, m);
        let part = if m.length > 0.0 { (pos / m.length) as f32 } else { 0.0 };
        let passed = self.passed(m, cx.now);
        self.cassette.turn(ui, part, passed, at.tape);
        let r = at.left;
        if m.length > 0.0 {
            // on a light background the cover's colour would be too pale
            let c = if th.text.0 > 0.5 { self.cassette.colour(Some(m)) } else { th.accents.music };
            Cassette::blocks(ui, Rect::new(r.x, r.y + 54.0, r.w, 12.0), pos, m.length, c, m.can_seek);
        }
        let (Some(r), Some(State::Found(l))) = (at.words, cx.words()) else { return };
        let current = l.line_at(pos);
        let first = current.unwrap_or(0) as isize - 1;
        for k in 0..LINES as isize {
            let Some(i) = usize::try_from(first + k).ok().filter(|i| *i < l.lines.len()) else { continue };
            let cy = r.y + 24.0 + 32.0 * k as f32;
            if current == Some(i) {
                line(ui, l, i, pos, r.x + 6.0, cy, 11.0, r.w - 8.0);
            } else {
                ui.label(&l.lines[i].text, r.x + 6.0, cy, 9.5, false, th.dim, Some(r.w - 8.0), Align::Left);
            }
        }
    }

    /// The place the handle is held at, if that was in this song.
    fn held(&self, m: &MediaInfo) -> Option<f32> {
        self.held.as_ref().filter(|(_, title, artist)| m.can_seek && *title == m.title && *artist == m.artist).map(|h| h.0)
    }

    /// Seconds into the song: where the handle is held, else where it plays.
    fn place(&self, cx: &Cx, m: &MediaInfo) -> f64 {
        self.held(m).map_or(m.position_now(cx.now), |f| f as f64 * m.length)
    }

    /// The part of it that stands still.
    fn draw_disc(&mut self, ui: &mut Ui<Action>, m: &MediaInfo, (cx, cy): (f32, f32)) {
        let px = (RECORD * ui.p.scale).round().max(1.0) as u32;
        if !self.record.as_ref().is_some_and(|r| r.fits(px, &m.art)) {
            self.record = Record::draw(px, m.art.clone(), ui.p.text);
        }
        if let Some(r) = &self.record {
            ui.p.turned(&r.disc, cx, cy, RECORD, 0.0, ui.a);
        }
    }

    fn turn_record(&mut self, ui: &mut Ui<Action>, m: &MediaInfo, now: Instant, at: (f32, f32)) {
        self.angle = (self.angle + self.passed(m, now) * 360.0 / TURN) % 360.0;
        if let Some(r) = &self.record {
            for turned in [self.angle, self.angle + 180.0] {
                let (x, y) = gleam(turned);
                ui.p.turned(&r.shine, at.0 + x, at.1 + y, GLEAM, turned, ui.a);
            }
            ui.p.turned(&r.label, at.0, at.1, OUTER, self.angle, ui.a);
        }
    }
}

impl Page for Music {
    fn id(&self) -> PageId {
        PageId::Music
    }

    fn size(&self, cx: &Cx) -> (f32, f32) {
        if cx.cassette && cx.lyrics.on && cx.media.is_some() { WIDE } else { PAGE }
    }

    fn largest(&self, _cx: &Cx) -> (f32, f32) {
        WIDE
    }

    fn tint(&mut self, cx: &Cx) -> Option<Rgb> {
        (cx.cassette && cx.media.is_some()).then(|| self.cassette.colour(cx.media.as_ref()))
    }

    fn draw(&mut self, ui: &mut Ui<Action>, cx: &Cx, area: Rect) {
        let accent = ui.theme.accents.music;
        let Some(m) = &cx.media else {
            empty(ui, area, Icon::Note, accent, t("music.none"), t("music.none_hint"));
            return;
        };
        if cx.cassette {
            self.draw_cassette(ui, cx, m, area);
            if !cx.only_still {
                self.draw_moving(ui, cx, area);
            }
            return;
        }
        let (text, dim) = (ui.theme.text, ui.theme.dim);
        let at = places(cx, area);
        let top = at.top;
        match &m.art {
            _ if cx.vinyl => self.draw_disc(ui, m, at.record),
            Some(img) => ui.p.image(img, area.x, top, COVER, 18.0, ui.a),
            None => {
                ui.face(Rect::new(area.x, top, COVER, COVER), 18.0, false, 1.0);
                ui.p.icon(Icon::Note, area.x + COVER / 2.0 - 28.0, top + COVER / 2.0 - 28.0, 56.0, dim, ui.a);
            }
        }
        let (l, r) = (at.left, area.x + area.w);
        ui.label(&m.title, l, top + 16.0, 14.0, true, text, Some(r - l), Align::Left);
        ui.label(&artist(m), l, top + 41.0, 10.5, false, dim, Some(r - l), Align::Left);
        let (mid, cy) = ((l + r) / 2.0, top + 112.0);
        let play = if m.playing { (Icon::Pause, t("music.pause")) } else { (Icon::Play, t("music.play")) };
        ui.icon_button(Icon::Previous, mid - 58.0, cy, 36.0, None, t("music.previous"), m.can_prev.then_some(Action::Media(MediaCmd::Previous)));
        let main = ui.block(accent).map(|b| b.fill);
        ui.icon_button(play.0, mid, cy, 44.0, main, play.1, Some(Action::Media(MediaCmd::PlayPause)));
        ui.icon_button(Icon::Next, mid + 58.0, cy, 36.0, None, t("music.next"), m.can_next.then_some(Action::Media(MediaCmd::Next)));
        if let Some(v) = cx.volume {
            volume(ui, v, r, cy);
        }
        if !cx.only_still {
            self.draw_moving(ui, cx, area);
        }
    }

    fn apart(&self) -> bool {
        true
    }

    fn behind(&self, cx: &Cx) -> u32 {
        let part = cx.media.as_ref().filter(|m| cx.cassette && m.length > 0.0).map_or(0.0, |m| self.place(cx, m) / m.length);
        cassette::wound(part as f32).0
    }

    /// The record, the row with the times and the wave, and the words.
    fn draw_moving(&mut self, ui: &mut Ui<Action>, cx: &Cx, area: Rect) {
        let Some(m) = &cx.media else { return };
        let pos = self.place(cx, m);
        self.shown = Shown::of(cx, m, pos);
        if cx.cassette {
            return self.move_cassette(ui, cx, m, area);
        }
        let at = places(cx, area);
        if cx.vinyl {
            self.turn_record(ui, m, cx.now, at.record);
        }
        let (l, r, top, text) = (at.left, area.x + area.w, at.top, ui.theme.text);
        let cy = top + 71.0;
        if m.length > 0.0 {
            // (the wave and the handle as they were at the last step)
            let step = |t: f64| (t * WAVES).floor() / WAVES;
            let now = step(m.position_now(cx.now));
            ui.label(&mmss(pos), l, cy, 9.0, false, text, None, Align::Left);
            ui.label(&format!("-{}", mmss(m.length - pos)), r, cy, 9.0, false, text, None, Align::Right);
            let bar = Rect::new(l + 48.0, cy - 8.0, r - l - 104.0, 16.0);
            let seek: Option<Box<dyn Fn(f32) -> Action>> = if m.can_seek { Some(Box::new(Action::Seek)) } else { None };
            let at = if self.held(m).is_some() { pos } else { step(pos) };
            ui.progress_wave(bar, (at / m.length) as f32, -(now * 2.0 % std::f64::consts::TAU) as f32, text, t("music.progress"), seek);
        }
        // one line of the song's words, when there are any
        if let Some(State::Found(words)) = cx.words() {
            if let Some(i) = words.line_at(pos) {
                line(ui, words, i, pos, l, top + 146.0, 9.5, r - l);
            }
        }
    }

    fn act(&mut self, a: Action, cx: &mut Cx) -> Option<Outcome> {
        match a {
            Action::Media(c) => Some(Outcome::Media(c)),
            Action::Seek(f) => {
                self.held = cx.media.as_ref().map(|m| (f, m.title.clone(), m.artist.clone()));
                None
            }
            a => super::set_volume(a, cx),
        }
    }

    fn let_go(&mut self, done: bool, cx: &mut Cx) -> Option<Outcome> {
        let to = cx.media.as_ref().and_then(|m| self.held(m));
        self.held = None;
        let (to, m) = (to.filter(|_| done)?, cx.media.as_mut()?);
        // it is there at once; the player tells later where it really is
        m.position = to as f64 * m.length;
        m.position_at = cx.now;
        Some(Outcome::Media(MediaCmd::Seek(m.position)))
    }

    fn header_from(&self, cx: &Cx) -> Option<f32> {
        (cx.vinyl && !cx.cassette && cx.media.is_some()).then_some(44.0 + RECORD)
    }

    fn moving_parts(&self, cx: &Cx, area: Rect) -> Vec<Rect> {
        if cx.cassette {
            let p = parts(cx, area);
            let more = |r: Rect, by: f32| Rect::new(r.x - by, r.y - by, r.w + 2.0 * by, r.h + 2.0 * by);
            let row = Rect::new(p.left.x - 2.0, p.left.y + 52.0, p.left.w + 4.0, 34.0);
            let next = cx.media.as_ref().map(|m| Shown::of(cx, m, self.place(cx, m)));
            let (times, words, wound) = next.map_or((true, true, true), |n| (n.row != self.shown.row, n.words != self.shown.words, n.wound != self.shown.wound));
            // (the reels are higher than their hubs)
            let reels = if wound { cassette::window(p.tape) } else { more(cassette::hubs(p.tape), 1.0) };
            return [Some(reels), times.then_some(row), p.words.filter(|_| words)].into_iter().flatten().collect();
        }
        // the row with the times and the wave, and the record
        let at = places(cx, area);
        let next = cx.media.as_ref().map(|m| Shown::of(cx, m, self.place(cx, m)));
        let mut parts = Vec::new();
        if next.as_ref().is_none_or(|n| n.wave != self.shown.wave || n.row != self.shown.row) {
            parts.push(Rect::new(at.left - 2.0, at.top + 61.0, area.x + area.w - at.left + 4.0, 20.0));
        }
        if cx.vinyl {
            let half = RECORD / 2.0 + 1.0;
            parts.push(Rect::new(at.record.0 - half, at.record.1 - half, 2.0 * half, 2.0 * half));
        }
        // (the words only when they go on)
        if next.is_some_and(|n| n.words.is_some() && n.words != self.shown.words) {
            parts.push(Rect::new(at.left - 2.0, at.top + 134.0, area.x + area.w - at.left + 4.0, 24.0));
        }
        parts
    }

    fn frame_every(&self, cx: &Cx) -> Option<Duration> {
        let moves = cx.media.as_ref().is_some_and(|m| m.playing && (cx.vinyl || cx.cassette || m.length > 0.0));
        moves.then_some(Duration::from_millis(1000 / 15))
    }
}

/// Who plays it, else the program.
fn artist(m: &MediaInfo) -> String {
    if m.artist.is_empty() { capitalize(&m.app) } else { m.artist.clone() }
}

/// The volume with its right end at `r`.
fn volume(ui: &mut Ui<Action>, (level, muted): (f32, bool), r: f32, cy: f32) {
    let text = ui.theme.text;
    let name = if muted { t("music.unmute") } else { t("music.mute") };
    ui.icon_button(Icon::speaker(level as f64 * 100.0, muted), r - 92.0, cy, 28.0, None, name, Some(Action::Mute(!muted)));
    let shown = if muted { 0.0 } else { level };
    ui.slider(Rect::new(r - 72.0, cy - 3.0, 72.0, 6.0), Axis::Horizontal, shown, None, text, t("music.volume"), Action::Volume);
}

fn capitalize(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + &c.as_str().to_lowercase(),
        None => String::new(),
    }
}
