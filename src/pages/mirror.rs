//! Mirror: the camera's picture, only to look at. The camera is on while this page is open.

use std::time::Duration;

use super::{Action, Cx, Outcome, Page, PageId};
use crate::draw::{Align, Icon, WHITE};
use crate::i18n::t;
use crate::mirror::{Fault, View};
use crate::sys::Panel;
use crate::ui::{Rect, Ui};

/// The picture is 16 to 9.
const SIZE: (f32, f32) = (690.0, 409.0);
pub const PICTURE: (f32, f32) = (602.0, 338.6);
const ROUND: f32 = 26.0;

#[derive(Default)]
pub struct Mirror;

impl Page for Mirror {
    fn id(&self) -> PageId {
        PageId::Mirror
    }

    fn size(&self, _cx: &Cx) -> (f32, f32) {
        SIZE
    }

    fn draw(&mut self, ui: &mut Ui<Action>, cx: &Cx, area: Rect) {
        let th = *ui.theme;
        let r = Rect::new(area.x, area.y, PICTURE.0, PICTURE.1);
        let (mx, my) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
        match &cx.mirror {
            View::Picture(p) => ui.p.still(p, r.x, r.y, r.w, r.h, ROUND, ui.a),
            View::Starting => {
                ui.p.round_rect(r.x, r.y, r.w, r.h, ROUND, th.control, 0.55 * ui.a);
                ui.p.icon(Icon::Camera, mx - 16.0, my - 30.0, 32.0, th.dim, ui.a);
                ui.label(t("mirror.starting"), mx, my + 22.0, 10.0, false, th.dim, Some(r.w - 40.0), Align::Center);
            }
            View::Failed(f) => {
                ui.p.round_rect(r.x, r.y, r.w, r.h, ROUND, th.control, 0.55 * ui.a);
                ui.p.icon(Icon::Camera, mx - 16.0, my - 76.0, 32.0, th.dim, ui.a);
                let (title, text) = match f {
                    Fault::None => ("mirror.none", ""),
                    Fault::NotAllowed => ("mirror.not_allowed", t(if cfg!(windows) { "mirror.allow" } else { "mirror.group" })),
                    Fault::Busy => ("mirror.busy", t("mirror.busy_hint")),
                    Fault::NoReader => ("mirror.failed", t("mirror.no_reader")),
                    Fault::Other(e) => ("mirror.failed", e.as_str()),
                };
                ui.label(t(title), mx, my - 22.0, 12.0, true, th.text, Some(r.w - 40.0), Align::Center);
                for (i, line) in ui.p.wrapped(text, 420.0, 2, 9.5).iter().enumerate() {
                    ui.label(line, mx, my + 2.0 + 17.0 * i as f32, 9.5, false, th.dim, Some(440.0), Align::Center);
                }
                let (label, act) = match f {
                    Fault::NotAllowed if cfg!(windows) => (t("control.settings"), Action::Panel(Panel::Camera)),
                    _ => (t("control.again"), Action::MirrorAgain),
                };
                let w = (ui.p.text_width(label, 9.5, true) + 36.0).max(110.0);
                ui.filled_button(Rect::new(mx - w / 2.0, my + 44.0, w, 34.0), label, th.accents.control, Some(act));
            }
        }
        // on the picture, so readable on any
        let back = Rect::new(r.x + 14.0, r.y + 14.0, 36.0, 36.0);
        ui.p.circle(back.x + 18.0, back.y + 18.0, 18.0, (0.0, 0.0, 0.0), ui.a * if ui.hovered(back) { 0.7 } else { 0.5 });
        ui.p.icon(Icon::ChevronLeft, back.x + 10.0, back.y + 10.0, 16.0, WHITE, ui.a);
        ui.click(back, t("control.back"), Action::GoTo(PageId::Control));
    }

    fn act(&mut self, a: Action, cx: &mut Cx) -> Option<Outcome> {
        match a {
            Action::MirrorAgain => {
                cx.mirror = View::Starting;
                Some(Outcome::MirrorAgain)
            }
            Action::Panel(p) => Some(Outcome::Panel(p)),
            _ => None,
        }
    }

    fn moving_parts(&self, cx: &Cx, area: Rect) -> Vec<Rect> {
        match cx.mirror {
            View::Picture(_) => vec![Rect::new(area.x, area.y, PICTURE.0, PICTURE.1)],
            _ => Vec::new(),
        }
    }

    fn frame_every(&self, cx: &Cx) -> Option<Duration> {
        // (the camera sets the pace; this only says that there is a part that moves)
        matches!(cx.mirror, View::Picture(_)).then_some(Duration::from_secs(1))
    }

    fn left(&mut self, cx: &mut Cx) {
        cx.mirror = View::Starting;
    }
}
