//! Windows: a layered window (per-pixel see-through, drawn with UpdateLayeredWindow), kept
//! on top, out of the task bar and Alt+Tab, taking the keyboard only for a text field.
//! Ordinary windows are drawn with BitBlt and keep their usual styles.

use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use tiny_skia::Pixmap;
use windows::core::{w, BOOL, HSTRING};
use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT, SIZE};
use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, ReleaseDC, SelectObject,
    AC_SRC_ALPHA, AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS,
    HBITMAP, HDC, HGDIOBJ, SRCCOPY,
};
use windows::Win32::Graphics::Dwm::{DwmFlush, DwmGetCompositionTimingInfo, DWM_TIMING_INFO};
use windows::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::Threading::{
    GetCurrentThread, SetThreadInformation, SetThreadPriority, ThreadPowerThrottling, THREAD_POWER_THROTTLING_CURRENT_VERSION,
    THREAD_POWER_THROTTLING_EXECUTION_SPEED, THREAD_POWER_THROTTLING_STATE, THREAD_PRIORITY_HIGHEST, THREAD_PRIORITY_NORMAL,
};
use windows::Win32::UI::Shell::{
    SHQueryUserNotificationState, QUNS_BUSY, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, FindWindowExW, GetClassNameW, IsIconic, IsWindowVisible, HWND_BOTTOM, HWND_NOTOPMOST, HWND_TOPMOST,
    GetCursorPos, GetForegroundWindow, GetWindowLongPtrW, SetForegroundWindow, SetWindowDisplayAffinity, SetWindowLongPtrW, WDA_EXCLUDEFROMCAPTURE, WDA_NONE, UpdateLayeredWindowIndirect, GWL_EXSTYLE, ULW_ALPHA, UPDATELAYEREDWINDOWINFO,
    SystemParametersInfoW, SPI_GETCLIENTAREAANIMATION, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
    SetWindowPos, ShowWindow, GWL_STYLE, SW_HIDE, SW_SHOWNA, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
    WS_CAPTION, WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_POPUP, WS_SYSMENU, WS_THICKFRAME,
    WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT,
};
use winit::event_loop::EventLoopBuilder;
use winit::platform::windows::WindowAttributesExtWindows;
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::{Window, WindowAttributes};

use super::Haste;
use crate::rhythm::Rhythm;
use crate::surface::Kind;

pub fn event_loop_options<T>(_b: &mut EventLoopBuilder<T>) {}

pub fn window_attributes(a: WindowAttributes, kind: Kind) -> WindowAttributes {
    if kind == Kind::Ordinary {
        return a;
    }
    a.with_skip_taskbar(true).with_undecorated_shadow(false)
}

pub(super) fn hwnd(window: &Window) -> Option<HWND> {
    match window.window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(h) => Some(HWND(h.hwnd.get() as *mut _)),
        _ => None,
    }
}

const OURS: u32 = WS_EX_LAYERED.0 | WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0;

/// A field has the keyboard: the window may be active meanwhile.
static TYPING: AtomicBool = AtomicBool::new(false);
/// Which window was in front before.
static BEFORE: AtomicIsize = AtomicIsize::new(0);
/// The window of ours that took it last. From one of ours to another, who had it before stays the same.
static TAKEN: AtomicIsize = AtomicIsize::new(0);

/// The parts of an ordinary window. winit leaves them on a window without a frame and only makes
/// them take no room, so now and then Windows draws an old-fashioned frame over everything.
const FRAME: u32 = WS_CAPTION.0 | WS_SYSMENU.0 | WS_THICKFRAME.0 | WS_MINIMIZEBOX.0 | WS_MAXIMIZEBOX.0;

fn without_frame(style: u32) -> u32 {
    style & !FRAME | WS_POPUP.0
}

fn take_frame_off(h: HWND) {
    unsafe {
        let old = GetWindowLongPtrW(h, GWL_STYLE) as u32;
        let new = without_frame(old);
        if new != old {
            SetWindowLongPtrW(h, GWL_STYLE, new as isize);
            let _ = SetWindowPos(h, None, 0, 0, 0, 0, SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
        }
    }
}

/// The extended style of a window without a frame, from the one it has. `typing`: a field of the notch
/// has the keyboard, which is nothing to a widget.
fn ex_style(old: u32, kind: Kind, typing: bool, click_through: Option<bool>) -> u32 {
    let mut new = old | OURS;
    if kind == Kind::Desktop {
        new &= !WS_EX_TOPMOST.0;
    } else {
        new |= WS_EX_TOPMOST.0;
        if typing {
            new &= !WS_EX_NOACTIVATE.0;
        }
    }
    match click_through {
        Some(true) => new | WS_EX_TRANSPARENT.0,
        Some(false) => new & !WS_EX_TRANSPARENT.0,
        None => new,
    }
}

/// Returns whether the window was not a layered one any more: then its picture is lost, too.
fn set_ex_style(window: &Window, kind: Kind, click_through: Option<bool>) -> bool {
    let Some(h) = hwnd(window) else { return false };
    take_frame_off(h);
    unsafe {
        let old = GetWindowLongPtrW(h, GWL_EXSTYLE) as u32;
        let new = ex_style(old, kind, TYPING.load(Ordering::Relaxed), click_through);
        if new != old {
            SetWindowLongPtrW(h, GWL_EXSTYLE, new as isize);
        }
        old & WS_EX_LAYERED.0 == 0
    }
}

/// Show or hide an overlay. Not with winit: that shows it first and then writes all its styles
/// anew, as those of an ordinary window. Without its picture it was a black box then, as large as
/// the window, until it was painted again.
///
/// So winit takes an overlay for hidden all the time (its flag VISIBLE stays false), and whatever
/// changes another flag of its (`set_window_level`, `set_cursor_hittest`, `set_resizable` ...) would
/// hide it: not for overlays.
pub fn show(window: &Window, on: bool) {
    if let Some(h) = hwnd(window) {
        let _ = unsafe { ShowWindow(h, if on { SW_SHOWNA } else { SW_HIDE }) };
    }
}

/// Its title bar has this colour (0 to 255), and letters that can be read on it; None: the usual one. (Windows 11;
/// before, it stays as it is.)
pub fn caption(window: &Window, c: Option<[u8; 3]>, dark: bool) {
    use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_CAPTION_COLOR, DWMWA_COLOR_DEFAULT, DWMWA_TEXT_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE};
    let Some(h) = hwnd(window) else { return };
    let (back, text) = match c {
        Some([r, g, b]) => (r as u32 | (g as u32) << 8 | (b as u32) << 16, if dark { 0x00F2_F2F2 } else { 0x0014_1414 }),
        None => (DWMWA_COLOR_DEFAULT, DWMWA_COLOR_DEFAULT),
    };
    for (what, v) in [(DWMWA_USE_IMMERSIVE_DARK_MODE, dark as u32), (DWMWA_CAPTION_COLOR, back), (DWMWA_TEXT_COLOR, text)] {
        let _ = unsafe { DwmSetWindowAttribute(h, what, &v as *const u32 as *const _, 4) };
    }
}

pub fn prepare_window(window: &Window, kind: Kind) {
    if kind != Kind::Ordinary {
        set_ex_style(window, kind, Some(true));
    }
    if let Some(h) = hwnd(window).filter(|_| kind == Kind::Desktop) {
        let _ = unsafe { SetWindowPos(h, Some(HWND_BOTTOM), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) };
    }
}

/// What a window is, as far as widgets care.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Who {
    Widget,
    Desktop,
    Other,
}

/// Whether widgets are not right above the desktop. `all`: the windows on the screen, the topmost first.
/// "Show desktop" (Win+D) raises the desktop above all windows, widgets too, and lowers it again.
fn off_desktop(all: &[Who]) -> bool {
    let Some(desk) = all.iter().position(|w| *w == Who::Desktop) else { return false };
    let first = all.iter().position(|w| *w == Who::Widget).unwrap_or(desk);
    first > desk || all[first..desk].contains(&Who::Other) || all[desk..].contains(&Who::Widget)
}

/// Lay these right below each other, the first one on top.
pub fn stack(windows: &[&Window]) {
    let all: Vec<HWND> = windows.iter().filter_map(|w| hwnd(w)).collect();
    for two in all.windows(2) {
        let _ = unsafe { SetWindowPos(two[1], Some(two[0]), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) };
    }
}

fn on_top(h: HWND) -> bool {
    unsafe { GetWindowLongPtrW(h, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 != 0 }
}

/// The lowest window of those that are always on top, hidden ones too.
fn last_on_top() -> Option<HWND> {
    use windows::Win32::UI::WindowsAndMessaging::{GetTopWindow, GetWindow, GW_HWNDNEXT};
    let mut last = None;
    let mut h = unsafe { GetTopWindow(None) }.ok();
    // (the limit is for windows coming and going meanwhile)
    for _ in 0..5000 {
        let Some(at) = h.filter(|h| !h.is_invalid()) else { break };
        last = if on_top(at) { Some(at) } else { last };
        h = unsafe { GetWindow(at, GW_HWNDNEXT) }.ok();
    }
    last
}

/// Whether the desktop itself is the window in front, as after Win+D.
pub fn desktop_in_front() -> bool {
    let mut name = [0u16; 16];
    let n = unsafe { GetClassNameW(GetForegroundWindow(), &mut name) } as usize;
    matches!(String::from_utf16_lossy(&name[..n]).as_str(), "Progman" | "WorkerW")
}

/// Put widgets back right above the desktop, when they are not there. Returns whether it was before them.
pub fn keep_on_desktop(widgets: &[&Window]) -> bool {
    unsafe extern "system" fn one(h: HWND, to: LPARAM) -> BOOL {
        unsafe {
            if IsWindowVisible(h).as_bool() && !IsIconic(h).as_bool() {
                (*(to.0 as *mut Vec<HWND>)).push(h);
            }
        }
        true.into()
    }
    let mine: Vec<HWND> = widgets.iter().filter_map(|w| hwnd(w)).collect();
    let mut all: Vec<HWND> = Vec::new();
    // (from the topmost to the lowest)
    if mine.is_empty() || unsafe { EnumWindows(Some(one), LPARAM(&mut all as *mut _ as isize)) }.is_err() {
        return false;
    }
    // (the window with the icons is in one of these; which of them, that changes)
    let desktop = |h: HWND| unsafe {
        let mut name = [0u16; 16];
        let n = GetClassNameW(h, &mut name) as usize;
        matches!(String::from_utf16_lossy(&name[..n]).as_str(), "Progman" | "WorkerW") && FindWindowExW(Some(h), None, w!("SHELLDLL_DefView"), None).is_ok()
    };
    let who: Vec<Who> = all.iter().map(|h| if mine.contains(h) { Who::Widget } else if desktop(*h) { Who::Desktop } else { Who::Other }).collect();
    if !off_desktop(&who) {
        return false;
    }
    let Some(desk) = who.iter().position(|w| *w == Who::Desktop) else { return false };
    // below the lowest one that is above the desktop; below one that is always on top would do, but
    // could make them so, too
    let above = (0..desk).rev().find(|i| who[*i] == Who::Other).map(|i| all[i]);
    let above = above.filter(|h| !on_top(*h));
    let put = |h, after| _ = unsafe { SetWindowPos(h, Some(after), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) };
    for h in mine {
        match above {
            Some(w) => put(h, w),
            // After Win+D the desktop is the window in front, and HWND_TOP only brings a window of a
            // program in the background right below that one. So behind the last of those that are always on
            // top: then it is above, and (unlike when it is one of them for a moment) before nothing else.
            None => {
                put(h, last_on_top().unwrap_or(HWND_TOPMOST));
                if on_top(h) {
                    put(h, HWND_NOTOPMOST);
                }
            }
        }
    }
    who[desk..].contains(&Who::Widget)
}

/// Whether a button of the mouse is held down (either: they may be swapped).
pub fn button_held() -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_RBUTTON};
    [VK_LBUTTON, VK_RBUTTON].iter().any(|k| unsafe { GetAsyncKeyState(k.0 as i32) } < 0)
}

/// A name for a screen that it still has after the next start. (Windows counts them anew: what
/// "DISPLAY1" is changes.)
pub fn screen_name(m: &winit::monitor::MonitorHandle) -> String {
    use windows::Win32::Graphics::Gdi::{EnumDisplayDevicesW, DISPLAY_DEVICEW};
    const PATH: u32 = 1; // EDD_GET_DEVICE_INTERFACE_NAME
    let name = m.name().unwrap_or_default();
    let mut d = DISPLAY_DEVICEW { cb: size_of::<DISPLAY_DEVICEW>() as u32, ..Default::default() };
    let there = unsafe { EnumDisplayDevicesW(&HSTRING::from(&name), 0, &mut d, PATH) }.as_bool();
    let path = String::from_utf16_lossy(&d.DeviceID).trim_end_matches('\0').to_string();
    if there && !path.is_empty() { path } else { name }
}

/// A stop for the pointer between two screens: none here.
pub struct Stop;

impl Stop {
    pub fn new(_: crate::shell::Area, _: super::reserve::Side) -> Option<Stop> {
        None
    }
}

/// Leave the window out of pictures of the screen, or no longer.
pub fn leave_out(window: &Window, out: bool) {
    let Some(h) = hwnd(window) else { return };
    unsafe {
        let _ = SetWindowDisplayAffinity(h, if out { WDA_EXCLUDEFROMCAPTURE } else { WDA_NONE });
        if out {
            // (it is gone with the next picture that Windows puts together)
            let _ = DwmFlush();
            let _ = DwmFlush();
        }
    }
}

/// Which parts of the window take clicks and touches. Windows lets them through by itself where
/// the picture is see-through, but not in the shadow: with the pointer beside the pill
/// (`pointer_beside`) everything goes through. A finger gives no sign before it lands, so
/// otherwise the window has to be ready for it.
pub fn set_click_areas(window: &Window, kind: Kind, areas: &[(i32, i32, u32, u32)], pointer_beside: bool) {
    set_ex_style(window, kind, Some(areas.is_empty() || pointer_beside));
}

/// Here nothing pushes the window away from its place.
pub fn reserved_top() -> Option<i32> {
    None
}

/// Where the pointer is on the whole screen, in pixels (the app is per-monitor DPI aware).
pub fn cursor_position(_scale: f64) -> Option<(f64, f64)> {
    let mut p = POINT::default();
    unsafe { GetCursorPos(&mut p).ok()? };
    Some((p.x as f64, p.y as f64))
}

/// (only window managers on Linux tell them apart)
pub fn as_panel(_: &Window) {}

/// (there the desktop is shown above all windows instead, with its widgets: `unveil`)
pub fn lift(_: &Window, _: bool) {}

/// Above the others that are always on top.
pub fn raise(window: &Window) {
    use windows::Win32::UI::WindowsAndMessaging::{SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE};
    let Some(h) = hwnd(window) else { return };
    // SAFETY: it is a window of ours.
    let _ = unsafe { SetWindowPos(h, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) };
}

pub fn take_keyboard(window: &Window) {
    let Some(h) = hwnd(window) else { return };
    unsafe {
        let before = GetForegroundWindow();
        if before != h {
            if BEFORE.load(Ordering::Relaxed) == 0 || TAKEN.load(Ordering::Relaxed) != before.0 as isize {
                BEFORE.store(before.0 as isize, Ordering::Relaxed);
            }
            TAKEN.store(h.0 as isize, Ordering::Relaxed);
        }
        TYPING.store(true, Ordering::Relaxed);
        set_ex_style(window, kind_of(h), None);
        let _ = SetForegroundWindow(h);
    }
}

pub fn has_keyboard(window: &Window) -> bool {
    hwnd(window).is_some_and(|h| unsafe { GetForegroundWindow() } == h)
}

/// The window that has the keyboard, and the one that gets it back from us.
pub fn in_front() -> Option<usize> {
    let h = unsafe { GetForegroundWindow() };
    (!h.is_invalid()).then_some(h.0 as usize)
}

pub fn gets_it_back() -> Option<usize> {
    Some(BEFORE.load(Ordering::Relaxed) as usize).filter(|h| *h != 0)
}

/// (a widget must not become one of those that are always on top)
fn kind_of(h: HWND) -> Kind {
    if on_top(h) { Kind::Overlay } else { Kind::Desktop }
}

pub fn release_keyboard(window: &Window) {
    let Some(h) = hwnd(window) else { return };
    // (another one of ours may have it by now, and gives it back then)
    let taken = TAKEN.load(Ordering::Relaxed);
    if taken != 0 && taken != h.0 as isize {
        return;
    }
    let before = HWND(BEFORE.swap(0, Ordering::Relaxed) as *mut _);
    if has_keyboard(window) && !before.is_invalid() {
        let _ = unsafe { SetForegroundWindow(before) };
    }
    TYPING.store(false, Ordering::Relaxed);
    set_ex_style(window, kind_of(h), None);
}

/// A full-screen program (a game, a video, a presentation) is in front.
pub fn fullscreen_app(_own: Option<&Window>) -> bool {
    match unsafe { SHQueryUserNotificationState() } {
        Ok(s) => s == QUNS_BUSY || s == QUNS_RUNNING_D3D_FULL_SCREEN || s == QUNS_PRESENTATION_MODE,
        Err(_) => false,
    }
}

/// (Windows does not tell which screen it is on)
pub fn fullscreen_on(own: Option<&Window>, _screen: crate::shell::Area) -> bool {
    fullscreen_app(own)
}

/// What this thread does is on the screen in a moment: it goes before what others do. Only for
/// threads that have little to do.
pub fn urgent() {
    // (we never have a window in use: after a while Windows would run it slowly, to save power)
    let fast = THREAD_POWER_THROTTLING_STATE { Version: THREAD_POWER_THROTTLING_CURRENT_VERSION, ControlMask: THREAD_POWER_THROTTLING_EXECUTION_SPEED, StateMask: 0 };
    // SAFETY: `fast` is what is announced, and outlives the call.
    unsafe {
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
        let _ = SetThreadInformation(GetCurrentThread(), ThreadPowerThrottling, &fast as *const _ as *const _, size_of_val(&fast) as u32);
    }
}

/// The same for the thread with the windows, but only while something moves: with others at work a
/// picture of ours would wait for them, and be late.
pub fn hurry(much: Haste) {
    if much == Haste::Full {
        return urgent();
    }
    let priority = if much == Haste::Some { THREAD_PRIORITY_HIGHEST } else { THREAD_PRIORITY_NORMAL };
    let as_usual = THREAD_POWER_THROTTLING_STATE { Version: THREAD_POWER_THROTTLING_CURRENT_VERSION, ControlMask: 0, StateMask: 0 };
    // SAFETY: `as_usual` is what is announced, and outlives the call.
    unsafe {
        let _ = SetThreadPriority(GetCurrentThread(), priority);
        let _ = SetThreadInformation(GetCurrentThread(), ThreadPowerThrottling, &as_usual as *const _ as *const _, size_of_val(&as_usual) as u32);
    }
}

/// Wait until the screen shows its next picture. False: it did not wait (there is no screen now).
pub fn next_frame() -> bool {
    let t = Instant::now();
    unsafe { DwmFlush() }.is_ok() && t.elapsed().as_micros() > 200
}

/// When the screen shows its pictures. None: there is no screen now.
pub fn rhythm() -> Option<Rhythm> {
    let mut i = DWM_TIMING_INFO { cbSize: size_of::<DWM_TIMING_INFO>() as u32, ..Default::default() };
    let (mut count, mut a_second) = (0i64, 0i64);
    // SAFETY: all of them outlive the calls.
    unsafe {
        DwmGetCompositionTimingInfo(HWND::default(), &mut i).ok()?;
        QueryPerformanceFrequency(&mut a_second).ok()?;
        QueryPerformanceCounter(&mut count).ok()?;
    }
    let now = Instant::now();
    let long = |ticks: u64| Duration::from_secs_f64(ticks as f64 / a_second.max(1) as f64);
    // (they are not one after the other in memory, so by value)
    let (shown, every) = (i.qpcVBlank as i64, long(i.qpcRefreshPeriod));
    if !(1..=100).contains(&every.as_millis()) {
        return None;
    }
    let far = long(shown.abs_diff(count));
    let at = if shown > count { now + far } else { now.checked_sub(far)? };
    Some(Rhythm { at, every })
}

/// Whether Windows' "Animation effects" are on.
pub fn animates() -> bool {
    let mut on = BOOL(1);
    // SAFETY: Windows writes a BOOL there.
    let _ = unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some(&mut on as *mut _ as *mut _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)) };
    on.as_bool()
}

/// The battery saver is on.
pub fn saves_power() -> bool {
    let mut p = SYSTEM_POWER_STATUS::default();
    // SAFETY: it outlives the call.
    unsafe { GetSystemPowerStatus(&mut p) }.is_ok() && p.SystemStatusFlag == 1
}

pub struct Presenter {
    window: Arc<Window>,
    kind: Kind,
    dc: HDC,
    bitmap: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u8,
    size: (u32, u32),
}

impl Presenter {
    pub fn new(window: Arc<Window>, kind: Kind) -> Option<Presenter> {
        let dc = unsafe { CreateCompatibleDC(None) };
        if dc.is_invalid() {
            return None;
        }
        Some(Presenter { window, kind, dc, bitmap: HBITMAP::default(), old: HGDIOBJ::default(), bits: std::ptr::null_mut(), size: (0, 0) })
    }

    fn resize(&mut self, w: u32, h: u32) -> bool {
        unsafe {
            if !self.bitmap.is_invalid() {
                SelectObject(self.dc, self.old);
                let _ = DeleteObject(self.bitmap.into());
                self.bitmap = HBITMAP::default();
            }
            let mut info = BITMAPINFO::default();
            info.bmiHeader = BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w as i32,
                biHeight: -(h as i32), // top-down
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            };
            let mut bits = std::ptr::null_mut();
            let Ok(bmp) = CreateDIBSection(Some(self.dc), &info, DIB_RGB_COLORS, &mut bits, None, 0) else {
                return false;
            };
            self.old = SelectObject(self.dc, bmp.into());
            self.bitmap = bmp;
            self.bits = bits as *mut u8;
            self.size = (w, h);
        }
        true
    }

    /// Show a premultiplied RGBA picture the size of the window. `damage`: the parts that
    /// changed (x, y, width, height); only what is around them is handed on.
    /// `at`: where the window is to be from now on; it also gets the picture's size.
    pub fn present(&mut self, pm: &Pixmap, damage: &[(u32, u32, u32, u32)], at: Option<(i32, i32)>) {
        let (w, h) = (pm.width(), pm.height());
        // (Windows takes one; only the parts themselves are handed on)
        let mut parts = damage;
        let Some(mut damage) = damage.iter().copied().reduce(|a, b| {
            let (x, y) = (a.0.min(b.0), a.1.min(b.1));
            (x, y, (a.0 + a.2).max(b.0 + b.2) - x, (a.1 + a.3).max(b.1 + b.3) - y)
        }) else { return };
        if self.size != (w, h) {
            if !self.resize(w, h) {
                return;
            }
            damage = (0, 0, w, h);
        }
        if self.kind != Kind::Ordinary && set_ex_style(&self.window, self.kind, None) {
            damage = (0, 0, w, h); // winit has rewritten the style
        }
        let whole = [damage];
        if damage == (0, 0, w, h) {
            parts = &whole;
        }
        let edges = |d: (u32, u32, u32, u32)| {
            let end = |from: u32, long: u32, most: u32| from.saturating_add(long).min(most) as usize;
            (d.0.min(w) as usize, d.1.min(h) as usize, end(d.0, d.2, w), end(d.1, d.3, h))
        };
        let (x0, y0, x1, y1) = edges(damage);
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        let Some(hwnd) = hwnd(&self.window) else { return };
        let n = (w * h * 4) as usize;
        let dst = unsafe { std::slice::from_raw_parts_mut(self.bits, n) };
        // premultiplied BGRA for the DIB
        for (x0, y0, x1, y1) in parts.iter().map(|d| edges(*d)).filter(|(x0, _, x1, _)| x0 < x1) {
            for row in y0..y1 {
                let part = (row * w as usize + x0) * 4..(row * w as usize + x1) * 4;
                for (d, s) in dst[part.clone()].chunks_exact_mut(4).zip(pm.data()[part].chunks_exact(4)) {
                    // (as one number, so that the compiler can do many at once)
                    let v = u32::from_le_bytes([s[0], s[1], s[2], s[3]]);
                    d.copy_from_slice(&(v & 0xFF00_FF00 | v >> 16 & 0xFF | (v & 0xFF) << 16).to_le_bytes());
                }
            }
        }
        if self.kind == Kind::Ordinary {
            unsafe {
                let to = GetDC(Some(hwnd));
                let _ = BitBlt(to, 0, 0, w as i32, h as i32, Some(self.dc), 0, 0, SRCCOPY);
                ReleaseDC(Some(hwnd), to);
            }
            return;
        }
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        unsafe {
            let at = at.map(|(x, y)| POINT { x, y });
            let (size, from) = (SIZE { cx: w as i32, cy: h as i32 }, POINT { x: 0, y: 0 });
            // (without the size nothing would be shown, though Windows says it was; and the screen, which
            // may be handed over, too, is only for those with few colours: asking for it takes a third of the time)
            let dirty = RECT { left: x0 as i32, top: y0 as i32, right: x1 as i32, bottom: y1 as i32 };
            let _ = UpdateLayeredWindowIndirect(hwnd, &UPDATELAYEREDWINDOWINFO {
                cbSize: size_of::<UPDATELAYEREDWINDOWINFO>() as u32,
                pptDst: at.as_ref().map_or(std::ptr::null(), |p| p as *const POINT),
                psize: &size,
                hdcSrc: self.dc,
                pptSrc: &from,
                pblend: &blend,
                dwFlags: ULW_ALPHA,
                prcDirty: &dirty,
                ..Default::default()
            });
        }
    }
}

impl Drop for Presenter {
    fn drop(&mut self) {
        unsafe {
            if !self.bitmap.is_invalid() {
                SelectObject(self.dc, self.old);
                let _ = DeleteObject(self.bitmap.into());
            }
            let _ = DeleteDC(self.dc);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use winit::platform::pump_events::EventLoopExtPumpEvents;
    use winit::platform::windows::EventLoopBuilderExtWindows;

    use super::*;
    use crate::surface::{Place, Surface};

    #[test]
    fn no_frame_is_left() {
        // what winit gives the pill, on the screen; the rest stays
        assert_eq!(without_frame(0x16CB_0000), 0x9600_0000 & !WS_CAPTION.0);
        assert_eq!(without_frame(without_frame(0x16CB_0000)), without_frame(0x16CB_0000));
    }

    #[test]
    fn styles_of_the_kinds() {
        let (top, quiet) = (WS_EX_TOPMOST.0, WS_EX_NOACTIVATE.0);
        // the notch and the Dock, as ever
        assert_eq!(ex_style(0, Kind::Overlay, false, Some(true)), OURS | top | WS_EX_TRANSPARENT.0);
        assert_eq!(ex_style(OURS | top | WS_EX_TRANSPARENT.0, Kind::Overlay, true, Some(false)), (OURS | top) & !quiet);
        // a widget: never on top, and never with the keyboard
        assert_eq!(ex_style(top, Kind::Desktop, true, Some(false)), OURS);
    }

    #[test]
    fn widgets_lie_right_above_the_desktop() {
        use Who::{Desktop as D, Other as O, Widget as W};
        assert!(!off_desktop(&[O, O, W, W, D]) && !off_desktop(&[W, D]) && !off_desktop(&[O, D, O]));
        assert!(off_desktop(&[O, D, O, W, W]), "the desktop was raised");
        assert!(off_desktop(&[O, W, W, O, O, D]), "... and lowered again");
        assert!(off_desktop(&[O, W, D, W]), "a new one");
        assert!(!off_desktop(&[O, W]), "Explorer is just starting");
    }

    struct One(Option<Surface>);

    impl winit::application::ApplicationHandler for One {
        fn resumed(&mut self, el: &winit::event_loop::ActiveEventLoop) {
            self.0 = Surface::overlay(el, "creative-island test", Some(Place { x: 60, y: 60, w: 64, h: 24 })).ok();
        }

        fn window_event(&mut self, _: &winit::event_loop::ActiveEventLoop, _: winit::window::WindowId, _: winit::event::WindowEvent) {}
    }

    /// The pill was a black box, as large as its window, for a moment each time it came back.
    /// A small window on the screen: cargo test an_overlay_comes_back -- --ignored
    #[test]
    #[ignore]
    fn an_overlay_comes_back_with_its_picture() {
        let mut el = winit::event_loop::EventLoop::builder().with_any_thread(true).build().unwrap();
        let mut one = One(None);
        el.pump_app_events(Some(Duration::ZERO), &mut one);
        let s = one.0.as_mut().unwrap();
        let mut text = crate::draw::TextEngine::new();
        s.paint(true, &mut text, |p, _, (w, h)| {
            p.round_rect(0.0, 0.0, w, h, 6.0, (0.5, 0.6, 0.7), 1.0);
            (0.0, 0.0, w, h)
        });
        let id = hwnd(&s.window).unwrap().0 as usize;
        // someone who looks all the time whether it is on the screen as an ordinary window
        let bare = |change: &mut dyn FnMut(bool)| {
            let (ends, seen) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
            let (e, y) = (ends.clone(), seen.clone());
            let eye = std::thread::spawn(move || {
                let h = HWND(id as *mut _);
                while !e.load(Ordering::Relaxed) {
                    let layered = unsafe { GetWindowLongPtrW(h, GWL_EXSTYLE) } as u32 & WS_EX_LAYERED.0 != 0;
                    y.fetch_or(!layered && unsafe { IsWindowVisible(h) }.as_bool(), Ordering::Relaxed);
                }
            });
            for on in [true, false, true, false] {
                change(on);
                std::thread::sleep(Duration::from_millis(20));
            }
            ends.store(true, Ordering::Relaxed);
            eye.join().unwrap();
            seen.load(Ordering::Relaxed)
        };
        assert!(!bare(&mut |on| s.show(on)), "it lost its picture");
        // (that says something: winit's way is noticed)
        assert!(bare(&mut |on| s.window.set_visible(on)));
    }
}
