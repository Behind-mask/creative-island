//! macOS: a borderless see-through window at the level of the menu bar (so it can sit at
//! the notch), on every Space, with no Dock icon. The picture goes straight into the view's
//! Core Animation layer.

use std::ffi::c_void;
use std::sync::atomic::{AtomicPtr, Ordering};
use std::sync::Arc;

use objc2::encode::{Encode, Encoding};
use objc2::runtime::AnyObject;
use objc2::{class, msg_send};
use tiny_skia::Pixmap;
use winit::event_loop::EventLoopBuilder;
use winit::platform::macos::{ActivationPolicy, EventLoopBuilderExtMacOS, WindowAttributesExtMacOS};
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::{Window, WindowAttributes};

use crate::surface::Kind;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct CGPoint {
    x: f64,
    y: f64,
}
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct CGSize {
    width: f64,
    height: f64,
}
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct CGRect {
    origin: CGPoint,
    size: CGSize,
}

unsafe impl Encode for CGPoint {
    const ENCODING: Encoding = Encoding::Struct("CGPoint", &[f64::ENCODING, f64::ENCODING]);
}
unsafe impl Encode for CGSize {
    const ENCODING: Encoding = Encoding::Struct("CGSize", &[f64::ENCODING, f64::ENCODING]);
}
unsafe impl Encode for CGRect {
    const ENCODING: Encoding = Encoding::Struct("CGRect", &[CGPoint::ENCODING, CGSize::ENCODING]);
}

type CFTypeRef = *const c_void;

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFDataCreate(alloc: CFTypeRef, bytes: *const u8, len: isize) -> CFTypeRef;
    fn CFRelease(v: CFTypeRef);
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGColorSpaceCreateDeviceRGB() -> CFTypeRef;
    fn CGDataProviderCreateWithCFData(data: CFTypeRef) -> CFTypeRef;
    fn CGImageCreate(
        width: usize, height: usize, bits_per_component: usize, bits_per_pixel: usize, bytes_per_row: usize,
        space: CFTypeRef, bitmap_info: u32, provider: CFTypeRef, decode: *const f64, interpolate: bool,
        intent: i32,
    ) -> CFTypeRef;
}

#[link(name = "QuartzCore", kind = "framework")]
unsafe extern "C" {}

pub fn event_loop_options<T>(b: &mut EventLoopBuilder<T>) {
    b.with_activation_policy(ActivationPolicy::Accessory).with_default_menu(false);
}

pub fn window_attributes(a: WindowAttributes, kind: Kind) -> WindowAttributes {
    if kind == Kind::Ordinary {
        return a;
    }
    a.with_transparent(true).with_has_shadow(false)
}

fn ns_view(window: &Window) -> Option<*mut AnyObject> {
    match window.window_handle().ok()?.as_raw() {
        RawWindowHandle::AppKit(h) => Some(h.ns_view.as_ptr() as *mut AnyObject),
        _ => None,
    }
}

pub fn prepare_window(window: &Window, kind: Kind) {
    let Some(view) = ns_view(window) else { return };
    unsafe {
        let _: () = msg_send![view, setWantsLayer: true];
        if kind == Kind::Ordinary {
            return;
        }
        let win: *mut AnyObject = msg_send![view, window];
        if win.is_null() {
            return;
        }
        // NSStatusWindowLevel: above the menu bar, like the notch
        let _: () = msg_send![win, setLevel: 25isize];
        // canJoinAllSpaces | stationary | ignoresCycle
        let _: () = msg_send![win, setCollectionBehavior: (1usize << 0) | (1usize << 4) | (1usize << 6)];
        let _: () = msg_send![win, setHasShadow: false];
        let _: () = msg_send![win, setHidesOnDeactivate: false];
    }
}

pub fn set_click_through(window: &Window, on: bool) {
    let _ = window.set_cursor_hittest(!on);
}

/// Here nothing pushes the window away from its place.
pub fn reserved_top() -> Option<i32> {
    None
}

/// Where the pointer is, in the window system's pixels (top-left origin).
pub fn cursor_position(scale: f64) -> Option<(f64, f64)> {
    unsafe {
        let p: CGPoint = msg_send![class!(NSEvent), mouseLocation];
        let screens: *mut AnyObject = msg_send![class!(NSScreen), screens];
        if screens.is_null() {
            return None;
        }
        let first: *mut AnyObject = msg_send![screens, firstObject];
        if first.is_null() {
            return None;
        }
        let frame: CGRect = msg_send![first, frame];
        Some((p.x * scale, (frame.size.height - p.y) * scale))
    }
}

/// The program that was active before us (an NSRunningApplication we hold on to).
static BEFORE: AtomicPtr<AnyObject> = AtomicPtr::new(std::ptr::null_mut());

fn hold(app: *mut AnyObject) {
    let old = BEFORE.swap(app, Ordering::Relaxed);
    if !old.is_null() {
        let _: () = unsafe { msg_send![old, release] };
    }
}

pub fn take_keyboard(window: &Window) {
    let Some(view) = ns_view(window) else { return };
    unsafe {
        let space: *mut AnyObject = msg_send![class!(NSWorkspace), sharedWorkspace];
        let front: *mut AnyObject = msg_send![space, frontmostApplication];
        let us: *mut AnyObject = msg_send![class!(NSRunningApplication), currentApplication];
        if !front.is_null() && front != us {
            let front: *mut AnyObject = msg_send![front, retain];
            hold(front);
        }
        let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
        let _: () = msg_send![app, activateIgnoringOtherApps: true];
        let win: *mut AnyObject = msg_send![view, window];
        if !win.is_null() {
            let _: () = msg_send![win, makeKeyWindow];
        }
    }
}

pub fn has_keyboard(window: &Window) -> bool {
    let Some(view) = ns_view(window) else { return false };
    unsafe {
        let win: *mut AnyObject = msg_send![view, window];
        !win.is_null() && msg_send![win, isKeyWindow]
    }
}

pub fn release_keyboard(window: &Window) {
    let before = BEFORE.load(Ordering::Relaxed);
    if !before.is_null() && has_keyboard(window) {
        // NSApplicationActivateIgnoringOtherApps
        let _: bool = unsafe { msg_send![before, activateWithOptions: 2usize] };
    }
    hold(std::ptr::null_mut());
}

/// Full-screen programs live in Spaces of their own, which this window does not join.
pub fn fullscreen_app(_own: Option<&Window>) -> bool {
    false
}

pub struct Presenter {
    window: Arc<Window>,
    space: CFTypeRef,
}

impl Presenter {
    pub fn new(window: Arc<Window>, _kind: Kind) -> Option<Presenter> {
        let space = unsafe { CGColorSpaceCreateDeviceRGB() };
        if space.is_null() {
            return None;
        }
        Some(Presenter { window, space })
    }

    /// Show a premultiplied RGBA picture the size of the window (all of it: `_damage`,
    /// the part that changed, matters little here).
    pub fn present(&mut self, pm: &Pixmap, _damage: (u32, u32, u32, u32)) {
        let Some(view) = ns_view(&self.window) else { return };
        let (w, h) = (pm.width() as usize, pm.height() as usize);
        unsafe {
            let layer: *mut AnyObject = msg_send![view, layer];
            if layer.is_null() {
                return;
            }
            let data = CFDataCreate(std::ptr::null(), pm.data().as_ptr(), pm.data().len() as isize);
            if data.is_null() {
                return;
            }
            let provider = CGDataProviderCreateWithCFData(data);
            // kCGImageAlphaPremultipliedLast, default (big-endian) byte order: R, G, B, A
            let image = CGImageCreate(w, h, 8, 32, w * 4, self.space, 1, provider, std::ptr::null(), false, 0);
            if !image.is_null() {
                let _: () = msg_send![class!(CATransaction), begin];
                let _: () = msg_send![class!(CATransaction), setDisableActions: true];
                let _: () = msg_send![layer, setContents: image as *mut AnyObject];
                let _: () = msg_send![class!(CATransaction), commit];
                CFRelease(image);
            }
            if !provider.is_null() {
                CFRelease(provider);
            }
            CFRelease(data);
        }
    }
}

impl Drop for Presenter {
    fn drop(&mut self) {
        unsafe { CFRelease(self.space) };
    }
}
