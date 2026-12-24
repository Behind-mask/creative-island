//! Room at an edge of the screen that other windows leave free, for a Dock that is always there.
//!   Windows: an "app bar", as the task bar is one. Gone with the window it belongs to.
//!   Linux:   what panels do (_NET_WM_STRUT_PARTIAL)

use winit::window::Window;

use crate::dock::layout::Edge;
use crate::shell::Area;

/// The outermost `thick` pixels of a screen at this edge.
fn strip(screen: Area, edge: Edge, thick: i32) -> Area {
    match edge {
        Edge::Bottom => Area { y: screen.y + screen.h - thick, h: thick, ..screen },
        Edge::Left => Area { w: thick, ..screen },
        Edge::Right => Area { x: screen.x + screen.w - thick, w: thick, ..screen },
    }
}

/// Kept until it is dropped.
pub struct Reserved {
    window: imp::Id,
    at: Option<(Area, Edge, i32)>,
}

impl Reserved {
    pub fn new(window: &Window) -> Option<Reserved> {
        imp::begin(window).map(|window| Reserved { window, at: None })
    }

    /// Keep `thick` pixels free at this edge of a screen. Costs nothing when that is so already.
    pub fn set(&mut self, screen: Area, edge: Edge, thick: i32) {
        if self.at.replace((screen, edge, thick)) != Some((screen, edge, thick)) {
            imp::set(self.window, screen, edge, thick);
        }
    }
}

impl Drop for Reserved {
    fn drop(&mut self) {
        imp::end(self.window);
    }
}

#[cfg(windows)]
mod imp {
    use windows::Win32::Foundation::{HWND, RECT};
    use windows::Win32::UI::Shell::{
        SHAppBarMessage, ABE_BOTTOM, ABE_LEFT, ABE_RIGHT, ABM_NEW, ABM_QUERYPOS, ABM_REMOVE, ABM_SETPOS, APPBARDATA,
    };

    use super::{strip, Area, Edge, Window};

    pub type Id = HWND;

    fn data(h: HWND) -> APPBARDATA {
        APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, hWnd: h, ..Default::default() }
    }

    pub fn begin(window: &Window) -> Option<Id> {
        let h = super::super::windows::hwnd(window)?;
        (unsafe { SHAppBarMessage(ABM_NEW, &mut data(h)) } != 0).then_some(h)
    }

    pub fn set(h: Id, screen: Area, edge: Edge, thick: i32) {
        let r = strip(screen, edge, thick);
        let mut d = data(h);
        d.rc = RECT { left: r.x, top: r.y, right: r.x + r.w, bottom: r.y + r.h };
        d.uEdge = match edge {
            Edge::Bottom => ABE_BOTTOM,
            Edge::Left => ABE_LEFT,
            Edge::Right => ABE_RIGHT,
        };
        unsafe {
            // (another bar may be there already: then it moves this one further in, and it stays as thick)
            SHAppBarMessage(ABM_QUERYPOS, &mut d);
            match edge {
                Edge::Bottom => d.rc.top = d.rc.bottom - thick,
                Edge::Left => d.rc.right = d.rc.left + thick,
                Edge::Right => d.rc.left = d.rc.right - thick,
            }
            SHAppBarMessage(ABM_SETPOS, &mut d);
        }
    }

    pub fn end(h: Id) {
        unsafe { SHAppBarMessage(ABM_REMOVE, &mut data(h)) };
    }
}

#[cfg(unix)]
mod imp {
    use super::{Area, Edge, Window};

    pub type Id = u32;

    pub fn begin(window: &Window) -> Option<Id> {
        super::super::linux::xid(window)
    }

    pub fn set(id: Id, screen: Area, edge: Edge, thick: i32) {
        let Some((w, h)) = super::super::linux::desktop_size() else { return };
        let n = |v: i32| v.max(0) as u32;
        let (across, down) = ((n(screen.x), n(screen.x + screen.w - 1)), (n(screen.y), n(screen.y + screen.h - 1)));
        // left, right, top, bottom; then from where to where each of them goes
        let mut all = [0u32; 12];
        match edge {
            Edge::Left => (all[0], all[4], all[5]) = (n(screen.x + thick), down.0, down.1),
            Edge::Right => (all[1], all[6], all[7]) = (n(w - screen.x - screen.w + thick), down.0, down.1),
            Edge::Bottom => (all[3], all[10], all[11]) = (n(h - screen.y - screen.h + thick), across.0, across.1),
        }
        super::super::linux::set_strut(id, Some(&all));
    }

    pub fn end(id: Id) {
        super::super::linux::set_strut(id, None);
    }
}

#[cfg(test)]
#[test]
fn strips() {
    let s = Area { x: -100, y: 0, w: 1000, h: 800 };
    assert_eq!(strip(s, Edge::Bottom, 90), Area { x: -100, y: 710, w: 1000, h: 90 });
    assert_eq!(strip(s, Edge::Left, 90), Area { x: -100, y: 0, w: 90, h: 800 });
    assert_eq!(strip(s, Edge::Right, 90), Area { x: 810, y: 0, w: 90, h: 800 });
}
