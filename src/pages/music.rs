//! What is playing: cover, title, progress and the controls.

use std::sync::Arc;
use std::time::{Duration, Instant};

use tiny_skia::Pixmap;

use super::{empty, Action, Cx, Outcome, Page, PageId};
use crate::draw::{mmss, Align, Icon, Painter, Rgb, TextEngine};
use crate::i18n::t;
use crate::model::{MediaCmd, MediaInfo};
use crate::ui::theme::rgb;
use crate::ui::{Axis, Rect, Ui};
use crate::volume::Set;

const COVER: f32 = 132.0;
/// The record, across, and the round cover in its middle.
const RECORD: f32 = 182.0;
const LABEL: f32 = 83.0;
/// Seconds for one turn.
const TURN: f32 = 9.0;

#[derive(Default)]
pub struct Music {
    /// Where the handle is held (0 to 1), and in which song.
    held: Option<(f32, String, String)>,
    record: Option<Record>,
    /// How far the record has turned (degrees), and when it was last drawn turning.
    angle: f32,
    turning: Option<Instant>,
}

/// The record as a picture, for one size and cover.
struct Record {
    image: Pixmap,
    art: Option<Arc<Pixmap>>,
}

impl Record {
    fn draw(px: u32, art: Option<Arc<Pixmap>>, text: &mut TextEngine) -> Option<Record> {
        const SHINE: Rgb = (1.0, 1.0, 1.0);
        let mut image = Pixmap::new(px, px)?;
        // measured on a record 133 across
        let mut p = Painter::new(image.as_mut(), px as f32 / RECORD, text);
        let (c, k) = (RECORD / 2.0, RECORD / 133.0);
        p.circle(c, c, c - 0.5, rgb(0x494A50), 1.0);
        p.circle(c, c, c - 0.5 - k, rgb(0x2B2C32), 1.0);
        for r in [62.0, 58.0, 54.0, 50.0, 46.0, 42.0, 38.0, 34.0] {
            p.arc(c, c, r * k, 0.0, 360.0, 0.8 * k, SHINE, 0.075);
        }
        for (r, from, sweep) in [(60.0, 290.0, 40.0), (53.0, 292.0, 34.0), (46.0, 295.0, 30.0)] {
            p.arc(c, c, r * k, from, sweep, k, SHINE, 0.3);
            p.arc(c, c, r * k, from - 180.0, sweep, k, SHINE, 0.3);
        }
        match &art {
            Some(img) => p.image(img, c - LABEL / 2.0, c - LABEL / 2.0, LABEL, LABEL / 2.0, 1.0),
            None => {
                p.circle(c, c, LABEL / 2.0, rgb(0x494A50), 1.0);
                p.icon(Icon::Note, c - 20.0, c - 20.0, 40.0, rgb(0xC9CCD4), 1.0);
            }
        }
        Some(Record { image, art })
    }

    fn fits(&self, px: u32, art: &Option<Arc<Pixmap>>) -> bool {
        self.image.width() == px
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

fn places(vinyl: bool, area: Rect) -> Places {
    let left = area.x + if vinyl { RECORD } else { COVER + 24.0 };
    // 16 from the notch's left and top edges, which are 44 from the page's own
    let c = 16.0 - 44.0 + RECORD / 2.0;
    Places { left, top: area.y + (area.h - COVER) / 2.0, record: (area.x + c, area.y + c) }
}

impl Music {
    /// The place the handle is held at, if that was in this song.
    fn held(&self, m: &MediaInfo) -> Option<f32> {
        self.held.as_ref().filter(|(_, title, artist)| m.can_seek && *title == m.title && *artist == m.artist).map(|h| h.0)
    }

    fn draw_record(&mut self, ui: &mut Ui<Action>, m: &MediaInfo, now: Instant, (cx, cy): (f32, f32)) {
        if let Some(t) = self.turning.filter(|_| m.playing) {
            self.angle = (self.angle + now.saturating_duration_since(t).as_secs_f32() * 360.0 / TURN) % 360.0;
        }
        self.turning = m.playing.then_some(now);
        let px = (RECORD * ui.p.scale).round().max(1.0) as u32;
        if !self.record.as_ref().is_some_and(|r| r.fits(px, &m.art)) {
            self.record = Record::draw(px, m.art.clone(), ui.p.text);
        }
        if let Some(r) = &self.record {
            ui.p.turned(&r.image, cx, cy, RECORD, self.angle, ui.a);
        }
    }
}

impl Page for Music {
    fn id(&self) -> PageId {
        PageId::Music
    }

    fn draw(&mut self, ui: &mut Ui<Action>, cx: &Cx, area: Rect) {
        let accent = ui.theme.accents.music;
        let Some(m) = &cx.media else {
            empty(ui, area, Icon::Note, accent, t("music.none"), t("music.none_hint"));
            return;
        };
        let (text, dim) = (ui.theme.text, ui.theme.dim);
        let at = places(cx.vinyl, area);
        let top = at.top;
        match &m.art {
            _ if cx.vinyl => self.draw_record(ui, m, cx.now, at.record),
            Some(img) => ui.p.image(img, area.x, top, COVER, 18.0, ui.a),
            None => {
                let c = ui.theme.control;
                ui.p.round_rect(area.x, top, COVER, COVER, 18.0, c, ui.a);
                ui.p.icon(Icon::Note, area.x + COVER / 2.0 - 28.0, top + COVER / 2.0 - 28.0, 56.0, dim, ui.a);
            }
        }
        let (l, r) = (at.left, area.x + area.w);
        ui.label(&m.title, l, top + 16.0, 14.0, true, text, Some(r - l), Align::Left);
        let sub = if m.artist.is_empty() { capitalize(&m.app) } else { m.artist.clone() };
        ui.label(&sub, l, top + 41.0, 10.5, false, dim, Some(r - l), Align::Left);
        let cy = top + 71.0;
        if m.length > 0.0 {
            let now = m.position_now(cx.now);
            let pos = self.held(m).map_or(now, |f| f as f64 * m.length);
            ui.label(&mmss(pos), l, cy, 9.0, false, text, None, Align::Left);
            ui.label(&format!("-{}", mmss(m.length - pos)), r, cy, 9.0, false, text, None, Align::Right);
            let bar = Rect::new(l + 48.0, cy - 8.0, r - l - 104.0, 16.0);
            let seek: Option<Box<dyn Fn(f32) -> Action>> = if m.can_seek { Some(Box::new(Action::Seek)) } else { None };
            ui.progress_wave(bar, (pos / m.length) as f32, -(now * 2.0 % std::f64::consts::TAU) as f32, text, t("music.progress"), seek);
        }
        let (mid, cy) = ((l + r) / 2.0, top + 112.0);
        let play = if m.playing { (Icon::Pause, t("music.pause")) } else { (Icon::Play, t("music.play")) };
        ui.icon_button(Icon::Previous, mid - 58.0, cy, 36.0, None, t("music.previous"), m.can_prev.then_some(Action::Media(MediaCmd::Previous)));
        ui.icon_button(play.0, mid, cy, 44.0, None, play.1, Some(Action::Media(MediaCmd::PlayPause)));
        ui.icon_button(Icon::Next, mid + 58.0, cy, 36.0, None, t("music.next"), m.can_next.then_some(Action::Media(MediaCmd::Next)));
        if let Some((level, muted)) = cx.volume {
            let name = if muted { t("music.unmute") } else { t("music.mute") };
            ui.icon_button(Icon::speaker(level as f64 * 100.0, muted), r - 92.0, cy, 28.0, None, name, Some(Action::Mute(!muted)));
            let shown = if muted { 0.0 } else { level };
            ui.slider(Rect::new(r - 72.0, cy - 4.0, 72.0, 8.0), Axis::Horizontal, shown, None, text, t("music.volume"), Action::Volume);
        }
    }

    fn act(&mut self, a: Action, cx: &mut Cx) -> Option<Outcome> {
        match a {
            Action::Media(c) => Some(Outcome::Media(c)),
            Action::Seek(f) => {
                self.held = cx.media.as_ref().map(|m| (f, m.title.clone(), m.artist.clone()));
                None
            }
            Action::Volume(v) => {
                let muted = cx.volume.is_some_and(|v| v.1);
                cx.volume = Some((v, false));
                Some(Outcome::Volume(Set { level: Some(v as f64 * 100.0), muted: muted.then_some(false) }))
            }
            Action::Mute(m) => {
                cx.volume = cx.volume.map(|v| (v.0, m));
                Some(Outcome::Volume(Set { level: None, muted: Some(m) }))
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
        (cx.vinyl && cx.media.is_some()).then_some(44.0 + RECORD)
    }

    fn moving_parts(&self, cx: &Cx, area: Rect) -> Vec<Rect> {
        // the row with the times and the wave, and the record
        let at = places(cx.vinyl, area);
        let mut parts = vec![Rect::new(at.left - 2.0, at.top + 61.0, area.x + area.w - at.left + 4.0, 20.0)];
        if cx.vinyl {
            let half = RECORD / 2.0 + 1.0;
            parts.push(Rect::new(at.record.0 - half, at.record.1 - half, 2.0 * half, 2.0 * half));
        }
        parts
    }

    fn frame_every(&self, cx: &Cx) -> Option<Duration> {
        let moves = cx.media.as_ref().is_some_and(|m| m.playing && (cx.vinyl || m.length > 0.0));
        moves.then_some(Duration::from_millis(50))
    }
}

fn capitalize(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + &c.as_str().to_lowercase(),
        None => String::new(),
    }
}
