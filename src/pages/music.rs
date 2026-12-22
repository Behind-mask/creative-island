//! What is playing: cover, title, progress and the controls.

use std::time::Duration;

use super::{empty, Action, Cx, Outcome, Page, PageId};
use crate::draw::{mmss, Align, Icon};
use crate::i18n::t;
use crate::model::MediaCmd;
use crate::ui::{Rect, Ui};

const COVER: f32 = 132.0;

pub struct Music;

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
        let size = COVER;
        let top = area.y + (area.h - size) / 2.0;
        match &m.art {
            Some(img) => ui.p.image(img, area.x, top, size, 18.0, ui.a),
            None => {
                let c = ui.theme.control;
                ui.p.round_rect(area.x, top, size, size, 18.0, c, ui.a);
                ui.p.icon(Icon::Note, area.x + size / 2.0 - 28.0, top + size / 2.0 - 28.0, 56.0, dim, ui.a);
            }
        }
        let (l, r) = (area.x + size + 24.0, area.x + area.w);
        ui.label(&m.title, l, top + 16.0, 14.0, true, text, Some(r - l), Align::Left);
        let sub = if m.artist.is_empty() { capitalize(&m.app) } else { m.artist.clone() };
        ui.label(&sub, l, top + 41.0, 10.5, false, dim, Some(r - l), Align::Left);
        let cy = top + 71.0;
        if m.length > 0.0 {
            let pos = m.position_now(cx.now);
            ui.label(&mmss(pos), l, cy, 9.0, false, text, None, Align::Left);
            ui.label(&format!("-{}", mmss(m.length - pos)), r, cy, 9.0, false, text, None, Align::Right);
            let bar = Rect::new(l + 48.0, cy - 8.0, r - l - 104.0, 16.0);
            ui.progress_wave(bar, (pos / m.length) as f32, -(pos * 2.0 % std::f64::consts::TAU) as f32, text, t("music.progress"), None);
        }
        let (mid, cy) = ((l + r) / 2.0, top + 112.0);
        let play = if m.playing { (Icon::Pause, t("music.pause")) } else { (Icon::Play, t("music.play")) };
        ui.icon_button(Icon::Previous, mid - 58.0, cy, 36.0, None, t("music.previous"), m.can_prev.then_some(Action::Media(MediaCmd::Previous)));
        ui.icon_button(play.0, mid, cy, 44.0, None, play.1, Some(Action::Media(MediaCmd::PlayPause)));
        ui.icon_button(Icon::Next, mid + 58.0, cy, 36.0, None, t("music.next"), m.can_next.then_some(Action::Media(MediaCmd::Next)));
    }

    fn act(&mut self, a: Action, _cx: &mut Cx) -> Option<Outcome> {
        match a {
            Action::Media(c) => Some(Outcome::Media(c)),
            _ => None,
        }
    }

    fn moving_part(&self, _cx: &Cx, area: Rect) -> Option<Rect> {
        // the row with the times and the wave
        let (l, cy) = (area.x + COVER + 24.0, area.y + (area.h - COVER) / 2.0 + 71.0);
        Some(Rect::new(l - 2.0, cy - 10.0, area.x + area.w - l + 4.0, 20.0))
    }

    fn frame_every(&self, cx: &Cx) -> Option<Duration> {
        let moves = cx.media.as_ref().is_some_and(|m| m.playing && m.length > 0.0);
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
