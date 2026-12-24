//! Linux: other programs' windows can't be drawn or hidden without the help of the window
//! manager, so they are put away as it does that.

use crate::genie::Layout;

pub fn allowed() -> bool {
    false
}

pub fn restore() {}

pub fn end() {}

pub struct Genie;

impl Genie {
    pub fn start() -> Result<Genie, String> {
        Err("the window manager puts windows away here".into())
    }

    pub fn set(&self, _: Layout) {}

    pub fn minimise(&self, id: u64) {
        crate::shell::act(crate::shell::Do::Minimise(id));
    }

    pub fn show(&self, id: u64) {
        crate::shell::act(crate::shell::Do::Show(id));
    }
}
