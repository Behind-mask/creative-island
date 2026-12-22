//! What the computer says about itself: the battery.

/// Charge from 0 to 1 and whether it is charging. None: this computer has no battery.
pub fn battery() -> Option<(f32, bool)> {
    read()
}

#[cfg(all(unix, not(target_os = "macos")))]
fn read() -> Option<(f32, bool)> {
    from_folder(std::path::Path::new("/sys/class/power_supply"))
}

/// All batteries of the computer as one. Those of mice, keyboards and headsets are left out.
#[cfg(all(unix, not(target_os = "macos")))]
fn from_folder(dir: &std::path::Path) -> Option<(f32, bool)> {
    let (mut energy, mut levels, mut charging) = (Vec::new(), Vec::new(), false);
    for e in std::fs::read_dir(dir).ok()?.flatten() {
        let text = |name: &str| std::fs::read_to_string(e.path().join(name)).ok().map(|s| s.trim().to_string());
        let number = |name: &str| text(name).and_then(|s| s.parse::<f64>().ok());
        if text("type").as_deref() != Some("Battery")
            || text("scope").as_deref() == Some("Device")
            || text("present").as_deref() == Some("0")
        {
            continue;
        }
        // in µWh, or in µAh: then times the voltage
        let volts = number("voltage_min_design").or(number("voltage_now")).unwrap_or(1e6) / 1e6;
        let pair = |now: &str, full: &str, k: f64| Some((number(now)? * k, number(full).filter(|f| *f > 0.0)? * k));
        let e = pair("energy_now", "energy_full", 1.0).or_else(|| pair("charge_now", "charge_full", volts));
        let Some(level) = number("capacity").map(|c| c / 100.0).or(e.map(|(now, full)| now / full)) else { continue };
        levels.push(level);
        energy.extend(e);
        charging |= text("status").as_deref() == Some("Charging");
    }
    let level = match levels.len() {
        0 => return None,
        1 => levels[0], // what other programs show too
        n if energy.len() == n => energy.iter().map(|e| e.0).sum::<f64>() / energy.iter().map(|e| e.1).sum::<f64>(),
        n => levels.iter().sum::<f64>() / n as f64,
    };
    Some((level.clamp(0.0, 1.0) as f32, charging))
}

#[cfg(windows)]
fn read() -> Option<(f32, bool)> {
    use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    let mut s = SYSTEM_POWER_STATUS::default();
    // SAFETY: it only fills in the structure.
    unsafe { GetSystemPowerStatus(&mut s) }.ok()?;
    // 255: unknown; flag 128: no battery, 8: charging
    if s.BatteryLifePercent > 100 || s.BatteryFlag == 255 || s.BatteryFlag & 128 != 0 {
        return None;
    }
    Some((s.BatteryLifePercent as f32 / 100.0, s.BatteryFlag & 8 != 0))
}

#[cfg(target_os = "macos")]
fn read() -> Option<(f32, bool)> {
    use std::ffi::{c_char, c_void, CStr};
    type Ref = *const c_void;
    const UTF8: u32 = 0x0800_0100;
    const INT: isize = 9; // kCFNumberIntType

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFRelease(v: Ref);
        fn CFArrayGetCount(a: Ref) -> isize;
        fn CFArrayGetValueAtIndex(a: Ref, i: isize) -> Ref;
        fn CFDictionaryGetValue(d: Ref, key: Ref) -> Ref;
        fn CFStringCreateWithCString(alloc: Ref, s: *const c_char, encoding: u32) -> Ref;
        fn CFEqual(a: Ref, b: Ref) -> u8;
        fn CFNumberGetValue(n: Ref, kind: isize, to: *mut c_void) -> u8;
        fn CFBooleanGetValue(b: Ref) -> u8;
    }
    #[link(name = "IOKit", kind = "framework")]
    unsafe extern "C" {
        fn IOPSCopyPowerSourcesInfo() -> Ref;
        fn IOPSCopyPowerSourcesList(info: Ref) -> Ref;
        fn IOPSGetPowerSourceDescription(info: Ref, source: Ref) -> Ref;
    }

    // SAFETY: what "Copy" and "Create" functions return is released once, what "Get"
    // functions return is only used while its owner is alive, and null is checked for.
    unsafe {
        let string = |s: &CStr| CFStringCreateWithCString(std::ptr::null(), s.as_ptr(), UTF8);
        let get = |d: Ref, key: &CStr| {
            let k = string(key);
            if k.is_null() {
                return k;
            }
            let v = CFDictionaryGetValue(d, k);
            CFRelease(k);
            v
        };
        let number = |d: Ref, key: &CStr| {
            let (v, mut n) = (get(d, key), 0i32);
            (!v.is_null() && CFNumberGetValue(v, INT, (&raw mut n).cast()) != 0).then_some(n as f32)
        };
        let info = IOPSCopyPowerSourcesInfo();
        if info.is_null() {
            return None;
        }
        let list = IOPSCopyPowerSourcesList(info);
        let mut found = None;
        if !list.is_null() {
            let internal = string(c"InternalBattery");
            for i in 0..CFArrayGetCount(list) {
                let d = IOPSGetPowerSourceDescription(info, CFArrayGetValueAtIndex(list, i));
                if d.is_null() || internal.is_null() {
                    continue;
                }
                let kind = get(d, c"Type");
                if kind.is_null() || CFEqual(kind, internal) == 0 {
                    continue;
                }
                if let (Some(now), Some(max)) = (number(d, c"Current Capacity"), number(d, c"Max Capacity").filter(|m| *m > 0.0)) {
                    let charging = get(d, c"Is Charging");
                    found = Some(((now / max).clamp(0.0, 1.0), !charging.is_null() && CFBooleanGetValue(charging) != 0));
                    break;
                }
            }
            if !internal.is_null() {
                CFRelease(internal);
            }
            CFRelease(list);
        }
        CFRelease(info);
        found
    }
}

#[cfg(all(test, unix, not(target_os = "macos")))]
mod tests {
    use super::*;

    /// A folder like /sys/class/power_supply: "name: file=value file=value".
    fn read(name: &str, supplies: &[&str]) -> Option<(f32, bool)> {
        let dir = std::env::temp_dir().join(format!("creative-island-power-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for s in supplies {
            let (n, files) = s.split_once(": ").unwrap();
            std::fs::create_dir_all(dir.join(n)).unwrap();
            for f in files.split(' ') {
                let (k, v) = f.split_once('=').unwrap();
                std::fs::write(dir.join(n).join(k), format!("{v}\n")).unwrap();
            }
        }
        let r = from_folder(&dir);
        std::fs::remove_dir_all(&dir).unwrap();
        r
    }

    const MAINS: &str = "ADP1: type=Mains online=1";
    const MOUSE: &str = "hidpp_battery_0: type=Battery scope=Device capacity=15 status=Discharging";

    #[test]
    fn no_battery() {
        assert_eq!(read("none", &[MAINS, MOUSE]), None, "a mouse is not the computer");
        assert_eq!(read("gone", &["BAT0: type=Battery present=0 capacity=0"]), None);
        assert_eq!(from_folder(std::path::Path::new("/nonexistent")), None);
    }

    #[test]
    fn one_battery() {
        let bat = "BAT0: type=Battery present=1 status=Charging capacity=42 energy_now=21000000 energy_full=50000000";
        assert_eq!(read("one", &[MAINS, bat, MOUSE]), Some((0.42, true)));
        assert_eq!(read("bare", &["BAT0: type=Battery status=Full charge_now=300 charge_full=400"]), Some((0.75, false)));
    }

    #[test]
    fn two_batteries_count_by_their_size() {
        let a = "BAT0: type=Battery status=Discharging capacity=100 energy_now=20000000 energy_full=20000000";
        let b = "BAT1: type=Battery status=Charging capacity=50 energy_now=30000000 energy_full=60000000";
        assert_eq!(read("two", &[a, b]), Some((0.625, true)));
        // one in µAh: 3 Ah at 10 V of 6 Ah
        let c = "BAT1: type=Battery status=Unknown capacity=50 charge_now=3000000 charge_full=6000000 voltage_min_design=10000000";
        assert_eq!(read("mixed", &[a, c]), Some((0.625, false)));
        assert_eq!(read("percent", &[a, "BAT1: type=Battery capacity=50"]), Some((0.75, false)));
    }
}
