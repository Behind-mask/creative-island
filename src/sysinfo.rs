//! What the computer says about itself: the battery, and how busy it is.

use std::time::{Duration, Instant};

/// How busy the processor and how full the memory is, from 0 to 1.
#[derive(Default)]
pub struct Load {
    pub processor: Option<f32>,
    pub memory: Option<f32>,
    /// Busy and all time of the processor since the start, and when that was read.
    before: Option<((u64, u64), Instant)>,
    /// What it says about the processor is of now.
    fresh: bool,
}

/// After a first look the second one, which tells how busy the processor is, may come so soon.
pub const SOON: Duration = Duration::from_millis(250);

impl Load {
    /// Look again, at most once a second. The first look says nothing about the processor yet: until
    /// the next one, which may come `SOON`, there is what was known before.
    pub fn look(&mut self, now: Instant) {
        let ago = self.before.map(|b| now.saturating_duration_since(b.1));
        if ago.is_some_and(|a| a < if self.fresh { Duration::from_millis(850) } else { SOON }) {
            return;
        }
        self.memory = memory();
        self.take(processor(), now);
    }

    /// Whether to look again soon.
    pub fn waits(&self) -> bool {
        !self.fresh && self.before.is_some()
    }

    fn take(&mut self, new: Option<(u64, u64)>, now: Instant) {
        let ago = self.before.map(|b| now.saturating_duration_since(b.1));
        // (a value from long ago would be the average since then)
        let recent = self.before.filter(|_| ago.is_some_and(|a| a < Duration::from_secs(5)));
        self.fresh = false;
        if let (Some(((busy, all), _)), Some((b, a))) = (recent, new) {
            if a > all {
                self.processor = Some((b.saturating_sub(busy) as f64 / (a - all) as f64).clamp(0.0, 1.0) as f32);
                self.fresh = true;
            }
        }
        self.before = new.map(|n| (n, now));
    }
}

#[cfg(unix)]
fn processor() -> Option<(u64, u64)> {
    parse_stat(&std::fs::read_to_string("/proc/stat").ok()?)
}

/// The first line: user nice system idle iowait irq softirq steal ...
#[cfg(unix)]
fn parse_stat(s: &str) -> Option<(u64, u64)> {
    let n: Vec<u64> = s.lines().next()?.strip_prefix("cpu ")?.split_whitespace().take(8).map_while(|v| v.parse().ok()).collect();
    let all: u64 = n.iter().sum();
    Some((all - n.get(3)? - n.get(4).unwrap_or(&0), all))
}

#[cfg(unix)]
fn memory() -> Option<f32> {
    parse_memory(&std::fs::read_to_string("/proc/meminfo").ok()?)
}

#[cfg(unix)]
fn parse_memory(s: &str) -> Option<f32> {
    let get = |name: &str| s.lines().find_map(|l| l.strip_prefix(name)?.split_whitespace().next()?.parse::<f32>().ok());
    let all = get("MemTotal:").filter(|a| *a > 0.0)?;
    Some((1.0 - get("MemAvailable:")? / all).clamp(0.0, 1.0))
}

#[cfg(windows)]
fn processor() -> Option<(u64, u64)> {
    use windows::Win32::Foundation::FILETIME;
    use windows::Win32::System::Threading::GetSystemTimes;
    let (mut idle, mut kernel, mut user) = (FILETIME::default(), FILETIME::default(), FILETIME::default());
    // SAFETY: it only fills in the three.
    unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)) }.ok()?;
    let n = |f: FILETIME| (f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64;
    // (the kernel's time has the idle time in it)
    let all = n(kernel) + n(user);
    Some((all.saturating_sub(n(idle)), all))
}

#[cfg(windows)]
fn memory() -> Option<f32> {
    use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut m = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    // SAFETY: it only fills in the structure, whose length it is told.
    unsafe { GlobalMemoryStatusEx(&mut m) }.ok()?;
    Some(m.dwMemoryLoad as f32 / 100.0)
}

/// How the computer is connected.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Link {
    Off,
    Wifi,
    Cable,
}

/// One network adapter: how it is connected, and the bytes that came in and went out.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Adapter {
    wifi: bool,
    up: bool,
    bytes: (u64, u64),
}

/// How fast data comes in and goes out.
#[derive(Default)]
pub struct Net {
    before: Option<((u64, u64), Instant)>,
    now: (Option<Link>, Option<(f64, f64)>),
}

impl Net {
    /// Look again, at most twice a second. The first look says nothing about the speed yet (bytes in a second).
    pub fn look(&mut self, now: Instant) -> (Option<Link>, Option<(f64, f64)>) {
        if self.before.is_none_or(|b| now.saturating_duration_since(b.1) >= Duration::from_millis(500)) {
            self.take(&adapters(), now);
        }
        self.now
    }

    fn take(&mut self, all: &[Adapter], now: Instant) {
        let link = match all.iter().filter(|a| a.up).map(|a| a.wifi).min() {
            Some(false) => Some(Link::Cable),
            Some(true) => Some(Link::Wifi),
            None => (!all.is_empty()).then_some(Link::Off),
        };
        let sum = all.iter().fold((0, 0), |s, a| (s.0 + a.bytes.0, s.1 + a.bytes.1));
        let speed = self.before.and_then(|(old, t)| {
            let s = now.saturating_duration_since(t).as_secs_f64();
            // (an adapter may be gone: then there is less than before)
            let of = |new: u64, old: u64| new.saturating_sub(old) as f64 / s;
            (s > 0.0 && s < 5.0).then(|| (of(sum.0, old.0), of(sum.1, old.1)))
        });
        self.before = Some((sum, now));
        self.now = (link, speed);
    }
}

/// Those that are real: not bridges, tunnels and the like, whose data goes through a real one, too.
#[cfg(unix)]
fn adapters() -> Vec<Adapter> {
    let Ok(all) = std::fs::read_dir("/sys/class/net") else { return Vec::new() };
    all.flatten().map(|e| e.path()).filter(|p| p.join("device").exists()).map(|p| {
        let text = |name: &str| std::fs::read_to_string(p.join(name)).unwrap_or_default().trim().to_string();
        let bytes = |name: &str| text(name).parse().unwrap_or(0);
        Adapter { wifi: p.join("wireless").exists() || p.join("phy80211").exists(), up: text("operstate") == "up", bytes: (bytes("statistics/rx_bytes"), bytes("statistics/tx_bytes")) }
    }).collect()
}

#[cfg(windows)]
fn adapters() -> Vec<Adapter> {
    use windows::Win32::NetworkManagement::IpHelper::{FreeMibTable, GetIfTable2, MIB_IF_TABLE2};
    use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
    const CABLE: u32 = 6;
    const WIFI: u32 = 71;
    // it is hardware; and it only stands between another one and its users, and counts the same again
    const HARDWARE: u8 = 1;
    const FILTER: u8 = 2;
    let mut table: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
    // SAFETY: it gives a table with so many rows as it says, which is given back afterwards.
    unsafe {
        if GetIfTable2(&mut table).0 != 0 || table.is_null() {
            return Vec::new();
        }
        let rows = std::slice::from_raw_parts((*table).Table.as_ptr(), (*table).NumEntries as usize);
        let real = rows.iter().filter(|r| {
            let flags = r.InterfaceAndOperStatusFlags._bitfield;
            [CABLE, WIFI].contains(&r.Type) && flags & HARDWARE != 0 && flags & FILTER == 0
        });
        let all = real.map(|r| Adapter { wifi: r.Type == WIFI, up: r.OperStatus == IfOperStatusUp, bytes: (r.InOctets, r.OutOctets) }).collect();
        FreeMibTable(table as *const _);
        all
    }
}

/// Charge from 0 to 1 and whether it is charging. None: this computer has no battery.
pub fn battery() -> Option<(f32, bool)> {
    read()
}

#[cfg(unix)]
fn read() -> Option<(f32, bool)> {
    from_folder(std::path::Path::new("/sys/class/power_supply"))
}

/// All batteries of the computer as one. Those of mice, keyboards and headsets are left out.
#[cfg(unix)]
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

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn how_busy() {
        assert_eq!(parse_stat("cpu  10 0 20 60 10 0 0 0 5 5\ncpu0 1 2"), Some((30, 100)));
        assert_eq!(parse_stat("nonsense"), None);
        assert_eq!(parse_memory("MemTotal:  1000 kB\nMemFree: 1 kB\nMemAvailable:  250 kB\n"), Some(0.75));
        let (mut l, now) = (Load::default(), Instant::now());
        l.look(now);
        assert!(l.processor.is_none() && l.memory.is_some_and(|m| m > 0.0 && m < 1.0));
        l.before = Some(((0, 1), now));
        l.look(now + Duration::from_millis(200));
        assert!(l.processor.is_none(), "too soon");
        l.look(now + Duration::from_secs(1));
        assert!(l.processor.is_some_and(|p| (0.0..=1.0).contains(&p)));
        l.look(now + Duration::from_secs(60));
        assert!(l.processor.is_some() && l.waits(), "too long ago: the next look tells");
    }

    #[test]
    fn how_fast() {
        let one = |wifi, up, a, b| Adapter { wifi, up, bytes: (a, b) };
        let (mut n, now) = (Net::default(), Instant::now());
        n.take(&[one(true, true, 1000, 10)], now);
        assert_eq!(n.now, (Some(Link::Wifi), None));
        n.take(&[one(true, true, 5000, 10), one(false, true, 0, 100)], now + Duration::from_secs(2));
        assert_eq!(n.now, (Some(Link::Cable), Some((2000.0, 50.0))));
        n.take(&[one(true, false, 0, 0)], now + Duration::from_secs(3));
        assert_eq!(n.now, (Some(Link::Off), Some((0.0, 0.0))), "one is gone");
        n.take(&[], now + Duration::from_secs(60));
        assert_eq!(n.now, (None, None), "too long ago");
        assert!(Net::default().look(now).1.is_none());
    }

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

#[cfg(test)]
mod load_tests {
    use super::*;

    /// Nothing looked at it for a while, as when the Dock was away: what was known stays until the
    /// next look, and that comes soon.
    #[test]
    fn the_processor_is_never_unknown_for_long() {
        let (mut l, t) = (Load::default(), Instant::now());
        let at = |ms: u64| t + Duration::from_millis(ms);
        l.take(Some((10, 100)), t);
        assert!(l.processor.is_none() && l.waits());
        l.take(Some((35, 200)), at(300));
        assert_eq!((l.processor, l.waits()), (Some(0.25), false));
        l.take(Some((5000, 10_000)), at(60_000));
        assert_eq!((l.processor, l.waits()), (Some(0.25), true), "not the average of a minute");
        l.take(Some((5050, 10_100)), at(60_300));
        assert_eq!((l.processor, l.waits()), (Some(0.5), false));
    }
}
