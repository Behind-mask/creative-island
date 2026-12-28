//! What the Control Center sees and changes: the screens' brightness, the radios, locking and
//! sleeping. One thread does it, because some answers take their time (a monitor on a cable,
//! a radio that starts); it is only started when the notch is opened for the first time.
//! Networks and devices (`wifi`, `bluetooth`) have threads of their own.

pub mod bluetooth;
pub mod brightness;
#[cfg(unix)]
mod bus;
#[cfg(unix)]
mod dark;
pub mod fault;
pub mod power;
pub mod quick;
pub mod radio;
pub mod secret;
pub mod sound;
pub mod wifi;

use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::model::{AppEvent, Tx};
use quick::{Power, Quick, Switch};
use radio::{Kind, Radios};

/// How often to look while the page is open: others change these, too.
const LOOK_EVERY: Duration = Duration::from_secs(4);
/// After a change of our own what was read a moment before does not count.
const SETTLES: Duration = Duration::from_millis(1500);

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Do {
    /// This screen's brightness, from 0 to 1.
    Screen(u32, f32),
    Wifi(bool),
    Bluetooth(bool),
    Airplane(bool),
    Lock,
    Sleep,
    Switch(Switch, bool),
    Power(Power),
    /// Show the screen on a device nearby, or on a second one: Windows asks where.
    Cast,
    Project,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ask {
    Look,
    Do(Do),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Screen {
    pub id: u32,
    /// Empty: the system has no good name for it.
    pub name: String,
    /// The computer's own, whose brightness is also watched.
    pub built_in: bool,
    /// From 0 to 1.
    pub level: f32,
}

/// What there is and how it stands. What a computer doesn't have is left out.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct State {
    pub screens: Vec<Screen>,
    pub radios: Radios,
    pub can_sleep: bool,
    /// The Wi-Fi network in use.
    pub network: Option<String>,
    /// The names of the connected Bluetooth devices.
    pub devices: Vec<String>,
    pub lists: Lists,
    pub quick: Quick,
}

/// Whether the system can list networks and devices, not only switch the radio.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Lists {
    pub wifi: bool,
    pub bluetooth: bool,
}

/// What to ask the threads of the lists.
#[derive(Clone, Debug, PartialEq)]
pub enum Near {
    Wifi(wifi::Ask),
    Bluetooth(bluetooth::Ask),
    Sound(sound::Ask),
}

/// The state as the page shows it.
#[derive(Default)]
pub struct Controls {
    pub state: State,
    /// How full what is connected is, when it tells that.
    pub charges: Vec<crate::accessories::Charge>,
    /// The list that is open.
    pub open: Option<Kind>,
    pub wifi: wifi::Nearby,
    pub bluetooth: bluetooth::Nearby,
    pub sound: sound::Sound,
    /// There was an answer: `state` is not only the empty beginning.
    pub known: bool,
    asked: Option<Instant>,
    changed: Option<Instant>,
    /// A radio was switched on, and has not said yet that it is.
    starting: bool,
}

impl Controls {
    /// Time for the first look, so that the page has something to show when it is opened?
    pub fn first(&mut self, now: Instant) -> bool {
        self.asked.is_none() && self.due(now)
    }

    /// Time to look again? Says so once.
    pub fn due(&mut self, now: Instant) -> bool {
        let due = self.asked.is_none_or(|t| now >= t + LOOK_EVERY);
        if due {
            self.asked = Some(now);
        }
        due
    }

    fn settling(&self, now: Instant) -> bool {
        self.changed.is_some_and(|t| now < t + SETTLES)
    }

    /// What the thread has found.
    pub fn answer(&mut self, now: Instant, new: State) {
        (self.starting, self.known) = (false, true);
        let old = std::mem::replace(&mut self.state, new);
        if self.settling(now) {
            // a slider that is being moved is ahead of its screen
            for s in &mut self.state.screens {
                if let Some(o) = old.screens.iter().find(|o| o.id == s.id) {
                    s.level = o.level;
                }
            }
            // (some take a moment until they say so themselves)
            self.state.quick = old.quick;
        }
    }

    /// The built-in screen's brightness was changed (0..100), by a key, say.
    pub fn brightness(&mut self, now: Instant, level: f64) {
        if !self.settling(now) {
            if let Some(s) = self.state.screens.iter_mut().find(|s| s.built_in) {
                s.level = (level / 100.0) as f32;
            }
        }
    }

    /// Show a change at once; the thread tells later how it really went.
    pub fn expect(&mut self, now: Instant, d: Do) {
        self.starting |= matches!(d, Do::Wifi(true) | Do::Bluetooth(true));
        let r = &mut self.state.radios;
        match d {
            Do::Screen(id, v) => {
                self.changed = Some(now);
                if let Some(s) = self.state.screens.iter_mut().find(|s| s.id == id) {
                    s.level = v;
                }
            }
            Do::Wifi(on) => r.wifi = r.wifi.map(|_| on),
            Do::Bluetooth(on) => r.bluetooth = r.bluetooth.map(|_| on),
            Do::Airplane(on) if on => (r.wifi, r.bluetooth) = (r.wifi.map(|_| false), r.bluetooth.map(|_| false)),
            Do::Switch(s, on) => {
                self.changed = Some(now);
                self.state.quick.set(s, on);
            }
            Do::Power(p) => {
                self.changed = Some(now);
                self.state.quick.power = self.state.quick.power.map(|_| p);
            }
            Do::Airplane(_) | Do::Lock | Do::Sleep | Do::Cast | Do::Project => {}
        }
        if self.state.radios.wifi != Some(true) {
            self.state.network = None;
        }
        if self.state.radios.bluetooth != Some(true) {
            self.state.devices.clear();
        }
    }

    /// What to ask about networks and devices now. `shown`: the page is on screen.
    pub fn near(&mut self, now: Instant, shown: bool) -> Vec<Near> {
        let on = |k| match k {
            Kind::Wifi => self.state.radios.wifi == Some(true),
            Kind::Bluetooth => self.state.radios.bluetooth == Some(true),
        };
        // (what was there before a radio was off says nothing any more)
        if !on(Kind::Wifi) {
            self.wifi.list = None;
        }
        if !on(Kind::Bluetooth) {
            self.bluetooth.list = None;
        }
        match self.open.filter(|k| shown && on(*k) && !self.starting) {
            Some(Kind::Wifi) => self.wifi.due(now).map(Near::Wifi).into_iter().chain(self.bluetooth.close().map(Near::Bluetooth)).collect(),
            Some(Kind::Bluetooth) => {
                self.wifi.close();
                self.bluetooth.due(now).map(Near::Bluetooth).into_iter().collect()
            }
            None => {
                self.wifi.close();
                self.bluetooth.close().map(Near::Bluetooth).into_iter().collect()
            }
        }
    }

    /// Look again at the next moment, not only when it is time.
    pub fn hurry(&mut self) {
        self.asked = None;
    }

    /// This would cut the connection the computer has now: ask first.
    pub fn cuts_off(&self, d: Do) -> bool {
        let r = &self.state.radios;
        matches!(d, Do::Wifi(false) | Do::Airplane(true)) && r.wifi == Some(true) && r.wifi_used
    }
}

/// Only the last place of a slider counts, and one look is enough.
fn thin_out(asks: Vec<Ask>) -> Vec<Ask> {
    let same = |a: &Ask, b: &Ask| match (a, b) {
        (Ask::Do(Do::Screen(a, _)), Ask::Do(Do::Screen(b, _))) => a == b,
        (Ask::Look, _) => true, // one follows anyway
        _ => false,
    };
    (0..asks.len()).filter(|&i| asks[i] != Ask::Look && !asks[i + 1..].iter().any(|b| same(&asks[i], b))).map(|i| asks[i]).collect()
}

/// Nothing but sliders is moved: what else there is needs no look then. (One that was asked for is a
/// look at everything.)
fn only_slides(asks: &[Ask]) -> bool {
    asks.iter().all(|a| matches!(a, Ask::Do(Do::Screen(..))))
}

/// What may take many seconds has a thread of its own: nothing else waits for it.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Slow {
    Switch(Switch, bool),
    /// How the hotspot stands.
    Look,
}

/// It does one after the other. When something has changed, `again` is asked to look; `failed` holds
/// what went wrong.
fn slowly(again: Sender<Ask>, failed: Arc<Mutex<Option<String>>>) -> Sender<Slow> {
    let (send, recv) = channel::<Slow>();
    let _ = std::thread::Builder::new().name("slow-control".into()).spawn(move || {
        prepare_thread();
        while let Ok(first) = recv.recv() {
            let mut news = false;
            // (one look at the end is enough)
            for s in std::iter::once(first).chain(recv.try_iter()) {
                let Slow::Switch(s, on) = s else { continue };
                news = true;
                if let (Err(e), Ok(mut f)) = (quick::set(s, on), failed.lock()) {
                    *f = Some(e);
                }
            }
            if (quick::look_slowly() || news) && again.send(Ask::Look).is_err() {
                return;
            }
        }
    });
    send
}

/// What airplane mode switches: off, or on again as it was before.
fn airplane(on: bool, now: &Radios, before: &mut Option<Radios>) -> Vec<(Kind, bool)> {
    let has = [(Kind::Wifi, now.wifi), (Kind::Bluetooth, now.bluetooth)];
    if on {
        *before = Some(now.clone());
        return has.into_iter().filter(|(_, r)| *r == Some(true)).map(|(k, _)| (k, false)).collect();
    }
    let was = before.take().unwrap_or_default();
    // (when nothing is known, or nothing was on: everything)
    let some = was.wifi == Some(true) || was.bluetooth == Some(true);
    has.into_iter().filter(|(k, r)| {
        let was_on = match k {
            Kind::Wifi => was.wifi,
            Kind::Bluetooth => was.bluetooth,
        };
        *r == Some(false) && (!some || was_on == Some(true))
    }).map(|(k, _)| (k, true)).collect()
}

/// Windows wants this once on a thread that asks it for these things.
pub fn prepare_thread() {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
}

/// What was there the last time: something that is missing now is looked for once more.
#[derive(Default)]
struct Last {
    radios: Option<Radios>,
    own_screen: bool,
    quick: Option<Quick>,
}

/// `slides`: only a slider was moved; the switches are as they were.
fn look(last: &mut Last, slides: bool) -> State {
    // (side by side: one opens the page and waits)
    let had = last.own_screen;
    let screens = std::thread::spawn(move || {
        prepare_thread();
        let own = |all: &[Screen]| all.iter().any(|s| s.built_in);
        let found = brightness::look();
        if had && !own(&found) {
            std::thread::sleep(Duration::from_millis(250));
            return brightness::look();
        }
        found
    });
    last.radios = radio::look_well(last.radios.as_ref());
    let radios = last.radios.clone().unwrap_or_default();
    let (wifi, bluetooth) = (radios.wifi == Some(true), radios.bluetooth == Some(true));
    // (only with the radio on: without one, a service that can't start might be waited for)
    let devices = bluetooth.then(|| std::thread::spawn(|| {
        prepare_thread();
        bluetooth::connected()
    }));
    let state = State {
        quick: last.quick.filter(|_| slides).unwrap_or_else(quick::look),
        can_sleep: power::can_sleep(),
        network: wifi.then(wifi::current).flatten(),
        devices: devices.and_then(|d| d.join().ok()).unwrap_or_default(),
        lists: lists(&radios),
        screens: screens.join().unwrap_or_default(),
        radios,
    };
    last.quick = Some(state.quick);
    last.own_screen = state.screens.iter().any(|s| s.built_in);
    state
}

#[cfg(windows)]
fn lists(r: &Radios) -> Lists {
    Lists { wifi: r.wifi.is_some(), bluetooth: r.bluetooth.is_some() }
}

#[cfg(unix)]
fn lists(r: &Radios) -> Lists {
    Lists { wifi: r.wifi.is_some() && wifi::there(), bluetooth: r.bluetooth.is_some() && bluetooth::there() }
}

/// The answer is an `AppEvent::Control` with the new state, and what went wrong.
pub fn start(tx: Tx) -> Sender<Ask> {
    let (send, recv) = channel::<Ask>();
    let again = send.clone();
    let _ = std::thread::Builder::new().name("control".into()).spawn(move || {
        prepare_thread();
        let (mut before, mut last) = (None, Last::default());
        let failed = Arc::new(Mutex::new(None));
        let (slow, mut mobile) = (slowly(again.clone(), failed.clone()), None);
        while let Ok(first) = recv.recv() {
            let asks: Vec<Ask> = std::iter::once(first).chain(recv.try_iter()).collect();
            let slides = only_slides(&asks);
            let mut error = failed.lock().ok().and_then(|mut f| f.take());
            for ask in thin_out(asks) {
                let Ask::Do(d) = ask else { continue };
                let done = match d {
                    Do::Screen(id, v) => brightness::set(id, v),
                    Do::Wifi(on) => radio::set(Kind::Wifi, on),
                    Do::Bluetooth(on) => radio::set(Kind::Bluetooth, on),
                    Do::Airplane(on) => {
                        // (each of them, also when one fails)
                        let all = airplane(on, &radio::look_well(last.radios.as_ref()).unwrap_or_default(), &mut before).into_iter().map(|(k, on)| radio::set(k, on));
                        all.fold(Ok(()), |r, one| r.and(one))
                    }
                    Do::Lock => power::lock(),
                    Do::Sleep => power::sleep(),
                    Do::Switch(s @ (Switch::Hotspot | Switch::Cellular), on) => {
                        // (mobile data does not wait for the hotspot's service)
                        let to = if s == Switch::Cellular { mobile.get_or_insert_with(|| slowly(again.clone(), failed.clone())) } else { &slow };
                        if s == Switch::Hotspot {
                            quick::expect_hotspot(on);
                        }
                        let _ = to.send(Slow::Switch(s, on));
                        Ok(())
                    }
                    Do::Switch(s, on) => quick::set(s, on),
                    Do::Power(p) => quick::set_power(p),
                    Do::Cast => { quick::cast(); Ok(()) }
                    Do::Project => { quick::project(); Ok(()) }
                };
                error = done.err().or(error);
            }
            if tx.send_event(AppEvent::Control(look(&mut last, slides), error)).is_err() {
                return;
            }
            if !slides {
                let _ = slow.send(Slow::Look);
            }
        }
    });
    send
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn state() -> State {
        let screen = |id, name: &str, built_in, level| Screen { id, name: name.into(), built_in, level };
        State {
            screens: vec![screen(0, "", true, 0.6), screen(1, "DELL U2723QE", false, 0.35)],
            radios: Radios { wifi: Some(true), bluetooth: Some(false), wifi_used: true },
            can_sleep: true,
            network: Some("Maple House".into()),
            devices: Vec::new(),
            lists: Lists { wifi: true, bluetooth: true },
            quick: Quick::all(false),
        }
    }

    #[test]
    fn only_the_last_place_of_a_slider_counts() {
        let s = |id, v| Ask::Do(Do::Screen(id, v));
        let w = Ask::Do(Do::Wifi(false));
        assert_eq!(thin_out(vec![s(0, 0.1), Ask::Look, s(1, 0.5), w, s(0, 0.2), s(0, 0.3), Ask::Look]), [s(1, 0.5), w, s(0, 0.3)]);
        assert_eq!(thin_out(vec![Ask::Look]), []);
        assert!(only_slides(&[s(0, 0.1), s(1, 0.2)]));
        assert!(!only_slides(&[Ask::Look]) && !only_slides(&[s(0, 0.1), Ask::Look]) && !only_slides(&[w]), "a look is a look at everything");
    }

    #[test]
    fn airplane_mode_puts_back_what_was_on() {
        let r = |w, b| Radios { wifi: w, bluetooth: b, wifi_used: false };
        let mut before = None;
        assert_eq!(airplane(true, &r(Some(true), Some(false)), &mut before), [(Kind::Wifi, false)]);
        assert_eq!(airplane(false, &r(Some(false), Some(false)), &mut before), [(Kind::Wifi, true)], "Bluetooth was off before");
        // not switched on here: all of them come back, but only what there is
        assert_eq!(airplane(false, &r(Some(false), Some(false)), &mut before), [(Kind::Wifi, true), (Kind::Bluetooth, true)]);
        assert_eq!(airplane(false, &r(Some(false), None), &mut before), [(Kind::Wifi, true)]);
    }

    #[test]
    fn a_moved_slider_does_not_jump_back() {
        let t = Instant::now();
        let mut c = Controls::default();
        assert!(c.due(t) && !c.due(t) && c.due(t + LOOK_EVERY));
        c.answer(t, state());
        c.expect(t, Do::Screen(0, 0.9));
        c.answer(t, state()); // read before the change
        c.brightness(t, 61.0);
        assert_eq!(c.state.screens[0].level, 0.9);
        c.brightness(t + SETTLES, 40.0);
        assert_eq!((c.state.screens[0].level, c.state.screens[1].level), (0.4, 0.35));
        c.answer(t + SETTLES, state());
        assert_eq!(c.state.screens[0].level, 0.6);
    }

    #[test]
    fn asks_before_cutting_the_connection() {
        let mut c = Controls { state: state(), ..Controls::default() };
        assert!(c.cuts_off(Do::Wifi(false)) && c.cuts_off(Do::Airplane(true)));
        assert!(!c.cuts_off(Do::Wifi(true)) && !c.cuts_off(Do::Bluetooth(false)) && !c.cuts_off(Do::Airplane(false)));
        c.state.radios.wifi_used = false;
        assert!(!c.cuts_off(Do::Wifi(false)));
    }

    #[test]
    fn asks_about_the_open_list_only() {
        let (t, s) = (Instant::now(), Duration::from_secs(60));
        let mut c = Controls { state: state(), ..Controls::default() };
        assert_eq!(c.near(t, true), [], "none is open");
        c.open = Some(Kind::Wifi);
        assert_eq!(c.near(t, false), [], "not on screen");
        assert_eq!(c.near(t, true), [Near::Wifi(wifi::Ask::Look { scan: true })]);
        c.open = Some(Kind::Bluetooth);
        assert_eq!(c.near(t + s, true), [], "switched off");
        c.expect(t, Do::Bluetooth(true));
        assert_eq!(c.near(t + s, true), [], "it only begins to start");
        let mut on = state();
        on.radios.bluetooth = Some(true);
        c.answer(t, on);
        assert_eq!(c.near(t + s, true), [Near::Bluetooth(bluetooth::Ask::Search)]);
        assert_eq!(c.near(t + s, false), [Near::Bluetooth(bluetooth::Ask::Stop)], "closed: nothing goes on");
        assert_eq!(c.near(t + s * 2, false), []);
        // the lists of a radio that was off say nothing any more
        (c.wifi.list, c.bluetooth.list) = (Some(Ok(Vec::new())), Some(Ok(Vec::new())));
        c.near(t + s * 2, false);
        assert!(c.wifi.list.is_some() && c.bluetooth.list.is_some());
        c.expect(t, Do::Bluetooth(false));
        c.near(t + s * 2, false);
        assert!(c.wifi.list.is_some() && c.bluetooth.list.is_none());
    }

    /// Changes this computer's brightness a little and puts it back: cargo test real_ -- --ignored
    #[test]
    #[ignore]
    fn real_brightness() {
        prepare_thread();
        assert!(!brightness::look().is_empty(), "no screen");
        for s in brightness::look() {
            println!("{s:?}");
            let other = if s.level > 0.5 { s.level - 0.1 } else { s.level + 0.1 };
            brightness::set(s.id, other).unwrap();
            std::thread::sleep(Duration::from_millis(600));
            let now = brightness::look().into_iter().find(|n| n.id == s.id).unwrap().level;
            brightness::set(s.id, s.level).unwrap();
            std::thread::sleep(Duration::from_millis(600));
            let back = brightness::look().into_iter().find(|n| n.id == s.id).unwrap().level;
            assert!((now - other).abs() < 0.03 && (back - s.level).abs() < 0.03, "{now} {back}");
        }
    }

    /// How long each part of a look takes, the first time and again. Only looks:
    /// cargo test --release real_parts -- --ignored --nocapture
    #[test]
    #[ignore]
    fn real_parts() {
        prepare_thread();
        for round in 0..3 {
            let mut all: Vec<(String, u128)> = Vec::new();
            let mut time = |name: &str, f: &mut dyn FnMut()| {
                let t = Instant::now();
                f();
                all.push((name.into(), t.elapsed().as_millis()));
            };
            time("radios", &mut || _ = radio::look());
            time("sleep", &mut || _ = power::can_sleep());
            time("network", &mut || _ = wifi::current());
            time("devices", &mut || _ = bluetooth::connected());
            time("own screen", &mut || _ = crate::brightness::read());
            time("all screens", &mut || _ = brightness::look());
            time("power", &mut || _ = quick::power());
            for s in Switch::ALL {
                time(&format!("{s:?}"), &mut || _ = quick::state_of(s));
            }
            time("hotspot itself", &mut || _ = quick::look_slowly());
            time("ALL", &mut || _ = look(&mut Last::default(), false));
            time("sound", &mut || _ = sound::real());
            println!("round {round}: {all:?}");
        }
    }

    /// Only looks.
    #[test]
    #[ignore]
    fn real_look() {
        prepare_thread();
        let t = Instant::now();
        println!("{:#?} in {:?}", look(&mut Last::default(), false), t.elapsed());
    }

    /// Switches Bluetooth over and back.
    #[test]
    #[ignore]
    fn real_bluetooth() {
        prepare_thread();
        let was = radio::look().unwrap().bluetooth.expect("no Bluetooth");
        radio::set(Kind::Bluetooth, !was).unwrap();
        std::thread::sleep(Duration::from_secs(2));
        let now = radio::look().unwrap().bluetooth;
        radio::set(Kind::Bluetooth, was).unwrap();
        std::thread::sleep(Duration::from_secs(2));
        assert_eq!((now, radio::look().unwrap().bluetooth), (Some(!was), Some(was)));
    }
}
