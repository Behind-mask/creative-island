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
use crate::ui::{Rect, Ui};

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
/// On glass, with the song's words beside it: the cover, and how wide the words are.
const SMALL: f32 = 88.0;
const VERSE: f32 = 288.0;

#[derive(Default)]
pub struct Music {
    /// Where the handle is held (0 to 1), and in which song.
    held: Option<(f32, String, String)>,
    record: Option<Record>,
    /// How far the record has turned (degrees), and the wave gone on.
    angle: f32,
    wave: f32,
    /// How fast they go, from 0 (at rest) to 1, and when they were last drawn.
    pace: f32,
    moved: Option<Instant>,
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
        Shown { row, words, wound }
    }
}

/// The light on the grooves is seen twice, at opposite sides. Its picture is so wide...
const GLEAM: f32 = 64.0;

/// ... and its middle is there, seen from the record's, when that has turned so far.
fn gleam(turned: f32) -> (f32, f32) {
    let (s, c) = (310.0 + turned).to_radians().sin_cos();
    (71.0 * s, -71.0 * c)
}

/// How far the wave goes on in a second (radians).
const FLOWS: f32 = 2.0;
/// The record and the wave get going, and come to rest, in so many seconds.
const EASES: f32 = 0.4;
/// Not drawn for so long: they go on from where they were, as if they had stood still.
const AWAY: Duration = Duration::from_millis(200);
/// The wave goes on with every picture of a usual screen. The record and the tape have every other one:
/// they are so much larger that all of them would take a tenth of a processor's core.
const WAVE: Duration = Duration::from_millis(16);
const RECORDS: Duration = Duration::from_millis(33);
/// With the battery saver on, and on Linux, where the screen's rhythm is not known.
const RARER: Duration = Duration::from_millis(1000 / 15);
/// Nothing glides, but the times and the song's words go on.
const STILL: Duration = Duration::from_millis(250);

/// The light's lines: how far from the middle, from where on (degrees from the top), and how long.
const LINES_OF_LIGHT: [(f32, f32, f32); 3] = [(60.0, 290.0, 40.0), (53.0, 292.0, 34.0), (46.0, 295.0, 30.0)];

/// What the light covers, seen from the record's middle, when that has turned so far.
fn lit(turned: f32) -> Rect {
    let (inner, outer) = (46.0 * GROOVE - 2.0, 60.0 * GROOVE + 2.0);
    let (from, to) = (289.0 + turned, 331.0 + turned);
    // its corners, and where it is furthest up, down, left or right
    let furthest = (0..4).map(|i| 90.0 * i as f32).map(|a| a + ((from - a) / 360.0).ceil() * 360.0).filter(|a| *a < to).map(|a| (outer, a));
    let all = [(inner, from), (inner, to), (outer, from), (outer, to)].into_iter().chain(furthest).map(|(r, a)| {
        let (s, c) = a.to_radians().sin_cos();
        Rect::new(r * s, -r * c, 0.0, 0.0)
    });
    all.reduce(|a, b| a.union(b)).unwrap_or(Rect::new(0.0, 0.0, 0.0, 0.0))
}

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
        for (r, from, sweep) in LINES_OF_LIGHT {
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
    /// The middles of the row with the times and of the keys, and where the player ends.
    row: f32,
    keys: f32,
    right: f32,
}

/// On glass the words have their own side, if there are to be any.
fn beside(cx: &Cx) -> bool {
    cx.glass && !cx.vinyl && !cx.cassette && cx.lyrics.on && cx.media.is_some()
}

fn verse(area: Rect) -> Rect {
    Rect::new(area.x + area.w - VERSE, area.y, VERSE, area.h)
}

fn places(cx: &Cx, area: Rect) -> Places {
    if beside(cx) {
        return Places { left: area.x, top: area.y + 7.0, record: (0.0, 0.0), row: area.y + 119.0, keys: area.y + 155.0, right: verse(area).x - 30.0 };
    }
    let left = area.x + if cx.vinyl { RECORD } else { COVER + 24.0 };
    // 16 from the notch's left and top edges, the top one 44 from the page's own; nearer where there
    // is less room at the side: the title is to have some air, too. Below the row of pages, if there is one
    let side = if cx.side < 40.0 { 13.0 } else { 16.0 };
    let half = RECORD / 2.0;
    let top = area.y + (area.h - COVER) / 2.0;
    Places { left, top, row: top + 71.0, keys: top + 112.0, right: area.x + area.w, record: (area.x + side - cx.side + half, area.y + if cx.tabs { 0.0 } else { 16.0 - 44.0 } + half) }
}

/// Where the song's progress is, between its two times.
fn bar(at: &Places) -> Rect {
    Rect::new(at.left + 48.0, at.row - 8.0, at.right - at.left - 104.0, 16.0)
}

/// `r` with so much more around it.
fn more(r: Rect, by: f32) -> Rect {
    Rect::new(r.x - by, r.y - by, r.w + 2.0 * by, r.h + 2.0 * by)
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
    /// Seconds of movement since the last frame, and how fast it goes now. When the song pauses, or goes
    /// on, it gets slower or faster little by little.
    fn ahead(&self, cx: &Cx, m: &MediaInfo) -> (f32, f32) {
        let to = if m.playing && !cx.calm { 1.0 } else { 0.0 };
        let since = self.moved.map(|t| cx.now.saturating_duration_since(t)).filter(|d| *d < AWAY);
        let Some(since) = since.filter(|_| !cx.calm) else { return (0.0, 0.0) };
        let (since, before) = (since.as_secs_f32(), self.pace);
        let pace = to + (before - to).signum() * ((before - to).abs() - since / EASES).max(0.0);
        // (gently at both ends)
        let soft = |p: f32| p * p * (3.0 - 2.0 * p);
        (since * (soft(before) + soft(pace)) / 2.0, pace)
    }

    /// The same, and this is the next frame.
    fn passed(&mut self, cx: &Cx, m: &MediaInfo) -> f32 {
        let (passed, pace) = self.ahead(cx, m);
        (self.pace, self.moved) = (pace, Some(cx.now));
        passed
    }

    /// How far the record has turned after so many seconds more.
    fn turned(&self, passed: f32) -> f32 {
        (self.angle + passed * 360.0 / TURN) % 360.0
    }

    /// What of the record is another with the next frame: the label, and the light where it was and
    /// where it will be.
    fn turning_parts(&self, cx: &Cx, m: &MediaInfo, (x, y): (f32, f32)) -> Vec<Rect> {
        let next = self.turned(self.ahead(cx, m).0);
        let light = |by: f32| {
            let r = lit(self.angle + by).union(lit(next + by));
            Rect::new(x + r.x, y + r.y, r.w, r.h)
        };
        let label = OUTER / 2.0 + 1.0;
        vec![Rect::new(x - label, y - label, 2.0 * label, 2.0 * label), light(0.0), light(180.0)]
    }

    fn draw_cassette(&mut self, ui: &mut Ui<Action>, cx: &Cx, m: &MediaInfo, area: Rect) {
        let th = *ui.theme;
        let at = parts(cx, area);
        let part = if m.length > 0.0 { (self.place(cx, m) / m.length) as f32 } else { 0.0 };
        self.cassette.draw(ui, m, part, at.tape);
        let r = at.left;
        ui.label(&m.title, r.x, r.y + 12.0, 13.0, true, th.text, Some(r.w), Align::Left);
        ui.label(&artist(m), r.x, r.y + 34.0, 10.0, false, th.dim, Some(r.w), Align::Left);
        Cassette::keys(ui, m, r.x, r.y + 98.0, r.w);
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
        let passed = self.passed(cx, m);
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

    /// Whether the record or the wave moves, or has yet to come to rest.
    fn moves(&self, cx: &Cx) -> bool {
        !cx.calm && cx.media.as_ref().is_some_and(|m| (m.playing || self.pace > 0.0) && (cx.vinyl || cx.cassette || m.length > 0.0))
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

    fn turn_record(&self, ui: &mut Ui<Action>, at: (f32, f32)) {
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
        if cx.cassette && cx.lyrics.on && cx.media.is_some() || beside(cx) { WIDE } else { PAGE }
    }

    fn cover(&self, cx: &Cx) -> Option<Arc<Pixmap>> {
        cx.media.as_ref()?.art.clone()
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
        let (top, words) = (at.top, beside(cx));
        let size = if words { SMALL } else { COVER };
        match &m.art {
            _ if cx.vinyl => self.draw_disc(ui, m, at.record),
            Some(img) => {
                ui.p.image(img, area.x, top, size, 18.0, ui.a);
                ui.hairline(Rect::new(area.x, top, size, size), 18.0, 1.0);
            }
            None => {
                ui.face(Rect::new(area.x, top, size, size), 18.0, false, 1.0);
                let s = size * 0.42;
                ui.p.icon(Icon::Note, area.x + (size - s) / 2.0, top + (size - s) / 2.0, s, dim, ui.a);
            }
        }
        let (l, r) = (at.left, at.right);
        let (x, y) = if words { (area.x + SMALL + 18.0, top + 16.0) } else { (l, top) };
        ui.label(&m.title, x, y + 16.0, 14.0, true, text, Some(r - x), Align::Left);
        ui.label(&artist(m), x, y + 41.0, 10.5, false, dim, Some(r - x), Align::Left);
        let (mid, cy) = ((l + r) / 2.0, at.keys);
        let play = if m.playing { (Icon::Pause, t("music.pause")) } else { (Icon::Play, t("music.play")) };
        let (back, on) = (m.can_prev.then_some(Action::Media(MediaCmd::Previous)), m.can_next.then_some(Action::Media(MediaCmd::Next)));
        let toggle = Some(Action::Media(MediaCmd::PlayPause));
        if cx.glass {
            bare_key(ui, Icon::Backward, (mid - 60.0, cy, 38.0), 22.0, t("music.previous"), back);
            bare_key(ui, play.0, (mid, cy, 44.0), 27.0, play.1, toggle);
            bare_key(ui, Icon::Forward, (mid + 60.0, cy, 38.0), 22.0, t("music.next"), on);
        } else {
            ui.icon_button(Icon::Previous, mid - 58.0, cy, 36.0, None, t("music.previous"), back);
            let main = ui.block(accent).map(|b| b.fill);
            ui.icon_button(play.0, mid, cy, 44.0, main, play.1, toggle);
            ui.icon_button(Icon::Next, mid + 58.0, cy, 36.0, None, t("music.next"), on);
        }
        if words && !matches!(cx.words(), Some(State::Found(_))) {
            let v = verse(area);
            ui.p.text_block(no_words(cx.words()), v.x, v.y + v.h / 2.0 - 10.0, v.w, 3, 10.5, false, dim, ui.a);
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
        let passed = self.passed(cx, m);
        self.angle = self.turned(passed);
        self.wave = (self.wave + passed * FLOWS) % std::f32::consts::TAU;
        if cx.vinyl {
            self.turn_record(ui, at.record);
        }
        let (l, r, top, cy, text) = (at.left, at.right, at.top, at.row, ui.theme.text);
        if m.length > 0.0 {
            let bar = bar(&at);
            // (not for the frames that only show the bar or the record: they take longer than the wave)
            let (gone, left) = (mmss(pos), format!("-{}", mmss(m.length - pos)));
            let wide = |s: &str| 7.0 * s.len() as f32;
            if ui.p.shows(l, bar.y, wide(&gone), bar.h) {
                ui.label(&gone, l, cy, 9.0, false, text, None, Align::Left);
            }
            if ui.p.shows(r - wide(&left), bar.y, wide(&left), bar.h) {
                ui.label(&left, r, cy, 9.0, false, text, None, Align::Right);
            }
            let seek: Option<Box<dyn Fn(f32) -> Action>> = if m.can_seek { Some(Box::new(Action::Seek)) } else { None };
            ui.progress_wave(bar, (pos / m.length) as f32, -self.wave, text, t("music.progress"), seek);
        }
        // one line of the song's words, when there are any
        if let Some(State::Found(words)) = cx.words() {
            if let Some(i) = words.line_at(pos) {
                if !beside(cx) {
                    line(ui, words, i, pos, l, top + 146.0, 9.5, r - l);
                }
            }
            if beside(cx) {
                sing(ui, words, words.line_at(pos), verse(area));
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
            _ => None,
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
            let row = Rect::new(p.left.x - 2.0, p.left.y + 52.0, p.left.w + 4.0, 34.0);
            let next = cx.media.as_ref().map(|m| Shown::of(cx, m, self.place(cx, m)));
            let (times, words, wound) = next.map_or((true, true, true), |n| (n.row != self.shown.row, n.words != self.shown.words, n.wound != self.shown.wound));
            // (the reels are higher than their hubs)
            let reels = if wound { Some(cassette::window(p.tape)) } else { self.moves(cx).then(|| more(cassette::hubs(p.tape), 1.0)) };
            return [reels, times.then_some(row), p.words.filter(|_| words)].into_iter().flatten().collect();
        }
        // the row with the times and the wave, and the record
        let at = places(cx, area);
        let next = cx.media.as_ref().map(|m| Shown::of(cx, m, self.place(cx, m)));
        let mut parts = Vec::new();
        let moves = self.moves(cx);
        if next.as_ref().is_none_or(|n| n.row != self.shown.row) {
            parts.push(Rect::new(at.left - 2.0, at.row - 10.0, at.right - at.left + 4.0, 20.0));
        } else if moves && next.as_ref().is_some_and(|n| n.row.is_some()) {
            // (the handle is a little larger than the bar's ends)
            let b = bar(&at);
            parts.push(Rect::new(b.x - 8.0, b.y, b.w + 16.0, b.h));
        }
        if let Some(m) = cx.media.as_ref().filter(|_| cx.vinyl && moves) {
            parts.extend(self.turning_parts(cx, m, at.record));
        }
        // (the words only when they go on)
        if beside(cx) {
            // (whole lines there: not with each word)
            let line = |s: &Shown| s.words.map(|w| w.0);
            if next.is_some_and(|n| line(&n) != line(&self.shown)) {
                parts.push(more(verse(area), 2.0));
            }
        } else if next.is_some_and(|n| n.words.is_some() && n.words != self.shown.words) {
            parts.push(Rect::new(at.left - 2.0, at.top + 134.0, area.x + area.w - at.left + 4.0, 24.0));
        }
        parts
    }

    fn grounds(&self, cx: &Cx, area: Rect) -> Vec<Rect> {
        if !cx.vinyl || cx.cassette {
            return Vec::new();
        }
        let ((x, y), half) = (places(cx, area).record, RECORD / 2.0 + 4.0);
        vec![Rect::new(x - half, y - half, 2.0 * half, 2.0 * half)]
    }

    fn frame_every(&self, cx: &Cx) -> Option<Duration> {
        if self.moves(cx) {
            let large = cx.vinyl || cx.cassette;
            return Some(if cx.frugal || cfg!(unix) { RARER } else if large { RECORDS } else { WAVE });
        }
        cx.media.as_ref().is_some_and(|m| m.playing && m.length > 0.0).then_some(STILL)
    }
}

/// Who plays it, else the program.
fn artist(m: &MediaInfo) -> String {
    if m.artist.is_empty() { capitalize(&m.app) } else { m.artist.clone() }
}

/// A key that is only its sign; there is glass round it when the pointer is on it.
fn bare_key(ui: &mut Ui<Action>, icon: Icon, (x, y, d): (f32, f32, f32), size: f32, name: &str, act: Option<Action>) {
    let r = Rect::new(x - d / 2.0, y - d / 2.0, d, d);
    if act.is_some() && ui.hovered(r) {
        ui.face(r, d / 2.0, true, 1.0);
    }
    let rgb = ui.theme.text;
    ui.p.icon(icon, x - size / 2.0, y - size / 2.0, size, rgb, ui.a * if act.is_some() { 1.0 } else { 0.35 });
    if let Some(a) = act {
        ui.click(r, name, a);
    }
}

/// The song's words beside the player: the line that is sung now in the middle, one before and one after it.
fn sing(ui: &mut Ui<Action>, l: &Lyrics, current: Option<usize>, r: Rect) {
    const SIZE: f32 = 12.5;
    const APART: f32 = 13.0;
    let (text, dim) = (ui.theme.text, ui.theme.dim);
    let first = current.unwrap_or(0);
    let high = |ui: &mut Ui<Action>, i: usize| ui.p.text_block(&l.lines[i].text, r.x, r.y, r.w, 2, SIZE, true, text, 0.0);
    let Some(now) = l.lines.get(first).map(|_| high(ui, first)) else { return };
    let top = r.y + (r.h - now) / 2.0;
    let (bright, quiet) = (ui.a, ui.a * 0.62);
    let sung = current.is_some();
    ui.p.text_block(&l.lines[first].text, r.x, top, r.w, 2, SIZE, true, if sung { text } else { dim }, if sung { bright } else { quiet });
    if first > 0 {
        let h = high(ui, first - 1);
        ui.p.text_block(&l.lines[first - 1].text, r.x, top - APART - h, r.w, 2, SIZE, true, dim, quiet);
    }
    if let Some(next) = l.lines.get(first + 1) {
        ui.p.text_block(&next.text, r.x, top + now + APART, r.w, 2, SIZE, true, dim, quiet);
    }
}

fn capitalize(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + &c.as_str().to_lowercase(),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// All of the light is in what is painted anew, and that on the record, however far it has turned.
    #[test]
    fn the_light_is_painted_where_it_is() {
        for turned in (0..360).step_by(7).map(|t| t as f32) {
            let r = lit(turned);
            for (radius, from, sweep) in LINES_OF_LIGHT {
                for a in [from, from + sweep / 2.0, from + sweep] {
                    let (s, c) = (a + turned).to_radians().sin_cos();
                    let (x, y) = (radius * GROOVE * s, -radius * GROOVE * c);
                    assert!(r.contains(x - 1.0, y - 1.0) && r.contains(x + 1.0, y + 1.0), "{turned}: {r:?} {x} {y}");
                }
            }
            let half = RECORD / 2.0;
            assert!(r.x > -half && r.y > -half && r.x + r.w < half && r.y + r.h < half);
        }
    }
}
