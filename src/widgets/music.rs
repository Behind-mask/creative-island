//! What is playing, with its controls. A click opens the Music page.

use std::sync::Arc;

use super::{link, look, Size, Widget, PAD};
use crate::draw::{Align, Icon};
use crate::i18n::t;
use crate::model::{MediaCmd, MediaInfo};
use crate::pages::{Action, Cx, PageId};
use crate::ui::{Rect, Ui};

pub struct Music;

fn part(m: &MediaInfo, cx: &Cx) -> f32 {
    if m.length > 0.0 { (m.position_now(cx.now) / m.length).clamp(0.0, 1.0) as f32 } else { 0.0 }
}

fn cover(ui: &mut Ui<Action>, m: &MediaInfo, x: f32, y: f32, size: f32) {
    let th = *ui.theme;
    match &m.art {
        Some(img) => {
            ui.p.image(img, x, y, size, 12.0, ui.a);
            if m.playing {
                let k = (size / 42.0).min(2.2);
                look::bars(ui, x + size - 2.0 * k, y + size - 3.0 * k, k);
            }
        }
        None => {
            ui.p.round_rect(x, y, size, size, 12.0, th.control, ui.a);
            ui.p.icon(Icon::Note, x + size * 0.3, y + size * 0.3, size * 0.4, th.dim, ui.a);
        }
    }
}

fn keys(ui: &mut Ui<Action>, m: &MediaInfo, mid: f32, cy: f32, apart: f32) {
    let play = if m.playing { (Icon::Pause, t("music.pause")) } else { (Icon::Play, t("music.play")) };
    look::key(ui, Icon::Previous, (mid - apart, cy, 32.0), false, t("music.previous"), m.can_prev.then_some(Action::Media(MediaCmd::Previous)));
    look::key(ui, play.0, (mid, cy, 42.0), true, play.1, Some(Action::Media(MediaCmd::PlayPause)));
    look::key(ui, Icon::Next, (mid + apart, cy, 32.0), false, t("music.next"), m.can_next.then_some(Action::Media(MediaCmd::Next)));
}

fn bar(ui: &mut Ui<Action>, m: &MediaInfo, cx: &Cx, x: f32, y: f32, w: f32) {
    if m.length > 0.0 {
        let (th, c) = (*ui.theme, ui.theme.text);
        ui.p.round_rect(x, y, w, 4.0, 2.0, th.faint, ui.a);
        ui.p.round_rect(x, y, (w * part(m, cx)).max(4.0), 4.0, 2.0, c, ui.a);
    }
}

impl Widget for Music {
    fn draw(&mut self, ui: &mut Ui<Action>, cx: &Cx, r: Rect, size: Size) {
        link(ui, cx, r, PageId::Music);
        let th = *ui.theme;
        let Some(m) = &cx.media else { return super::nothing(ui, r, Icon::Note, t("music.none")) };
        let who = if m.artist.is_empty() { &m.app } else { &m.artist };
        match size {
            Size::Small => {
                cover(ui, m, r.x + 14.0, r.y + 14.0, 48.0);
                let w = r.w - 14.0 - 48.0 - 10.0 - 12.0;
                ui.p.text_block(&m.title, r.x + 72.0, r.y + 16.0, w, 3, 9.0, true, th.text, ui.a);
                ui.label(who, r.x + 14.0, r.y + 80.0, 9.0, false, th.dim, Some(r.w - 28.0), Align::Left);
                bar(ui, m, cx, r.x + 14.0, r.y + 96.0, r.w - 28.0);
                keys(ui, m, r.x + 80.0, r.y + 127.0, 45.0);
            }
            Size::Large => {
                cover(ui, m, r.x + (r.w - 176.0) / 2.0, r.y + 18.0, 176.0);
                let (mid, w) = (r.x + r.w / 2.0, r.w - 2.0 * PAD);
                ui.label(&m.title, mid, r.y + 216.0, 13.0, true, th.text, Some(w), Align::Center);
                ui.label(who, mid, r.y + 239.0, 10.0, false, th.dim, Some(w), Align::Center);
                bar(ui, m, cx, r.x + PAD, r.y + 260.0, w);
                keys(ui, m, mid, r.y + 296.0, 60.0);
            }
            _ => {
                cover(ui, m, r.x + 16.0, r.y + 16.0, 128.0);
                let (x, w) = (r.x + 160.0, r.w - 160.0 - PAD);
                ui.label(&m.title, x, r.y + 32.0, 12.0, true, th.text, Some(w), Align::Left);
                ui.label(who, x, r.y + 54.0, 9.5, false, th.dim, Some(w), Align::Left);
                bar(ui, m, cx, x, r.y + 76.0, w);
                keys(ui, m, x + w / 2.0, r.y + 116.0, 48.0);
            }
        }
    }

    fn looks(&self, cx: &Cx, _: Size) -> String {
        cx.media.as_ref().map_or(String::new(), |m| {
            // (the bar moves by a point or two each time)
            let art = m.art.as_ref().map(|a| Arc::as_ptr(a) as usize);
            format!("{} {} {} {} {} {} {art:?} {}", m.title, m.artist, m.app, m.playing, m.can_next, m.can_prev, (part(m, cx) * 100.0) as i32)
        })
    }
}
