//! Something to remember. A click opens it to write (`app/widgets.rs` has the field: a window on the
//! desktop never has the keyboard).

use super::{look, Do, Size, Widget, PAD};
use crate::draw::Rgb;
use crate::i18n::t;
use crate::pages::{Action, Cx};
use crate::ui::theme::Theme;
use crate::ui::{Rect, Ui};

const SIZE: f32 = 10.5;

#[derive(Default)]
pub struct Notes {
    text: String,
}

impl Widget for Notes {
    fn draw(&mut self, ui: &mut Ui<Action>, _: &Cx, r: Rect, _: Size) {
        ui.click(r, t("widget.notes"), Action::Widget(Do::Write));
        let th = *ui.theme;
        look::card(ui, look::whole(r), th.accents.focus, 0.4);
        let (text, c) = if self.text.trim().is_empty() { (t("widget.notes_hint"), th.dim) } else { (self.text.as_str(), th.text) };
        let (w, mut y, end) = (r.w - 2.0 * PAD, r.y + PAD, r.y + r.h - PAD);
        let line = crate::draw::pt(SIZE) * 1.3;
        for part in text.lines() {
            let room = ((end - y) / line) as usize;
            if room == 0 {
                break;
            }
            // (an empty line is one, too)
            y += ui.p.text_block(part, r.x + PAD, y, w, room, SIZE, false, c, ui.a).max(line * 0.8);
        }
    }

    fn glow(&self, _: &Cx, th: &Theme) -> Option<Rgb> {
        Some(th.accents.focus)
    }

    fn looks(&self, _: &Cx, _: Size) -> String {
        self.text.clone()
    }

    fn set(&mut self, data: &str) {
        self.text = data.into();
    }
}
