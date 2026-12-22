//! What each operating system does its own way for the window: making it see-through and
//! always on top, letting clicks pass through around the pill, where the pointer is, and
//! whether a full-screen program is in front.
//!
//! Each module has the same functions: `event_loop_options`, `window_attributes`,
//! `prepare_window`, `set_click_through`, `cursor_position`, `fullscreen_app` and a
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
