//! Watching the brightness of the built-in screen, per operating system: each change is sent
//! as `AppEvent::Brightness` (0..100). Monitors on a cable don't report theirs.
//!   Linux:   /sys/class/backlight, read 4 times a second
//!   Windows: WMI's WmiMonitorBrightnessEvent (it tells us; nothing is polled)

use std::time::{Duration, Instant};

use crate::model::{AppEvent, Tx};

/// Tells a change made by hand from the slow drift of a light sensor.
#[derive(Default)]
struct Changes {
    last: Option<f64>,
    shown: Option<Instant>,
}

impl Changes {
    /// The first reading only sets the baseline; then steps of 1.5 or more count, and
    /// smaller ones too right after one that did (a slider being moved).
    fn show(&mut self, level: f64, now: Instant) -> bool {
        let Some(last) = self.last.replace(level) else { return false };
        let d = (level - last).abs();
        let following = self.shown.is_some_and(|t| now < t + Duration::from_millis(1000));
        let show = d >= 1.5 || (d > 0.1 && following);
        if show {
            self.shown = Some(now);
        }
        show
    }

    /// False once the window is gone.
    fn report(&mut self, tx: &Tx, level: f64) -> bool {
        !self.show(level, Instant::now()) || tx.send_event(AppEvent::Brightness(level)).is_ok()
    }
}

pub fn start(tx: Tx) {
    let _ = std::thread::Builder::new().name("brightness".into()).spawn(move || imp::run(tx));
}

/// The built-in screen's brightness now (0..100). None without one.
pub fn read() -> Option<f64> {
    imp::now()
}

/// Set it (0..100).
pub fn set(level: f64) -> Result<(), String> {
    imp::set(level.clamp(0.0, 100.0))
}

#[cfg(unix)]
mod imp {
    use std::path::{Path, PathBuf};
    use std::time::Duration;

    use super::{Changes, Tx};

    fn number(p: &Path) -> Option<f64> {
        std::fs::read_to_string(p).ok()?.trim().parse().ok()
    }

    /// The backlight to watch: the kernel's advice is firmware before platform before raw.
    pub fn find(dir: &Path) -> Option<PathBuf> {
        let rank = |p: &PathBuf| match std::fs::read_to_string(p.join("type")).unwrap_or_default().trim() {
            "firmware" => 0,
            "platform" => 1,
            _ => 2,
        };
        std::fs::read_dir(dir).ok()?.flatten().map(|e| e.path()).min_by_key(|p| (rank(p), p.clone()))
    }

    pub fn read(dev: &Path) -> Option<f64> {
        let max = number(&dev.join("max_brightness")).filter(|m| *m > 0.0)?;
        Some((number(&dev.join("brightness"))? / max * 100.0).clamp(0.0, 100.0))
    }

    pub fn now() -> Option<f64> {
        read(&find(Path::new("/sys/class/backlight"))?)
    }

    const LOGIND: &str = "org.freedesktop.login1";

    /// Number, user, name, seat, path.
    pub type Session = (String, u32, String, String, zbus::zvariant::OwnedObjectPath);

    /// The session of this user that has a seat: a screen and a keyboard.
    pub fn with_seat(all: Vec<Session>, user: u32) -> Option<zbus::zvariant::OwnedObjectPath> {
        all.into_iter().find(|(_, u, _, seat, _)| *u == user && !seat.is_empty()).map(|(.., path)| path)
    }

    fn at_screen(bus: &zbus::blocking::Connection) -> Option<zbus::zvariant::OwnedObjectPath> {
        use std::os::unix::fs::MetadataExt;
        let user = std::fs::metadata("/proc/self").ok()?.uid();
        let manager = zbus::blocking::Proxy::new(bus, LOGIND, "/org/freedesktop/login1", "org.freedesktop.login1.Manager").ok()?;
        with_seat(manager.call("ListSessions", &()).ok()?, user)
    }

    pub fn set(level: f64) -> Result<(), String> {
        let dev = find(Path::new("/sys/class/backlight")).ok_or("no backlight")?;
        let max = number(&dev.join("max_brightness")).ok_or("no range")?;
        let name = dev.file_name().unwrap_or_default().to_string_lossy();
        let value = (level / 100.0 * max).round() as u32;
        let go = || -> zbus::Result<()> {
            let bus = zbus::blocking::Connection::system()?;
            let ask = |session: &str| -> zbus::Result<()> {
                zbus::blocking::Proxy::new(&bus, LOGIND, session, "org.freedesktop.login1.Session")?.call("SetBrightness", &("backlight", &*name, value))
            };
            // "auto" can be another session of ours, without a screen: one for remote access, say
            ask("/org/freedesktop/login1/session/auto").or_else(|e| match at_screen(&bus) {
                Some(session) => ask(session.as_str()),
                None => Err(e),
            })
        };
        go().map_err(|e| e.to_string())
    }

    pub fn run(tx: Tx) {
        let mut changes = Changes::default();
        let mut dev = None;
        loop {
            match dev.as_deref().and_then(read) {
                Some(level) => {
                    if !changes.report(&tx, level) {
                        return;
                    }
                    std::thread::sleep(Duration::from_millis(250));
                }
                None => {
                    // none (yet): a desktop computer, or the graphics driver is still loading
                    dev = find(Path::new("/sys/class/backlight"));
                    if dev.as_deref().and_then(read).is_none() {
                        std::thread::sleep(Duration::from_secs(30));
                    }
                }
            }
        }
    }
}

#[cfg(windows)]
mod imp {
    use windows::core::{w, BSTR, PCWSTR};
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoSetProxyBlanket, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, EOAC_NONE,
        RPC_C_AUTHN_LEVEL_CALL, RPC_C_IMP_LEVEL_IMPERSONATE,
    };
    use windows::Win32::System::Variant::{VariantClear, VariantToInt32, VARIANT};
    use windows::Win32::System::Wmi::{
        IEnumWbemClassObject, IWbemLocator, IWbemServices, WbemLocator, WBEM_FLAG_FORWARD_ONLY,
        WBEM_FLAG_RETURN_IMMEDIATELY, WBEM_FLAG_RETURN_WBEM_COMPLETE, WBEM_GENERIC_FLAG_TYPE, WBEM_INFINITE,
    };

    use super::{Changes, Tx};

    const RPC_C_AUTHN_WINNT: u32 = 10;
    const RPC_C_AUTHZ_NONE: u32 = 0;
    const FLAGS: WBEM_GENERIC_FLAG_TYPE = WBEM_GENERIC_FLAG_TYPE(WBEM_FLAG_FORWARD_ONLY.0 | WBEM_FLAG_RETURN_IMMEDIATELY.0);

    fn connect() -> windows::core::Result<IWbemServices> {
        unsafe {
            let loc: IWbemLocator = CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER)?;
            let none = BSTR::new();
            let svc = loc.ConnectServer(&BSTR::from("ROOT\\WMI"), &none, &none, &none, 0, &none, None)?;
            CoSetProxyBlanket(
                &svc, RPC_C_AUTHN_WINNT, RPC_C_AUTHZ_NONE, PCWSTR::null(), RPC_C_AUTHN_LEVEL_CALL,
                RPC_C_IMP_LEVEL_IMPERSONATE, None, EOAC_NONE,
            )?;
            Ok(svc)
        }
    }

    /// Wait for the next object and read a number from it.
    fn next(en: &IEnumWbemClassObject, property: PCWSTR, wait: i32) -> Option<f64> {
        unsafe {
            let mut found = [None];
            let mut n = 0u32;
            if en.Next(wait, &mut found, &mut n).is_err() || n == 0 {
                return None;
            }
            let mut v = VARIANT::default();
            found[0].take()?.Get(property, 0, &mut v, None, None).ok()?;
            let level = VariantToInt32(&v).ok();
            let _ = VariantClear(&mut v);
            level.map(|l| (l as f64).clamp(0.0, 100.0))
        }
    }

    fn level(svc: &IWbemServices) -> Option<f64> {
        let now = BSTR::from("SELECT * FROM WmiMonitorBrightness WHERE Active = TRUE");
        let en = unsafe { svc.ExecQuery(&BSTR::from("WQL"), &now, FLAGS, None) }.ok()?;
        next(&en, w!("CurrentBrightness"), 5000)
    }

    /// (The thread must have started COM.)
    pub fn now() -> Option<f64> {
        level(&connect().ok()?)
    }

    pub fn set(to: f64) -> Result<(), String> {
        let go = || -> windows::core::Result<bool> {
            let svc = connect()?;
            let class = BSTR::from("WmiMonitorBrightnessMethods");
            let method = BSTR::from("WmiSetBrightness");
            unsafe {
                // the method's parameters: how many seconds to take, and the level
                let mut c = None;
                svc.GetObject(&class, WBEM_FLAG_RETURN_WBEM_COMPLETE, None, Some(&mut c), None)?;
                let mut signature = None;
                let Some(c) = c else { return Ok(false) };
                c.GetMethod(&method, 0, &mut signature, std::ptr::null_mut())?;
                let Some(signature) = signature else { return Ok(false) };
                let with = signature.SpawnInstance(0)?;
                with.Put(w!("Timeout"), 0, &VARIANT::from(0i32), 0)?;
                with.Put(w!("Brightness"), 0, &VARIANT::from(to.round() as u8), 0)?;
                let which = BSTR::from("SELECT * FROM WmiMonitorBrightnessMethods WHERE Active = TRUE");
                let en = svc.ExecQuery(&BSTR::from("WQL"), &which, FLAGS, None)?;
                let mut any = false;
                loop {
                    let mut found = [None];
                    let mut n = 0u32;
                    if en.Next(5000, &mut found, &mut n).is_err() || n == 0 {
                        return Ok(any);
                    }
                    let Some(screen) = found[0].take() else { return Ok(any) };
                    let mut path = VARIANT::default();
                    screen.Get(w!("__PATH"), 0, &mut path, None, None)?;
                    let at = BSTR::try_from(&path)?;
                    svc.ExecMethod(&at, &method, WBEM_FLAG_RETURN_WBEM_COMPLETE, None, &with, None, None)?;
                    any = true;
                }
            }
        };
        match go() {
            Ok(true) => Ok(()),
            Ok(false) => Err(crate::i18n::t("control.gone").into()),
            Err(e) => Err(e.message().to_string()),
        }
    }

    pub fn run(tx: Tx) {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let Ok(svc) = connect() else { return };
        let wql = BSTR::from("WQL");
        let mut changes = Changes::default();
        // where it stands now; fails on computers without a built-in screen
        if let Some(l) = level(&svc) {
            changes.report(&tx, l);
        }
        let events = BSTR::from("SELECT * FROM WmiMonitorBrightnessEvent");
        let Ok(en) = (unsafe { svc.ExecNotificationQuery(&wql, &events, FLAGS, None) }) else { return };
        while let Some(l) = next(&en, w!("Brightness"), WBEM_INFINITE) {
            if !changes.report(&tx, l) {
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_show_and_drift_does_not() {
        let t = Instant::now();
        let ms = |n: u64| t + Duration::from_millis(n);
        let mut c = Changes::default();
        assert!(!c.show(50.0, ms(0))); // the baseline
        assert!(!c.show(50.0, ms(250)));
        for i in 1..40 {
            assert!(!c.show(50.0 + i as f64 * 0.8, ms(250 + i * 250))); // a light sensor
        }
        assert!(c.show(90.0, ms(20_000))); // a key
        assert!(c.show(90.5, ms(20_250))); // still moving
        assert!(!c.show(90.5, ms(20_500)));
        assert!(!c.show(91.0, ms(30_000)));
    }

    #[cfg(unix)]
    #[test]
    fn sysfs() {
        let dir = std::env::temp_dir().join(format!("creative-island-backlight-{}", std::process::id()));
        for (dev, kind, now, max) in [("a_raw", "raw", "10", "100"), ("b_fw", "firmware", "600", "800")] {
            let d = dir.join(dev);
            std::fs::create_dir_all(&d).unwrap();
            for (n, v) in [("type", kind), ("brightness", now), ("max_brightness", max)] {
                std::fs::write(d.join(n), format!("{v}\n")).unwrap();
            }
        }
        let dev = imp::find(&dir).unwrap();
        assert!(dev.ends_with("b_fw"));
        assert_eq!(imp::read(&dev), Some(75.0));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn the_session_at_the_screen() {
        let one = |id: &str, user, seat: &str| -> imp::Session {
            (id.into(), user, "me".into(), seat.into(), format!("/s/{id}").try_into().unwrap())
        };
        let all = || vec![one("c1", 1000, ""), one("4", 1001, "seat0"), one("2", 1000, "seat0")];
        assert_eq!(imp::with_seat(all(), 1000).unwrap().as_str(), "/s/2");
        assert!(imp::with_seat(all(), 1002).is_none());
    }
}
