//! Linux: what NetworkManager and BlueZ have in common, properties over D-Bus.

use std::collections::HashMap;

use zbus::blocking::{Connection, Proxy};
use zbus::zvariant::{OwnedValue, Value};

use super::fault::Fault;

pub type Props = HashMap<String, OwnedValue>;

pub fn system() -> Result<Connection, Fault> {
    Connection::system().map_err(fault)
}

/// The service's own words, without its error's name. None of them carry a password.
pub fn fault(e: zbus::Error) -> Fault {
    match e {
        zbus::Error::MethodError(name, words, _) => named(name.as_str(), words.as_deref()),
        e => Fault::Other(e.to_string()),
    }
}

fn named(name: &str, words: Option<&str>) -> Fault {
    match name.rsplit('.').next().unwrap_or_default() {
        "PermissionDenied" | "NotAuthorized" | "AccessDenied" => Fault::NotAllowed,
        "AuthenticationFailed" => Fault::Code,
        "AuthenticationCanceled" | "AuthenticationRejected" | "Rejected" => Fault::Refused,
        "ConnectionAttemptFailed" | "NotReady" => Fault::NotReady,
        "AuthenticationTimeout" | "DoesNotExist" | "UnknownObject" => Fault::OutOfReach,
        _ => Fault::Other(words.unwrap_or_default().to_string()),
    }
}

/// Every property of one interface; empty when it can't be read.
pub fn props(c: &Connection, service: &str, path: &str, interface: &str) -> Props {
    let get = || Proxy::new(c, service.to_string(), path.to_string(), "org.freedesktop.DBus.Properties")?.call("GetAll", &(interface,));
    get().unwrap_or_default()
}

pub fn text(p: &Props, key: &str) -> Option<String> {
    match &**p.get(key)? {
        Value::Str(s) => Some(s.to_string()),
        Value::ObjectPath(o) => Some(o.to_string()),
        _ => None,
    }
}

pub fn flag(p: &Props, key: &str) -> bool {
    matches!(p.get(key).map(|v| &**v), Some(Value::Bool(true)))
}

pub fn number(p: &Props, key: &str) -> Option<u32> {
    Some(match &**p.get(key)? {
        Value::U8(n) => *n as u32,
        Value::U16(n) => *n as u32,
        Value::U32(n) => *n,
        _ => return None,
    })
}

pub fn bytes(p: &Props, key: &str) -> Vec<u8> {
    let Some(Value::Array(a)) = p.get(key).map(|v| &**v) else { return Vec::new() };
    a.iter().filter_map(|v| if let Value::U8(b) = v { Some(*b) } else { None }).collect()
}

pub fn paths(p: &Props, key: &str) -> Vec<String> {
    let Some(Value::Array(a)) = p.get(key).map(|v| &**v) else { return Vec::new() };
    a.iter().filter_map(|v| if let Value::ObjectPath(o) = v { Some(o.to_string()) } else { None }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_of_errors() {
        assert_eq!(named("org.bluez.Error.AuthenticationFailed", Some("x")), Fault::Code);
        assert_eq!(named("org.freedesktop.NetworkManager.PermissionDenied", None), Fault::NotAllowed);
        assert_eq!(named("org.bluez.Error.Failed", Some("br-connection-page-timeout")), Fault::Other("br-connection-page-timeout".into()));
    }
}
