//! The other switches of Windows' quick settings (Win+A). Linux desktops each have their own; there
//! these are left out, but for dark mode (dark.rs).
//!
//! Windows has no interface for some of them, so they are changed where it keeps them itself: night
//! light and dark mode in the registry, energy saver as the charge from which it begins on battery. Live
//! captions, casting and projecting are called with their own keys.

/// Something that is on or off.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Switch {
    Cellular,
    Hotspot,
    Night,
    Dark,
    Saver,
    Captions,
    /// The screen does not turn with the computer.
    Rotation,
}

impl Switch {
    pub const ALL: [Switch; 7] = [Switch::Cellular, Switch::Hotspot, Switch::Night, Switch::Dark, Switch::Saver, Switch::Captions, Switch::Rotation];
}

/// What the processor is to care about more.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Power {
    Saving,
    Balanced,
    Fast,
}

impl Power {
    pub fn next(self) -> Power {
        match self {
            Power::Saving => Power::Balanced,
            Power::Balanced => Power::Fast,
            Power::Fast => Power::Saving,
        }
    }
}

/// How they stand; None: this computer has no such thing.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Quick {
    on: [Option<bool>; 7],
    pub power: Option<Power>,
    /// Not on battery. Only Windows itself can save energy then.
    pub plugged: bool,
    /// How the hotspot stands is not known yet: its service may have to start first.
    pub waits: bool,
}

impl Quick {
    pub fn get(&self, s: Switch) -> Option<bool> {
        self.on[s as usize]
    }

    /// (only what there is)
    pub fn set(&mut self, s: Switch, on: bool) {
        let one = &mut self.on[s as usize];
        *one = one.map(|_| on);
    }

    #[cfg(test)]
    pub fn all(on: bool) -> Quick {
        Quick { on: [Some(on); 7], power: Some(Power::Balanced), plugged: false, waits: false }
    }
}

pub fn look() -> Quick {
    let mut q = Quick { power: imp::power(), plugged: imp::plugged(), waits: imp::waits(), ..Quick::default() };
    for s in Switch::ALL {
        q.on[s as usize] = imp::get(s);
    }
    q
}

/// From which charge on energy is to be saved, so that it is on or off now. `own`: as someone has set
/// it; `charge`: how full the battery is.
#[cfg_attr(unix, allow(dead_code))]
fn from_charge(on: bool, own: u32, charge: u32) -> u32 {
    match on {
        true => 100,
        false if charge > own => own,
        false => 0,
    }
}

/// From the note: the charge someone had set themself. None: it is another one now than we left.
#[cfg_attr(unix, allow(dead_code))]
fn own_charge(note: &str, now: u32) -> Option<u32> {
    let (own, ours) = note.trim().split_once(' ')?;
    let own = own.parse().ok().filter(|v| *v <= 100)?;
    (ours.parse() == Ok(now)).then_some(own)
}

pub use imp::{cast, expect_hotspot, look_slowly, project, set, set_power};
#[cfg(test)]
pub use imp::{get as state_of, power};

/// The registry's note about night light with it on or off, and changed at `now` (Unix seconds).
/// None: it does not look as we know it.
#[cfg_attr(unix, allow(dead_code))]
mod night {
    /// Where the time of the last change is (seven bits in each byte), the length of the second
    /// part, and in that the mark that it is on.
    const WHEN: std::ops::Range<usize> = 10..15;
    const LENGTH: usize = 18;
    const MARK: usize = 23;
    const ON: [u8; 2] = [0x10, 0];
    /// Somebody switched it by hand. Without this, the schedule did: Windows then goes by the time of
    /// day, and the screen stays as it is, whatever the mark that it is on says.
    const BY_HAND: [u8; 3] = [0xD0, 0x0A, 2];
    /// What comes next: who switched it (only sometimes there), or when. So how long the second part is
    /// does not tell whether it is on.
    const NEXT: [[u8; 2]; 2] = [[BY_HAND[0], BY_HAND[1]], [0xC6, 0x14]];

    pub fn is_on(d: &[u8]) -> Option<bool> {
        let length = *d.get(LENGTH)? as usize;
        let second = d.get(LENGTH + 1..LENGTH + 1 + length)?;
        if d[..4] != *b"CB\x01\0" || d[WHEN.end..LENGTH] != [0x2A, 0x2B, 0x0E] || length > 0x7A {
            return None;
        }
        let rest = second.strip_prefix(b"CB\x01\0")?;
        let on = rest.starts_with(&ON);
        let next = if on { &rest[ON.len()..] } else { rest };
        NEXT.iter().any(|n| next.starts_with(n)).then_some(on)
    }

    /// Always as switched by hand, also when the schedule was the last to do it.
    pub fn turned(d: &[u8], on: bool, now: u64) -> Option<Vec<u8>> {
        let was = is_on(d)?;
        let mut d = d.to_vec();
        if on && !was {
            d.splice(MARK..MARK, ON);
            d[LENGTH] += ON.len() as u8;
        } else if was && !on {
            d.drain(MARK..MARK + ON.len());
            d[LENGTH] -= ON.len() as u8;
        }
        let who = if on { MARK + ON.len() } else { MARK };
        if d[who..].starts_with(&NEXT[0]) {
            d[who + 2] = BY_HAND[2];
        } else {
            d.splice(who..who, BY_HAND);
            d[LENGTH] += BY_HAND.len() as u8;
        }
        // (always later than it was: Windows passes over a second change in the same second)
        let last = d[WHEN].iter().enumerate().fold(0, |n, (i, b)| n | ((b & 0x7F) as u64) << (7 * i));
        let now = now.max(last + 1);
        for (i, b) in d[WHEN].iter_mut().enumerate() {
            *b = (now >> (7 * i)) as u8 & 0x7F | if i < 4 { 0x80 } else { 0 };
        }
        Some(d)
    }
}

#[cfg(windows)]
mod imp {
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Mutex;

    use windows::core::{s, w, GUID, PCSTR, PCWSTR, PWSTR};
    use windows::Devices::Radios::{Radio, RadioAccessStatus, RadioKind, RadioState};
    use windows::Networking::Connectivity::NetworkInformation;
    use windows::Networking::NetworkOperators::{NetworkOperatorTetheringManager, TetheringCapability, TetheringOperationStatus, TetheringOperationalState};
    use windows::Win32::Devices::Display::GetAutoRotationState;
    use windows::Win32::Foundation::{CloseHandle, LocalFree, HLOCAL, LPARAM, WPARAM};
    use windows::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS};
    use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryW};
    use windows::Win32::System::Power::{
        GetSystemPowerStatus, PowerGetActiveScheme, PowerReadDCValueIndex, PowerSetActiveScheme, PowerWriteDCValueIndex, SYSTEM_POWER_STATUS,
    };
    use windows::Win32::System::Registry::{RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_BINARY, REG_DWORD, RRF_RT_REG_BINARY, RRF_RT_REG_DWORD};
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, VIRTUAL_KEY, VK_K, VK_L, VK_LCONTROL, VK_LWIN, VK_P,
    };
    use windows::Win32::UI::WindowsAndMessaging::{SendMessageTimeoutW, HWND_BROADCAST, SMTO_ABORTIFHUNG, WM_SETTINGCHANGE};

    use super::{night, Power, Switch};
    use crate::i18n::t;

    type Done = Result<(), String>;

    fn said(e: windows::core::Error) -> String {
        e.message().to_string()
    }

    pub fn get(s: Switch) -> Option<bool> {
        match s {
            Switch::Cellular => {
                let mut all = cellular().ok()?.into_iter().peekable();
                all.peek()?;
                Some(all.any(|r| r.State().is_ok_and(|s| s == RadioState::On)))
            }
            Switch::Hotspot => HOTSPOT.lock().ok()?.flatten(),
            Switch::Night => night::is_on(&read_night()?),
            Switch::Dark => dword(THEME, w!("AppsUseLightTheme")).map(|v| v == 0),
            Switch::Saver => {
                let s = status()?;
                give_back(s.BatteryLifePercent as u32);
                const NO_BATTERY: u8 = 128;
                (s.BatteryFlag & NO_BATTERY == 0 && threshold().is_some()).then_some(s.SystemStatusFlag != 0)
            }
            Switch::Captions => captions_there().then(|| runs("LiveCaptions.exe")),
            Switch::Rotation => {
                let mut s = Default::default();
                unsafe { GetAutoRotationState(&mut s) }.ok().ok()?;
                // (no sensor, or not to be turned at all)
                (s.0 & 0x30 == 0).then_some(s.0 & 1 != 0)
            }
        }
    }

    /// As it was found the last time; None: not looked yet.
    static HOTSPOT: Mutex<Option<Option<bool>>> = Mutex::new(None);

    pub fn waits() -> bool {
        HOTSPOT.lock().is_ok_and(|h| h.is_none())
    }

    /// It is being switched: until that is done it counts as switched.
    pub fn expect_hotspot(on: bool) {
        if let Ok(mut h) = HOTSPOT.lock() {
            *h = Some(Some(on));
        }
    }

    /// Look how the hotspot stands. That may take seconds, when its service sleeps. Returns whether it
    /// is another way now.
    pub fn look_slowly() -> bool {
        // (without the internet there is nothing to share just now; its tile stays all the same)
        static SEEN: AtomicBool = AtomicBool::new(false);
        let m = hotspot();
        if m.is_none() && !SEEN.load(Ordering::Relaxed) && NetworkInformation::GetInternetConnectionProfile().is_err() {
            return false; // (nobody can tell before there is a connection)
        }
        let seen = SEEN.fetch_or(m.is_some(), Ordering::Relaxed) || m.is_some();
        let now = Some(seen.then(|| m.is_some_and(|m| shares(&m))));
        HOTSPOT.lock().is_ok_and(|mut h| std::mem::replace(&mut *h, now) != now)
    }

    pub fn set(s: Switch, on: bool) -> Done {
        match s {
            Switch::Cellular => {
                if Radio::RequestAccessAsync().and_then(|a| a.join()).map_err(said)? != RadioAccessStatus::Allowed {
                    return Err(t("control.denied").into());
                }
                let state = if on { RadioState::On } else { RadioState::Off };
                cellular().map_err(said)?.into_iter().try_for_each(|r| r.SetStateAsync(state)?.join().map(|_| ())).map_err(said)
            }
            Switch::Hotspot => {
                let m = if on { tethering() } else { hotspot() }.ok_or(t("control.failed"))?;
                let r = if on { m.StartTetheringAsync() } else { m.StopTetheringAsync() }.and_then(|a| a.join()).map_err(said)?;
                match r.Status().map_err(said)? {
                    TetheringOperationStatus::Success => Ok(()),
                    _ => Err(r.AdditionalErrorMessage().map(|m| m.to_string_lossy()).ok().filter(|m| !m.is_empty()).unwrap_or(t("control.failed").into())),
                }
            }
            Switch::Night => {
                let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
                let new = read_night().and_then(|d| night::turned(&d, on, now)).ok_or(t("control.failed"))?;
                write(NIGHT, w!("Data"), REG_BINARY.0, &new)
            }
            Switch::Dark => {
                for name in [w!("AppsUseLightTheme"), w!("SystemUsesLightTheme")] {
                    write(THEME, name, REG_DWORD.0, &(!on as u32).to_le_bytes())?;
                }
                let what = w!("ImmersiveColorSet");
                unsafe { SendMessageTimeoutW(HWND_BROADCAST, WM_SETTINGCHANGE, WPARAM(0), LPARAM(what.0 as isize), SMTO_ABORTIFHUNG, 200, None) };
                Ok(())
            }
            Switch::Saver => saver(on),
            Switch::Captions => {
                if runs("LiveCaptions.exe") != on {
                    keys(&[VK_LWIN, VK_LCONTROL, VK_L]);
                }
                Ok(())
            }
            Switch::Rotation => {
                // (user32 has it only by its number)
                const SET_AUTO_ROTATION: usize = 2507;
                let f = unsafe { GetModuleHandleW(w!("user32.dll")).ok().and_then(|m| GetProcAddress(m, PCSTR(SET_AUTO_ROTATION as *const u8))) };
                let f = f.ok_or(t("control.failed"))?;
                // SAFETY: that is how it is declared: BOOL SetAutoRotation(BOOL).
                let f: unsafe extern "system" fn(i32) -> i32 = unsafe { std::mem::transmute(f) };
                if unsafe { f(!on as i32) } != 0 { Ok(()) } else { Err(t("control.failed").into()) }
            }
        }
    }

    fn cellular() -> windows::core::Result<Vec<Radio>> {
        Ok(Radio::GetRadiosAsync()?.join()?.into_iter().filter(|r| r.Kind().is_ok_and(|k| k == RadioKind::MobileBroadband)).collect())
    }

    /// (one that is just starting counts, too)
    fn shares(m: &NetworkOperatorTetheringManager) -> bool {
        m.TetheringOperationalState().is_ok_and(|s| s == TetheringOperationalState::On || s == TetheringOperationalState::InTransition)
    }

    /// The one of the connection in use, or one that is still on without that. (There may be many
    /// connections: they are only searched when one of them was seen on.)
    fn hotspot() -> Option<NetworkOperatorTetheringManager> {
        static WAS_ON: AtomicBool = AtomicBool::new(false);
        let mut m = tethering();
        if !m.as_ref().is_some_and(shares) && WAS_ON.load(Ordering::Relaxed) {
            m = running().or(m);
        }
        WAS_ON.store(m.as_ref().is_some_and(shares), Ordering::Relaxed);
        m
    }

    /// The hotspot that is on, whatever became of the connection it began with.
    fn running() -> Option<NetworkOperatorTetheringManager> {
        let all = NetworkInformation::GetConnectionProfiles().ok()?;
        all.into_iter().filter_map(|p| NetworkOperatorTetheringManager::CreateFromConnectionProfile(&p).ok()).find(shares)
    }

    /// None: there is nothing to share, or it is not allowed.
    fn tethering() -> Option<NetworkOperatorTetheringManager> {
        let p = NetworkInformation::GetInternetConnectionProfile().ok()?;
        let may = NetworkOperatorTetheringManager::GetTetheringCapabilityFromConnectionProfile(&p).ok()?;
        (may == TetheringCapability::Enabled).then(|| NetworkOperatorTetheringManager::CreateFromConnectionProfile(&p).ok()).flatten()
    }

    // ---- the registry ----

    const NIGHT: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\CloudStore\\Store\\DefaultAccount\\Current\\default$windows.data.bluelightreduction.bluelightreductionstate\\windows.data.bluelightreduction.bluelightreductionstate");
    const THEME: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");

    fn dword(key: PCWSTR, name: PCWSTR) -> Option<u32> {
        let (mut v, mut n) = (0u32, 4u32);
        unsafe { RegGetValueW(HKEY_CURRENT_USER, key, name, RRF_RT_REG_DWORD, None, Some(&mut v as *mut _ as *mut _), Some(&mut n)) }.is_ok().then_some(v)
    }

    fn read_night() -> Option<Vec<u8>> {
        let (mut v, mut n) = (vec![0u8; 256], 256u32);
        unsafe { RegGetValueW(HKEY_CURRENT_USER, NIGHT, w!("Data"), RRF_RT_REG_BINARY, None, Some(v.as_mut_ptr() as *mut _), Some(&mut n)) }.is_ok().then(|| {
            v.truncate(n as usize);
            v
        })
    }

    fn write(key: PCWSTR, name: PCWSTR, kind: u32, data: &[u8]) -> Done {
        unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, key, name, kind, Some(data.as_ptr() as *const _), data.len() as u32) }.ok().map_err(said)
    }

    // ---- energy ----

    const ENERGY_SAVER: GUID = GUID::from_u128(0xde830923_a562_41af_a086_e3a2c6bad2da);
    const FROM_CHARGE: GUID = GUID::from_u128(0xe69653ca_cf7f_4f05_aa73_cb833fa90ad4);
    /// As Windows has it: from 30 % on.
    const USUAL: u32 = 30;
    const ALWAYS: u32 = 100;
    /// Holds what it was before we changed it, and what we made of it.
    fn note() -> PathBuf {
        crate::store::data_dir().join("energy.txt")
    }

    /// What it was, as long as it is still as we have left it.
    fn noted() -> Option<u32> {
        let own = super::own_charge(&std::fs::read_to_string(note()).ok()?, threshold()?);
        if own.is_none() {
            // (someone has set it since: that counts now)
            let _ = std::fs::remove_file(note());
        }
        own
    }

    fn status() -> Option<SYSTEM_POWER_STATUS> {
        let mut s = SYSTEM_POWER_STATUS::default();
        unsafe { GetSystemPowerStatus(&mut s) }.ok()?;
        Some(s)
    }

    pub fn plugged() -> bool {
        status().is_some_and(|s| s.ACLineStatus == 1)
    }

    fn with_scheme<T>(f: impl FnOnce(*const GUID) -> Option<T>) -> Option<T> {
        let mut g: *mut GUID = std::ptr::null_mut();
        unsafe { PowerGetActiveScheme(None, &mut g) }.is_ok().then_some(())?;
        let r = f(g);
        unsafe { LocalFree(Some(HLOCAL(g as *mut _))) };
        r
    }

    /// From which charge on it saves energy, on battery.
    fn threshold() -> Option<u32> {
        with_scheme(|g| {
            let mut dc = 0;
            (unsafe { PowerReadDCValueIndex(None, Some(g), Some(&ENERGY_SAVER), Some(&FROM_CHARGE), &mut dc) } == 0).then_some(dc)
        })
    }

    fn begin_at(charge: u32) -> Done {
        let done = with_scheme(|g| unsafe {
            (PowerWriteDCValueIndex(None, g, Some(&ENERGY_SAVER), Some(&FROM_CHARGE), charge) == 0 && PowerSetActiveScheme(None, Some(g)).is_ok()).then_some(())
        });
        done.ok_or(t("control.failed").into())
    }

    fn saver(on: bool) -> Done {
        let now = threshold().ok_or(t("control.failed"))?;
        let own = noted().unwrap_or(if now == ALWAYS { USUAL } else { now });
        let new = super::from_charge(on, own, status().map_or(ALWAYS, |s| s.BatteryLifePercent as u32));
        let note = note();
        if new != own {
            if let Some(dir) = note.parent() {
                std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
            }
            crate::store::write_atomic(&note, format!("{own} {new}").as_bytes(), false).map_err(|e| e.to_string())?;
        }
        begin_at(new)?;
        if new == own {
            let _ = std::fs::remove_file(note);
        }
        Ok(())
    }

    /// It was turned off below the charge at which it begins by itself: from above that on it may
    /// do so again.
    fn give_back(charge: u32) {
        if let Some(own) = noted().filter(|own| charge > *own && threshold() == Some(0)) {
            if begin_at(own).is_ok() {
                let _ = std::fs::remove_file(note());
            }
        }
    }

    const SAVING: GUID = GUID::from_u128(0x961cc777_2547_4f9d_8174_7d86181b8a7a);
    const FAST: GUID = GUID::from_u128(0xded574b5_45a0_4f42_8737_46345c09c238);

    /// (Windows' own settings use these, but nothing tells about them)
    fn powrprof(name: PCSTR) -> Option<unsafe extern "system" fn() -> isize> {
        unsafe { GetProcAddress(LoadLibraryW(w!("powrprof.dll")).ok()?, name) }
    }

    pub fn power() -> Option<Power> {
        let f = powrprof(s!("PowerGetActualOverlayScheme"))?;
        let mut g = GUID::zeroed();
        // SAFETY: DWORD PowerGetActualOverlayScheme(GUID *).
        let f: unsafe extern "system" fn(*mut GUID) -> u32 = unsafe { std::mem::transmute(f) };
        if unsafe { f(&mut g) } != 0 {
            return None;
        }
        Some(if g == SAVING { Power::Saving } else if g == FAST { Power::Fast } else { Power::Balanced })
    }

    pub fn set_power(p: Power) -> Done {
        let f = powrprof(s!("PowerSetActiveOverlayScheme")).ok_or(t("control.failed"))?;
        let g = match p {
            Power::Saving => SAVING,
            Power::Balanced => GUID::zeroed(),
            Power::Fast => FAST,
        };
        // SAFETY: DWORD PowerSetActiveOverlayScheme(GUID); that is handed over as a pointer to it.
        let f: unsafe extern "system" fn(GUID) -> u32 = unsafe { std::mem::transmute(f) };
        if unsafe { f(g) } == 0 { Ok(()) } else { Err(t("control.failed").into()) }
    }

    // ---- keys and programs ----

    fn captions_there() -> bool {
        std::env::var_os("SystemRoot").is_some_and(|r| std::path::Path::new(&r).join("System32\\LiveCaptions.exe").exists())
    }

    fn runs(name: &str) -> bool {
        unsafe {
            let Ok(all) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return false };
            let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
            let mut next = Process32FirstW(all, &mut e).is_ok();
            let mut found = false;
            while next && !found {
                found = PWSTR(e.szExeFile.as_mut_ptr()).to_string().is_ok_and(|n| n.eq_ignore_ascii_case(name));
                next = Process32NextW(all, &mut e).is_ok();
            }
            let _ = CloseHandle(all);
            found
        }
    }

    /// Press these together, as if on the keyboard.
    fn keys(all: &[VIRTUAL_KEY]) {
        let key = |k: &VIRTUAL_KEY, up: bool| {
            let mut flags = KEYBD_EVENT_FLAGS(0);
            if *k == VK_LWIN {
                flags |= KEYEVENTF_EXTENDEDKEY;
            }
            if up {
                flags |= KEYEVENTF_KEYUP;
            }
            INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: *k, dwFlags: flags, dwExtraInfo: crate::platform::MARK, ..Default::default() } } }
        };
        let list: Vec<INPUT> = all.iter().map(|k| key(k, false)).chain(all.iter().rev().map(|k| key(k, true))).collect();
        unsafe { SendInput(&list, size_of::<INPUT>() as i32) };
    }

    pub fn cast() {
        keys(&[VK_LWIN, VK_K]);
    }

    pub fn project() {
        keys(&[VK_LWIN, VK_P]);
    }
}

#[cfg(unix)]
mod imp {
    use super::{Power, Switch};

    fn no<T>() -> Result<T, String> {
        Err(crate::i18n::t("control.failed").into())
    }

    pub fn get(s: Switch) -> Option<bool> {
        match s {
            Switch::Dark => crate::control::dark::get(),
            _ => None,
        }
    }

    pub fn set(s: Switch, on: bool) -> Result<(), String> {
        match s {
            Switch::Dark => crate::control::dark::set(on),
            _ => no(),
        }
    }

    pub fn power() -> Option<Power> {
        None
    }

    pub fn set_power(_: Power) -> Result<(), String> {
        no()
    }

    pub fn plugged() -> bool {
        false
    }

    pub fn waits() -> bool {
        false
    }

    pub fn look_slowly() -> bool {
        false
    }

    pub fn expect_hotspot(_: bool) {}

    pub fn cast() {}

    pub fn project() {}
}

#[cfg(test)]
mod tests {
    use super::*;

    /// As Windows 11 wrote it, with other times.
    const OFF: [u8; 43] = [
        0x43, 0x42, 0x01, 0x00, 0x0A, 0x02, 0x01, 0x00, 0x2A, 0x06, 0x81, 0x82, 0x83, 0x84, 0x05, 0x2A, 0x2B, 0x0E, 0x13, 0x43, 0x42, 0x01, 0x00,
        0xD0, 0x0A, 0x02, 0xC6, 0x14, 0xBF, 0xF5, 0xAC, 0xFF, 0xAC, 0xFD, 0xE4, 0xEE, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    ];

    #[test]
    fn night_light_there_and_back() {
        assert_eq!(night::is_on(&OFF), Some(false));
        let on = night::turned(&OFF, true, 1_790_000_000).unwrap();
        assert_eq!((night::is_on(&on), on.len()), (Some(true), OFF.len() + 2));
        assert_eq!(on[19..25], [0x43, 0x42, 0x01, 0x00, 0x10, 0x00]);
        assert_eq!(on[25..], OFF[23..]);
        let when = |d: &[u8]| d[10..15].iter().enumerate().fold(0u64, |n, (i, b)| n | ((b & 0x7F) as u64) << (7 * i));
        assert_eq!(when(&on), 1_790_000_000);
        // clicked twice in one second: the time still goes on, or Windows would not see the second one
        assert_eq!(when(&night::turned(&on, false, 1_790_000_000).unwrap()), 1_790_000_001);
        assert_eq!(night::turned(&on, true, 5).unwrap().len(), on.len(), "it is on already");
        let off = night::turned(&on, false, 1_790_000_009).unwrap();
        assert_eq!((night::is_on(&off), &off[15..]), (Some(false), &OFF[15..]));
        assert_eq!((on[18], off[18]), (0x15, 0x13));
        // the shorter one, that the schedule leaves: it is on, and nobody has switched it by hand
        let short = [
            0x43, 0x42, 0x01, 0x00, 0x0A, 0x02, 0x01, 0x00, 0x2A, 0x06, 0x81, 0x82, 0x83, 0x84, 0x05, 0x2A, 0x2B, 0x0E, 0x12, 0x43, 0x42, 0x01, 0x00,
            0x10, 0x00, 0xC6, 0x14, 0xBF, 0xF5, 0xAC, 0xFF, 0xAC, 0xFD, 0xE4, 0xEE, 0x01, 0x00, 0x00, 0x00, 0x00,
        ];
        assert_eq!(night::is_on(&short), Some(true));
        // (Windows does nothing without the note that somebody did: D0 0A 02)
        let off = night::turned(&short, false, 5).unwrap();
        assert_eq!((night::is_on(&off), off[18], off.len()), (Some(false), 0x13, 41));
        assert_eq!((&off[23..26], &off[26..]), (&[0xD0, 0x0A, 0x02][..], &short[25..]));
        let on = night::turned(&off, true, 1_790_000_000).unwrap();
        assert_eq!((night::is_on(&on), on[18], on.len()), (Some(true), 0x15, 43));
        assert_eq!((&on[23..28], &on[28..]), (&[0x10, 0x00, 0xD0, 0x0A, 0x02][..], &short[25..]));
        assert_eq!(night::turned(&short, true, 1_790_000_000).unwrap(), on, "also when it is on already");
        let early = [&short[..18], &[0x10], &short[19..23], &short[25..]].concat();
        assert_eq!(night::is_on(&early), Some(false), "the schedule has turned it off");
        assert_eq!(night::turned(&early, true, 1_790_000_000).unwrap(), on);
        let mut other_hand = off.clone();
        other_hand[25] = 1;
        assert_eq!(night::turned(&other_hand, false, 5).unwrap()[15..], off[15..]);
        // anything else is left alone
        let mut other = OFF;
        other[23] = 0x77;
        for bad in [&OFF[..20], &[0; 60], &[], &other] {
            assert_eq!((night::is_on(bad), night::turned(bad, true, 1)), (None, None));
        }
    }

    #[test]
    fn energy_saver_is_off_when_it_is_turned_off() {
        assert_eq!([from_charge(true, 30, 80), from_charge(true, 30, 20)], [100, 100]);
        assert_eq!(from_charge(false, 30, 80), 30, "it still begins by itself later");
        assert_eq!(from_charge(false, 30, 25), 0, "or it would go on");
        assert_eq!(from_charge(false, 0, 0), 0);
        // what someone sets themself meanwhile counts
        assert_eq!([own_charge("30 100", 100), own_charge("30 0\n", 0)], [Some(30), Some(30)]);
        assert_eq!([own_charge("30 100", 50), own_charge("30 100", 0), own_charge("30", 100), own_charge("999 100", 100), own_charge("", 0)], [None; 5]);
    }

    #[test]
    fn only_what_there_is_changes() {
        let mut q = Quick::default();
        q.set(Switch::Dark, true);
        assert_eq!(q, Quick::default());
        let mut q = Quick::all(false);
        q.set(Switch::Dark, true);
        assert_eq!((q.get(Switch::Dark), q.get(Switch::Night)), (Some(true), Some(false)));
        assert_eq!([Power::Saving, Power::Balanced, Power::Fast].map(Power::next), [Power::Balanced, Power::Fast, Power::Saving]);
    }

    /// Only looks.
    #[test]
    #[ignore]
    fn real_quick_look() {
        crate::control::prepare_thread();
        let t = std::time::Instant::now();
        let q = look();
        println!("{:?} {:?} in {:?}", Switch::ALL.map(|s| (s, q.get(s))), q.power, t.elapsed());
    }

    /// Turns night light alone over for some seconds and back, and then quickly there and back. (The
    /// screen has to follow each time: that is for you to see.)
    #[test]
    #[ignore]
    fn real_night_light() {
        let was = state_of(Switch::Night).expect("night light");
        for on in [!was, was] {
            assert_eq!((set(Switch::Night, on), state_of(Switch::Night)), (Ok(()), Some(on)));
            std::thread::sleep(std::time::Duration::from_secs(3));
            assert_eq!(state_of(Switch::Night), Some(on), "Windows leaves it");
        }
        for on in [!was, was] {
            assert_eq!(set(Switch::Night, on), Ok(()));
            std::thread::sleep(std::time::Duration::from_millis(300));
        }
    }

    /// Turns night light, energy saver, dark mode and the power mode over for a moment, and back:
    /// cargo test real_quick_switches -- --ignored --nocapture
    #[test]
    #[ignore]
    fn real_quick_switches() {
        crate::control::prepare_thread();
        let wait = || std::thread::sleep(std::time::Duration::from_millis(1500));
        let mut bad = Vec::new();
        for s in [Switch::Night, Switch::Saver, Switch::Dark] {
            if s == Switch::Saver && look().plugged {
                println!("{s:?}: only on battery");
                continue;
            }
            let Some(was) = look().get(s) else {
                println!("{s:?}: not here");
                continue;
            };
            let done = set(s, !was);
            wait();
            let now = look().get(s);
            let back = set(s, was);
            wait();
            println!("{s:?}: {was} -> {now:?} ({done:?}) -> {:?} ({back:?})", look().get(s));
            if now != Some(!was) || look().get(s) != Some(was) {
                bad.push(s);
            }
        }
        if let Some(was) = look().power {
            set_power(was.next()).unwrap();
            let now = look().power;
            set_power(was).unwrap();
            println!("{was:?} -> {now:?} -> {:?}", look().power);
            assert_eq!((now, look().power), (Some(was.next()), Some(was)));
        }
        assert!(bad.is_empty(), "{bad:?}");
    }
}
