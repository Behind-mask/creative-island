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

pub fn look() -> Radios {
    imp::look()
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

    pub fn look() -> Radios {
        let radios = all().unwrap_or_default();
        let on = |k| {
            let mut found = radios.iter().filter(|r| is(r, k)).peekable();
            found.peek()?;
            Some(found.any(|r| r.State().is_ok_and(|s| s == RadioState::On)))
        };
        // (when it can't be told, better ask once too often)
        Radios { wifi: on(Kind::Wifi), bluetooth: on(Kind::Bluetooth), wifi_used: wifi_used().unwrap_or(true) }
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

    pub fn look() -> Radios {
        Radios { wifi_used: wifi_used(), ..read(Path::new("/sys/class/rfkill")) }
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
