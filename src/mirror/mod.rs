//! The camera as a mirror. It is on only while its page is open, and nothing is ever written
//! down: each picture is gone with the next one.
//!   Windows: Media Foundation
//!   Linux:   `ffmpeg`, if installed, from /dev/video0

#[cfg_attr(windows, path = "windows.rs")]
#[cfg_attr(unix, path = "linux.rs")]
mod imp;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use tiny_skia::Pixmap;

use crate::model::{AppEvent, Tx};

/// Why there is no picture.
#[derive(Clone, Debug, PartialEq)]
pub enum Fault {
    /// No camera is there.
    None,
    /// The system does not let programs use it.
    NotAllowed,
    /// Another program has it.
    Busy,
    /// No `ffmpeg` (Linux).
    #[cfg_attr(windows, allow(dead_code))]
    NoReader,
    Other(String),
}

/// What the page shows. Pictures are as large as it asked for, and mirrored.
#[derive(Clone, Debug, Default)]
pub enum View {
    /// It takes a moment until there is one.
    #[default]
    Starting,
    Picture(Arc<Pixmap>),
    Failed(Fault),
}

/// Between the camera's thread and the window.
struct Shared {
    over: AtomicBool,
    /// Newer than what the window has; it has been told.
    new: Mutex<Option<View>>,
    tx: Mutex<Tx>,
}

impl Shared {
    /// False: the window is gone, or wants no more.
    fn give(&self, v: View) -> bool {
        if self.over() {
            return false;
        }
        // (told once, however many come until it looks)
        let told = self.new.lock().is_ok_and(|mut n| n.replace(v).is_some());
        told || self.tx.lock().is_ok_and(|tx| tx.send_event(AppEvent::Mirror).is_ok())
    }

    fn over(&self) -> bool {
        self.over.load(Ordering::Relaxed)
    }
}

/// The camera is on until this is dropped.
pub struct Camera {
    shared: Arc<Shared>,
    stop: imp::Stop,
}

impl Camera {
    /// Sends `AppEvent::Mirror` when there is something new to `take`. `size`: in pixels.
    pub fn start(size: (u32, u32), tx: Tx) -> Camera {
        let shared = Arc::new(Shared { over: AtomicBool::new(false), new: Mutex::new(None), tx: Mutex::new(tx) });
        let (s, stop) = (shared.clone(), imp::Stop::default());
        let handle = stop.clone();
        let _ = std::thread::Builder::new().name("mirror".into()).spawn(move || {
            crate::control::prepare_thread();
            if let Err(f) = imp::run(size, &s, &handle) {
                s.give(View::Failed(f));
            }
        });
        Camera { shared, stop }
    }

    pub fn take(&self) -> Option<View> {
        self.shared.new.lock().ok()?.take()
    }
}

impl Drop for Camera {
    fn drop(&mut self) {
        self.shared.over.store(true, Ordering::Relaxed);
        self.stop.now();
    }
}

/// The middle of a picture of `w` by `h` pixels (blue, green, red, nothing; a line every `stride`
/// bytes, from the bottom up when that is negative), as large as it fits, mirrored.
#[cfg_attr(unix, allow(dead_code))]
fn mirrored(data: &[u8], (w, h): (usize, usize), stride: isize, (tw, th): (u32, u32)) -> Option<Pixmap> {
    let line = stride.unsigned_abs();
    if w < 2 || h < 2 || line < w * 4 || data.len() < line * (h - 1) + w * 4 {
        return None;
    }
    let mut to = Pixmap::new(tw, th)?;
    // (in 256ths of a pixel)
    let k = (w as f32 / tw as f32).min(h as f32 / th as f32);
    let (x0, y0) = ((w as f32 - tw as f32 * k) / 2.0, (h as f32 - th as f32 * k) / 2.0);
    let spot = |from: f32, i: u32, most: usize| -> (usize, u32) {
        let at = ((from + (i as f32 + 0.5) * k - 0.5).max(0.0) * 256.0) as usize;
        ((at >> 8).min(most - 2), if at >> 8 > most - 2 { 256 } else { (at & 255) as u32 })
    };
    let columns: Vec<(usize, u32)> = (0..tw).rev().map(|i| spot(x0, i, w)).map(|(x, f)| (x * 4, f)).collect();
    let row = |y: usize| {
        let y = if stride < 0 { h - 1 - y } else { y };
        &data[y * line..y * line + w * 4]
    };
    for (i, out) in to.data_mut().chunks_exact_mut(tw as usize * 4).enumerate() {
        let (y, fy) = spot(y0, i as u32, h);
        let (a, b) = (row(y), row(y + 1));
        for (c, (x, fx)) in out.chunks_exact_mut(4).zip(&columns) {
            let mix = |i: usize| {
                let above = a[x + i] as u32 * (256 - fx) + a[x + 4 + i] as u32 * fx;
                let below = b[x + i] as u32 * (256 - fx) + b[x + 4 + i] as u32 * fx;
                ((above * (256 - fy) + below * fy) >> 16) as u8
            };
            c.copy_from_slice(&[mix(2), mix(1), mix(0), 255]);
        }
    }
    Some(to)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Red grows to the right, green down.
    fn picture(w: usize, h: usize, stride: usize) -> Vec<u8> {
        let mut d = vec![0; stride * h];
        for y in 0..h {
            for x in 0..w {
                d[y * stride + x * 4..y * stride + x * 4 + 4].copy_from_slice(&[9, y as u8, x as u8, 0]);
            }
        }
        d
    }

    #[test]
    fn like_in_a_mirror() {
        let d = picture(160, 90, 700);
        let p = mirrored(&d, (160, 90), 700, (160, 90)).unwrap();
        let at = |p: &Pixmap, x, y| { let c = p.pixel(x, y).unwrap(); (c.red(), c.green(), c.blue(), c.alpha()) };
        assert_eq!((at(&p, 0, 0), at(&p, 159, 0), at(&p, 100, 40)), ((159, 0, 9, 255), (0, 0, 9, 255), (59, 40, 9, 255)));
        // from the bottom up
        let p = mirrored(&d, (160, 90), -700, (160, 90)).unwrap();
        assert_eq!((at(&p, 159, 0), at(&p, 159, 89)), ((0, 89, 9, 255), (0, 0, 9, 255)));
    }

    #[test]
    fn cut_to_the_shape_and_made_to_fit() {
        // an old camera, 4:3: above and below are cut off
        let p = mirrored(&picture(200, 150, 800), (200, 150), 800, (320, 180)).unwrap();
        let (first, last) = (p.pixel(0, 0).unwrap(), p.pixel(319, 179).unwrap());
        assert!((197..=199).contains(&first.red()) && (18..=20).contains(&first.green()), "{first:?}");
        assert!(last.red() <= 1 && (130..=132).contains(&last.green()), "{last:?}");
        assert!(mirrored(&[0; 100], (200, 150), 800, (320, 180)).is_none(), "less than it says");
    }

    /// Turns the camera on for a moment. Prints no pictures: only their size and how many.
    #[test]
    #[ignore]
    fn real_camera() {
        crate::control::prepare_thread();
        println!("{:?}", imp::try_out(std::time::Duration::from_secs(4), (880, 495)));
    }
}
