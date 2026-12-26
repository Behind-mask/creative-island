//! Three fingers that move down or up on the touchpad: Windows is about to put the windows away, or back. It says so to
//! nobody, but a touchpad tells every program that asks where the fingers are. Only how many there are and
//! how far they have moved is looked at, and nothing of it is kept.

use std::time::{Duration, Instant};

use windows::Win32::Devices::HumanInterfaceDevice::{HidP_GetUsageValue, HidP_GetValueCaps, HidP_Input, HIDP_STATUS_SUCCESS, HIDP_VALUE_CAPS, PHIDP_PREPARSED_DATA};
use windows::Win32::Foundation::{HWND, LPARAM};
use windows::Win32::UI::Input::{
    GetRawInputData, GetRawInputDeviceInfoW, RegisterRawInputDevices, HRAWINPUT, RAWINPUTDEVICE, RAWINPUTHEADER, RIDEV_INPUTSINK, RIDEV_REMOVE, RIDI_PREPARSEDDATA, RID_INPUT, RIM_TYPEHID,
};

/// The page of touch devices, and what is asked for there; and where a finger is.
const DIGITIZER: u16 = 0x0D;
const TOUCHPAD: u16 = 0x05;
const COUNT: u16 = 0x54;
const DESKTOP: u16 = 0x01;
const X: u16 = 0x30;
const Y: u16 = 0x31;
/// So far down (of the touchpad's height) it is a swipe.
const FAR: f32 = 0.012;

/// When nothing was told for so long, the fingers were lifted.
const LIFTED: Duration = Duration::from_millis(100);

/// What the fingers do.
#[derive(Default)]
struct Swipe {
    /// Where the first one was at the highest and at the lowest, since there are three.
    ends: Option<[(f32, f32); 2]>,
    last: Option<Instant>,
    /// It was told already.
    told: bool,
}

impl Swipe {
    /// `fingers`: so many are there; `x`, `y`: where the first of them is, in heights of the touchpad from its
    /// upper corner. Once, when it goes down (true) or up, and not to the side.
    fn feed(&mut self, fingers: u32, at: (f32, f32), now: Instant) -> Option<bool> {
        // (some tell about one finger after the other, and only with the first how many there are)
        if fingers == 0 {
            return None;
        }
        let lifted = self.last.replace(now).is_none_or(|l| now.saturating_duration_since(l) > LIFTED);
        if fingers < 3 || lifted {
            (self.ends, self.told) = (None, false);
        }
        if fingers < 3 {
            return None;
        }
        let [mut top, mut low] = self.ends.unwrap_or([at; 2]);
        if at.1 < top.1 {
            top = at;
        }
        if at.1 > low.1 {
            low = at;
        }
        self.ends = Some([top, low]);
        let far = |from: (f32, f32)| (at.1 - from.1).abs() > FAR && (at.1 - from.1).abs() > (at.0 - from.0).abs();
        let way = if far(top) { Some(true) } else if far(low) { Some(false) } else { None };
        let way = way.filter(|_| !self.told);
        self.told |= way.is_some();
        way
    }
}

/// What a touchpad says about how it tells.
struct Pad {
    // (eight bytes each: Windows wants it aligned)
    data: Vec<u64>,
    /// Which part of a report the first finger is, and the largest number for its place.
    finger: u16,
    high: i32,
}

#[derive(Default)]
pub struct Touchpad {
    /// The device that told last, and how it is read; None: it can't be.
    pad: Option<(isize, Option<Pad>)>,
    swipe: Swipe,
}

fn ask(window: Option<HWND>) -> bool {
    let d = RAWINPUTDEVICE { usUsagePage: DIGITIZER, usUsage: TOUCHPAD, dwFlags: if window.is_some() { RIDEV_INPUTSINK } else { RIDEV_REMOVE }, hwndTarget: window.unwrap_or_default() };
    // SAFETY: one of these, of that size.
    unsafe { RegisterRawInputDevices(&[d], size_of::<RAWINPUTDEVICE>() as u32) }.is_ok()
}

impl Touchpad {
    /// WM_INPUT comes to this window from now on, whoever is in front.
    pub fn listen(window: HWND) -> Touchpad {
        ask(Some(window));
        Touchpad::default()
    }

    /// What came with WM_INPUT. Three fingers move down (true) or up.
    pub fn swiped(&mut self, l: LPARAM) -> Option<bool> {
        let mut buf = [0u64; 64];
        let mut n = size_of_val(&buf) as u32;
        let head = size_of::<RAWINPUTHEADER>();
        // SAFETY: Windows writes at most `n` bytes.
        let got = unsafe { GetRawInputData(HRAWINPUT(l.0 as *mut _), RID_INPUT, Some(buf.as_mut_ptr() as *mut _), &mut n, head as u32) };
        if got == u32::MAX || (got as usize) < head + 8 {
            return None;
        }
        // SAFETY: that much was written, and it begins with one of these.
        let (h, bytes) = unsafe { (&*(buf.as_ptr() as *const RAWINPUTHEADER), std::slice::from_raw_parts(buf.as_ptr() as *const u8, got as usize)) };
        if h.dwType != RIM_TYPEHID.0 {
            return None;
        }
        let number = |at: usize| u32::from_ne_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]) as usize;
        let (size, count) = (number(head), number(head + 4));
        let device = h.hDevice.0 as isize;
        if self.pad.as_ref().is_none_or(|p| p.0 != device) {
            self.pad = Some((device, Pad::new(h)));
        }
        let Some((_, Some(pad))) = &self.pad else { return None };
        let now = Instant::now();
        let reports = bytes[head + 8..].chunks_exact(size.max(1)).take(count);
        reports.filter_map(|r| pad.read(r)).fold(None, |swiped, (fingers, at)| self.swipe.feed(fingers, at, now).or(swiped))
    }
}

impl Drop for Touchpad {
    fn drop(&mut self) {
        ask(None);
    }
}

impl Pad {
    fn new(h: &RAWINPUTHEADER) -> Option<Pad> {
        let mut n = 0;
        // SAFETY: first how much there is, and then room for that.
        let data = unsafe {
            GetRawInputDeviceInfoW(Some(h.hDevice), RIDI_PREPARSEDDATA, None, &mut n);
            let mut data = vec![0u64; (n as usize).div_ceil(8)];
            let got = GetRawInputDeviceInfoW(Some(h.hDevice), RIDI_PREPARSEDDATA, Some(data.as_mut_ptr() as *mut _), &mut n);
            if n == 0 || got == u32::MAX {
                return None;
            }
            data
        };
        let mut caps = vec![HIDP_VALUE_CAPS::default(); 128];
        let mut many = caps.len() as u16;
        // SAFETY: there is room for so many.
        let ok = unsafe { HidP_GetValueCaps(HidP_Input, caps.as_mut_ptr(), &mut many, PHIDP_PREPARSED_DATA(data.as_ptr() as isize)) } == HIDP_STATUS_SUCCESS;
        // SAFETY: when it is no range, there is a single usage in it.
        let first = caps.iter().take(many as usize).filter(|c| ok && c.UsagePage == DESKTOP && c.IsRange == 0 && unsafe { c.Anonymous.NotRange.Usage } == Y).min_by_key(|c| c.LinkCollection)?;
        Some(Pad { finger: first.LinkCollection, high: first.LogicalMax.max(1), data })
    }

    /// How many fingers, and where the first is (in heights).
    fn read(&self, report: &[u8]) -> Option<(u32, (f32, f32))> {
        let get = |page, part, what| {
            let mut v = 0;
            // SAFETY: the data is of the device that has sent this.
            let r = unsafe { HidP_GetUsageValue(HidP_Input, page, part, what, &mut v, PHIDP_PREPARSED_DATA(self.data.as_ptr() as isize), report) };
            (r == HIDP_STATUS_SUCCESS).then_some(v)
        };
        let place = |what| Some(get(DESKTOP, Some(self.finger), what)? as f32 / self.high as f32);
        Some((get(DIGITIZER, None, COUNT)?, (place(X)?, place(Y)?)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_three_that_go_up_or_down() {
        // so many fingers, where (sideways, down), and so many milliseconds later
        let run = |all: &[(u32, f32, f32, u64)]| {
            let (mut s, mut t) = (Swipe::default(), Instant::now());
            all.iter().map(|(n, x, y, ms)| {
                t += Duration::from_millis(*ms);
                s.feed(*n, (*x, *y), t)
            }).collect::<Vec<_>>()
        };
        let none = |all: &[(u32, f32, f32, u64)]| run(all).iter().all(Option::is_none);
        let (down, up) = (Some(true), Some(false));
        assert_eq!(run(&[(3, 0.5, 0.40, 8), (3, 0.5, 0.405, 8), (3, 0.5, 0.42, 8), (3, 0.5, 0.5, 8), (3, 0.5, 0.6, 8)]), [None, None, down, None, None], "once");
        assert_eq!(run(&[(3, 0.5, 0.8, 8), (3, 0.5, 0.6, 8), (3, 0.5, 0.3, 8), (3, 0.5, 0.5, 8)]), [None, up, None, None], "up");
        assert!(none(&[(1, 0.5, 0.1, 8), (1, 0.5, 0.9, 8), (2, 0.5, 0.1, 8), (2, 0.5, 0.9, 8)]), "scrolling and pointing");
        assert!(none(&[(3, 0.2, 0.40, 8), (3, 0.3, 0.42, 8), (3, 0.6, 0.45, 8)]), "to the side");
        assert!(none(&[(3, 0.5, 0.2, 8), (1, 0.5, 0.9, 8), (3, 0.5, 0.9, 8), (3, 0.5, 0.905, 8)]), "lifted in between");
        assert!(none(&[(3, 0.5, 0.2, 8), (3, 0.5, 0.8, 400), (3, 0.5, 0.805, 8)]), "lifted, and nobody said so");
        assert_eq!(run(&[(3, 0.5, 0.2, 8), (3, 0.5, 0.3, 8), (3, 0.5, 0.2, 400), (3, 0.5, 0.3, 8)]), [None, down, None, down], "twice");
        assert_eq!(run(&[(3, 0.5, 0.4, 8), (0, 0.5, 0.9, 8), (3, 0.5, 0.42, 8)]), [None, None, down], "a report about another finger");
    }

    /// Whether this computer's touchpad can be read: put fingers on it. cargo test real_touchpad -- --ignored --nocapture
    #[test]
    #[ignore = "needs a touchpad"]
    fn real_touchpad() {
        use windows::core::w;
        use windows::Win32::UI::WindowsAndMessaging::*;
        let h = unsafe { CreateWindowExW(Default::default(), w!("STATIC"), w!(""), WS_POPUP, 0, 0, 1, 1, None, None, None, None) }.unwrap();
        assert!(ask(Some(h)));
        println!("listening");
        ask(None);
    }
}
