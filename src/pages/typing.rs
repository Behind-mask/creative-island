//! Only to try typing until the first page that needs it is there (Tasks, whose place it
//! takes): shown when CREATIVE_ISLAND_TRY_TYPING is set.

use std::time::Duration;

use super::{Action, Cx, Outcome, Page, PageId};
use crate::draw::Align;
use crate::ui::textfield::TextField;
use crate::ui::{Rect, Ui};

pub struct Typing {
    line: TextField,
    block: TextField,
    sent: String,
}

impl Typing {
    pub fn new() -> Typing {
        Typing { line: TextField::new("One line", false), block: TextField::new("Several lines", true), sent: String::new() }
    }
}

impl Page for Typing {
    fn id(&self) -> PageId {
        PageId::Tasks
    }

    fn draw(&mut self, ui: &mut Ui<Action>, cx: &Cx, area: Rect) {
        self.line.draw(ui, Rect::new(area.x, area.y + 8.0, area.w, 34.0), cx.now);
        self.block.draw(ui, Rect::new(area.x, area.y + 52.0, area.w, 80.0), cx.now);
        let dim = ui.theme.dim;
        ui.label(&format!("Entered: {}", self.sent), area.x + 4.0, area.y + 150.0, 9.5, false, dim, Some(area.w), Align::Left);
    }

    fn act(&mut self, _a: Action, _cx: &mut Cx) -> Option<Outcome> {
        None
    }

    fn frame_every(&self, _cx: &Cx) -> Option<Duration> {
        self.line.frame_every().or(self.block.frame_every())
    }

    fn fields(&mut self) -> Vec<&mut TextField> {
        vec![&mut self.line, &mut self.block]
    }

    fn submitted(&mut self, _cx: &mut Cx) -> Option<Outcome> {
        self.sent = if self.line.focused { self.line.text() } else { self.block.text() };
        eprintln!("creative-island: entered {:?}", self.sent);
        None
    }
}
