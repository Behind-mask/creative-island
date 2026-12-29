//! Windows: the wallpaper, as Windows' own windows have it behind them; and the other programs' windows on it.

use std::cell::Cell;
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime};

use image::RgbImage;
use tiny_skia::Pixmap;
use windows::core::{w, PCWSTR, PWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_ALL};
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Shell::{DesktopWallpaper, IDesktopWallpaper, DWPOS_CENTER, DWPOS_FIT, DWPOS_SPAN, DWPOS_STRETCH, DWPOS_TILE};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetSystemMetrics, MsgWaitForMultipleObjects, PeekMessageW,
    PostThreadMessageW, RegisterClassW, MSG, PM_NOREMOVE, PM_REMOVE, QS_ALLINPUT, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN,
    SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, WM_APP, WM_DISPLAYCHANGE, WM_QUIT, WM_SETTINGCHANGE, WNDCLASSW, WS_EX_LAYERED,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP,
};

use super::{is_empty, Told, EVERY, SMALLER};
use crate::platform::genie::under::View;
use crate::shell::Area;

/// Many events come at once: look when they have been coming for so long.
const SETTLE: Duration = Duration::from_millis(60);
/// Some change the wallpaper without telling anyone.
const RARELY: Duration = Duration::from_secs(20);
/// "Another part is asked for."
const ASKED: u32 = WM_APP + 1;
/// "Look again now."
const SOON: u32 = WM_APP + 2;

/// The thread that waits for events; 0: not yet, 1: it is not to begin.
#[derive(Clone, Default)]
pub struct Stop {
    thread: Arc<AtomicU32>,
    part: Arc<Mutex<Area>>,
    /// The windows are looked at this often.
    live: Arc<Mutex<Option<Duration>>>,
}

impl Stop {
    fn post(thread: u32, message: u32) {
        if thread > 1 {
            let _ = unsafe { PostThreadMessageW(thread, message, WPARAM(0), LPARAM(0)) };
        }
    }

    pub fn now(&self) {
        Stop::post(self.thread.swap(1, Ordering::SeqCst), WM_QUIT);
    }

    pub fn ask(&self, part: Area) {
        let old = std::mem::replace(&mut *self.part.lock().unwrap_or_else(PoisonError::into_inner), part);
        if old != part {
            Stop::post(self.thread.load(Ordering::SeqCst), ASKED);
        }
    }

    pub fn live(&self, every: Option<Duration>) {
        let old = std::mem::replace(&mut *self.live.lock().unwrap_or_else(PoisonError::into_inner), every);
        // (less often from now on: that can wait until the next look)
        if old != every && (old.is_none() || every.is_none() || every < old) {
            Stop::post(self.thread.load(Ordering::SeqCst), SOON);
        }
    }

    fn part(&self) -> Area {
        *self.part.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

thread_local! {
    /// Something has happened to the wallpaper, perhaps.
    static NEWS: Cell<bool> = const { Cell::new(false) };
}

pub fn watch(stop: &Stop, tell: &mut dyn FnMut(Area, Option<Pixmap>, bool, bool) -> Told) {
    let mut m = MSG::default();
    unsafe {
        let _ = PeekMessageW(&mut m, None, 0, 0, PM_NOREMOVE); // (from now on it can be sent messages)
        if stop.thread.compare_exchange(0, GetCurrentThreadId(), Ordering::SeqCst, Ordering::SeqCst).is_err() {
            return;
        }
    }
    // (what it needs while something is asked for)
    let mut eyes: Option<(Wallpaper, Option<Host>)> = None;
    // (the windows; and the wallpaper under them, which changes far less often)
    let (mut view, mut paper) = (None::<View>, None::<(Area, Instant, Option<Pixmap>)>);
    let mut soon = false;
    let (mut asked, mut again, mut due, mut last) = (true, false, None::<Instant>, None::<Instant>);
    loop {
        // (the hooks are called while it takes its messages)
        while unsafe { PeekMessageW(&mut m, None, 0, 0, PM_REMOVE) }.as_bool() {
            match m.message {
                WM_QUIT => return,
                ASKED => asked = true,
                SOON => soon = true,
                _ => _ = unsafe { DispatchMessageW(&m) },
            }
        }
        let part = stop.part();
        let live = *stop.live.lock().unwrap_or_else(PoisonError::into_inner);
        if is_empty(&part) {
            (eyes, due, view, paper) = (None, None, None, None);
        } else if let Some(every) = live {
            let eyes = eyes.get_or_insert_with(|| (Wallpaper::default(), Host::new()));
            let now = Instant::now();
            let new = std::mem::take(&mut asked);
            again |= new;
            if NEWS.take() {
                paper = None;
            }
            if new || std::mem::take(&mut soon) || last.is_none_or(|l| l + every <= now) {
                last = Some(now);
                if paper.as_ref().is_none_or(|p| p.0 != part || p.1 + RARELY <= now) {
                    paper = Some((part, now, eyes.0.picture(part)));
                }
                let under = paper.as_ref().and_then(|p| p.2.as_ref());
                if view.is_none() {
                    view = View::new();
                }
                let with = under.and_then(|u| view.as_mut()?.over(part, u, SMALLER as i32)).or_else(|| under.cloned());
                if tell(part, with, std::mem::take(&mut again), true) == Told::Over {
                    return;
                }
            }
            // (counted from its beginning: a slow look does not make the next one later)
            due = Some((last.unwrap_or(now) + every).max(Instant::now() + every / 4));
        } else {
            (view, paper, soon) = (None, None, false);
            let eyes = eyes.get_or_insert_with(|| (Wallpaper::default(), Host::new()));
            let now = Instant::now();
            again |= asked;
            if std::mem::take(&mut asked) || NEWS.take() {
                let soon = last.map_or(now, |l| (l + EVERY).max(now + SETTLE));
                due = Some(due.map_or(soon, |d| d.min(soon)));
            }
            if due.is_none_or(|d| d <= now) {
                last = Some(now);
                if tell(part, eyes.0.picture(part), std::mem::take(&mut again), false) == Told::Over {
                    return;
                }
                due = Some(Instant::now() + RARELY);
            }
        }
        let ms = due.map_or(u32::MAX, |d| d.saturating_duration_since(Instant::now()).as_millis() as u32 + 1);
        unsafe { MsgWaitForMultipleObjects(None, false, ms, QS_ALLINPUT) };
    }
}

fn area(r: RECT) -> Area {
    Area { x: r.left, y: r.top, w: r.right - r.left, h: r.bottom - r.top }
}

/// A window that never shows, but hears what all windows are told.
struct Host(HWND);

impl Host {
    fn new() -> Option<Host> {
        let class = w!("creative-island-glass");
        let style = WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
        unsafe {
            RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(hosts), lpszClassName: class, ..Default::default() }); // (once is enough)
            CreateWindowExW(style, class, w!(""), WS_POPUP, 0, 0, 0, 0, None, None, None, None).ok().map(Host)
        }
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        let _ = unsafe { DestroyWindow(self.0) };
    }
}

unsafe extern "system" fn hosts(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if m == WM_SETTINGCHANGE || m == WM_DISPLAYCHANGE {
        NEWS.set(true);
    }
    unsafe { DefWindowProcW(h, m, w, l) }
}

fn small(part: Area) -> (u32, u32) {
    (part.w.max(0).cast_unsigned().div_ceil(SMALLER), part.h.max(0).cast_unsigned().div_ceil(SMALLER))
}

/// What Windows knows of the wallpaper on one screen.
#[derive(Clone, Debug, PartialEq)]
struct Paper {
    /// None: only a colour.
    file: Option<(PathBuf, Option<SystemTime>)>,
    /// `DWPOS_...`
    how: i32,
    colour: [u8; 3],
    screen: Area,
    /// All screens together.
    all: Area,
}

/// The one that is there, and its whole screen, `SMALLER` times smaller.
#[derive(Default)]
struct Wallpaper(Option<(Paper, Pixmap)>);

impl Wallpaper {
    fn picture(&mut self, part: Area) -> Option<Pixmap> {
        let middle = Area { x: part.x + part.w / 2, y: part.y + part.h / 2, w: 1, h: 1 };
        // (to ask takes a millisecond or two; to paint it, much longer)
        let new = Paper::at(middle).ok().flatten();
        if self.0.as_ref().map(|(p, _)| p) != new.as_ref() {
            self.0 = new.and_then(|p| Some((p.paint()?, p))).map(|(pm, p)| (p, pm));
        }
        let (paper, all) = self.0.as_ref()?;
        cut(all, ((part.x - paper.screen.x) / SMALLER as i32, (part.y - paper.screen.y) / SMALLER as i32), small(part))
    }
}

impl Paper {
    fn at(middle: Area) -> windows::core::Result<Option<Paper>> {
        let text = |p: PWSTR| unsafe {
            let s = p.to_string().unwrap_or_default();
            CoTaskMemFree(Some(p.0 as *const c_void));
            s
        };
        unsafe {
            let desktop: IDesktopWallpaper = CoCreateInstance(&DesktopWallpaper, None, CLSCTX_ALL)?;
            for i in 0..desktop.GetMonitorDevicePathCount()? {
                let id = desktop.GetMonitorDevicePathAt(i)?;
                // (one that is not connected now has no place)
                let screen = desktop.GetMonitorRECT(PCWSTR(id.0)).map(area).unwrap_or_default();
                if !screen.meets(&middle) {
                    CoTaskMemFree(Some(id.0 as *const c_void));
                    continue;
                }
                let file = desktop.GetWallpaper(PCWSTR(id.0)).map(text).unwrap_or_default();
                CoTaskMemFree(Some(id.0 as *const c_void));
                let [r, g, b, _] = desktop.GetBackgroundColor()?.0.to_le_bytes();
                let of = |i| GetSystemMetrics(i);
                return Ok(Some(Paper {
                    file: (!file.is_empty()).then(|| {
                        let changed = std::fs::metadata(&file).and_then(|m| m.modified()).ok();
                        (PathBuf::from(file), changed)
                    }),
                    how: desktop.GetPosition()?.0,
                    colour: [r, g, b],
                    screen,
                    all: Area { x: of(SM_XVIRTUALSCREEN), y: of(SM_YVIRTUALSCREEN), w: of(SM_CXVIRTUALSCREEN), h: of(SM_CYVIRTUALSCREEN) },
                }));
            }
        }
        Ok(None)
    }

    /// Its whole screen, `SMALLER` times smaller.
    fn paint(&self) -> Option<Pixmap> {
        let (w, h) = small(self.screen);
        let mut to = Pixmap::new(w, h)?;
        let [r, g, b] = self.colour;
        to.fill(tiny_skia::Color::from_rgba8(r, g, b, 255));
        if let Some(img) = self.file.as_ref().and_then(|(f, _)| read(f).or_else(|| read(&copy()?))) {
            self.lay(&img, &mut to);
        }
        Some(to)
    }

    /// Where the picture goes, from the screen's corner; None: side by side, as often as it fits.
    fn place(&self, (w, h): (u32, u32)) -> Option<Area> {
        let (w, h) = (w as f64, h as f64);
        let within = |a: Area, k: f64| {
            let (tw, th) = ((w * k).round() as i32, (h * k).round() as i32);
            Area { x: a.x - self.screen.x + (a.w - tw) / 2, y: a.y - self.screen.y + (a.h - th) / 2, w: tw, h: th }
        };
        let each = |a: Area| (a.w as f64 / w, a.h as f64 / h);
        let (kx, ky) = each(self.screen);
        Some(match self.how {
            i if i == DWPOS_TILE.0 => return None,
            i if i == DWPOS_CENTER.0 => within(self.screen, 1.0),
            i if i == DWPOS_STRETCH.0 => Area { x: 0, y: 0, ..self.screen },
            i if i == DWPOS_FIT.0 => within(self.screen, kx.min(ky)),
            i if i == DWPOS_SPAN.0 => {
                let (kx, ky) = each(self.all);
                within(self.all, kx.max(ky))
            }
            _ => within(self.screen, kx.max(ky)),
        })
    }

    fn lay(&self, img: &RgbImage, to: &mut Pixmap) {
        let (w, h) = img.dimensions();
        if w == 0 || h == 0 {
            return;
        }
        let (line, step) = (to.width() as usize * 4, SMALLER as i32);
        let Some(at) = self.place((w, h)) else {
            for (y, row) in to.data_mut().chunks_exact_mut(line).enumerate() {
                for (x, c) in row.chunks_exact_mut(4).enumerate() {
                    c[..3].copy_from_slice(&img.get_pixel((x as u32 * SMALLER + 2) % w, (y as u32 * SMALLER + 2) % h).0);
                }
            }
            return;
        };
        // only what is on the screen, in small pixels, and where that is in the picture
        let from = |a: i32, len: i32, most: u32| (a.max(0) / step, ((a + len + step - 1) / step).clamp(0, most as i32));
        let ((x0, x1), (y0, y1)) = (from(at.x, at.w, to.width()), from(at.y, at.h, to.height()));
        if x1 <= x0 || y1 <= y0 {
            return;
        }
        let back = |v: i32, a: i32, len: i32, most: u32| (((v * step - a).max(0) as f64 / len as f64 * most as f64) as u32).min(most);
        let (sx, sy) = (back(x0, at.x, at.w, w).min(w - 1), back(y0, at.y, at.h, h).min(h - 1));
        let (sw, sh) = ((back(x1, at.x, at.w, w) - sx).max(1), (back(y1, at.y, at.h, h) - sy).max(1));
        let cut = image::imageops::crop_imm(img, sx, sy, sw, sh);
        let part = image::imageops::thumbnail(&*cut, (x1 - x0) as u32, (y1 - y0) as u32);
        for (row, new) in to.data_mut().chunks_exact_mut(line).skip(y0 as usize).zip(part.rows()) {
            for (c, p) in row[x0 as usize * 4..].chunks_exact_mut(4).zip(new) {
                c[..3].copy_from_slice(&p.0);
            }
        }
    }
}

fn read(file: &Path) -> Option<RgbImage> {
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(256 << 20);
    let mut r = image::ImageReader::open(file).ok()?.with_guessed_format().ok()?;
    r.limits(limits);
    Some(r.decode().ok()?.into_rgb8())
}

/// Windows' own copy, for a picture of a kind that we can't read, or one that is gone.
fn copy() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("APPDATA")?).join(r"Microsoft\Windows\Themes\TranscodedWallpaper"))
}

/// A part of a picture; beyond its edges they go on.
fn cut(all: &Pixmap, (x, y): (i32, i32), (w, h): (u32, u32)) -> Option<Pixmap> {
    let mut to = Pixmap::new(w, h)?;
    let spot = |v: i32, i: usize, most: u32| v.saturating_add(i as i32).clamp(0, most as i32 - 1) as usize;
    for (i, row) in to.data_mut().chunks_exact_mut(w as usize * 4).enumerate() {
        let from = &all.data()[spot(y, i, all.height()) * all.width() as usize * 4..];
        for (j, c) in row.chunks_exact_mut(4).enumerate() {
            c.copy_from_slice(&from[spot(x, j, all.width()) * 4..][..4]);
        }
    }
    Some(to)
}

pub fn saving_power() -> bool {
    let mut p = SYSTEM_POWER_STATUS::default();
    let saver = unsafe { GetSystemPowerStatus(&mut p) }.is_ok() && p.SystemStatusFlag == 1;
    let (mut on, mut n) = (1u32, 4u32);
    let place = w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
    let known = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, place, w!("EnableTransparency"), RRF_RT_REG_DWORD, None, Some(&mut on as *mut _ as *mut c_void), Some(&mut n))
    };
    saver || (known.is_ok() && on == 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(w: u32, h: u32, c: [u8; 3]) -> Pixmap {
        let mut p = Pixmap::new(w, h).unwrap();
        p.fill(tiny_skia::Color::from_rgba8(c[0], c[1], c[2], 255));
        p
    }

    fn at(p: &Pixmap, x: u32, y: u32) -> [u8; 3] {
        let c = p.pixel(x, y).unwrap();
        [c.red(), c.green(), c.blue()]
    }

    /// Red on the left, blue on the right.
    fn two(w: u32, h: u32) -> RgbImage {
        RgbImage::from_fn(w, h, |x, _| image::Rgb(if x < w / 2 { [250, 0, 0] } else { [0, 0, 250] }))
    }

    #[test]
    fn each_way_to_lay_a_wallpaper() {
        let screen = Area { x: 800, y: 0, w: 800, h: 400 };
        let mut p = Paper { file: None, how: 0, colour: [7, 8, 9], screen, all: Area { x: 0, y: 0, w: 1600, h: 400 } };
        let mut lay = |how: i32, (w, h)| {
            p.how = how;
            let mut to = p.paint().unwrap();
            p.lay(&two(w, h), &mut to);
            assert_eq!((to.width(), to.height()), (200, 100));
            [at(&to, 1, 50), at(&to, 60, 50), at(&to, 140, 50), at(&to, 198, 50), at(&to, 60, 1)]
        };
        let (none, red, blue) = ([7, 8, 9], [250, 0, 0], [0, 0, 250]);
        assert_eq!(lay(DWPOS_CENTER.0, (400, 200)), [none, red, blue, none, none]);
        assert_eq!(lay(DWPOS_STRETCH.0, (10, 90)), [red, red, blue, blue, red]);
        assert_eq!(lay(DWPOS_FIT.0, (300, 300)), [none, red, blue, none, red]);
        assert_eq!(lay(4, (300, 300)), [red, red, blue, blue, red], "it fills the screen");
        assert_eq!(lay(4, (20_000, 20))[1..3], [red, blue], "however long it is");
        assert_eq!(lay(DWPOS_SPAN.0, (1600, 400)), [blue; 5], "its right half is on this screen");
        assert_eq!(lay(DWPOS_TILE.0, (400, 100)), [red, blue, red, blue, blue]);
        // a screen whose sides are no multiples of four: up to its last pixel
        let screen = Area { x: 0, y: 0, w: 1366, h: 1050 };
        let p = Paper { file: None, how: 4, colour: [7, 8, 9], screen, all: screen };
        let mut to = p.paint().unwrap();
        p.lay(&two(683, 525), &mut to);
        assert_eq!([at(&to, to.width() - 1, 9), at(&to, 9, to.height() - 1)], [blue, red]);
    }

    #[test]
    fn a_part_of_the_wallpaper() {
        let mut p = plain(4, 2, [1, 1, 1]);
        p.data_mut()[12..16].copy_from_slice(&[9, 9, 9, 255]);
        let c = cut(&p, (2, -1), (3, 2)).unwrap();
        assert_eq!([0, 1, 2].map(|x| at(&c, x, 1)[0]), [1, 9, 9]);
        assert_eq!(small(Area { x: 0, y: 0, w: 1101, h: 110 }), (276, 28));
    }

    /// Prints only times and sizes.
    #[test]
    #[ignore]
    fn real_wallpaper() {
        crate::control::prepare_thread();
        let part = Area { x: 100, y: 100, w: 1100, h: 110 };
        let mut wall = Wallpaper::default();
        for what in ["first", "again"] {
            let t = Instant::now();
            let got = wall.picture(part).map(|p| (p.width(), p.height()));
            println!("{what}: {got:?} after {:?}", t.elapsed());
        }
        let t = Instant::now();
        let p = Paper::at(part).unwrap().unwrap();
        println!("only asked: {:?}; a file: {}, screen {:?}, laid {}", t.elapsed(), p.file.is_some(), p.screen, p.how);
        println!("a file we can read: {:?}", p.file.map(|(f, _)| read(&f).is_some()));
        let t = Instant::now();
        println!("saving power: {}, {:?}", saving_power(), t.elapsed());
    }
}
