//! The Wi-Fi networks around, and connecting to them.
//!   Windows: the Native Wifi API; since Windows 11 24H2 it wants the Location permission
//!   Linux:   NetworkManager
//! A thread of its own does it, because connecting takes its time. It only works when it is
//! asked something, and the page only asks while its list is open.

#[cfg_attr(windows, path = "windows.rs")]
#[cfg_attr(unix, path = "linux.rs")]
mod imp;
#[cfg(any(windows, test))]
mod profile;
#[cfg(any(unix, test))]
mod nm;

use std::sync::mpsc::{channel, Sender};
use std::time::{Duration, Instant};

use super::fault::Fault;
use super::secret::Secret;
use crate::model::{AppEvent, Tx};

pub use imp::current;
#[cfg(windows)]
pub use imp::connected;
#[cfg(unix)]
pub use imp::there;

const LOOK_EVERY: Duration = Duration::from_secs(3);
/// A search costs the running connection a little, so not all the time.
const SCAN_EVERY: Duration = Duration::from_secs(30);
/// What a search finds is there after about this long.
const SCAN_TAKES: Duration = Duration::from_secs(4);

const LEAVE_TAKES: Duration = Duration::from_millis(700);

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Security {
    Open,
    /// Without a password, but encrypted ("Enhanced Open").
    Owe,
    Password(Kind),
    /// A name, a certificate...: for the system's own settings.
    Enterprise,
    /// Too old, or unknown: also for the system's own settings.
    Other,
}

/// How the password is used.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    #[cfg_attr(unix, allow(dead_code))] // NetworkManager works that out by itself
    Wpa,
    Wpa2,
    Wpa3,
}

/// The name as it is sent out: bytes that need not be text.
pub type Ssid = Vec<u8>;

#[derive(Clone, Debug, PartialEq)]
pub struct Network {
    pub ssid: Ssid,
    /// From 0 to 100.
    pub signal: u8,
    pub security: Security,
    /// The name the system has kept its password under, if it knows this network.
    pub known: Option<String>,
    pub connected: bool,
}

impl Network {
    pub fn name(&self) -> String {
        String::from_utf8_lossy(&self.ssid).chars().map(|c| if c.is_control() { ' ' } else { c }).collect()
    }

    /// Waves to show, 1 to 3.
    pub fn waves(&self) -> u8 {
        match self.signal {
            0..=33 => 1,
            34..=66 => 2,
            _ => 3,
        }
    }

    /// What has to be done before connecting to it.
    pub fn needs(&self) -> Needs {
        match self.security {
            _ if self.known.is_some() => Needs::Nothing,
            Security::Open | Security::Owe => Needs::Nothing,
            Security::Password(_) => Needs::Password,
            Security::Enterprise | Security::Other => Needs::Settings,
        }
    }

    pub fn secured(&self) -> bool {
        !matches!(self.security, Security::Open | Security::Owe)
    }

    fn rank(&self) -> u8 {
        if self.connected { 0 } else if self.known.is_some() { 1 } else { 2 }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Needs {
    Nothing,
    Password,
    Settings,
}

/// WPA takes 8 to 63 characters, or the key itself as 64 hexadecimal digits.
pub fn possible(password: &str) -> bool {
    is_key(password) || ((8..=63).contains(&password.len()) && password.bytes().all(|b| (32..127).contains(&b)))
}

pub fn is_key(password: &str) -> bool {
    password.len() == 64 && password.bytes().all(|b| b.is_ascii_hexdigit())
}

/// One row for each name: a network has several transmitters, and Windows also lists it once
/// for each saved profile. The connected one first, then the known ones, then the strongest.
pub fn tidy(found: Vec<Network>) -> Vec<Network> {
    let mut out: Vec<Network> = Vec::new();
    for n in found.into_iter().filter(|n| n.ssid.iter().any(|b| *b != 0)) {
        let Some(old) = out.iter_mut().find(|o| o.ssid == n.ssid) else {
            out.push(n);
            continue;
        };
        let signal = old.signal.max(n.signal);
        // (an open copy of a network with a password may be someone's trap)
        let better = |n: &Network| (n.rank(), !n.secured(), u8::MAX - n.signal);
        if better(&n) < better(old) {
            *old = n;
        }
        old.signal = signal;
    }
    out.sort_by(|a, b| {
        // (by steps, so that the list does not dance at every look)
        let key = |n: &Network| (n.rank(), 3 - n.waves(), n.name().to_lowercase());
        key(a).cmp(&key(b))
    });
    out
}

#[derive(Clone, Debug, PartialEq)]
pub enum Ask {
    /// The networks around; `scan`: search again for that.
    Look { scan: bool },
    Join(Network, Option<Secret>),
    Leave,
}

#[derive(Clone, Debug, PartialEq)]
pub enum News {
    Seen(Result<Vec<Network>, Fault>),
    /// Connecting to this one has ended.
    Joined(Ssid, Result<(), Fault>),
}

/// What the page knows of them.
#[derive(Default)]
pub struct Nearby {
    /// None: not looked yet.
    pub list: Option<Result<Vec<Network>, Fault>>,
    pub joining: Option<Ssid>,
    /// The last one that did not work.
    pub fault: Option<(Ssid, Fault)>,
    /// A password is being typed: the rows stay where they are.
    pub hold: bool,
    looked: Option<Instant>,
    scanned: Option<Instant>,
}

impl Nearby {
    /// Time to look again? While the list is open.
    pub fn due(&mut self, now: Instant) -> Option<Ask> {
        if self.hold || self.looked.is_some_and(|t| now < t + LOOK_EVERY) {
            return None;
        }
        self.looked = Some(now);
        // (not while connecting: it would disturb that)
        let scan = self.joining.is_none() && self.scanned.is_none_or(|t| now >= t + SCAN_EVERY);
        if scan {
            self.scanned = Some(now);
        }
        Some(Ask::Look { scan })
    }

    pub fn again(&mut self) {
        (self.looked, self.scanned) = (None, None);
    }

    pub fn searching(&self, now: Instant) -> bool {
        self.list.is_none() || self.scanned.is_some_and(|t| now < t + SCAN_TAKES)
    }

    pub fn join(&mut self, n: &Network) {
        self.joining = Some(n.ssid.clone());
        (self.fault, self.hold) = (None, false);
    }

    /// Returns whether there is something new to show.
    pub fn news(&mut self, n: News) -> bool {
        match n {
            News::Seen(list) => {
                let new = self.list.as_ref() != Some(&list);
                self.list = Some(list);
                // (the network whose password was asked for again is gone)
                self.hold &= self.fault.as_ref().is_none_or(|(ssid, _)| self.find(ssid).is_some());
                new
            }
            News::Joined(ssid, result) => {
                self.joining = None;
                self.hold = result == Err(Fault::WrongPassword); // (it is asked for again)
                self.fault = result.err().filter(|f| *f != Fault::Cancelled).map(|f| (ssid, f));
                self.looked = None;
                true
            }
        }
    }

    /// The list is closed: next time it is looked for anew, and what was there is shown until then.
    /// (Connecting goes on.)
    pub fn close(&mut self) {
        *self = Nearby { joining: self.joining.take(), list: self.list.take().filter(Result::is_ok), ..Nearby::default() };
    }

    pub fn find(&self, ssid: &[u8]) -> Option<&Network> {
        self.list.as_ref()?.as_ref().ok()?.iter().find(|n| n.ssid == ssid)
    }
}

/// Answers with `AppEvent::Wifi`.
pub fn start(tx: Tx) -> Sender<Ask> {
    let (send, recv) = channel::<Ask>();
    let _ = std::thread::Builder::new().name("wifi".into()).spawn(move || {
        super::prepare_thread();
        while let Ok(ask) = recv.recv() {
            let mut news = Vec::new();
            match ask {
                Ask::Look { scan } => {
                    if scan {
                        imp::scan();
                    }
                }
                Ask::Join(n, password) => {
                    let done = imp::join(&n, password);
                    news.push(News::Joined(n.ssid, done));
                }
                Ask::Leave => {
                    imp::leave();
                    std::thread::sleep(LEAVE_TAKES);
                }
            }
            news.push(News::Seen(imp::look().map(tidy)));
            if news.into_iter().any(|n| tx.send_event(AppEvent::Wifi(n)).is_err()) {
                return;
            }
        }
    });
    send
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn network(name: &str, signal: u8, security: Security, known: bool, connected: bool) -> Network {
        Network { ssid: name.into(), signal, security, known: known.then(|| name.to_string()), connected }
    }

    const WPA2: Security = Security::Password(Kind::Wpa2);

    pub fn list() -> Vec<Network> {
        tidy(vec![
            network("Riverside Cafe", 58, Security::Open, false, false),
            network("Maple House", 92, WPA2, true, true),
            network("Studio North", 71, Security::Password(Kind::Wpa3), true, false),
            network("Oak Street 12", 80, WPA2, false, false),
            network("Campus-Secure", 44, Security::Enterprise, false, false),
            network("Printer Room", 22, WPA2, false, false),
            network("Attic", 40, WPA2, false, false),
        ])
    }

    #[test]
    fn one_row_for_each_name_and_the_useful_ones_first() {
        let names: Vec<String> = list().iter().map(Network::name).collect();
        assert_eq!(names, ["Maple House", "Studio North", "Oak Street 12", "Attic", "Campus-Secure", "Riverside Cafe", "Printer Room"]);
        let many = tidy(vec![
            network("A", 30, WPA2, false, false), network("A", 90, WPA2, false, false), network("A", 40, WPA2, true, true),
            network("", 99, Security::Open, false, false), network("\0\0", 99, Security::Open, false, false),
            network("B", 90, Security::Open, false, false), network("B", 20, WPA2, false, false),
        ]);
        assert_eq!(many.len(), 2, "hidden ones have no name");
        assert_eq!((many[0].signal, many[0].connected, many[0].known.as_deref()), (90, true, Some("A")));
        assert_eq!((many[1].security, many[1].signal), (WPA2, 90), "not the open copy, however strong");
    }

    #[test]
    fn names_need_not_be_text() {
        let n = Network { ssid: vec![0xff, b'a', 7], ..network("", 1, Security::Open, false, false) };
        assert_eq!(n.name(), "\u{fffd}a ");
        let two = tidy(vec![n.clone(), Network { ssid: vec![0xfe, b'a', 7], ..n }]);
        assert_eq!(two.len(), 2, "different bytes, different networks");
    }

    #[test]
    fn asks_for_a_password_only_when_it_is_needed() {
        let needs = |s, known| network("A", 50, s, known, false).needs();
        assert_eq!([needs(Security::Open, false), needs(Security::Owe, false), needs(WPA2, true), needs(Security::Enterprise, true)], [Needs::Nothing; 4]);
        assert_eq!(needs(WPA2, false), Needs::Password);
        assert_eq!([needs(Security::Enterprise, false), needs(Security::Other, false)], [Needs::Settings; 2]);
        for (p, ok) in [("1234567", false), ("12345678", true), (&"x".repeat(63), true), (&"x".repeat(64), false), (&"a1".repeat(32), true), ("пароль78", false)] {
            assert_eq!(possible(p), ok, "{p}");
        }
    }

    #[test]
    fn looks_now_and_then_and_searches_rarely() {
        let (t, s) = (Instant::now(), Duration::from_secs(1));
        let mut n = Nearby::default();
        assert_eq!(n.due(t), Some(Ask::Look { scan: true }));
        assert_eq!((n.due(t + s), n.searching(t + s)), (None, true));
        assert!(n.news(News::Seen(Ok(list()))) && !n.news(News::Seen(Ok(list()))), "the same is no news");
        assert!(!n.searching(t + s * 5));
        assert_eq!(n.due(t + s * 5), Some(Ask::Look { scan: false }));
        n.join(&list()[1]);
        assert_eq!(n.due(t + s * 60), Some(Ask::Look { scan: false }), "not while connecting");
        n.news(News::Joined(b"Studio North".to_vec(), Err(Fault::WrongPassword)));
        assert_eq!((n.joining.clone(), n.fault.clone()), (None, Some((b"Studio North".to_vec(), Fault::WrongPassword))));
        assert_eq!(n.due(t + s * 61), None, "the password is being typed once more");
        n.hold = false;
        assert_eq!(n.due(t + s * 61), Some(Ask::Look { scan: true }));
        n.join(&list()[1]);
        n.close();
        assert!(n.joining.is_some() && n.list.is_none() && n.fault.is_none());
        n.joining = None;
        n.news(News::Seen(Ok(list())));
        n.close();
        assert!(n.list.is_some(), "what was there is shown the next time");
        assert_eq!(n.due(t + s * 61), Some(Ask::Look { scan: true }), "... and looked for anew");
        n.news(News::Seen(Err(Fault::NotAllowed)));
        n.close();
        assert!(n.list.is_none(), "but not what went wrong");
    }

    #[test]
    fn the_password_is_never_printed() {
        let ask = Ask::Join(list()[2].clone(), Some(Secret::new("correct horse".into())));
        assert!(!format!("{ask:?}").contains("horse"));
    }

    /// Only looks; prints numbers and kinds, no names: cargo test real_networks -- --ignored --nocapture
    #[test]
    #[ignore]
    fn real_networks() {
        crate::control::prepare_thread();
        println!("connected, by the system's own list: {}", current().is_some());
        imp::scan();
        std::thread::sleep(SCAN_TAKES);
        let t = Instant::now();
        let found = imp::look();
        println!("in {:?}", t.elapsed());
        match found {
            Err(e) => println!("{e:?}"),
            Ok(all) => {
                let (before, all) = (all.len(), tidy(all));
                println!("{before} entries, {} names", all.len());
                for n in all {
                    println!("{:3} % {:?} known {} connected {} name of {} bytes", n.signal, n.security, n.known.is_some(), n.connected, n.ssid.len());
                }
            }
        }
    }

    /// Connects for real, and stays connected: only with CREATIVE_ISLAND_WIFI=name and, for a
    /// new network with a password, CREATIVE_ISLAND_WIFI_PASSWORD.
    #[test]
    #[ignore]
    fn real_join() {
        let Ok(name) = std::env::var("CREATIVE_ISLAND_WIFI") else { return };
        crate::control::prepare_thread();
        let n = tidy(imp::look().unwrap()).into_iter().find(|n| n.name() == name).expect("not around");
        let password = std::env::var("CREATIVE_ISLAND_WIFI_PASSWORD").ok().map(Secret::new);
        assert_eq!(imp::join(&n, password), Ok(()));
    }
}
