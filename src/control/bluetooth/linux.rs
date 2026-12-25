//! Linux: BlueZ over D-Bus. It connects every kind of device, and asks an "agent" of ours
//! about codes while it pairs one.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

use zbus::blocking::{Connection, MessageIterator, Proxy};
use zbus::message::Type;
use zbus::zvariant::{ObjectPath, OwnedObjectPath};
use zbus::Message;

use super::{merge, Answer, Ask, Device, Entry, Kind, News, Question, Tell, ANSWER_WITHIN};
use crate::control::bus::{self, fault, flag, number, text, Props};
use crate::control::fault::Fault;

const BLUEZ: &str = "org.bluez";
const ADAPTER: &str = "org.bluez.Adapter1";
const DEVICE: &str = "org.bluez.Device1";
const BATTERY: &str = "org.bluez.Battery1";
const AGENT: &str = "org.bluez.Agent1";
const AGENT_PATH: &str = "/com/github/creative_island/agent";
/// A search disturbs what is connected a little: it ends by itself.
const SEARCH: Duration = Duration::from_secs(30);

type Objects = HashMap<OwnedObjectPath, HashMap<String, Props>>;

fn objects(c: &Connection) -> Result<Objects, Fault> {
    Proxy::new(c, BLUEZ, "/", "org.freedesktop.DBus.ObjectManager").and_then(|p| p.call("GetManagedObjects", &())).map_err(fault)
}

fn adapter(all: &Objects) -> Option<(String, &Props)> {
    all.iter().filter_map(|(path, i)| Some((path.to_string(), i.get(ADAPTER)?))).min_by(|a, b| a.0.cmp(&b.0))
}

/// Whether BlueZ is there, with an adapter.
pub fn there() -> bool {
    bus::system().and_then(|c| objects(&c)).is_ok_and(|o| adapter(&o).is_some())
}

fn entries(all: &Objects) -> Vec<Entry> {
    all.iter().filter_map(|(path, i)| {
        let p = i.get(DEVICE)?;
        let (paired, connected) = (flag(p, "Paired"), flag(p, "Connected"));
        // (BlueZ also remembers those that have gone; they have no signal)
        if !paired && !connected && !p.contains_key("RSSI") {
            return None;
        }
        let class = number(p, "Class").unwrap_or(0);
        let kinds = [
            Kind::of_icon(&text(p, "Icon").unwrap_or_default()), Kind::of_class(class >> 8 & 0x1f, class >> 2 & 0x3f),
            Kind::of_appearance(number(p, "Appearance").unwrap_or(0)),
        ];
        let device = Device {
            id: path.to_string(),
            // (without a name BlueZ gives the address as the alias)
            name: text(p, "Name").and_then(|n| text(p, "Alias").or(Some(n))).unwrap_or_default(),
            kind: kinds.into_iter().find(|k| *k != Kind::Other).unwrap_or(Kind::Other),
            paired, connected,
            linkable: true,
            battery: i.get(BATTERY).and_then(|b| number(b, "Percentage")).map(|b| b.min(100) as u8),
        };
        Some(Entry { device, body: String::new(), address: text(p, "Address").unwrap_or_default() })
    }).collect()
}

pub fn charges() -> Vec<Device> {
    merge(entries(&bus::system().and_then(|c| objects(&c)).unwrap_or_default()))
}

pub fn connected() -> Vec<String> {
    let all = bus::system().and_then(|c| objects(&c)).unwrap_or_default();
    merge(entries(&all)).into_iter().filter(|d| d.connected).map(|d| d.name).collect()
}

fn device<'a>(c: &Connection, id: &str) -> Result<Proxy<'a>, Fault> {
    Proxy::new(c, BLUEZ, id.to_string(), DEVICE).map_err(fault)
}

fn link(id: &str, on: bool) -> Result<(), Fault> {
    let c = bus::system()?;
    match device(&c, id)?.call::<_, _, ()>(if on { "Connect" } else { "Disconnect" }, &()).map_err(fault) {
        // (it says so in words only programmers know)
        Err(Fault::Other(_)) => Err(Fault::OutOfReach),
        done => done,
    }
}

// -- pairing ----------------------------------------------------------------

/// Answer BlueZ's questions about this device until the connection is closed.
fn agent(c: &Connection, id: &str, tell: &Tell, answers: &Receiver<Answer>) {
    for m in MessageIterator::from(c).flatten() {
        let h = m.header();
        if m.message_type() != Type::MethodCall || h.interface().map(|i| i.as_str()) != Some(AGENT) {
            continue;
        }
        let member = h.member().map(|m| m.to_string()).unwrap_or_default();
        if reply(c, &m, &member, id, tell, answers).is_none() {
            let _ = c.reply_error(&h, "org.bluez.Error.Rejected", &"no");
        }
    }
}

/// None: no.
fn reply(c: &Connection, m: &Message, member: &str, id: &str, tell: &Tell, answers: &Receiver<Answer>) -> Option<()> {
    let h = m.header();
    let body = m.body();
    let ask = |q| {
        tell(News::Question(id.into(), q));
        answers.recv_timeout(ANSWER_WITHIN).ok()
    };
    let ours = |who: ObjectPath| who.as_str() == id;
    match member {
        "RequestPinCode" | "RequestPasskey" => {
            if !ours(body.deserialize().ok()?) {
                return None;
            }
            let Answer::Code(code) = ask(Question::Code)? else { return None };
            if member == "RequestPinCode" { c.reply(&h, &code.reveal()) } else { c.reply(&h, &code.reveal().parse::<u32>().ok()?) }.ok()
        }
        "RequestConfirmation" => {
            let (who, code): (ObjectPath, u32) = body.deserialize().ok()?;
            if !ours(who) || ask(Question::Same(format!("{code:06}")))? != Answer::Yes {
                return None;
            }
            c.reply(&h, &()).ok()
        }
        "DisplayPinCode" => {
            let (_, code): (ObjectPath, String) = body.deserialize().ok()?;
            tell(News::Question(id.into(), Question::Type(code)));
            c.reply(&h, &()).ok()
        }
        "DisplayPasskey" => {
            // (it comes again with every digit typed there)
            let (_, code, typed): (ObjectPath, u32, u16) = body.deserialize().ok()?;
            if typed == 0 {
                tell(News::Question(id.into(), Question::Type(format!("{code:06}"))));
            }
            c.reply(&h, &()).ok()
        }
        // that was the click on "Pair"
        "RequestAuthorization" => ours(body.deserialize().ok()?).then(|| c.reply(&h, &()))?.ok(),
        "AuthorizeService" => {
            let (who, _): (ObjectPath, String) = body.deserialize().ok()?;
            ours(who).then(|| c.reply(&h, &()))?.ok()
        }
        _ => c.reply(&h, &()).ok(), // Release, Cancel
    }
}

fn pair(id: &str, tell: Arc<Tell>, answers: Receiver<Answer>) -> Result<(), Fault> {
    // (BlueZ asks the agent of whoever called "Pair": the same connection)
    let c = bus::system()?;
    let (on, who) = (c.clone(), id.to_string());
    let _ = std::thread::Builder::new().name("bluetooth-agent".into()).spawn(move || agent(&on, &who, &tell, &answers));
    let go = || -> Result<(), Fault> {
        let me = ObjectPath::try_from(AGENT_PATH).map_err(|e| fault(e.into()))?;
        let agents = Proxy::new(&c, BLUEZ, "/org/bluez", "org.bluez.AgentManager1").map_err(fault)?;
        agents.call::<_, _, ()>("RegisterAgent", &(&me, "KeyboardDisplay")).map_err(fault)?;
        let d = device(&c, id)?;
        d.call::<_, _, ()>("Pair", &()).map_err(fault)?;
        // so that it may connect by itself from now on
        let _ = d.set_property("Trusted", true);
        // (some do that already while pairing)
        let _ = d.call::<_, _, ()>("Connect", &());
        Ok(())
    };
    let done = go();
    let _ = c.close(); // ends the agent, too
    done
}

// -- all of it --------------------------------------------------------------

pub struct Radio {
    tell: Arc<Tell>,
    /// Kept while it searches: the search ends with it.
    on: Option<(Connection, Instant)>,
    /// The device being paired, where its answers go, and whether it was called off.
    asked: Option<(String, Sender<Answer>, Arc<AtomicBool>)>,
}

impl Radio {
    pub fn new(tell: Tell) -> Radio {
        Radio { tell: Arc::new(tell), on: None, asked: None }
    }

    fn search(&self, what: &str) {
        let Some((c, _)) = &self.on else { return };
        if let Some((path, _)) = objects(c).ok().as_ref().and_then(adapter) {
            let _ = Proxy::new(c, BLUEZ, path, ADAPTER).and_then(|p| p.call::<_, _, ()>(what, &()));
        }
    }

    pub fn ask(&mut self, a: Ask) {
        match a {
            Ask::Search => {
                self.search("StopDiscovery");
                self.on = bus::system().ok().map(|c| (c, Instant::now()));
                self.search("StartDiscovery");
            }
            Ask::Stop => {
                self.search("StopDiscovery");
                self.on = None;
                self.call_off();
            }
            Ask::Look => {}
            Ask::Link(id, on) => {
                let tell = self.tell.clone();
                self.beside(move || {
                    let done = link(&id, on);
                    tell(News::Done(id, done));
                });
            }
            Ask::Pair(id) => {
                self.call_off();
                self.search("StopDiscovery"); // (pairing goes better without it)
                let (send, answers) = channel();
                let no = Arc::new(AtomicBool::new(false));
                self.asked = Some((id.clone(), send, no.clone()));
                let tell = self.tell.clone();
                self.beside(move || {
                    let done = pair(&id, tell.clone(), answers);
                    let done = if no.load(Ordering::Relaxed) && done.is_err() { Err(Fault::Cancelled) } else { done };
                    tell(News::Done(id, done));
                });
            }
            Ask::Answer(Answer::No) => self.call_off(),
            Ask::Answer(a) => {
                if let Some((_, to, _)) = &self.asked {
                    let _ = to.send(a);
                }
            }
        }
    }

    /// The pairing that is going on, if any: no.
    fn call_off(&mut self) {
        if let Some((id, to, no)) = self.asked.take() {
            no.store(true, Ordering::Relaxed);
            let _ = to.send(Answer::No);
            self.beside(move || {
                let _ = bus::system().and_then(|c| device(&c, &id)?.call::<_, _, ()>("CancelPairing", &()).map_err(fault));
            });
        }
    }

    /// On a thread of its own, so that the list goes on.
    fn beside(&self, f: impl FnOnce() + Send + 'static) {
        let _ = std::thread::Builder::new().name("bluetooth-one".into()).spawn(f);
    }

    pub fn look(&mut self) -> Result<News, Fault> {
        let all = match &self.on {
            Some((c, _)) => objects(c)?,
            None => objects(&bus::system()?)?,
        };
        let over = self.on.as_ref().is_some_and(|(_, t)| t.elapsed() > SEARCH);
        let searching = adapter(&all).is_some_and(|(_, p)| flag(p, "Discovering"));
        if over && searching {
            self.search("StopDiscovery");
        }
        Ok(News::Seen { devices: merge(entries(&all)), searching: searching && !over })
    }
}
