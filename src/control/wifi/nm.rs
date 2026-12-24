//! What NetworkManager's numbers mean.

use super::{Kind, Security};
use crate::control::fault::Fault;

/// An access point's Flags, WpaFlags and RsnFlags.
pub fn security(flags: u32, wpa: u32, rsn: u32) -> Security {
    const PRIVACY: u32 = 0x1;
    const PSK: u32 = 0x100;
    const ENTERPRISE: u32 = 0x200 | 0x2000; // 802.1X, and with 192 bits
    const SAE: u32 = 0x400;
    const OWE: u32 = 0x800 | 0x1000; // also beside an open one
    let all = wpa | rsn;
    if all & PSK != 0 {
        // (with WPA3 beside it: WPA2 works with every card)
        Security::Password(if rsn & PSK != 0 { Kind::Wpa2 } else { Kind::Wpa })
    } else if all & SAE != 0 {
        Security::Password(Kind::Wpa3)
    } else if all & ENTERPRISE != 0 {
        Security::Enterprise
    } else if all & OWE != 0 {
        Security::Owe
    } else if flags & PRIVACY != 0 {
        Security::Other // WEP
    } else {
        Security::Open
    }
}

/// NM_DEVICE_STATE_REASON_*. `typed`: the password was typed just now.
pub fn fault(reason: u32, typed: bool, secured: bool) -> Fault {
    match reason {
        // no secrets; the supplicant disconnected or failed: a wrong password looks like this
        7 | 8 | 10 if typed => Fault::WrongPassword,
        7 | 8 | 10 if secured => Fault::SavedPassword,
        11 | 53 => Fault::OutOfReach, // took too long, not found
        _ => Fault::Other(String::new()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_of_networks() {
        assert_eq!(security(0, 0, 0), Security::Open);
        assert_eq!(security(1, 0, 0), Security::Other);
        assert_eq!(security(1, 0x100 | 0x8, 0), Security::Password(Kind::Wpa));
        assert_eq!(security(1, 0, 0x100 | 0x400 | 0x88), Security::Password(Kind::Wpa2));
        assert_eq!(security(1, 0, 0x400 | 0x88), Security::Password(Kind::Wpa3));
        assert_eq!(security(1, 0, 0x200), Security::Enterprise);
        assert_eq!(security(0, 0, 0x800), Security::Owe);
    }

    #[test]
    fn reasons() {
        assert_eq!([fault(7, true, true), fault(8, false, true), fault(53, true, true)], [Fault::WrongPassword, Fault::SavedPassword, Fault::OutOfReach]);
        assert_eq!(fault(8, false, false), Fault::Other(String::new()));
    }
}
