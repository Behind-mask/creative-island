//! Windows: the Native Wifi API.

use std::ffi::c_void;
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

use windows::core::{GUID, PCWSTR};
use windows::Networking::Connectivity::{ConnectionProfile, NetworkInformation};
use windows::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_SUCCESS, HANDLE, WIN32_ERROR};
use windows::Win32::NetworkManagement::WiFi::*;

use super::{profile, Kind, Network, Security};
use crate::control::fault::Fault;
use crate::control::secret::{wipe, Secret};

/// Longer than any answer takes, also of a network that is far away.
const PATIENCE: Duration = Duration::from_secs(35);

/// Windows' own words for an error.
fn fault(error: u32) -> Fault {
    if error == ERROR_ACCESS_DENIED.0 {
        return Fault::NotAllowed;
    }
    Fault::Other(WIN32_ERROR(error).to_hresult().message().to_string())
}

fn ok(error: u32) -> Result<(), Fault> {
    if error == ERROR_SUCCESS.0 { Ok(()) } else { Err(fault(error)) }
}

/// A connection to the Wi-Fi service, closed when it is let go.
struct Client(HANDLE);

/// Something the service has made, to be given back to it.
struct Given<T>(*mut T);

impl<T> Drop for Given<T> {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { WlanFreeMemory(self.0 as *const c_void) };
        }
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        unsafe { WlanCloseHandle(self.0, None) };
    }
}

/// Text up to its end mark.
fn text(s: &[u16]) -> String {
    String::from_utf16_lossy(&s[..s.iter().position(|c| *c == 0).unwrap_or(s.len())])
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

impl Client {
    fn open() -> Result<Client, Fault> {
        const VISTA_OR_LATER: u32 = 2;
        let (mut version, mut h) = (0, HANDLE::default());
        ok(unsafe { WlanOpenHandle(VISTA_OR_LATER, None, &mut version, &mut h) })?;
        Ok(Client(h))
    }

    /// The adapter to use: a connected one before the others.
    fn adapter(&self) -> Result<(GUID, bool), Fault> {
        let mut list = Given(std::ptr::null_mut());
        ok(unsafe { WlanEnumInterfaces(self.0, None, &mut list.0) })?;
        let Some(l) = (unsafe { list.0.as_ref() }) else { return Err(Fault::Other(String::new())) };
        let all = unsafe { std::slice::from_raw_parts(l.InterfaceInfo.as_ptr(), l.dwNumberOfItems as usize) };
        let connected = |i: &&WLAN_INTERFACE_INFO| i.isState == wlan_interface_state_connected;
        let best = all.iter().find(connected).or(all.first()).ok_or(Fault::Other(String::new()))?;
        Ok((best.InterfaceGuid, connected(&best)))
    }

    fn networks(&self, on: &GUID) -> Result<Vec<WLAN_AVAILABLE_NETWORK_V2>, Fault> {
        let mut list = Given(std::ptr::null_mut());
        ok(unsafe { WlanGetAvailableNetworkList2(self.0, on, 0, None, &mut list.0) })?;
        let Some(l) = (unsafe { list.0.as_ref() }) else { return Ok(Vec::new()) };
        Ok(unsafe { std::slice::from_raw_parts(l.Network.as_ptr(), l.dwNumberOfItems as usize) }.to_vec())
    }

    /// The names of all profiles.
    fn profiles(&self, on: &GUID) -> Result<Vec<String>, Fault> {
        let mut list = Given(std::ptr::null_mut());
        ok(unsafe { WlanGetProfileList(self.0, on, None, &mut list.0) })?;
        let Some(l) = (unsafe { list.0.as_ref() }) else { return Ok(Vec::new()) };
        let all = unsafe { std::slice::from_raw_parts(l.ProfileInfo.as_ptr(), l.dwNumberOfItems as usize) };
        Ok(all.iter().map(|p| text(&p.strProfileName)).collect())
    }

    /// The profile and the network in use.
    fn connection(&self, on: &GUID) -> Option<(String, Vec<u8>)> {
        let (mut size, mut data) = (0, Given(std::ptr::null_mut::<c_void>()));
        ok(unsafe { WlanQueryInterface(self.0, on, wlan_intf_opcode_current_connection, None, &mut size, &mut data.0, None) }).ok()?;
        if (size as usize) < size_of::<WLAN_CONNECTION_ATTRIBUTES>() {
            return None;
        }
        let c = unsafe { (data.0 as *const WLAN_CONNECTION_ATTRIBUTES).as_ref()? };
        (c.isState == wlan_interface_state_connected).then(|| (text(&c.strProfileName), ssid(&c.wlanAssociationAttributes.dot11Ssid)))
    }

    /// Begin to connect with a profile that is there.
    fn connect(&self, on: &GUID, name: &str) -> Result<(), Fault> {
        let name = wide(name);
        let how = WLAN_CONNECTION_PARAMETERS {
            wlanConnectionMode: wlan_connection_mode_profile,
            strProfile: PCWSTR(name.as_ptr()),
            dot11BssType: dot11_BSS_type_infrastructure,
            ..Default::default()
        };
        ok(unsafe { WlanConnect(self.0, on, &how, None) })
    }

    /// Keep a new profile. One of the same name stays as it is, and this fails.
    fn add_profile(&self, on: &GUID, xml: &Secret, typed: bool) -> Result<(), Fault> {
        const FOR_EVERYONE: u32 = 0; // as Windows' own list does it
        let mut words = wide(xml.reveal());
        let mut reason = 0;
        let mut done = 0;
        for who in [FOR_EVERYONE, WLAN_PROFILE_USER] {
            done = unsafe { WlanSetProfile(self.0, on, who, PCWSTR(words.as_ptr()), PCWSTR::null(), false, None, &mut reason) };
            if done != ERROR_ACCESS_DENIED.0 {
                break;
            }
        }
        wipe(&mut words);
        match profile::fault(reason, typed, false) {
            Some(f) if done != 0 && f != Fault::Other(String::new()) => Err(f),
            _ => ok(done),
        }
    }

    fn remove_profile(&self, on: &GUID, name: &str) {
        let name = wide(name);
        unsafe { WlanDeleteProfile(self.0, on, PCWSTR(name.as_ptr()), None) };
    }
}

fn ssid(s: &DOT11_SSID) -> Vec<u8> {
    s.ucSSID[..(s.uSSIDLength as usize).min(s.ucSSID.len())].to_vec()
}

fn security(n: &WLAN_AVAILABLE_NETWORK_V2) -> Security {
    #[allow(non_upper_case_globals)]
    match n.dot11DefaultAuthAlgorithm {
        DOT11_AUTH_ALGO_80211_OPEN if !n.bSecurityEnabled.as_bool() => Security::Open,
        DOT11_AUTH_ALGO_OWE => Security::Owe,
        DOT11_AUTH_ALGO_WPA_PSK => Security::Password(Kind::Wpa),
        DOT11_AUTH_ALGO_RSNA_PSK => Security::Password(Kind::Wpa2),
        DOT11_AUTH_ALGO_WPA3_SAE => Security::Password(Kind::Wpa3),
        DOT11_AUTH_ALGO_WPA | DOT11_AUTH_ALGO_RSNA | DOT11_AUTH_ALGO_WPA3 | DOT11_AUTH_ALGO_WPA3_ENT => Security::Enterprise,
        _ => Security::Other, // WEP, or something this adapter can't do
    }
}

fn network(n: &WLAN_AVAILABLE_NETWORK_V2) -> Network {
    let known = n.dwFlags & WLAN_AVAILABLE_NETWORK_HAS_PROFILE != 0;
    Network {
        ssid: ssid(&n.dot11Ssid),
        signal: n.wlanSignalQuality.min(100) as u8,
        security: if n.bNetworkConnectable.as_bool() || known { security(n) } else { Security::Other },
        known: known.then(|| text(&n.strProfileName)),
        connected: n.dwFlags & WLAN_AVAILABLE_NETWORK_CONNECTED != 0,
    }
}

/// The computer is connected over Wi-Fi. None: it can't be told.
pub fn connected() -> Option<bool> {
    Client::open().and_then(|c| c.adapter()).ok().map(|(_, on)| on)
}

/// The name of the network in use. Windows tells it without the Location permission.
pub fn current() -> Option<String> {
    let ssid = |p: &ConnectionProfile| -> windows::core::Result<Option<String>> {
        if !p.IsWlanConnectionProfile()? {
            return Ok(None);
        }
        Ok(Some(p.WlanConnectionProfileDetails()?.GetConnectedSsid()?.to_string_lossy()).filter(|n| !n.is_empty()))
    };
    // nearly always it is the way to the internet. (All connections together are asked for only when
    // it is another one: that takes half a second where many networks are saved)
    let used = NetworkInformation::GetInternetConnectionProfile().ok().and_then(|p| ssid(&p).ok().flatten());
    if used.is_some() || connected() == Some(false) {
        return used;
    }
    let name = || -> windows::core::Result<Option<String>> {
        for p in NetworkInformation::GetConnectionProfiles()? {
            if p.IsWlanConnectionProfile()? && p.GetNetworkConnectivityLevel()?.0 > 0 {
                return Ok(Some(p.WlanConnectionProfileDetails()?.GetConnectedSsid()?.to_string_lossy()));
            }
        }
        Ok(None)
    };
    name().ok().flatten().filter(|n| !n.is_empty())
}

pub fn scan() {
    if let Ok(c) = Client::open() {
        if let Ok((on, _)) = c.adapter() {
            unsafe { WlanScan(c.0, &on, None, None, None) };
        }
    }
}

pub fn look() -> Result<Vec<Network>, Fault> {
    let c = Client::open()?;
    let (on, _) = c.adapter()?;
    Ok(c.networks(&on)?.iter().map(network).collect())
}

pub fn leave() {
    if let Ok(c) = Client::open() {
        if let Ok((on, _)) = c.adapter() {
            unsafe { WlanDisconnect(c.0, &on, None) };
        }
    }
}

/// What the service says while it connects.
struct Heard {
    code: i32,
    profile: String,
    reason: u32,
}

unsafe extern "system" fn hear(n: *mut L2_NOTIFICATION_DATA, to: *mut c_void) {
    let (Some(n), Some(to)) = (unsafe { n.as_ref() }, unsafe { (to as *const Sender<Heard>).as_ref() }) else { return };
    let code = n.NotificationCode as i32;
    let ends = [wlan_notification_acm_connection_complete.0, wlan_notification_acm_connection_attempt_fail.0].contains(&code);
    if n.NotificationSource != WLAN_NOTIFICATION_SOURCE_ACM || !ends || (n.dwDataSize as usize) < std::mem::offset_of!(WLAN_CONNECTION_NOTIFICATION_DATA, strProfileXml) {
        return;
    }
    // (field by field: what comes last may be shorter than the type says)
    let d = n.pData as *const WLAN_CONNECTION_NOTIFICATION_DATA;
    if !d.is_null() {
        let (profile, reason) = unsafe { (text(&(*d).strProfileName), (*d).wlanReasonCode) };
        let _ = to.send(Heard { code, profile, reason });
    }
}

/// Listens until it is let go.
struct Ear<'a> {
    client: &'a Client,
    heard: Receiver<Heard>,
    _to: Box<Sender<Heard>>, // the service has its address
}

impl<'a> Ear<'a> {
    fn new(client: &'a Client) -> Result<Ear<'a>, Fault> {
        let (send, heard) = channel();
        let to = Box::new(send);
        let at = &*to as *const Sender<Heard> as *const c_void;
        ok(unsafe { WlanRegisterNotification(client.0, WLAN_NOTIFICATION_SOURCE_ACM, false, Some(hear), Some(at), None, None) })?;
        Ok(Ear { client, heard, _to: to })
    }

    /// The reason connecting with this profile ended with (0: it worked). None: too long.
    fn end_of(&self, profile: &str) -> Option<u32> {
        let (until, mut attempt) = (Instant::now() + PATIENCE, 0);
        loop {
            match self.heard.recv_timeout(until.saturating_duration_since(Instant::now())) {
                Ok(h) if h.profile != profile => {} // the one before, going away
                Ok(h) if h.code == wlan_notification_acm_connection_attempt_fail.0 => attempt = h.reason,
                Ok(h) => return Some(profile::telling(attempt, h.reason)),
                Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => return None,
            }
        }
    }
}

impl Drop for Ear<'_> {
    fn drop(&mut self) {
        // (it waits for a call that is going on)
        unsafe { WlanRegisterNotification(self.client.0, WLAN_NOTIFICATION_SOURCE_NONE, false, None, None, None, None) };
    }
}

pub fn join(n: &Network, password: Option<Secret>) -> Result<(), Fault> {
    let c = Client::open()?;
    let (on, _) = c.adapter()?;
    let before = c.connection(&on);
    let (name, new) = match &n.known {
        Some(name) => (name.clone(), false),
        None => {
            let name = profile::free_name(&n.name(), &c.profiles(&on)?);
            // (as it is now: the list may be a moment old)
            let found = c.networks(&on)?.into_iter().filter(|w| ssid(&w.dot11Ssid) == n.ssid && security(w) == n.security);
            let cipher = match found.max_by_key(|w| w.wlanSignalQuality).ok_or(Fault::OutOfReach)?.dot11DefaultCipherAlgorithm {
                DOT11_CIPHER_ALGO_TKIP => "TKIP",
                DOT11_CIPHER_ALGO_GCMP => "GCMP",
                DOT11_CIPHER_ALGO_GCMP_256 => "GCMP256",
                _ => "AES",
            };
            let xml = profile::xml(&name, &n.ssid, n.security, cipher, password.as_ref()).ok_or(Fault::NeedsSettings)?;
            c.add_profile(&on, &xml, password.is_some())?;
            (name, true)
        }
    };
    let typed = password.is_some();
    drop(password);
    let go = || {
        let ear = Ear::new(&c)?;
        c.connect(&on, &name)?;
        match ear.end_of(&name) {
            Some(reason) => profile::fault(reason, typed, n.secured() && !new).map_or(Ok(()), Err),
            // nothing was heard: see for ourselves
            None if c.connection(&on).is_some_and(|(p, _)| p == name) => Ok(()),
            None => Err(Fault::OutOfReach),
        }
    };
    let done = go();
    if done.is_err() {
        if new {
            c.remove_profile(&on, &name); // ours, from a moment ago
        }
        // back to where it was, rather than without any connection
        if let Some((old, _)) = before.filter(|(old, _)| !old.is_empty() && *old != name) {
            if c.connection(&on).is_none() {
                let _ = c.connect(&on, &old);
            }
        }
    }
    done
}
