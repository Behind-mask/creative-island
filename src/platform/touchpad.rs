//! Three fingers that move down on the touchpad: Windows is about to put the windows away. It says so to
//! nobody, but a touchpad tells every program that asks where the fingers are. Only how many there are and
//! how far they have moved is looked at, and nothing of it is kept.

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
const Y: u16 = 0x31;
/// So far down (of the touchpad's height) it is a swipe.
const FAR: f32 = 0.012;

/// What the fingers do.
#[derive(Default)]
struct Swipe {
    /// Where the first one was, at the highest, since there are three.
    top: Option<f32>,
}

impl Swipe {
    /// `fingers`: so many are there; `y`: where the first of them is, from 0 (above) to 1. True: down it goes.
    fn feed(&mut self, fingers: u32, y: f32) -> bool {
        match fingers {
            // (some tell about one finger after the other, and only with the first how many there are)
            0 => false,
            1 | 2 => {
                self.top = None;
                false
            }
            _ => {
                let top = self.top.map_or(y, |t| t.min(y));
                self.top = Some(top);
                y - top > FAR
            }
        }
    }
}

/// What a touchpad says about how it tells.
struct Pad {
    device: isize,
    // (eight bytes each: Windows wants it aligned)
    data: Vec<u64>,
    /// Which part of a report the first finger is, and the largest number for its place.
    finger: u16,
    high: i32,
}

#[derive(Default)]
pub struct Touchpad {
    pad: Option<Pad>,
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

    /// What came with WM_INPUT. True: three fingers move down.
    pub fn is_swiped(&mut self, l: LPARAM) -> bool {
        let mut buf = [0u64; 64];
        let mut n = size_of_val(&buf) as u32;
        let head = size_of::<RAWINPUTHEADER>();
        // SAFETY: Windows writes at most `n` bytes.
        let got = unsafe { GetRawInputData(HRAWINPUT(l.0 as *mut _), RID_INPUT, Some(buf.as_mut_ptr() as *mut _), &mut n, head as u32) };
        if got == u32::MAX || (got as usize) < head + 8 {
            return false;
        }
        // SAFETY: that much was written, and it begins with one of these.
        let (h, bytes) = unsafe { (&*(buf.as_ptr() as *const RAWINPUTHEADER), std::slice::from_raw_parts(buf.as_ptr() as *const u8, got as usize)) };
        if h.dwType != RIM_TYPEHID.0 {
            return false;
        }
        let number = |at: usize| u32::from_ne_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]) as usize;
        let (size, count) = (number(head), number(head + 4));
        let device = h.hDevice.0 as isize;
        if self.pad.as_ref().is_none_or(|p| p.device != device) {
            self.pad = Pad::new(h);
        }
        let Some(pad) = &self.pad else { return false };
        let reports = bytes[head + 8..].chunks_exact(size.max(1)).take(count);
        reports.fold(false, |swiped, r| swiped | pad.read(r).is_some_and(|(fingers, y)| self.swipe.feed(fingers, y)))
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
        Some(Pad { device: h.hDevice.0 as isize, finger: first.LinkCollection, high: first.LogicalMax.max(1), data })
    }

    /// How many fingers, and where the first is.
    fn read(&self, report: &[u8]) -> Option<(u32, f32)> {
        let get = |page, part, what| {
            let mut v = 0;
            // SAFETY: the data is of the device that has sent this.
            let r = unsafe { HidP_GetUsageValue(HidP_Input, page, part, what, &mut v, PHIDP_PREPARSED_DATA(self.data.as_ptr() as isize), report) };
            (r == HIDP_STATUS_SUCCESS).then_some(v)
        };
        Some((get(DIGITIZER, None, COUNT)?, get(DESKTOP, Some(self.finger), Y)? as f32 / self.high as f32))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_three_that_go_down() {
        let run = |all: &[(u32, f32)]| {
            let mut s = Swipe::default();
            all.iter().map(|(n, y)| s.feed(*n, *y)).collect::<Vec<_>>()
        };
        assert_eq!(run(&[(3, 0.40), (3, 0.405), (3, 0.42), (3, 0.5)]), [false, false, true, true]);
        assert!(!run(&[(1, 0.1), (1, 0.9), (2, 0.1), (2, 0.9)]).contains(&true), "scrolling and pointing");
        assert!(!run(&[(3, 0.8), (3, 0.6), (3, 0.3)]).contains(&true), "up");
        assert_eq!(run(&[(3, 0.8), (3, 0.3), (3, 0.35)]), [false, false, true], "up, and down again");
        assert!(!run(&[(3, 0.2), (1, 0.9), (3, 0.9), (3, 0.905)]).contains(&true), "lifted in between");
        assert_eq!(run(&[(3, 0.4), (0, 0.9), (3, 0.42)]), [false, false, true], "a report about another finger");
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
