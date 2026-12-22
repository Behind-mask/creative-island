//! Keys for online services, in the system's own store: the Credential Manager on Windows,
//! the Keychain on macOS, the Secret Service (GNOME Keyring, KWallet...) on Linux. Never in
//! a file of ours: without a store there is an error, and the key is not kept.
//!
//! The system may ask the user to unlock the store and wait for that: call these from a
//! thread, not from the window's.

#![allow(dead_code)] // first used by Ask, plan 03-03

use keyring::{Entry, Error};

const SERVICE: &str = "creative-island";

fn message(e: Error) -> String {
    // not the error's own text everywhere: some of them carry the value
    match e {
        Error::NoDefaultStore | Error::NoStorageAccess(_) => {
            if cfg!(any(windows, target_os = "macos")) {
                "The system's key store can't be opened".into()
            } else {
                "No key store: GNOME Keyring or KWallet has to be running and unlocked".into()
            }
        }
        Error::TooLong(..) => "This key is too long for the system's key store".into(),
        _ => "The system's key store refused".into(),
    }
}

/// The key kept under `name` ("openai"), None when there is none.
pub fn get(name: &str) -> Result<Option<String>, String> {
    match Entry::new(SERVICE, name).and_then(|e| e.get_password()) {
        Ok(s) => Ok(Some(s)),
        Err(Error::NoEntry) => Ok(None),
        Err(e) => Err(message(e)),
    }
}

pub fn set(name: &str, key: &str) -> Result<(), String> {
    Entry::new(SERVICE, name).and_then(|e| e.set_password(key)).map_err(message)
}

/// Forget it; fine when there is none.
pub fn remove(name: &str) -> Result<(), String> {
    match Entry::new(SERVICE, name).and_then(|e| e.delete_credential()) {
        Ok(()) | Err(Error::NoEntry) => Ok(()),
        Err(e) => Err(message(e)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_never_carry_the_key() {
        for e in [Error::BadEncoding(b"sk-secret".to_vec()), Error::Invalid("sk-secret".into(), "sk-secret".into()), Error::NoDefaultStore] {
            let m = message(e);
            assert!(!m.contains("sk-secret") && !m.is_empty());
        }
    }

    /// Uses the real key store, so only when asked: cargo test key_store -- --ignored
    #[test]
    #[ignore]
    fn key_store_round_trip() {
        let name = format!("test-{}", std::process::id());
        assert_eq!(get(&name), Ok(None));
        set(&name, "sk-é😀 1").unwrap();
        assert_eq!(get(&name), Ok(Some("sk-é😀 1".into())));
        set(&name, "sk-2").unwrap();
        assert_eq!(get(&name), Ok(Some("sk-2".into())));
        remove(&name).unwrap();
        assert_eq!(get(&name), Ok(None));
        remove(&name).unwrap();
    }

    /// With no store there is a clear message, and nothing falls back to a file.
    #[test]
    #[ignore]
    fn key_store_missing() {
        assert!(set("test", "sk-1").unwrap_err().contains("key store"));
        assert!(get("test").is_err());
    }
}
