//! What each operating system does its own way for the window: making it see-through and
//! always on top, letting clicks pass through around the pill, where the pointer is, and
//! whether a full-screen program is in front.
//!
//! Each module has the same functions: `event_loop_options`, `window_attributes`,
//! `prepare_window`, `set_click_through`, `set_geometry`, `reserved_top`, `cursor_position`,
//! `fullscreen_app`,
//! `watch_theme`, `give_memory_back`, `take_keyboard`, `has_keyboard`, `release_keyboard` (the window never takes the keyboard by
//! itself; giving it back only does something while we still have it) and a
//! `Presenter` that puts a premultiplied RGBA picture on the window.

#[cfg(all(unix, not(target_os = "macos")))]
mod linux;
#[cfg(all(unix, not(target_os = "macos")))]
pub use linux::*;

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use self::windows::*;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub use macos::*;

/// Elsewhere the window keeps the size of the opened notch: moving and resizing are two
/// steps there, which could show.
#[cfg(any(windows, target_os = "macos"))]
pub const RESIZES: bool = false;

/// The window itself says whether the desktop is dark (`Window::theme`, `ThemeChanged`).
#[cfg(any(windows, target_os = "macos"))]
pub fn watch_theme(_tx: crate::model::Tx) {}

/// After closing a window: hand what it used back to the system (these do so by themselves).
#[cfg(any(windows, target_os = "macos"))]
pub fn give_memory_back() {}

/// Move and resize the window (pixels).
#[cfg(any(windows, target_os = "macos"))]
pub fn set_geometry(window: &winit::window::Window, x: i32, y: i32, w: u32, h: u32) {
    use winit::dpi::{PhysicalPosition, PhysicalSize};
    let size = PhysicalSize::new(w, h);
    if window.inner_size() != size {
        let _ = window.request_inner_size(size);
    }
    window.set_outer_position(PhysicalPosition::new(x, y));
}
