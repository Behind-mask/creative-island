//! Windows: Core Audio.

use std::ffi::c_void;

use windows::core::{Interface, GUID, HRESULT, HSTRING, IUnknown, PCWSTR, PWSTR};
use windows::Win32::Devices::FunctionDiscovery::{PKEY_DeviceInterface_FriendlyName, PKEY_Device_DeviceDesc, PKEY_Device_FriendlyName};
use windows::Win32::Foundation::{CloseHandle, PROPERTYKEY, S_OK};
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{
    eCapture, eCommunications, eConsole, eMultimedia, eRender, AudioSessionStateExpired, ERole, IAudioSessionControl2,
    IAudioSessionManager2, IMMDevice, IMMDeviceEnumerator, ISimpleAudioVolume, MMDeviceEnumerator, PKEY_AudioEndpoint_FormFactor,
    DEVICE_STATE_ACTIVE,
};
use windows::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};
use windows::Win32::System::Com::StructuredStorage::{PropVariantToStringAlloc, PropVariantToUInt32};
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_ALL, STGM_READ};
use windows::Win32::System::Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION};

use super::{Do, Kind, Mix, Output, State};

type Result<T> = windows::core::Result<T>;

/// The system's own sounds, among the programs.
const SYSTEM: &str = "system";

fn devices() -> Result<IMMDeviceEnumerator> {
    unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
}

/// Text that was made for us, given back.
fn taken(p: PWSTR) -> String {
    let s = unsafe { p.to_hstring() }.to_string_lossy();
    unsafe { CoTaskMemFree(Some(p.0 as *const c_void)) };
    s
}

fn id(d: &IMMDevice) -> Result<String> {
    Ok(taken(unsafe { d.GetId() }?))
}

/// Every output that can be used now.
fn active(en: &IMMDeviceEnumerator) -> Result<Vec<IMMDevice>> {
    let all = unsafe { en.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE) }?;
    Ok((0..unsafe { all.GetCount() }?).filter_map(|i| unsafe { all.Item(i) }.ok()).collect())
}

fn output(d: &IMMDevice, used: &str) -> Result<Output> {
    let p = unsafe { d.OpenPropertyStore(STGM_READ) }?;
    let text = |k: &PROPERTYKEY| unsafe { p.GetValue(k).and_then(|v| PropVariantToStringAlloc(&v)) }.map(taken).unwrap_or_default();
    // EndpointFormFactor
    let kind = match unsafe { p.GetValue(&PKEY_AudioEndpoint_FormFactor).and_then(|v| PropVariantToUInt32(&v)) } {
        Ok(3 | 5) => Kind::Headphones,
        Ok(9) => Kind::Screen,
        _ => Kind::Speaker,
    };
    let (name, of) = (text(&PKEY_Device_DeviceDesc), text(&PKEY_DeviceInterface_FriendlyName));
    let id = id(d)?;
    Ok(Output { used: id == used, id, name: if name.is_empty() { text(&PKEY_Device_FriendlyName) } else { name }, of, kind })
}

/// A sound stream of a program: which program, and its volume.
struct Stream {
    id: String,
    path: String,
    volume: ISimpleAudioVolume,
}

fn path(pid: u32) -> Option<String> {
    let mut name = [0u16; 1024];
    let mut n = name.len() as u32;
    unsafe {
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let done = QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(name.as_mut_ptr()), &mut n);
        let _ = CloseHandle(p);
        done.ok()?;
    }
    Some(String::from_utf16_lossy(&name[..n as usize]))
}

fn streams(en: &IMMDeviceEnumerator) -> Result<Vec<Stream>> {
    let mut out = Vec::new();
    for d in active(en)? {
        let Ok(all) = (unsafe { d.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None).and_then(|m| m.GetSessionEnumerator()) }) else { continue };
        for i in 0..unsafe { all.GetCount() }.unwrap_or(0) {
            let one = || -> Option<Stream> {
                let s: IAudioSessionControl2 = unsafe { all.GetSession(i) }.ok()?.cast().ok()?;
                if unsafe { s.GetState() }.ok()? == AudioSessionStateExpired {
                    return None;
                }
                let volume = s.cast().ok()?;
                if unsafe { s.IsSystemSoundsSession() } == S_OK {
                    return Some(Stream { id: SYSTEM.into(), path: String::new(), volume });
                }
                let path = path(unsafe { s.GetProcessId() }.ok()?)?;
                Some(Stream { id: path.to_lowercase(), path, volume })
            };
            out.extend(one());
        }
    }
    Ok(out)
}

/// How a program calls itself, or the name of its file.
pub fn name(path: &str) -> String {
    let file = path.rsplit('\\').next().unwrap_or(path);
    let stem = file.strip_suffix(".exe").or(file.strip_suffix(".EXE")).unwrap_or(file);
    described(path).filter(|n| !n.trim().is_empty()).unwrap_or_else(|| stem.to_string())
}

/// The "file description" in a program's version information.
fn described(path: &str) -> Option<String> {
    let path = HSTRING::from(path);
    unsafe {
        let size = GetFileVersionInfoSizeW(&path, None);
        if size == 0 {
            return None;
        }
        let mut data = vec![0u8; size as usize];
        GetFileVersionInfoW(&path, None, size, data.as_mut_ptr() as *mut c_void).ok()?;
        let read = |what: &str| -> Option<(*mut c_void, u32)> {
            let (mut p, mut n) = (std::ptr::null_mut(), 0);
            (VerQueryValueW(data.as_ptr() as *const c_void, &HSTRING::from(what), &mut p, &mut n).as_bool() && !p.is_null() && n > 0).then_some((p, n))
        };
        // the first language it has
        let (p, n) = read("\\VarFileInfo\\Translation")?;
        if n < 4 {
            return None;
        }
        let (language, page) = (std::ptr::read_unaligned(p as *const u16), std::ptr::read_unaligned((p as *const u16).add(1)));
        let (p, n) = read(&format!("\\StringFileInfo\\{language:04x}{page:04x}\\FileDescription"))?;
        let words: Vec<u16> = (0..n as usize).map(|i| std::ptr::read_unaligned((p as *const u16).add(i))).take_while(|c| *c != 0).collect();
        Some(String::from_utf16_lossy(&words))
    }
}

/// The microphones in use: there may be another one for calls, and muted means both.
fn microphones(en: &IMMDeviceEnumerator) -> Vec<IAudioEndpointVolume> {
    let mut seen = Vec::new();
    let mut one = |role| {
        let d = unsafe { en.GetDefaultAudioEndpoint(eCapture, role) }.ok()?;
        let id = id(&d).ok()?;
        if seen.contains(&id) {
            return None;
        }
        seen.push(id);
        unsafe { d.Activate(CLSCTX_ALL, None) }.ok()
    };
    [eConsole, eCommunications].into_iter().filter_map(&mut one).collect()
}

pub fn look() -> State {
    let Ok(en) = devices() else { return State::default() };
    let used = unsafe { en.GetDefaultAudioEndpoint(eRender, eConsole) }.and_then(|d| id(&d)).unwrap_or_default();
    let mut mix = Mix::default();
    for s in streams(&en).unwrap_or_default() {
        let (level, muted) = unsafe { (s.volume.GetMasterVolume(), s.volume.GetMute()) };
        if let (Ok(level), Ok(muted)) = (level, muted) {
            mix.add(&s.id, || if s.path.is_empty() { String::new() } else { name(&s.path) }, level, muted.as_bool());
        }
    }
    State {
        outputs: active(&en).unwrap_or_default().iter().filter_map(|d| output(d, &used).ok()).collect(),
        apps: mix.done(),
        mic: microphones(&en).iter().filter_map(|m| unsafe { m.GetMute() }.ok()).map(|m| m.as_bool()).reduce(|a, b| a && b),
    }
}

/// `IPolicyConfig::SetDefaultEndpoint`: what the Sound settings call. Not documented, the same
/// since Windows 7.
fn use_output(id: &str) -> Result<()> {
    const CLIENT: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);
    const CONFIG: GUID = GUID::from_u128(0xf8679f50_850a_41cf_9c72_430f290290c8);
    /// Its place among the functions: three of IUnknown and ten others come before.
    const PLACE: usize = 13;
    type SetDefaultEndpoint = unsafe extern "system" fn(*mut c_void, PCWSTR, ERole) -> HRESULT;
    let id = HSTRING::from(id);
    unsafe {
        let client: IUnknown = CoCreateInstance(&CLIENT, None, CLSCTX_ALL)?;
        let mut p = std::ptr::null_mut();
        // (fails where Windows no longer has it)
        client.query(&CONFIG, &mut p).ok()?;
        let config = IUnknown::from_raw(p); // (lets go of it at the end)
        let functions = *(config.as_raw() as *const *const *const c_void);
        let set: SetDefaultEndpoint = std::mem::transmute(*functions.add(PLACE));
        for role in [eConsole, eMultimedia, eCommunications] {
            set(config.as_raw(), PCWSTR(id.as_ptr()), role).ok()?;
        }
    }
    Ok(())
}

pub fn change(d: &Do) -> std::result::Result<(), String> {
    let go = || -> Result<()> {
        let en = devices()?;
        let each = |id: &str, f: &dyn Fn(&ISimpleAudioVolume) -> Result<()>| -> Result<()> {
            streams(&en)?.iter().filter(|s| s.id == id).map(|s| f(&s.volume)).fold(Ok(()), |r, one| r.and(one))
        };
        match d {
            Do::Output(id) => {
                use_output(id)?;
                crate::volume::new_output();
                Ok(())
            }
            Do::App(id, level) => each(id, &|v| unsafe {
                v.SetMasterVolume(level.clamp(0.0, 1.0), std::ptr::null())?;
                v.SetMute(false, std::ptr::null())
            }),
            Do::MuteApp(id, on) => each(id, &|v| unsafe { v.SetMute(*on, std::ptr::null()) }),
            Do::MuteMic(on) => microphones(&en).iter().map(|m| unsafe { m.SetMute(*on, std::ptr::null()) }).fold(Ok(()), |r, one| r.and(one)),
        }
    };
    go().map_err(|e| e.message().to_string())
}
