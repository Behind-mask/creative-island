//! Files to and from a phone: the code to scan, how long it holds, and what has come and gone.
//! Shown by the Shelf page while a session is open.

use super::{Action, Cx, Outcome};
use crate::draw::{mmss, Align, Icon};
use crate::i18n::{t, tf};
use crate::transfer::{downloads, qr, Part, Session};
use crate::ui::theme::rgb;
use crate::ui::{Rect, Ui};

pub const SIZE: (f32, f32) = (851.0, 460.0);
const CODE: f32 = 250.0;
const ROWS: usize = 4;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Do {
    /// The phone takes files, instead of sending some.
    Send(bool),
    CopyLink,
    Folder,
    Again,
    Done,
}

/// The files of the shelf, for the phone to take.
fn offer(cx: &Cx) -> Vec<std::path::PathBuf> {
    cx.shelf.there().filter(|i| i.size.is_some()).map(|i| i.path.clone()).collect()
}

pub fn draw(ui: &mut Ui<Action>, cx: &Cx, s: &Result<Session, String>, area: Rect) {
    let (th, c) = (*ui.theme, ui.theme.accents.shelf);
    let act = |d: Do| Action::Transfer(d);
    let (x, y) = (area.x + 6.0, area.y + 6.0);

    // the code, dark on white in every theme: some cameras need that
    ui.p.round_rect(x, y, CODE, CODE, 20.0, rgb(0xFFFFFF), ui.a);
    let over = match s {
        Ok(s) => s.left().is_zero(),
        Err(_) => true,
    };
    if let Some((n, dark)) = s.as_ref().ok().filter(|_| !over).and_then(|s| qr(&s.url)) {
        let step = (CODE - 28.0) / n as f32;
        let edge = x + 14.0;
        for (i, _) in dark.iter().enumerate().filter(|(_, d)| **d) {
            let (px, py) = (edge + step * (i % n) as f32, y + 14.0 + step * (i / n) as f32);
            // (a little larger, so that no light shows between them)
            ui.p.round_rect(px, py, step + 0.3, step + 0.3, 0.0, rgb(0x000000), ui.a);
        }
    } else {
        ui.p.icon(Icon::Phone, x + CODE / 2.0 - 30.0, y + CODE / 2.0 - 30.0, 60.0, rgb(0xC9CCD4), ui.a);
    }

    let rx = x + CODE + 28.0;
    let w = area.x + area.w - 6.0 - rx;
    ui.label(t("transfer"), rx, y + 12.0, 15.0, true, th.text, Some(w), Align::Left);
    let bottom = area.y + area.h - 22.0;
    let mut right = area.x + area.w - 6.0;
    let mut button = |ui: &mut Ui<Action>, key: &str, main: bool, d: Do| {
        let bw = ui.p.text_width(t(key), 9.5, true) + 30.0;
        let r = Rect::new(right - bw, bottom - 17.0, bw, 34.0);
        if main { ui.tint_button(r, t(key), c, act(d)) } else { ui.button(r, t(key), act(d)) }
        right -= bw + 10.0;
    };
    button(ui, "done", true, Do::Done);
    let session = match s {
        Ok(s) => s,
        Err(e) => {
            ui.p.text_block(e, rx, y + 40.0, w, 4, 10.5, false, th.alarm, ui.a);
            button(ui, "transfer.again", false, Do::Again);
            return;
        }
    };
    let mut st = session.status();
    if st.send {
        // what is on the shelf now
        let now = offer(cx);
        if st.offer != now {
            st.offer = now;
        }
    }
    if over {
        button(ui, "transfer.again", false, Do::Again);
    } else {
        button(ui, "transfer.copy", false, Do::CopyLink);
    }
    if st.moved.iter().any(|m| m.path.starts_with(downloads())) {
        button(ui, "transfer.folder", false, Do::Folder);
    }
    let hint = y + CODE + 12.0;
    let left = session.left().as_secs_f64().ceil();
    let text = if over { t("transfer.over").to_string() } else { tf("transfer.ends", &[("time", &mmss(left))]) };
    ui.small(&text, x + CODE / 2.0, hint + 6.0, 10.0, if over { th.alarm } else { th.dim }, CODE);

    let names = [t("transfer.receive"), t("transfer.send")];
    let sw = names.iter().map(|n| ui.p.text_width(n, 9.0, true)).fold(60.0, f32::max) * 2.0 + 60.0;
    ui.segmented(Rect::new(rx, y + 34.0, sw.min(w), 30.0), &names, st.send as usize, |i| act(Do::Send(i == 1)));

    let y = y + 80.0;
    if st.moved.is_empty() {
        let (icon, say) = if st.seen { (Icon::Check, t("transfer.detected")) } else { (Icon::Phone, t("transfer.waiting")) };
        ui.p.icon(icon, rx, y + 2.0, 18.0, if st.seen { th.good } else { c }, ui.a);
        ui.label(say, rx + 28.0, y + 11.0, 11.0, true, th.text, Some(w - 28.0), Align::Left);
        let mut ty = y + 32.0;
        if st.send && st.offer.is_empty() {
            ty += ui.p.text_block(t("transfer.nothing"), rx, ty, w, 2, 10.0, false, th.alarm, ui.a) + 8.0;
        } else if !st.seen {
            ty += ui.p.text_block(t("transfer.scan"), rx, ty, w, 2, 10.0, false, th.text, ui.a) + 8.0;
        }
        ui.p.text_block(t("transfer.same_net"), rx, ty, w, 4, 9.0, false, th.dim, ui.a);
        return;
    }
    let sheet = |p: &std::path::Path| p.starts_with(downloads());
    for (i, m) in st.moved.iter().rev().take(ROWS).enumerate() {
        let r = Rect::new(rx, y + 48.0 * i as f32, w, 42.0);
        ui.p.round_rect(r.x, r.y, r.w, r.h, 12.0, th.control, 0.55 * ui.a);
        let taken = sheet(&m.path);
        let (say, rgb) = match (&m.part, taken) {
            (Part::Moving(_), true) => ("transfer.receiving", th.dim),
            (Part::Moving(_), false) => ("transfer.sending", th.dim),
            (Part::Done, true) => ("transfer.saved", th.good),
            (Part::Done, false) => ("transfer.sent", th.good),
            (Part::Failed, _) => ("transfer.failed", th.alarm),
        };
        let cy = r.y + r.h / 2.0;
        let sw = ui.label(t(say), r.x + r.w - 14.0, cy, 9.0, true, rgb, None, Align::Right);
        ui.label(&m.name, r.x + 14.0, cy, 10.0, true, th.text, Some(r.w - sw - 42.0), Align::Left);
        if let Part::Moving(f) = m.part {
            let bar = Rect::new(r.x + 14.0, r.y + r.h - 7.0, r.w - 28.0, 3.0);
            ui.p.round_rect(bar.x, bar.y, bar.w, bar.h, 1.5, th.faint, ui.a);
            ui.p.round_rect(bar.x, bar.y, bar.w * f.clamp(0.0, 1.0), bar.h, 1.5, c, ui.a);
        }
    }
}

pub fn act(what: Do, cx: &mut Cx) -> Option<Outcome> {
    match what {
        Do::Done => cx.transfer = None,
        Do::Again => {
            cx.transfer = None;
            return Some(Outcome::Transfer);
        }
        Do::Folder => return Some(Outcome::OpenPath(downloads())),
        Do::CopyLink => return cx.transfer.as_ref().and_then(|s| s.as_ref().ok()).map(|s| Outcome::Copy(s.url.clone())),
        Do::Send(on) => {
            let files = offer(cx);
            if let Some(Ok(s)) = &cx.transfer {
                let mut st = s.status();
                (st.send, st.offer) = (on, files);
            }
        }
    }
    None
}
