//! Reading and setting the brightness of every screen that allows it.
//!   Windows: WMI for the built-in screen, DDC/CI for monitors on a cable
//!   Linux:   the backlight, set through logind (no special rights needed)

use super::Screen;

/// The built-in screen; the others count from 1.
const BUILT_IN: u32 = 0;

pub fn look() -> Vec<Screen> {
    let own = crate::brightness::read().map(|l| Screen { id: BUILT_IN, name: String::new(), built_in: true, level: (l / 100.0) as f32 });
    own.into_iter().chain(imp::others()).collect()
}

/// `level`: from 0 to 1. A built-in screen stays readable at 0.
pub fn set(id: u32, level: f32) -> Result<(), String> {
    if !level.is_finite() {
        return Err("not a level".into());
    }
    let level = level.clamp(0.0, 1.0);
    if id == BUILT_IN {
        return crate::brightness::set((level as f64 * 100.0).round().max(1.0));
    }
    imp::set_other(id, level)
}

/// From a monitor's own range to 0..1 and back.
#[cfg(any(windows, test))]
fn part(now: u32, min: u32, max: u32) -> f32 {
    if max <= min { 0.0 } else { (now.clamp(min, max) - min) as f32 / (max - min) as f32 }
}

#[cfg(any(windows, test))]
fn value(part: f32, min: u32, max: u32) -> u32 {
    min + (part.clamp(0.0, 1.0) * max.saturating_sub(min) as f32).round() as u32
}

#[cfg(windows)]
mod imp {
    use windows::core::BOOL;
    use windows::Win32::Devices::Display::{
        DestroyPhysicalMonitors, GetMonitorBrightness, GetNumberOfPhysicalMonitorsFromHMONITOR, GetPhysicalMonitorsFromHMONITOR,
        SetMonitorBrightness, PHYSICAL_MONITOR,
    };
    use windows::Win32::Foundation::{LPARAM, RECT};
    use windows::Win32::Graphics::Gdi::{EnumDisplayMonitors, HDC, HMONITOR};

    use super::{part, value, Screen};

    unsafe extern "system" fn note(m: HMONITOR, _: HDC, _: *mut RECT, to: LPARAM) -> BOOL {
        unsafe { (*(to.0 as *mut Vec<HMONITOR>)).push(m) };
        true.into()
    }

    /// Every monitor that answers about its brightness, with its number and range. A built-in
    /// screen does not answer here.
    fn each(mut f: impl FnMut(u32, &PHYSICAL_MONITOR, (u32, u32, u32))) {
        let mut displays: Vec<HMONITOR> = Vec::new();
        unsafe {
            let _ = EnumDisplayMonitors(None, None, Some(note), LPARAM(&mut displays as *mut _ as isize));
        }
        let mut id = 0;
        for d in displays {
            let mut n = 0;
            if unsafe { GetNumberOfPhysicalMonitorsFromHMONITOR(d, &mut n) }.is_err() {
                continue;
            }
            let mut all = vec![PHYSICAL_MONITOR::default(); n as usize];
            if unsafe { GetPhysicalMonitorsFromHMONITOR(d, &mut all) }.is_err() {
                continue;
            }
            for m in &all {
                id += 1; // also for those that don't answer: the numbers must stay the same
                let (mut min, mut now, mut max) = (0, 0, 0);
                if unsafe { GetMonitorBrightness(m.hPhysicalMonitor, &mut min, &mut now, &mut max) } != 0 && max > min {
                    f(id, m, (min, now, max));
                }
            }
            let _ = unsafe { DestroyPhysicalMonitors(&all) };
        }
    }

    pub fn others() -> Vec<Screen> {
        let mut out = Vec::new();
        each(|id, m, (min, now, max)| {
            let text = m.szPhysicalMonitorDescription; // (a copy: the struct is packed)
            let end = text.iter().position(|c| *c == 0).unwrap_or(text.len());
            let name = String::from_utf16_lossy(&text[..end]);
            // "Generic PnP Monitor", in the system's language, says nothing
            let name = if name.contains("PnP") { String::new() } else { name };
            out.push(Screen { id, name, built_in: false, level: part(now, min, max) });
        });
        out
    }

    pub fn set_other(wanted: u32, level: f32) -> Result<(), String> {
        let mut done = Err(crate::i18n::t("control.gone").to_string());
        each(|id, m, (min, _, max)| {
            if id == wanted {
                done = if unsafe { SetMonitorBrightness(m.hPhysicalMonitor, value(level, min, max)) } != 0 {
                    Ok(())
                } else {
                    Err(windows::core::Error::from_thread().message().to_string())
                };
            }
        });
        done
    }
}

#[cfg(unix)]
mod imp {
    use super::Screen;

    /// Monitors on a cable would need rights on the I2C bus that people don't have.
    pub fn others() -> Vec<Screen> {
        Vec::new()
    }

    pub fn set_other(_: u32, _: f32) -> Result<(), String> {
        Err(crate::i18n::t("control.gone").into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_monitors_own_range() {
        assert_eq!([part(20, 20, 120), part(70, 20, 120), part(500, 20, 120), part(5, 9, 9)], [0.0, 0.5, 1.0, 0.0]);
        assert_eq!([value(0.0, 20, 120), value(0.5, 20, 120), value(9.0, 20, 120)], [20, 70, 120]);
        for v in 0..=100 {
            assert_eq!(value(part(v, 0, 100), 0, 100), v);
        }
    }
}
