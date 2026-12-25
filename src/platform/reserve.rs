//! Room at an edge of the screen that other windows leave free, for a Dock or a top bar that is always there.
//!   Windows: an "app bar", as the task bar is one. Gone with the window it belongs to.
//!   Linux:   what panels do (_NET_WM_STRUT_PARTIAL)

use std::time::{Duration, Instant};

use winit::window::Window;

use crate::dock::layout::Edge;
use crate::shell::Area;

/// Which edge of the screen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Side {
    Top,
    Bottom,
    Left,
    Right,
}

impl From<Edge> for Side {
    fn from(e: Edge) -> Side {
        match e {
            Edge::Bottom => Side::Bottom,
            Edge::Left => Side::Left,
            Edge::Right => Side::Right,
        }
    }
}

/// How often to look whether the system still keeps it.
const LOOK: Duration = Duration::from_secs(1);

/// Kept until it is dropped.
pub struct Reserved {
    window: imp::Id,
    at: Option<(Area, Side, i32)>,
    looked: Option<Instant>,
    /// It is there: nothing else was in the way, and the system has not started anew.
    good: Option<imp::Keeper>,
}

impl Reserved {
    pub fn new(window: &Window) -> Option<Reserved> {
        imp::begin(window).map(|window| Reserved { window, at: None, looked: None, good: None })
    }

    /// Keep `thick` pixels free at this edge of a screen. Costs nothing when that is so already.
    pub fn set(&mut self, screen: Area, edge: impl Into<Side>, thick: i32, now: Instant) {
        let edge = edge.into();
        let new = self.at.replace((screen, edge, thick)) != Some((screen, edge, thick));
        if new || self.looked.is_none_or(|t| now >= t + LOOK) {
            self.looked = Some(now);
            let keeper = imp::keeper();
            if new || self.good != Some(keeper) {
                imp::set(self.window, screen, edge, thick, &mut self.good, keeper);
            }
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
    use windows::core::w;
    use crate::dock::layout::Edge;
    use windows::Win32::Foundation::{HWND, RECT};
    use windows::Win32::UI::Shell::{
        SHAppBarMessage, ABE_BOTTOM, ABE_LEFT, ABE_RIGHT, ABE_TOP, ABM_NEW, ABM_QUERYPOS, ABM_REMOVE, ABM_SETPOS, APPBARDATA,
    };

    use windows::Win32::UI::WindowsAndMessaging::FindWindowW;

    use super::{Area, Side, Window};

    pub type Id = HWND;
    /// Explorer's task bar: another one when Explorer was started again, which knows no bars.
    pub type Keeper = isize;

    pub fn keeper() -> Keeper {
        unsafe { FindWindowW(w!("Shell_TrayWnd"), None) }.map_or(0, |h| h.0 as isize)
    }

    fn data(h: HWND) -> APPBARDATA {
        APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, hWnd: h, ..Default::default() }
    }

    pub fn begin(window: &Window) -> Option<Id> {
        let h = super::super::windows::hwnd(window)?;
        (unsafe { SHAppBarMessage(ABM_NEW, &mut data(h)) } != 0).then_some(h)
    }

    pub fn set(h: Id, screen: Area, edge: Side, thick: i32, good: &mut Option<Keeper>, keeper: Keeper) {
        if keeper == 0 {
            return; // (it is just starting)
        }
        let r = match edge {
            Side::Top => Area { h: thick, ..screen },
            Side::Bottom => Edge::Bottom.strip(screen, thick),
            Side::Left => Edge::Left.strip(screen, thick),
            Side::Right => Edge::Right.strip(screen, thick),
        };
        unsafe { SHAppBarMessage(ABM_NEW, &mut data(h)) }; // (nothing happens when it is known)
        let mut d = data(h);
        d.rc = RECT { left: r.x, top: r.y, right: r.x + r.w, bottom: r.y + r.h };
        d.uEdge = match edge {
            Side::Top => ABE_TOP,
            Side::Bottom => ABE_BOTTOM,
            Side::Left => ABE_LEFT,
            Side::Right => ABE_RIGHT,
        };
        unsafe {
            // (another bar may be there: then this one is moved further in, stays as thick, and is
            // asked for again until it is where it belongs)
            SHAppBarMessage(ABM_QUERYPOS, &mut d);
            match edge {
                Side::Top => d.rc.bottom = d.rc.top + thick,
                Side::Bottom => d.rc.top = d.rc.bottom - thick,
                Side::Left => d.rc.right = d.rc.left + thick,
                Side::Right => d.rc.left = d.rc.right - thick,
            }
            SHAppBarMessage(ABM_SETPOS, &mut d);
        }
        *good = (d.rc == RECT { left: r.x, top: r.y, right: r.x + r.w, bottom: r.y + r.h }).then_some(keeper);
    }

    pub fn end(h: Id) {
        unsafe { SHAppBarMessage(ABM_REMOVE, &mut data(h)) };
    }
}

#[cfg(unix)]
mod imp {
    use super::{Area, Side, Window};

    pub type Id = u32;
    pub type Keeper = ();

    pub fn keeper() -> Keeper {}

    pub fn begin(window: &Window) -> Option<Id> {
        super::super::linux::xid(window)
    }

    pub fn set(id: Id, screen: Area, edge: Side, thick: i32, good: &mut Option<Keeper>, _: Keeper) {
        *good = Some(());
        let Some((w, h)) = super::super::linux::desktop_size() else { return };
        let n = |v: i32| v.max(0) as u32;
        let (across, down) = ((n(screen.x), n(screen.x + screen.w - 1)), (n(screen.y), n(screen.y + screen.h - 1)));
        // left, right, top, bottom; then from where to where each of them goes
        let mut all = [0u32; 12];
        match edge {
            Side::Left => (all[0], all[4], all[5]) = (n(screen.x + thick), down.0, down.1),
            Side::Right => (all[1], all[6], all[7]) = (n(w - screen.x - screen.w + thick), down.0, down.1),
            Side::Top => (all[2], all[8], all[9]) = (n(screen.y + thick), across.0, across.1),
            Side::Bottom => (all[3], all[10], all[11]) = (n(h - screen.y - screen.h + thick), across.0, across.1),
        }
        super::super::linux::set_strut(id, Some(&all));
    }

    pub fn end(id: Id) {
        super::super::linux::set_strut(id, None);
    }
}
