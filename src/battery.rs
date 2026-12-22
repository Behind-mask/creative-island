//! Watching the battery, per operating system: each change is sent as `AppEvent::Battery`.
//! Computers without a battery send nothing.
//!   Linux:   /sys/class/power_supply, read every 2 seconds
//!   Windows: GetSystemPowerStatus, every 2 seconds

use std::time::Duration;

use crate::model::{AppEvent, Tx};

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Reading {
    pub percent: u8,
    pub plugged: bool,
    pub charging: bool,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Alert {
    Plugged,
    Unplugged,
    Low,
}

/// Decides which readings are worth showing.
#[derive(Default)]
pub struct Watch {
    last: Option<Reading>,
    warned_at: Option<u8>,
}

impl Watch {
    /// `low`: warn at this many percent, and once more at half of it (0: never).
    pub fn update(&mut self, r: Reading, low: u8) -> Option<Alert> {
        let before = self.last.replace(r);
        if r.plugged {
            self.warned_at = None;
            return before.is_some_and(|b| !b.plugged).then_some(Alert::Plugged);
        }
        // a warning counts again once the level has clearly been above it
        if self.warned_at.is_some() && r.percent > low.saturating_add(3) {
            self.warned_at = None;
        }
        let level = if r.percent <= low / 2 { low / 2 } else { low };
        if low > 0 && r.percent <= level && self.warned_at.is_none_or(|w| level < w) {
            self.warned_at = Some(level);
            return Some(Alert::Low);
        }
        before.is_some_and(|b| b.plugged).then_some(Alert::Unplugged)
    }
}

pub fn start(tx: Tx) {
    let _ = std::thread::Builder::new().name("battery".into()).spawn(move || {
        let mut last = None;
        loop {
            let now = imp::read();
            if let Some(r) = now {
                if now != last && tx.send_event(AppEvent::Battery(r)).is_err() {
                    return;
                }
                last = now;
            }
            std::thread::sleep(Duration::from_secs(2));
        }
    });
}

#[cfg(unix)]
mod imp {
    use std::path::Path;

    use super::Reading;

    pub fn read() -> Option<Reading> {
        read_in(Path::new("/sys/class/power_supply"))
    }

    pub fn read_in(dir: &Path) -> Option<Reading> {
        let (mut percents, mut adapters, mut plugged) = (Vec::new(), 0, false);
        let (mut charging, mut discharging) = (false, false);
        for e in std::fs::read_dir(dir).ok()?.flatten() {
            let get = |name: &str| {
                std::fs::read_to_string(e.path().join(name)).map(|s| s.trim().to_string()).unwrap_or_default()
            };
            if get("scope") == "Device" {
                continue; // the battery of a mouse or a headset
            }
            if get("type") == "Battery" {
                let Ok(p) = get("capacity").parse::<f64>() else { continue };
                percents.push(p);
                match get("status").as_str() {
                    "Charging" => charging = true,
                    "Discharging" => discharging = true,
                    _ => {}
                }
            } else {
                adapters += 1;
                plugged |= get("online") == "1";
            }
        }
        if percents.is_empty() {
            return None;
        }
        if adapters == 0 {
            plugged = !discharging; // nothing says so directly
        }
        let mean = percents.iter().sum::<f64>() / percents.len() as f64;
        Some(Reading { percent: mean.round().clamp(0.0, 100.0) as u8, plugged, charging: charging && plugged })
    }
}

#[cfg(windows)]
mod imp {
    use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};

    use super::Reading;

    pub fn read() -> Option<Reading> {
        let mut s = SYSTEM_POWER_STATUS::default();
        unsafe { GetSystemPowerStatus(&mut s) }.ok()?;
        // flags: 8 charging, 128 no battery, 255 unknown; 255 percent or mains: unknown
        if s.BatteryFlag & 128 != 0 || s.BatteryLifePercent > 100 || s.ACLineStatus > 1 {
            return None;
        }
        Some(Reading { percent: s.BatteryLifePercent, plugged: s.ACLineStatus == 1, charging: s.BatteryFlag & 8 != 0 })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn on_battery(percent: u8) -> Reading {
        Reading { percent, plugged: false, charging: false }
    }

    fn plugged(percent: u8) -> Reading {
        Reading { percent, plugged: true, charging: true }
    }

    #[test]
    fn plugging_in_and_out() {
        let mut w = Watch::default();
        assert_eq!(w.update(plugged(80), 20), None); // only the baseline
        assert_eq!(w.update(plugged(81), 20), None);
        assert_eq!(w.update(on_battery(81), 20), Some(Alert::Unplugged));
        assert_eq!(w.update(on_battery(80), 20), None);
        assert_eq!(w.update(plugged(80), 20), Some(Alert::Plugged));
    }

    #[test]
    fn low_warns_once_per_level() {
        let mut w = Watch::default();
        let mut warned = Vec::new();
        for p in (1..=30).rev() {
            if w.update(on_battery(p), 20) == Some(Alert::Low) {
                warned.push(p);
            }
        }
        assert_eq!(warned, [20, 10]);
        w.update(plugged(5), 20);
        assert_eq!(w.update(on_battery(8), 20), Some(Alert::Low)); // still low after a short charge
        assert_eq!(w.update(on_battery(7), 20), None);
        assert_eq!(Watch::default().update(on_battery(3), 0), None); // switched off
    }

    #[cfg(unix)]
    #[test]
    fn sysfs() {
        let dir = std::env::temp_dir().join(format!("creative-island-battery-{}", std::process::id()));
        let put = |dev: &str, files: &[(&str, &str)]| {
            std::fs::create_dir_all(dir.join(dev)).unwrap();
            for (n, v) in files {
                std::fs::write(dir.join(dev).join(n), format!("{v}\n")).unwrap();
            }
        };
        put("hidpp_battery_0", &[("type", "Battery"), ("scope", "Device"), ("capacity", "3")]);
        put("AC", &[("type", "Mains"), ("online", "0")]);
        assert_eq!(imp::read_in(&dir), None); // only the mouse has a battery
        put("BAT0", &[("type", "Battery"), ("status", "Discharging"), ("capacity", "42")]);
        assert_eq!(imp::read_in(&dir), Some(on_battery(42)));
        put("AC", &[("online", "1")]);
        put("BAT0", &[("status", "Charging")]);
        assert_eq!(imp::read_in(&dir), Some(plugged(42)));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
