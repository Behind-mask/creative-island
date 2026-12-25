//! Windows: the screen by GDI, the windows by the desktop window manager, the text by Windows' reader.

use std::ffi::c_void;
use std::path::{Path, PathBuf};

use tiny_skia::Pixmap;
use windows::core::BOOL;
use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::OcrEngine;
use windows::Storage::Streams::DataWriter;
use windows::Win32::Foundation::{HWND, LPARAM, RECT};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS};
use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC, GetDIBits, ReleaseDC, SelectObject, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, SRCCOPY,
};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::UI::Shell::{FOLDERID_Music, FOLDERID_Pictures, SHGetKnownFolderPath, KF_FLAG_DEFAULT};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetClassNameW, GetWindowLongPtrW, GetWindowThreadProcessId, IsIconic, IsWindowVisible, GWL_EXSTYLE, WS_EX_TRANSPARENT,
};

use super::Area;
use crate::surface::Place;

pub fn by_desktop() -> bool {
    false
}

pub fn ask_desktop() -> Result<Option<PathBuf>, String> {
    Ok(None)
}

pub fn ask_colour() -> Result<Option<[u8; 3]>, String> {
    Ok(None)
}

pub fn pictures() -> PathBuf {
    folder(&FOLDERID_Pictures, "Pictures")
}

pub fn music() -> PathBuf {
    folder(&FOLDERID_Music, "Music")
}

fn folder(which: &windows::core::GUID, usual: &str) -> PathBuf {
    let known = unsafe {
        SHGetKnownFolderPath(which, KF_FLAG_DEFAULT, None).ok().and_then(|p| {
            let s = p.to_string().ok();
            CoTaskMemFree(Some(p.0 as *const c_void));
            s
        })
    };
    known.map(PathBuf::from).unwrap_or_else(|| std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_default().join(usual))
}

pub fn grab(at: Place) -> Result<Pixmap, String> {
    let (w, h) = (at.w as i32, at.h as i32);
    let mut pm = Pixmap::new(at.w, at.h).ok_or("no size")?;
    let done = unsafe {
        let screen = GetDC(None);
        let dc = CreateCompatibleDC(Some(screen));
        let bitmap = CreateCompatibleBitmap(screen, w, h);
        let old = SelectObject(dc, bitmap.into());
        let copied = BitBlt(dc, 0, 0, w, h, Some(screen), at.x, at.y, SRCCOPY);
        SelectObject(dc, old);
        let head = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default()
        };
        let mut info = BITMAPINFO { bmiHeader: head, ..Default::default() };
        let lines = GetDIBits(dc, bitmap, 0, at.h, Some(pm.data_mut().as_mut_ptr() as *mut c_void), &mut info, DIB_RGB_COLORS);
        let _ = DeleteObject(bitmap.into());
        let _ = DeleteDC(dc);
        ReleaseDC(None, screen);
        copied.map_err(|e| e.message().to_string()).map(|_| lines == h)
    }?;
    if !done {
        return Err(crate::i18n::t("control.failed").into());
    }
    for c in pm.data_mut().chunks_exact_mut(4) {
        c.swap(0, 2);
        c[3] = 255;
    }
    Ok(pm)
}

/// What one can see of other programs, the topmost first. In pixels of the whole desktop.
pub fn windows() -> Vec<Area> {
    unsafe extern "system" fn one(h: HWND, all: LPARAM) -> BOOL {
        // SAFETY: `all` is the list below, which outlives the call.
        let all = unsafe { &mut *(all.0 as *mut Vec<Area>) };
        all.extend(place(h));
        true.into()
    }
    let mut all: Vec<Area> = Vec::new();
    let _ = unsafe { EnumWindows(Some(one), LPARAM(&mut all as *mut _ as isize)) };
    all
}

fn place(h: HWND) -> Option<Area> {
    unsafe {
        if !IsWindowVisible(h).as_bool() || IsIconic(h).as_bool() || GetWindowLongPtrW(h, GWL_EXSTYLE) as u32 & WS_EX_TRANSPARENT.0 != 0 {
            return None;
        }
        let mut pid = 0;
        GetWindowThreadProcessId(h, Some(&mut pid));
        let mut name = [0u16; 32];
        let n = GetClassNameW(h, &mut name) as usize;
        // the desktop itself is all of the screen; ours are not to be seen
        if pid == std::process::id() || ["Progman", "WorkerW"].contains(&String::from_utf16_lossy(&name[..n]).as_str()) {
            return None;
        }
        // on another desktop, or a program from the Store that sleeps
        let mut hidden = 0u32;
        let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut hidden as *mut _ as *mut c_void, 4);
        // (its frame without the shadow)
        let mut r = RECT::default();
        DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, &mut r as *mut _ as *mut c_void, size_of::<RECT>() as u32).ok()?;
        let a = Area { x: r.left, y: r.top, w: r.right - r.left, h: r.bottom - r.top };
        (hidden == 0 && a.w > 20 && a.h > 20).then_some(a)
    }
}

pub fn read_text(path: &Path) -> Result<String, String> {
    let why = |e: windows::core::Error| e.message().to_string();
    let img = image::load_from_memory(&std::fs::read(path).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    let most = OcrEngine::MaxImageDimension().map_err(why)?;
    let img = if img.width().max(img.height()) > most { img.thumbnail(most, most) } else { img }.to_rgba8();
    // (fails without a language that Windows can read)
    let engine = OcrEngine::TryCreateFromUserProfileLanguages().map_err(|_| crate::i18n::t("capture.no_reader").to_string())?;
    let read = || -> windows::core::Result<String> {
        let w = DataWriter::new()?;
        w.WriteBytes(&img)?;
        let bitmap = SoftwareBitmap::CreateCopyFromBuffer(&w.DetachBuffer()?, BitmapPixelFormat::Rgba8, img.width() as i32, img.height() as i32)?;
        let bitmap = SoftwareBitmap::Convert(&bitmap, BitmapPixelFormat::Bgra8)?;
        let lines = engine.RecognizeAsync(&bitmap)?.join()?.Lines()?;
        Ok(lines.into_iter().filter_map(|l| l.Text().ok()).map(|t| t.to_string_lossy()).collect::<Vec<_>>().join("\n"))
    };
    read().map_err(why)
}
