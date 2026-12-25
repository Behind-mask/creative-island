//! Linux: other programs' windows can't be drawn or hidden without the help of the window
//! manager, so they are put away as it does that.

use crate::genie::{Layout, Way};
use crate::shell::Area;

pub fn id(_: &winit::window::Window) -> u64 {
    0
}

pub type Tell = Box<dyn Fn(Option<(u64, Area)>) + Send>;

pub struct Genie;

impl Genie {
    pub fn start(_: Tell) -> Result<Genie, String> {
        Err("the window manager puts windows away here".into())
    }

    pub fn set(&self, _: Layout) {}

    pub fn expect(&self, _: u64, _: Way) {}

    pub fn minimise(&self, id: u64) {
        crate::shell::act(crate::shell::Do::Minimise(id));
    }

    pub fn show(&self, id: u64) {
        crate::shell::act(crate::shell::Do::Show(id));
    }
}
