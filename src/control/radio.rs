//! Wi-Fi and Bluetooth on and off.
//!   Windows: the Radio API (what the system's own quick settings use)
//!   Linux:   the kernel's rfkill switches; NetworkManager and BlueZ follow them

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Wifi,
    Bluetooth,
}

/// Whether each is on; None: the computer has none.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Radios {
    pub wifi: Option<bool>,
    pub bluetooth: Option<bool>,
    /// The computer is connected over Wi-Fi.
    pub wifi_used: bool,
}

impl Radios {
    /// Everything is off; None without any radio.
    pub fn airplane(&self) -> Option<bool> {
        let all = [self.wifi, self.bluetooth];
        all.iter().any(Option::is_some).then(|| all.iter().all(|r| *r != Some(true)))
    }
}

/// None: the system did not answer just now. That is not the same as having no radio.
pub fn look() -> Option<Radios> {
    imp::look()
}

/// Look, and believe that a radio is gone only when it is still gone a moment later: a service
/// that is busy or just starting leaves one out at times.
pub fn look_well(last: Option<&Radios>) -> Option<Radios> {
    steady(last, look, || std::thread::sleep(std::time::Duration::from_millis(250)))
}

fn steady(last: Option<&Radios>, mut look: impl FnMut() -> Option<Radios>, mut wait: impl FnMut()) -> Option<Radios> {
    let lacks = |r: &Radios| last.is_some_and(|l| (l.wifi.is_some() && r.wifi.is_none()) || (l.bluetooth.is_some() && r.bluetooth.is_none()));
    let mut found = look();
    for _ in 0..2 {
        if found.as_ref().is_some_and(|r| !lacks(r)) {
            break;
        }
        wait();
        found = look().or(found);
    }
    found.or(last.cloned())
}

pub fn set(k: Kind, on: bool) -> Result<(), String> {
    imp::set(k, on)
}

#[cfg(windows)]
mod imp {
    use windows::Devices::Radios::{Radio, RadioAccessStatus, RadioKind, RadioState};
    use windows::Networking::Connectivity::{NetworkConnectivityLevel, NetworkInformation};

    use super::{Kind, Radios};

    fn all() -> windows::core::Result<Vec<Radio>> {
        Ok(Radio::GetRadiosAsync()?.join()?.into_iter().collect())
    }

    fn is(r: &Radio, k: Kind) -> bool {
        let kind = match k {
            Kind::Wifi => RadioKind::WiFi,
            Kind::Bluetooth => RadioKind::Bluetooth,
        };
        r.Kind().is_ok_and(|have| have == kind)
    }

    fn wifi_used() -> windows::core::Result<bool> {
        for p in NetworkInformation::GetConnectionProfiles()? {
            if p.IsWlanConnectionProfile()? && p.GetNetworkConnectivityLevel()? != NetworkConnectivityLevel::None {
                return Ok(true);
            }
        }
        Ok(false)
    }

    pub fn look() -> Option<Radios> {
        let radios = all().ok()?;
        let on = |k| {
            let mut found = radios.iter().filter(|r| is(r, k)).peekable();
            found.peek()?;
            Some(found.any(|r| r.State().is_ok_and(|s| s == RadioState::On)))
        };
        // (when it can't be told, better ask once too often)
        Some(Radios { wifi: on(Kind::Wifi), bluetooth: on(Kind::Bluetooth), wifi_used: wifi_used().unwrap_or(true) })
    }

    pub fn set(k: Kind, on: bool) -> Result<(), String> {
        let go = || -> windows::core::Result<bool> {
            if Radio::RequestAccessAsync()?.join()? != RadioAccessStatus::Allowed {
                return Ok(false);
            }
            let state = if on { RadioState::On } else { RadioState::Off };
            let mut allowed = true;
            for r in all()?.iter().filter(|r| is(r, k)) {
                allowed &= r.SetStateAsync(state)?.join()? == RadioAccessStatus::Allowed;
            }
            Ok(allowed)
        };
        match go() {
            Ok(true) => Ok(()),
            Ok(false) => Err(crate::i18n::t("control.denied").into()),
            Err(e) => Err(e.message().to_string()),
        }
    }
}

#[cfg(unix)]
mod imp {
    use std::io::Write;
    use std::path::Path;

    use super::{Kind, Radios};

    fn text(p: &Path) -> String {
        std::fs::read_to_string(p).unwrap_or_default().trim().to_string()
    }

    /// From the kernel's list of switches; one that is on is enough.
    pub fn read(rfkill: &Path) -> Radios {
        let mut r = Radios::default();
        for d in std::fs::read_dir(rfkill).into_iter().flatten().flatten().map(|e| e.path()) {
            let which = match text(&d.join("type")).as_str() {
                "wlan" => &mut r.wifi,
                "bluetooth" => &mut r.bluetooth,
                _ => continue,
            };
            let on = text(&d.join("soft")) == "0" && text(&d.join("hard")) == "0";
            *which = Some(which.unwrap_or(false) || on);
        }
        r
    }

    fn wifi_used() -> bool {
        std::fs::read_dir("/sys/class/net").into_iter().flatten().flatten().map(|e| e.path())
            .any(|d| d.join("wireless").exists() && text(&d.join("operstate")) == "up")
    }

    pub fn look() -> Option<Radios> {
        Some(Radios { wifi_used: wifi_used(), ..read(Path::new("/sys/class/rfkill")) })
    }

    /// The kernel's `struct rfkill_event`: index, type, operation, soft block, hard block.
    pub fn event(k: Kind, on: bool) -> [u8; 8] {
        let kind = match k {
            Kind::Wifi => 1,
            Kind::Bluetooth => 2,
        };
        const CHANGE_ALL: u8 = 3;
        [0, 0, 0, 0, kind, CHANGE_ALL, !on as u8, 0]
    }

    pub fn set(k: Kind, on: bool) -> Result<(), String> {
        // whoever sits at the computer may write to it (logind sees to that)
        let mut f = std::fs::OpenOptions::new().write(true).open("/dev/rfkill").map_err(|e| format!("/dev/rfkill: {e}"))?;
        f.write_all(&event(k, on)).map_err(|e| format!("/dev/rfkill: {e}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_answer_is_not_no_radio() {
        let r = |wifi, bluetooth| Radios { wifi, bluetooth, wifi_used: false };
        let both = r(Some(true), Some(false));
        let run = |last: Option<&Radios>, answers: &[Option<Radios>]| {
            let (mut n, mut waits) = (0, 0);
            let found = steady(last, || { n += 1; answers[n - 1].clone() }, || waits += 1);
            (found, waits)
        };
        assert_eq!(run(None, &[Some(both.clone())]), (Some(both.clone()), 0));
        assert_eq!(run(None, &[None, Some(both.clone())]), (Some(both.clone()), 1), "asked again at once");
        assert_eq!(run(Some(&both), &[None, None, None]), (Some(both.clone()), 2), "as it was last");
        assert_eq!(run(None, &[None, None, None]), (None, 2));
        let less = r(Some(true), None);
        assert_eq!(run(Some(&both), &[Some(less.clone()), Some(both.clone())]), (Some(both.clone()), 1));
        assert_eq!(run(Some(&both), &[Some(less.clone()), Some(less.clone()), Some(less.clone())]), (Some(less), 2), "really pulled out");
    }

    #[test]
    fn airplane_mode_is_everything_off() {
        let r = |wifi, bluetooth| Radios { wifi, bluetooth, wifi_used: false }.airplane();
        assert_eq!(r(None, None), None);
        assert_eq!(r(Some(false), None), Some(true));
        assert_eq!(r(Some(false), Some(true)), Some(false));
        assert_eq!(r(Some(false), Some(false)), Some(true));
    }

    #[cfg(unix)]
    #[test]
    fn reads_the_kernels_switches() {
        let dir = std::env::temp_dir().join(format!("creative-island-rfkill-{}", std::process::id()));
        for (d, kind, soft, hard) in [("rfkill0", "bluetooth", "1", "0"), ("rfkill1", "wlan", "0", "0"), ("rfkill2", "wlan", "0", "1"), ("rfkill3", "nfc", "0", "0")] {
            std::fs::create_dir_all(dir.join(d)).unwrap();
            for (n, v) in [("type", kind), ("soft", soft), ("hard", hard)] {
                std::fs::write(dir.join(d).join(n), format!("{v}\n")).unwrap();
            }
        }
        assert_eq!(imp::read(&dir), Radios { wifi: Some(true), bluetooth: Some(false), wifi_used: false });
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(imp::read(&dir), Radios::default());
        assert_eq!(imp::event(Kind::Wifi, false), [0, 0, 0, 0, 1, 3, 1, 0]);
    }
}
