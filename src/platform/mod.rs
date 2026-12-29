//! What each operating system does its own way for the window: making it see-through and
//! always on top, letting clicks pass through around the pill, where the pointer is, and
//! whether a full-screen program is in front.
//!
//! Each module has the same functions: `event_loop_options`, `window_attributes`,
//! `show`, `prepare_window`, `set_click_areas`, `set_geometry`, `reserved_top`, `cursor_position`,
//! `button_held`, `screen_name`, `keep_on_desktop` (the widgets stay above the wallpaper and below all else), `desktop_in_front`,
//! `fullscreen_app`, `urgent`, `hurry`, `next_frame`, `rhythm`, `animates`, `saves_power`, `watch_theme`, `give_memory_back`, `take_keyboard`, `has_keyboard`, `release_keyboard` (the window never takes the keyboard by
//! itself; giving it back only does something while we still have it) and a
//! `Presenter` that puts a premultiplied RGBA picture on the window. `watch_level_popup`,
//! `replace_level_popup` and `hide_level_popup` are for the system's own volume and brightness popup.

/// How much the thread with the windows goes before other programs.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Haste {
    #[default]
    None,
    /// Something small goes on and on: it is to be on time, but the processor may take it easy.
    Some,
    /// The pill moves, for a moment.
    Full,
}

#[cfg(unix)]
mod linux;
#[cfg(unix)]
pub use linux::*;

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use self::windows::*;
#[cfg(windows)]
mod level_popup;
#[cfg(windows)]
pub use level_popup::*;
#[cfg(windows)]
mod keys;
#[cfg(windows)]
pub mod maker_popup;
#[cfg(windows)]
pub use keys::{give_back, holds_modifier, paste, pill_tells, take_over, watch_keys, Keys, ALT, CTRL, MARK, SHIFT};

/// Something of the laptop's maker is put out of sight now and then.
#[cfg(windows)]
pub fn hides_popup() -> bool {
    maker_popup::there()
}
#[cfg(not(windows))]
pub fn hides_popup() -> bool {
    false
}
#[cfg(not(windows))]
pub fn pill_tells(_on: bool) {}

/// Only Windows has a Control Center of its own behind these keys.
#[cfg(not(windows))]
pub fn watch_keys(_: Keys, _tx: &crate::model::Tx) {}

#[cfg(unix)]
#[allow(dead_code)]
pub struct Keys {
    pub win_a: bool,
    pub win_s: bool,
    pub win_v: bool,
    pub win_n: bool,
    pub win: bool,
    pub locks: bool,
    pub catch: bool,
}

/// The system's own volume and brightness popup, which would show beside the pill's bar: only
/// Windows' is known how to put away.
#[cfg(not(windows))]
pub fn watch_level_popup() {}
#[cfg(not(windows))]
pub fn replace_level_popup(_on: bool) {}
#[cfg(not(windows))]
pub fn hide_level_popup() {}

#[cfg(unix)]
#[path = "drag_x11.rs"]
mod drag_out;
#[cfg(windows)]
#[path = "drag_windows.rs"]
mod drag_out;
pub use drag_out::drag_out;
#[cfg(unix)]
pub use drag_out::uri as file_uri;

/// On Windows the window keeps the size of the opened notch: moving and resizing are two
/// steps there, which could show.
#[cfg(windows)]
pub const RESIZES: bool = false;

#[cfg(windows)]
mod theme_windows;
#[cfg(windows)]
pub use theme_windows::{is_dark, watch_theme};

/// (`watch_theme` tells it)
#[cfg(not(windows))]
pub fn is_dark() -> Option<bool> {
    None
}

/// After closing a window: hand what it used back to the system (Windows does so by itself).
#[cfg(windows)]
pub fn give_memory_back() {}

/// Move and resize the window (pixels).
#[cfg(windows)]
pub fn set_geometry(window: &winit::window::Window, x: i32, y: i32, w: u32, h: u32) {
    use winit::dpi::{PhysicalPosition, PhysicalSize};
    let size = PhysicalSize::new(w, h);
    if window.inner_size() != size {
        let _ = window.request_inner_size(size);
    }
    window.set_outer_position(PhysicalPosition::new(x, y));
}

/// The part of a screen (pixels) that the system's own bars leave free.
#[cfg(windows)]
pub fn work_area(screen: crate::shell::Area) -> crate::shell::Area {
    use ::windows::Win32::Foundation::POINT;
    use ::windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST};
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    let there = unsafe {
        let m = MonitorFromPoint(POINT { x: screen.x + screen.w / 2, y: screen.y + screen.h / 2 }, MONITOR_DEFAULTTONEAREST);
        GetMonitorInfoW(m, &mut info).as_bool()
    };
    let r = info.rcWork;
    if there { crate::shell::Area { x: r.left, y: r.top, w: r.right - r.left, h: r.bottom - r.top } } else { screen }
}

/// The system's own task bar. On Linux there are too many kinds of panels to hide them.
#[cfg(windows)]
pub mod taskbar;
#[cfg(unix)]
pub mod taskbar {
    pub fn hide() -> Result<(), String> {
        Ok(())
    }
    pub fn keep_hidden() {}
    pub fn restore() -> bool {
        true
    }
}
pub mod reserve;
pub mod screens;
#[cfg(windows)]
pub mod toast;
#[cfg(windows)]
mod touchpad;
/// Live pictures of other windows.
#[cfg(windows)]
pub mod thumbs;
#[cfg(unix)]
#[path = "thumbs_linux.rs"]
pub mod thumbs;
/// Gives back what is hidden of the system, whatever happens to the app.
#[cfg(windows)]
pub mod guard;
#[cfg(unix)]
pub mod guard {
    pub fn ensure() -> Result<(), String> {
        Ok(())
    }
    pub fn give_everything_back() -> bool {
        true
    }
    pub fn end() {}
}
#[cfg(unix)]
pub mod toast {
    pub fn pill_shows(_: bool) {}
}

/// What the app asks the system again and again: how long each takes, in microseconds.
/// cargo test what_asking_costs -- --ignored --nocapture
#[cfg(all(test, windows))]
#[test]
#[ignore]
fn what_asking_costs() {
    let time = |name: &str, f: &mut dyn FnMut()| {
        f();
        let t = std::time::Instant::now();
        (0..50).for_each(|_| f());
        println!("{name}: {:.0}", t.elapsed().as_secs_f64() * 1e6 / 50.0);
    };
    let screen = crate::shell::Area { x: 0, y: 0, w: 1920, h: 1200 };
    time("full-screen program", &mut || { let _ = fullscreen_app(None); });
    time("work area", &mut || { let _ = work_area(screen); });
    time("pointer", &mut || { let _ = cursor_position(1.0); });
    time("settings file", &mut || { let _ = crate::settings::modified(); });
    time("task bar windows", &mut || { let _ = taskbar::windows_there(); });
    time("the screen's rhythm", &mut || { let _ = rhythm(); });
    time("battery", &mut || { let _ = crate::sysinfo::battery(); });
}
/// Windows pour into their icon in the Dock when they are put away.
#[cfg_attr(windows, path = "genie_windows.rs")]
#[cfg_attr(unix, path = "genie_linux.rs")]
pub mod genie;

/// As large as fits into a room (x, y, width, height), in its middle. Never larger than it is itself.
fn fit((w, h): (i32, i32), (x, y, rw, rh): (i32, i32, i32, i32)) -> [i32; 4] {
    let (w, h) = (w.max(1) as f32, h.max(1) as f32);
    let k = (rw as f32 / w).min(rh as f32 / h).min(1.0);
    let (tw, th) = (((w * k).round() as i32).max(1), ((h * k).round() as i32).max(1));
    [x + (rw - tw) / 2, y + (rh - th) / 2, tw, th]
}

#[cfg(test)]
#[test]
fn keeps_its_shape() {
    assert_eq!(fit((1600, 900), (10, 20, 160, 120)), [10, 35, 160, 90]);
    assert_eq!(fit((300, 900), (0, 0, 160, 120)), [60, 0, 40, 120]);
    assert_eq!(fit((80, 40), (0, 0, 160, 120)), [40, 40, 80, 40], "a small window stays small");
    assert_eq!(fit((0, 0), (0, 0, 10, 10)), [4, 4, 1, 1]);
}
