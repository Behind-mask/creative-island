//! Bluetooth devices: the paired ones, new ones around, connecting and pairing.
//!   Windows: device watchers and pairing (WinRT); audio devices are connected through their
//!            sound driver, for the others Windows has no way (they connect by themselves)
//!   Linux:   BlueZ
//! A thread of its own does it. It searches only while the page shows the list.

#[cfg_attr(windows, path = "windows.rs")]
#[cfg_attr(unix, path = "linux.rs")]
mod imp;
mod kind;

use std::sync::mpsc::{channel, Sender};
use std::time::{Duration, Instant};

pub use kind::Kind;

use super::fault::Fault;
use super::secret::Secret;
use crate::model::{AppEvent, Tx};

pub use imp::connected;
#[cfg(unix)]
pub use imp::there;

const LOOK_EVERY: Duration = Duration::from_secs(1);

/// How full what is connected is, when it tells that. The system knows it: nothing is searched for.
pub fn charges() -> Vec<crate::accessories::Charge> {
    imp::charges().into_iter().filter(|d| d.connected && !d.name.is_empty())
        .filter_map(|d| Some(crate::accessories::Charge { id: d.id, name: d.name, kind: d.kind, percent: d.battery? })).collect()
}

/// Someone has to answer the question within this time; the other device gives up, too.
const ANSWER_WITHIN: Duration = Duration::from_secs(60);

/// One physical device.
#[derive(Clone, Debug, PartialEq)]
pub struct Device {
    /// The system's own name for it.
    pub id: String,
    pub name: String,
    pub kind: Kind,
    pub paired: bool,
    pub connected: bool,
    /// It can be connected and disconnected from here.
    pub linkable: bool,
    /// In percent.
    pub battery: Option<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Offer {
    Pair,
    Connect,
    Disconnect,
    /// Only the device itself can do it.
    Nothing,
}

impl Device {
    pub fn offers(&self) -> Offer {
        match (self.paired, self.linkable, self.connected) {
            (false, ..) => Offer::Pair,
            (true, true, false) => Offer::Connect,
            (true, true, true) => Offer::Disconnect,
            (true, false, _) => Offer::Nothing,
        }
    }

    fn rank(&self) -> u8 {
        if self.connected { 0 } else if self.paired { 1 } else { 2 }
    }
}

/// What the system lists: a device that speaks both kinds of Bluetooth is there twice.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub device: Device,
    /// The same for all entries of one device; may be empty.
    pub body: String,
    pub address: String,
}

/// One device for each body, without those that have no name. In the same order at every
/// look: the connected ones, the paired ones, the others.
pub fn merge(all: Vec<Entry>) -> Vec<Device> {
    let mut out: Vec<Entry> = Vec::new();
    // (what is paired first: that entry is the one to work with)
    let mut all = all;
    all.sort_by_key(|e| (e.device.rank(), e.device.kind == Kind::Other));
    for e in all {
        let same = |o: &&mut Entry| (!e.body.is_empty() && o.body == e.body) || (!e.address.is_empty() && o.address == e.address);
        let Some(old) = out.iter_mut().find(same) else {
            out.push(e);
            continue;
        };
        let (d, more) = (&mut old.device, e.device);
        d.connected |= more.connected;
        d.paired |= more.paired;
        d.linkable |= more.linkable;
        d.battery = d.battery.or(more.battery);
        if d.kind == Kind::Other {
            d.kind = more.kind;
        }
        if d.name.trim().is_empty() {
            d.name = more.name;
        }
    }
    let mut out: Vec<Device> = out.into_iter().map(|e| e.device).filter(|d| !d.name.trim().is_empty()).collect();
    out.sort_by(|a, b| {
        let key = |d: &Device| (d.rank(), !d.paired && d.kind == Kind::Other, d.name.to_lowercase());
        key(a).cmp(&key(b)).then_with(|| a.id.cmp(&b.id))
    });
    out
}

/// What the device wants to know before it is paired.
#[derive(Clone, Debug, PartialEq)]
pub enum Question {
    /// It shows a code, too: is it the same?
    Same(String),
    /// This code has to be typed on the device.
    Type(String),
    /// The device shows a code, or has one in its manual.
    Code,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Answer {
    Yes,
    Code(Secret),
    No,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Ask {
    /// Begin to search.
    Search,
    /// The list is closed: nothing goes on any more.
    Stop,
    Look,
    /// Connect (true) or disconnect this one.
    Link(String, bool),
    Pair(String),
    Answer(Answer),
}

#[derive(Clone, Debug, PartialEq)]
pub enum News {
    Seen { devices: Vec<Device>, searching: bool },
    Failed(Fault),
    Question(String, Question),
    /// Connecting, disconnecting or pairing this one has ended.
    Done(String, Result<(), Fault>),
}

/// What the page knows of them.
#[derive(Default)]
pub struct Nearby {
    /// None: not looked yet.
    pub list: Option<Result<Vec<Device>, Fault>>,
    /// Some of it is from the last time: a new search finds the devices one after the other.
    kept: bool,
    pub searching: bool,
    /// Something is going on with this one.
    pub busy: Option<String>,
    pub question: Option<(String, Question)>,
    pub fault: Option<(String, Fault)>,
    began: bool,
    looked: Option<Instant>,
}

impl Nearby {
    /// Time to look again? While the list is open.
    pub fn due(&mut self, now: Instant) -> Option<Ask> {
        if self.looked.is_some_and(|t| now < t + LOOK_EVERY) {
            return None;
        }
        self.looked = Some(now);
        Some(if std::mem::replace(&mut self.began, true) { Ask::Look } else { Ask::Search })
    }

    pub fn again(&mut self) {
        (self.looked, self.began, self.searching) = (None, false, true);
    }

    pub fn start(&mut self, id: &str) {
        (self.busy, self.fault, self.question) = (Some(id.to_string()), None, None);
    }

    /// Returns whether there is something new to show.
    pub fn news(&mut self, n: News) -> bool {
        match n {
            News::Seen { mut devices, searching } => {
                self.kept &= searching;
                if let Some(Ok(old)) = self.list.as_ref().filter(|_| self.kept) {
                    devices.extend(old.iter().filter(|o| !devices.iter().any(|d| d.id == o.id)).cloned().collect::<Vec<_>>());
                }
                let new = self.searching != searching || !matches!(&self.list, Some(Ok(l)) if *l == devices);
                (self.list, self.searching) = (Some(Ok(devices)), searching);
                new
            }
            News::Failed(f) => {
                (self.list, self.searching) = (Some(Err(f)), false);
                true
            }
            News::Question(id, q) => {
                // (one that was called off may still ask)
                let ours = self.busy.as_ref() == Some(&id);
                if ours {
                    self.question = Some((id, q));
                }
                ours
            }
            News::Done(id, result) => {
                if self.busy.as_ref() == Some(&id) {
                    (self.busy, self.question) = (None, None);
                    self.fault = result.err().filter(|f| *f != Fault::Cancelled).map(|f| (id, f));
                }
                self.looked = None;
                true
            }
        }
    }

    /// The list is closed: next time it begins anew. What to tell the thread, if anything.
    pub fn close(&mut self) -> Option<Ask> {
        let began = self.began;
        // (what was there is shown the next time, until there is news)
        *self = Nearby { busy: self.busy.take().filter(|_| self.question.is_none()), list: self.list.take().filter(Result::is_ok), ..Nearby::default() };
        self.kept = self.list.is_some();
        began.then_some(Ask::Stop)
    }

    /// A device is being paired, whether it asks something or not.
    pub fn pairing(&self) -> bool {
        self.busy.as_ref().and_then(|id| self.find(id)).is_some_and(|d| !d.paired)
    }

    pub fn find(&self, id: &str) -> Option<&Device> {
        self.list.as_ref()?.as_ref().ok()?.iter().find(|d| d.id == id)
    }
}

/// Answers with `AppEvent::Bluetooth`.
pub fn start(tx: Tx) -> Sender<Ask> {
    let (send, recv) = channel::<Ask>();
    let _ = std::thread::Builder::new().name("bluetooth".into()).spawn(move || {
        super::prepare_thread();
        let tell = move |n| tx.send_event(AppEvent::Bluetooth(n)).is_ok();
        let mut radio = imp::Radio::new(Box::new(tell.clone()));
        while let Ok(ask) = recv.recv() {
            let on = !matches!(ask, Ask::Stop | Ask::Answer(_));
            radio.ask(ask);
            if on && !tell(radio.look().unwrap_or_else(News::Failed)) {
                return;
            }
        }
    });
    send
}

/// Says what there is to say, from any thread. False once the window is gone.
type Tell = Box<dyn Fn(News) -> bool + Send + Sync>;

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn device(name: &str, kind: Kind, paired: bool, connected: bool, linkable: bool) -> Device {
        Device { id: format!("id-{name}"), name: name.into(), kind, paired, connected, linkable, battery: None }
    }

    pub fn list() -> Vec<Device> {
        let entry = |d: Device| Entry { body: d.id.clone(), address: String::new(), device: d };
        merge([
            device("Travel Mouse", Kind::Mouse, true, false, false),
            Device { battery: Some(70), ..device("Studio Buds", Kind::Headphones, true, true, true) },
            device("Kitchen Speaker", Kind::Speaker, true, false, true),
            device("Mina's Phone", Kind::Phone, false, false, false),
            device("K380 Keyboard", Kind::Keyboard, false, false, false),
            device("Living Room TV", Kind::Screen, false, false, false),
        ].map(entry).to_vec())
    }

    #[test]
    fn one_row_for_each_device() {
        let e = |id: &str, name: &str, body: &str, address: &str, paired, connected| Entry {
            device: Device { id: id.into(), ..device(name, Kind::Other, paired, connected, false) }, body: body.into(), address: address.into(),
        };
        let mut classic = e("classic", "Buds", "b1", "aa", true, true);
        (classic.device.kind, classic.device.linkable) = (Kind::Headphones, true);
        let mut le = e("le", "LE Buds", "b1", "bb", false, false);
        le.device.battery = Some(40);
        let all = merge(vec![le, e("x", " ", "b2", "cc", false, false), classic, e("m1", "", "", "dd", true, false), e("m2", "Mouse", "", "dd", false, false)]);
        assert_eq!(all.len(), 2, "{all:?}");
        assert_eq!((all[0].id.as_str(), all[0].name.as_str(), all[0].battery, all[0].connected), ("classic", "Buds", Some(40), true));
        assert_eq!((all[1].id.as_str(), all[1].name.as_str(), all[1].paired), ("m1", "Mouse", true));
        let names: Vec<String> = list().into_iter().map(|d| d.name).collect();
        assert_eq!(names, ["Studio Buds", "Kitchen Speaker", "Travel Mouse", "K380 Keyboard", "Living Room TV", "Mina's Phone"]);
    }

    #[test]
    fn offers_only_what_works() {
        let o = |p, c, l| device("a", Kind::Other, p, c, l).offers();
        assert_eq!([o(false, false, false), o(true, false, true), o(true, true, true)], [Offer::Pair, Offer::Connect, Offer::Disconnect]);
        assert_eq!([o(true, false, false), o(true, true, false)], [Offer::Nothing; 2], "a mouse connects by itself");
    }

    #[test]
    fn searches_only_while_it_is_open() {
        let (t, s) = (Instant::now(), Duration::from_secs(1));
        let mut n = Nearby::default();
        assert_eq!(n.close(), None, "it had not begun");
        assert_eq!([n.due(t), n.due(t), n.due(t + s)], [Some(Ask::Search), None, Some(Ask::Look)]);
        n.again();
        assert_eq!(n.due(t + s), Some(Ask::Search));
        let seen = News::Seen { devices: list(), searching: false };
        assert!(n.news(seen.clone()) && !n.news(seen));
        assert_eq!(n.close(), Some(Ask::Stop));
        assert_eq!((n.close(), n.list.is_some()), (None, true), "what was there is shown the next time");
        assert_eq!(n.due(t + s), Some(Ask::Search), "... and looked for anew");
        let of = |n: &Nearby| n.list.clone().unwrap().unwrap().len();
        let seen = |devices, searching| News::Seen { devices, searching };
        n.news(seen(Vec::new(), true));
        assert_eq!(of(&n), list().len(), "nothing goes while the search has only begun");
        n.news(seen(list()[..1].to_vec(), true));
        assert_eq!(of(&n), list().len());
        n.news(seen(list()[..1].to_vec(), false));
        assert_eq!(of(&n), 1, "at the end only what is there");
        n.news(seen(Vec::new(), true));
        assert_eq!(of(&n), 0, "what goes while it is open, is gone");
        n.news(News::Failed(Fault::NotReady));
        n.close();
        assert!(n.list.is_none(), "but not what went wrong");
    }

    #[test]
    fn questions_and_answers() {
        let mut n = Nearby::default();
        let q = || News::Question("a".into(), Question::Same("123456".into()));
        assert!(!n.news(q()), "nobody asked for it");
        n.start("a");
        assert!(n.news(q()) && n.question.is_some());
        n.news(News::Done("a".into(), Err(Fault::Code)));
        assert_eq!((n.busy.clone(), n.question.clone(), n.fault.clone()), (None, None, Some(("a".into(), Fault::Code))));
        n.start("a");
        assert!(n.fault.is_none());
        n.news(News::Done("a".into(), Err(Fault::Cancelled)));
        assert!(n.fault.is_none(), "one's own no is no error");
        assert!(!format!("{:?}", Ask::Answer(Answer::Code(Secret::new("4711".into())))).contains("4711"));
    }

    /// Only looks and searches; prints kinds and numbers, no names:
    /// cargo test real_devices -- --ignored --nocapture
    #[test]
    #[ignore]
    fn real_devices() {
        crate::control::prepare_thread();
        let t = Instant::now();
        println!("{} connected, in {:?}", connected().len(), t.elapsed());
        let mut radio = imp::Radio::new(Box::new(|_| true));
        radio.ask(Ask::Search);
        for _ in 0..4 {
            std::thread::sleep(Duration::from_secs(4));
            let t = Instant::now();
            match radio.look() {
                Ok(News::Seen { devices, searching }) => {
                    println!("searching {searching}, {} devices, in {:?}", devices.len(), t.elapsed());
                    for d in devices {
                        println!("  {:?} paired {} connected {} linkable {} battery {:?} name of {} letters", d.kind, d.paired, d.connected, d.linkable, d.battery, d.name.chars().count());
                    }
                }
                other => println!("{:?}", other.err()),
            }
        }
        radio.ask(Ask::Stop);
    }
}
