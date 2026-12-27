//! Linux: other programs' windows can't be drawn or hidden without the help of the window
//! manager, so they are put away as it does that.

use crate::genie::{Layout, Tell, Way};
use crate::launch::Launch;

pub fn id(_: &winit::window::Window) -> u64 {
    0
}

/// Whether windows are animated: nobody tells us here.
pub fn allowed() -> bool {
    true
}

/// Whether something flies.
pub fn busy() -> bool {
    false
}

pub fn widgets_are_back() {}

/// (nobody has to know beforehand)
pub fn pointer_at(_: i32, _: i32) -> bool {
    false
}

pub struct Genie;

impl Genie {
    pub fn start(_: Tell) -> Result<Genie, String> {
        Err("the window manager puts windows away here".into())
    }

    pub fn set(&self, _: Layout) {}

    pub fn expect(&self, _: u64, _: Way) {}

    pub fn aim(&self, _: Vec<(u64, crate::shell::Area)>) {}

    pub fn prime(&self, _: Launch) {}

    pub fn begin(&self, _: Launch) {}

    pub fn recall(&self, _: u64) {}

    pub fn minimise(&self, id: u64) {
        crate::shell::act(crate::shell::Do::Minimise(id));
    }

    pub fn show(&self, id: u64) {
        crate::shell::act(crate::shell::Do::Show(id));
    }
}
