//! Something to remember. A click opens it to write (`app/widgets.rs` has the field: a window on the
//! desktop never has the keyboard).

use super::{look, Do, Size, Widget};
use crate::i18n::t;
use crate::pages::{Action, Cx};
use crate::ui::{Rect, Ui};

const SIZE: f32 = 10.5;

/// A short line in the note's colour. Returns where the text is, also while someone writes.
pub fn mark(ui: &mut Ui<Action>, r: Rect) -> Rect {
    let (on, pad) = (look::Part::plain(ui, r, ui.theme.accents.focus), look::PAD);
    ui.p.round_rect(r.x + pad, r.y + pad + 1.0, 20.0, 3.0, 1.5, on.mark, ui.a);
    Rect::new(r.x + pad, r.y + pad + 13.0, r.w - 2.0 * pad, r.h - 2.0 * pad - 13.0)
}

#[derive(Default)]
pub struct Notes {
    text: String,
}

impl Widget for Notes {
    fn draw(&mut self, ui: &mut Ui<Action>, _: &Cx, r: Rect, _: Size) {
        ui.click(r, t("widget.notes"), Action::Widget(Do::Write));
        let (th, at) = (*ui.theme, mark(ui, r));
        let (text, c) = if self.text.trim().is_empty() { (t("widget.notes_hint"), th.dim) } else { (self.text.as_str(), th.text) };
        let (mut y, end) = (at.y, at.y + at.h);
        let line = crate::draw::pt(SIZE) * 1.3;
        for part in text.lines() {
            let room = ((end - y) / line) as usize;
            if room == 0 {
                break;
            }
            // (an empty line is one, too)
            y += ui.p.text_block(part, at.x, y, at.w, room, SIZE, false, c, ui.a).max(line * 0.8);
        }
    }

    fn looks(&self, _: &Cx, _: Size) -> String {
        self.text.clone()
    }

    fn set(&mut self, data: &str) {
        self.text = data.into();
    }
}
