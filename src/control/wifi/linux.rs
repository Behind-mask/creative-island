//! Linux: NetworkManager over D-Bus.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use zbus::blocking::{Connection, Proxy};
use zbus::zvariant::{ObjectPath, OwnedObjectPath, Value};

use super::{nm, Kind, Network, Security, Ssid};
use crate::control::bus::{self, bytes, fault, number, props, text, Props};
use crate::control::fault::Fault;
use crate::control::secret::Secret;

const NM: &str = "org.freedesktop.NetworkManager";
const ROOT: &str = "/org/freedesktop/NetworkManager";
const DEVICE: &str = "org.freedesktop.NetworkManager.Device";
const WIRELESS: &str = "org.freedesktop.NetworkManager.Device.Wireless";
const POINT: &str = "org.freedesktop.NetworkManager.AccessPoint";
const ACTIVE: &str = "org.freedesktop.NetworkManager.Connection.Active";
const SETTINGS: &str = "org.freedesktop.NetworkManager.Settings";
const CONNECTION: &str = "org.freedesktop.NetworkManager.Settings.Connection";
const PATIENCE: Duration = Duration::from_secs(45);
const NONE: &str = "/";

type Group<'a> = HashMap<&'a str, Value<'a>>;

fn proxy<'a>(c: &Connection, path: &str, interface: &'a str) -> zbus::Result<Proxy<'a>> {
    Proxy::new(c, NM, path.to_string(), interface)
}

/// The Wi-Fi card's object.
fn card(c: &Connection) -> Result<String, Fault> {
    const WIFI: u32 = 2;
    let all: Vec<OwnedObjectPath> = proxy(c, ROOT, NM).and_then(|p| p.call("GetDevices", &())).map_err(fault)?;
    all.iter().map(|d| d.to_string()).find(|d| number(&props(c, NM, d, DEVICE), "DeviceType") == Some(WIFI)).ok_or(Fault::Other(String::new()))
}

/// Whether NetworkManager is there and looks after a card.
pub fn there() -> bool {
    bus::system().is_ok_and(|c| card(&c).is_ok())
}

/// The access point in use.
fn active(c: &Connection, card: &str) -> Option<String> {
    const ACTIVATED: u32 = 100;
    if number(&props(c, NM, card, DEVICE), "State") != Some(ACTIVATED) {
        return None;
    }
    text(&props(c, NM, card, WIRELESS), "ActiveAccessPoint").filter(|p| p != NONE)
}

pub fn current() -> Option<String> {
    let c = bus::system().ok()?;
    let point = active(&c, &card(&c).ok()?)?;
    let name = bytes(&props(&c, NM, &point, POINT), "Ssid");
    (!name.is_empty()).then(|| String::from_utf8_lossy(&name).into_owned())
}

pub fn scan() {
    if let Ok(c) = bus::system() {
        if let Ok(card) = card(&c) {
            // (it refuses when the last one was a moment ago)
            let _ = proxy(&c, &card, WIRELESS).and_then(|p| p.call::<_, _, ()>("RequestScan", &(HashMap::<&str, Value>::new(),)));
        }
    }
}

/// The saved Wi-Fi connections: network and object.
fn saved(c: &Connection) -> Vec<(Ssid, String)> {
    let list: Vec<OwnedObjectPath> = proxy(c, "/org/freedesktop/NetworkManager/Settings", SETTINGS)
        .and_then(|p| p.call("ListConnections", &())).unwrap_or_default();
    list.iter().filter_map(|p| {
        // (without its password: that takes another call)
        let all: HashMap<String, Props> = proxy(c, p, CONNECTION).ok()?.call("GetSettings", &()).ok()?;
        let ssid = bytes(all.get("802-11-wireless")?, "ssid");
        (!ssid.is_empty()).then(|| (ssid, p.to_string()))
    }).collect()
}

/// An access point as a network, with its object.
fn points(c: &Connection, card: &str) -> Vec<(Network, String)> {
    let (used, saved) = (active(c, card), saved(c));
    bus::paths(&props(c, NM, card, WIRELESS), "AccessPoints").into_iter().map(|path| {
        let p = props(c, NM, &path, POINT);
        let flags = |k| number(&p, k).unwrap_or(0);
        let ssid = bytes(&p, "Ssid");
        let n = Network {
            signal: flags("Strength").min(100) as u8,
            security: nm::security(flags("Flags"), flags("WpaFlags"), flags("RsnFlags")),
            known: saved.iter().find(|(s, _)| *s == ssid).map(|(_, p)| p.clone()),
            connected: used.as_deref() == Some(&path),
            ssid,
        };
        (n, path)
    }).collect()
}

pub fn look() -> Result<Vec<Network>, Fault> {
    let c = bus::system()?;
    let card = card(&c)?;
    Ok(points(&c, &card).into_iter().map(|(n, _)| n).collect())
}

pub fn leave() {
    if let Ok(c) = bus::system() {
        if let Ok(card) = card(&c) {
            let _ = proxy(&c, &card, DEVICE).and_then(|p| p.call::<_, _, ()>("Disconnect", &()));
        }
    }
}

/// Wait until it is connected.
fn settled(c: &Connection, card: &str, active: &str, typed: bool, secured: bool) -> Result<(), Fault> {
    const ACTIVATED: u32 = 2;
    const DEACTIVATED: u32 = 4;
    let until = Instant::now() + PATIENCE;
    while Instant::now() < until {
        std::thread::sleep(Duration::from_millis(300));
        let state = number(&props(c, NM, active, ACTIVE), "State");
        if state == Some(ACTIVATED) {
            return Ok(());
        }
        // (its object goes away once it has failed)
        if state.is_none_or(|s| s >= DEACTIVATED) {
            let why = props(c, NM, card, DEVICE).get("StateReason").and_then(|v| v.try_clone().ok()).and_then(|v| <(u32, u32)>::try_from(v).ok());
            return Err(nm::fault(why.map_or(0, |w| w.1), typed, secured));
        }
    }
    Err(Fault::OutOfReach)
}

pub fn join(n: &Network, password: Option<Secret>) -> Result<(), Fault> {
    let c = bus::system()?;
    let card = card(&c)?;
    let device = ObjectPath::try_from(card.as_str()).map_err(|e| fault(e.into()))?;
    let root = proxy(&c, ROOT, NM).map_err(fault)?;
    if let Some(known) = &n.known {
        let known = ObjectPath::try_from(known.as_str()).map_err(|e| fault(e.into()))?;
        let any = ObjectPath::try_from(NONE).map_err(|e| fault(e.into()))?;
        let active: OwnedObjectPath = root.call("ActivateConnection", &(known, &device, any)).map_err(fault)?;
        return settled(&c, &card, &active, false, n.secured());
    }
    let near = points(&c, &card).into_iter().filter(|(p, _)| p.ssid == n.ssid && p.security == n.security).max_by_key(|(p, _)| p.signal);
    let (_, point) = near.ok_or(Fault::OutOfReach)?;
    let point = ObjectPath::try_from(point.as_str()).map_err(|e| fault(e.into()))?;
    let name = n.name();
    let mut wireless = Group::new();
    wireless.insert("ssid", Value::from(n.ssid.clone()));
    let mut about = Group::new();
    about.insert("id", Value::from(name.as_str()));
    about.insert("type", Value::from("802-11-wireless"));
    let mut all: HashMap<&str, Group> = HashMap::from([("connection", about), ("802-11-wireless", wireless)]);
    let how = match n.security {
        Security::Open => None,
        Security::Owe => Some("owe"),
        Security::Password(Kind::Wpa3) => Some("sae"),
        Security::Password(_) => Some("wpa-psk"),
        Security::Enterprise | Security::Other => return Err(Fault::NeedsSettings),
    };
    if let Some(how) = how {
        let mut key = Group::from([("key-mgmt", Value::from(how))]);
        if let (Some(p), Security::Password(_)) = (&password, n.security) {
            key.insert("psk", Value::from(p.reveal()));
        }
        all.insert("802-11-wireless-security", key);
    }
    let made: (OwnedObjectPath, OwnedObjectPath) = root.call("AddAndActivateConnection", &(all, &device, point)).map_err(fault)?;
    let done = settled(&c, &card, &made.1, password.is_some(), n.secured());
    if done.is_err() {
        // ours, from a moment ago; the others stay. (It goes back to one of them by itself.)
        let _ = proxy(&c, &made.0, CONNECTION).and_then(|p| p.call::<_, _, ()>("Delete", &()));
    }
    done
}
