//! Windows: live pictures of other windows, drawn by the system itself on one of ours, over what
//! we painted there. They cost us nothing while they are shown.

use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Dwm::{
    DwmQueryThumbnailSourceSize, DwmRegisterThumbnail, DwmUnregisterThumbnail, DwmUpdateThumbnailProperties, DWM_THUMBNAIL_PROPERTIES,
    DWM_TNP_OPACITY, DWM_TNP_RECTDESTINATION, DWM_TNP_VISIBLE,
};
use winit::window::Window;

/// Gone when it is dropped.
pub struct Picture {
    number: isize,
    at: Option<[i32; 4]>,
}

impl Picture {
    /// Of the window with this number, on `to`. It shows once it has a place.
    pub fn new(to: &Window, of: u64, _: &crate::model::Tx) -> Option<Picture> {
        let number = unsafe { DwmRegisterThumbnail(super::windows::hwnd(to)?, HWND(of as *mut _)) }.ok()?;
        Some(Picture { number, at: None })
    }

    /// As large as fits into a part of our window (pixels: x, y, width, height), in its middle.
    pub fn place(&mut self, x: i32, y: i32, w: i32, h: i32) {
        let size = unsafe { DwmQueryThumbnailSourceSize(self.number) }.map_or((w, h), |s| (s.cx, s.cy));
        let at = super::fit(size, (x, y, w, h));
        if self.at.replace(at) == Some(at) {
            return;
        }
        let how = DWM_THUMBNAIL_PROPERTIES {
            dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_VISIBLE | DWM_TNP_OPACITY,
            rcDestination: RECT { left: at[0], top: at[1], right: at[0] + at[2], bottom: at[1] + at[3] },
            opacity: 255,
            fVisible: true.into(),
            ..Default::default()
        };
        let _ = unsafe { DwmUpdateThumbnailProperties(self.number, &how) };
    }
}

impl Drop for Picture {
    fn drop(&mut self) {
        let _ = unsafe { DwmUnregisterThumbnail(self.number) };
    }
}
