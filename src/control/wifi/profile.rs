//! Windows keeps each network as an XML profile, and says with a number why connecting to it
//! did not work.

use super::{is_key, Kind, Security};
use crate::control::fault::Fault;
use crate::control::secret::Secret;

/// Text for between two tags. What XML can't hold at all is left out.
fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            '\t' => out.push(c),
            '\u{fffe}' | '\u{ffff}' => {}
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

/// A profile for this network. It holds the password, so it is a secret itself.
/// None: this kind of network can't be described with a password only.
pub fn xml(name: &str, ssid: &[u8], security: Security, cipher: &str, password: Option<&Secret>) -> Option<Secret> {
    let (auth, encryption) = match security {
        Security::Open => ("open", "none"),
        Security::Owe => ("OWE", "AES"),
        Security::Password(Kind::Wpa) => ("WPAPSK", cipher),
        Security::Password(Kind::Wpa2) => ("WPA2PSK", cipher),
        Security::Password(Kind::Wpa3) => ("WPA3SAE", cipher),
        Security::Enterprise | Security::Other => return None,
    };
    let key = match (security, password) {
        (Security::Password(kind), Some(p)) => {
            // (WPA3 knows no ready-made keys)
            let of = if is_key(p.reveal()) && kind != Kind::Wpa3 { "networkKey" } else { "passPhrase" };
            let word = Secret::new(escape(p.reveal()));
            Secret::new(format!("<sharedKey><keyType>{of}</keyType><protected>false</protected><keyMaterial>{}</keyMaterial></sharedKey>", word.reveal()))
        }
        (Security::Password(_), None) => return None,
        _ => Secret::default(),
    };
    // (the name's bytes, in case they are not text)
    let hex: String = ssid.iter().map(|b| format!("{b:02X}")).collect();
    Some(Secret::new(format!(
        "<?xml version=\"1.0\"?><WLANProfile xmlns=\"http://www.microsoft.com/networking/WLAN/profile/v1\"><name>{}</name>\
         <SSIDConfig><SSID><hex>{hex}</hex></SSID></SSIDConfig><connectionType>ESS</connectionType><connectionMode>auto</connectionMode>\
         <MSM><security><authEncryption><authentication>{auth}</authentication><encryption>{encryption}</encryption><useOneX>false</useOneX></authEncryption>\
         {}</security></MSM></WLANProfile>",
        escape(name), key.reveal())))
}

/// A name for a new profile that none of the others has: theirs are never written over.
pub fn free_name(wanted: &str, taken: &[String]) -> String {
    let wanted: String = wanted.chars().filter(|c| !c.is_control()).collect();
    let wanted = if wanted.trim().is_empty() { "Wi-Fi" } else { wanted.trim() };
    let free = |n: &String| !taken.iter().any(|t| t.to_lowercase() == n.to_lowercase());
    std::iter::once(wanted.to_string()).chain((2..).map(|i| format!("{wanted} {i}"))).find(free).unwrap_or_default()
}

/// What a WLAN_REASON_CODE means here; None: it worked. `typed`: the password was typed just
/// now, `kept`: Windows has kept one.
pub fn fault(reason: u32, typed: bool, kept: bool) -> Option<Fault> {
    const NO_VISIBLE_AP: u32 = 229396;
    const NETWORK_NOT_AVAILABLE: u32 = 163851;
    const ASSOCIATION_TIMEOUT: u32 = 229379;
    const USER_CANCELLED: u32 = 229377;
    const DENIED: [u32; 2] = [163843, 163844]; // by a group policy, by the person
    const PASSWORD: [u32; 8] = [
        294932, // PSK_MISMATCH_SUSPECTED
        163853, // KEY_MISMATCH
        294917, // KEY_SUCCESS_TIMEOUT: the transmitter does not go on after our half of the key
        229382, // SECURITY_FAILURE
        262148, // PROFILE_PSK_LENGTH
        262147, // PROFILE_KEY_LENGTH
        262166, // PROFILE_PASSPHRASE_CHAR
        262167, // PROFILE_KEYMATERIAL_CHAR
    ];
    Some(match reason {
        0 => return None,
        r if PASSWORD.contains(&r) && typed => Fault::WrongPassword,
        r if PASSWORD.contains(&r) && kept => Fault::SavedPassword,
        NO_VISIBLE_AP | NETWORK_NOT_AVAILABLE | ASSOCIATION_TIMEOUT => Fault::OutOfReach,
        USER_CANCELLED => Fault::Cancelled,
        r if DENIED.contains(&r) => Fault::NotAllowed,
        _ => Fault::Other(String::new()),
    })
}

/// The one that says more: first each attempt ends, then all of them together.
pub fn telling(attempt: u32, all: u32) -> u32 {
    let vague = fault(all, true, false).is_some_and(|f| f == Fault::Other(String::new()));
    if vague && attempt != 0 { attempt } else { all }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WPA2: Security = Security::Password(Kind::Wpa2);

    #[test]
    fn a_profile_holds_any_name_and_password() {
        let p = Secret::new("a<b>&\"c' ]]>".into());
        let x = xml("Tom & <Ann>", b"Tom & <Ann>\xff", WPA2, "AES", Some(&p)).unwrap();
        let x = x.reveal();
        assert!(x.contains("<name>Tom &amp; &lt;Ann&gt;</name>"), "{x}");
        assert!(x.contains("<hex>546F6D2026203C416E6E3EFF</hex>"));
        assert!(x.contains("<keyMaterial>a&lt;b&gt;&amp;&quot;c&apos; ]]&gt;</keyMaterial>"));
        assert!(x.contains("<authentication>WPA2PSK</authentication><encryption>AES</encryption>") && x.contains("passPhrase"));
        assert_eq!(x.matches('<').count(), x.matches('>').count());
        assert_eq!(escape("a\u{1}b\u{0}\u{ffff}\t"), "ab\t");
    }

    #[test]
    fn a_profile_for_each_kind() {
        let p = Secret::new("ab".repeat(32));
        let of = |s, p: Option<&Secret>| xml("A", b"A", s, "AES", p).map(|x| x.reveal().to_string());
        assert!(of(WPA2, Some(&p)).unwrap().contains("networkKey"));
        let sae = of(Security::Password(Kind::Wpa3), Some(&p)).unwrap();
        assert!(sae.contains("WPA3SAE") && sae.contains("passPhrase"));
        let open = of(Security::Open, Some(&p)).unwrap();
        assert!(open.contains("<encryption>none</encryption>") && !open.contains("sharedKey") && !open.contains(p.reveal()));
        assert!(of(Security::Owe, None).unwrap().contains("OWE"));
        assert_eq!([of(WPA2, None), of(Security::Enterprise, Some(&p)), of(Security::Other, None)], [None, None, None]);
    }

    #[test]
    fn a_new_profile_never_takes_another_ones_name() {
        let have = ["Cafe".to_string(), "cafe 2".to_string()];
        assert_eq!(free_name("CAFE", &have), "CAFE 3");
        assert_eq!(free_name("Home", &have), "Home");
        assert_eq!(free_name("\u{1} ", &have), "Wi-Fi");
    }

    #[test]
    fn tells_a_wrong_password_from_the_rest() {
        assert_eq!(fault(0, true, false), None);
        assert_eq!(fault(294932, true, false), Some(Fault::WrongPassword));
        assert_eq!(fault(294932, false, true), Some(Fault::SavedPassword));
        assert_eq!(fault(294932, false, false), Some(Fault::Other(String::new())), "an open network has none");
        assert_eq!(fault(163851, true, false), Some(Fault::OutOfReach));
        assert_eq!(fault(229378, true, false), Some(Fault::Other(String::new())));
        assert_eq!((telling(294932, 163847), telling(294932, 0), telling(0, 163847), telling(5, 163851)), (294932, 0, 163847, 163851));
    }
}
