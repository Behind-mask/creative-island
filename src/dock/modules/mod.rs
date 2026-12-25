//! Modules: small live tiles between the Dock's icons. Here is what they are and how they look; the
//! Dock treats their pictures like icons, and `app/dock.rs` draws them anew when they change.
//!
//! A new one is a line in `ALL`, a face in `face` and what it depends on in `looks`.

pub mod sun;

use chrono::{Datelike, Timelike};
use tiny_skia::Pixmap;

use super::layout::ICON;
use crate::control::sound;
use crate::days;
use crate::draw::{Icon, Painter, TextEngine};
use crate::i18n::t;
use crate::model::MediaInfo;
use crate::pages::{control::Step, weather::sky, Action, Cx, PageId};
use crate::prayer;
use crate::shell::Program;
use crate::ui::theme::Theme;
use crate::ui::Ui;
use crate::weather::degrees;
use crate::widgets::{self, Size, Widget};

/// What the key of a module's pin begins with; no program has it.
const MARK: &str = "module:";

#[derive(Debug)]
pub struct Module {
    /// In the settings, after `MARK`.
    pub key: &'static str,
    /// Its name's text.
    title: &'static str,
    /// In the list of the + panel.
    pub icon: Icon,
    /// The page of the notch it belongs to.
    pub page: Option<PageId>,
    /// What opens above it; None: a click does something at once (`tap`).
    card: Option<Card>,
}

#[derive(Clone, Copy, Debug)]
enum Card {
    /// The widget with this key.
    Widget(&'static str, Size),
    Sun,
}

const M: Size = Size::Medium;

pub const ALL: &[Module] = &[
    Module { key: "clock", title: "widget.clock", icon: Icon::Alarm, page: None, card: Some(Card::Widget("clock", M)) },
    Module { key: "music", title: "page.music", icon: Icon::Note, page: Some(PageId::Music), card: Some(Card::Widget("music", M)) },
    Module { key: "weather", title: "page.weather", icon: Icon::Cloud, page: Some(PageId::Weather), card: Some(Card::Widget("weather", M)) },
    Module { key: "battery", title: "home.battery", icon: Icon::Battery(false), page: None, card: Some(Card::Widget("battery", Size::Small)) },
    Module { key: "system", title: "home.computer", icon: Icon::Computer, page: None, card: Some(Card::Widget("system", M)) },
    Module { key: "prayer", title: "page.prayer", icon: Icon::Moon, page: Some(PageId::Prayer), card: Some(Card::Widget("prayer", M)) },
    Module { key: "agenda", title: "widget.agenda", icon: Icon::Calendar, page: Some(PageId::Calendar), card: Some(Card::Widget("agenda", M)) },
    Module { key: "tasks", title: "page.tasks", icon: Icon::Check, page: Some(PageId::Tasks), card: Some(Card::Widget("tasks", M)) },
    Module { key: "mic", title: "control.mic", icon: Icon::Mic, page: None, card: None },
    Module { key: "pomodoro", title: "pomodoro", icon: Icon::Watch, page: Some(PageId::Focus), card: None },
    Module { key: "water", title: "page.water", icon: Icon::Drop, page: Some(PageId::Water), card: Some(Card::Widget("water", M)) },
    Module { key: "sun", title: "dock.sun", icon: Icon::Sun, page: None, card: Some(Card::Sun) },
];

/// Whether this pin is a module, also one of a newer version.
pub fn is_module(pin: &str) -> bool {
    pin.starts_with(MARK)
}

/// The module of a pin.
pub fn of(pin: &str) -> Option<&'static Module> {
    let key = pin.strip_prefix(MARK)?;
    ALL.iter().find(|m| m.key == key)
}

/// As the Dock's entries know it.
pub fn program(pin: &str) -> Option<Program> {
    of(pin).map(|m| Program { key: pin.into(), name: m.name().into(), icon: None })
}

impl PartialEq for Module {
    fn eq(&self, o: &Module) -> bool {
        self.key == o.key
    }
}

impl Module {
    pub fn name(&self) -> &'static str {
        t(self.title)
    }

    /// How it stands among the pins.
    pub fn pin(&self) -> String {
        format!("{MARK}{}", self.key)
    }

    /// Its card's size (points).
    pub fn card_size(&self) -> Option<(f32, f32)> {
        let s = match self.card? {
            Card::Widget(_, s) => s,
            Card::Sun => Size::Small,
        }.points();
        Some((s.0 as f32, s.1 as f32))
    }

    /// What draws its card.
    pub fn card(&self) -> Option<(Box<dyn Widget>, Size)> {
        match self.card? {
            Card::Widget(key, size) => Some(((widgets::kind(key)?.make)(), size)),
            Card::Sun => Some((Box::new(sun::Card), Size::Small)),
        }
    }

    /// What a click does where no card opens.
    pub fn tap(&self, cx: &Cx) -> Option<Action> {
        match self.key {
            "mic" => cx.control.sound.state.mic.map(|muted| Action::Near(Step::Sound(sound::Do::MuteMic(!muted)))),
            "pomodoro" => Some(if cx.timer.timer.is_some() { Action::PauseTimer } else { Action::StartPomodoro }),
            _ => None,
        }
    }

    /// See to it that what it shows is not too old.
    pub fn refresh(&self, cx: &mut Cx) {
        match self.key {
            "weather" => {
                if let Some(p) = cx.places.home().cloned() {
                    cx.ask_weather(p);
                }
            }
            "prayer" => cx.ask_prayer(),
            "system" => cx.load.look(cx.now),
            _ => {}
        }
    }

    /// Something that is different when its face has to be drawn again.
    pub fn looks(&self, cx: &Cx) -> String {
        let city = cx.places.home();
        match self.key {
            "clock" => format!("{}", cx.time.floor()),
            "music" => format!("{:?}", cx.media.as_ref().map(|m| (m.playing, m.art.as_ref().map(|a| std::sync::Arc::as_ptr(a) as usize)))),
            "weather" => format!("{:?}", weather(cx)),
            "battery" => format!("{:?}", cx.battery.map(|(v, on)| (hundred(v), on))),
            "system" => format!("{:?}", [cx.load.processor, cx.load.memory].map(|v| v.map(hundred))),
            "prayer" => format!("{:?}", next_prayer(cx)),
            "agenda" => format!("{} {}", days::date(cx.time), t("language")),
            "tasks" => format!("{:?}", cx.tasks.count(cx.time)),
            "mic" => format!("{:?}", cx.control.sound.state.mic),
            "pomodoro" => format!("{:?} {}", timer(cx).map(|(v, min)| (hundred(v), min)), cx.timer.paused()),
            "water" => format!("{}", hundred(cx.water.part(cx.time))),
            "sun" => format!("{:?} {:?}", city.is_some(), sun::here(cx).and_then(|s| sun::part(s, cx.time)).map(hundred)),
            _ => String::new(),
        }
    }
}

fn hundred(v: f32) -> i32 {
    (v * 100.0).round() as i32
}

fn weather(cx: &Cx) -> Option<(u8, bool, String)> {
    let f = cx.weather.at(cx.places.home()?, cx.time)?;
    Some((f.code, f.light, degrees(f.now)))
}

fn next_prayer(cx: &Cx) -> Option<(&'static str, String)> {
    let city = cx.places.home().filter(|_| cx.prayer.on())?;
    let n = cx.prayer.next(city, cx.time)?;
    Some((prayer::name(n.which), prayer::clock(city.minute(n.at))))
}

/// How much is left, from 0 to 1, and the minutes, rounded up.
fn timer(cx: &Cx) -> Option<(f32, i32)> {
    let left = cx.timer.left(cx.now)?;
    Some(((left / cx.timer.length.max(1.0)).clamp(0.0, 1.0) as f32, (left / 60.0).ceil() as i32))
}

/// The module as a picture, `pixels` each way.
pub fn picture(m: &Module, cx: &Cx, th: &Theme, text: &mut TextEngine, pixels: u32) -> Option<Pixmap> {
    let mut pm = Pixmap::new(pixels, pixels)?;
    let mut p = Painter::new(pm.as_mut(), pixels as f32 / ICON, text);
    face(m, &mut Ui::new(&mut p, th, 1.0, None), cx);
    Some(pm)
}

/// On a square of `ICON` points.
fn face(m: &Module, ui: &mut Ui<Action>, cx: &Cx) {
    const MID: f32 = ICON / 2.0;
    const RING: f32 = 17.0;
    let (th, a) = (*ui.theme, ui.theme.accents);
    ui.p.gradient_rect(0.0, 0.0, ICON, ICON, ICON * 0.24, th.control, th.bg_bottom, 1.0);
    let sign = |ui: &mut Ui<Action>, icon, c| ui.p.icon(icon, MID - 11.0, MID - 11.0, 22.0, c, 1.0);
    // a sign above, and a few letters below it
    let two = |ui: &mut Ui<Action>, icon, c, s: &str| {
        ui.p.icon(icon, MID - 8.0, 6.0, 16.0, c, 1.0);
        ui.small(s, MID, 32.0, 9.5, th.text, ICON - 5.0);
    };
    let percent = |v: f32| hundred(v).to_string();
    match m.key {
        "clock" => clock(ui, cx.time, MID),
        "music" => match &cx.media {
            Some(MediaInfo { art: Some(art), playing, .. }) => {
                ui.p.image(art, 0.0, 0.0, ICON, ICON * 0.24, 1.0);
                if !playing {
                    ui.p.round_rect(0.0, 0.0, ICON, ICON, ICON * 0.24, (0.0, 0.0, 0.0), 0.45);
                    sign(ui, Icon::Pause, (1.0, 1.0, 1.0));
                }
            }
            media => sign(ui, Icon::Note, if media.is_some() { a.music } else { th.dim }),
        },
        "weather" => match weather(cx) {
            Some((code, light, now)) => {
                sky(ui, code, light, MID - 9.0, 5.0, 18.0);
                ui.small(&now, MID, 33.0, 10.5, th.text, ICON - 5.0);
            }
            None => sign(ui, Icon::Cloud, th.dim),
        },
        "battery" => match cx.battery {
            Some((v, on)) => {
                ui.ring(MID, MID, RING, 3.5, v, if v <= 0.2 && !on { a.calendar } else { a.tasks });
                if on {
                    ui.p.icon(Icon::Battery(true), MID - 6.0, 9.0, 12.0, a.tasks, 1.0);
                }
                ui.small(&percent(v), MID, if on { MID + 5.0 } else { MID }, 9.5, th.text, 24.0);
            }
            None => sign(ui, Icon::Battery(false), th.dim),
        },
        "system" => {
            ui.ring(MID, MID, RING, 4.0, cx.load.processor.unwrap_or(0.0), a.control);
            ui.ring(MID, MID, RING - 6.5, 4.0, cx.load.memory.unwrap_or(0.0), a.focus);
        }
        "prayer" => match next_prayer(cx) {
            Some((name, at)) => {
                ui.p.icon(Icon::Moon, MID - 5.0, 4.0, 10.0, a.prayer, 1.0);
                ui.small(name, MID, 21.0, 7.5, th.text, ICON - 6.0);
                ui.small(&at, MID, 34.0, 9.0, a.prayer, ICON - 6.0);
            }
            None => sign(ui, Icon::Moon, th.dim),
        },
        "agenda" => {
            let d = days::date(cx.time);
            ui.small(t(&format!("weekday.{}", d.weekday().num_days_from_monday())), MID, 11.0, 7.5, a.calendar, ICON - 6.0);
            ui.small(&d.day().to_string(), MID, 28.0, 16.0, th.text, ICON - 6.0);
        }
        "tasks" => {
            let (done, all) = cx.tasks.count(cx.time);
            two(ui, Icon::Check, a.tasks, &(all - done).to_string());
        }
        "mic" => match cx.control.sound.state.mic {
            Some(true) => {
                sign(ui, Icon::Mic, a.calendar);
                ui.p.polyline(&[(MID - 11.0, MID - 11.0), (MID + 11.0, MID + 11.0)], 2.4, a.calendar, 1.0);
            }
            on => sign(ui, Icon::Mic, if on.is_some() { th.text } else { th.dim }),
        },
        "pomodoro" => match timer(cx) {
            Some((v, min)) => {
                ui.ring(MID, MID, RING, 3.5, v, a.focus);
                if cx.timer.paused() {
                    ui.p.icon(Icon::Pause, MID - 7.0, MID - 7.0, 14.0, th.text, 1.0);
                } else {
                    ui.small(&min.to_string(), MID, MID, 11.0, th.text, 24.0);
                }
            }
            None => sign(ui, Icon::Watch, a.focus),
        },
        "water" => {
            let v = cx.water.part(cx.time);
            ui.ring(MID, MID, RING, 3.5, v, a.water);
            ui.p.icon(Icon::Drop, MID - 8.0, MID - 8.0, 16.0, a.water, 1.0);
        }
        "sun" => match sun::here(cx) {
            Some(s) => {
                sun::way(ui, (MID, 31.0, 16.0), 2.6, sun::part(s, cx.time));
                ui.p.round_rect(5.0, 35.0, ICON - 10.0, 1.6, 0.8, th.dim, 1.0);
            }
            None => sign(ui, Icon::Sun, th.dim),
        },
        _ => {}
    }
}

/// With hands, as it is here.
fn clock(ui: &mut Ui<Action>, time: f64, mid: f32) {
    let (th, a) = (*ui.theme, ui.theme.accents);
    ui.p.circle(mid, mid, 19.0, th.text, 0.1);
    for i in 0..12 {
        let (sin, cos) = (i as f32 * 30.0).to_radians().sin_cos();
        ui.p.circle(mid + 16.0 * sin, mid - 16.0 * cos, if i % 3 == 0 { 1.1 } else { 0.6 }, th.dim, 1.0);
    }
    let Some(d) = days::local(time) else { return };
    let (h, m, s) = (d.hour() as f32, d.minute() as f32, d.second() as f32);
    let mut hand = |turn: f32, from: f32, to: f32, width: f32, c| {
        let (sin, cos) = (turn * std::f32::consts::TAU).sin_cos();
        ui.p.polyline(&[(mid + from * sin, mid - from * cos), (mid + to * sin, mid - to * cos)], width, c, 1.0);
    };
    hand((h % 12.0 + m / 60.0) / 12.0, 0.0, 8.5, 2.6, th.text);
    hand((m + s / 60.0) / 60.0, 0.0, 13.0, 2.0, th.text);
    hand(s / 60.0, -3.5, 14.5, 1.0, a.calendar);
    ui.p.circle(mid, mid, 1.8, a.calendar, 1.0);
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;
    use crate::i18n::{self, Lang};
    use crate::widgets::tests::busy;

    const TIME: f64 = 1_798_230_600.0;

    #[test]
    fn known_by_their_pins() {
        for m in ALL {
            assert_eq!(of(&m.pin()).map(|o| o.key), Some(m.key));
            assert!(is_module(&m.pin()) && !m.name().is_empty());
            assert_eq!(m.card().map(|(_, s)| (s.points().0 as f32, s.points().1 as f32)), m.card_size(), "{}", m.key);
            if let Some(Card::Widget(k, s)) = m.card {
                assert!(widgets::kind(k).is_some_and(|k| k.sizes.contains(&s)), "{k}");
            }
        }
        assert!(is_module("module:of tomorrow") && of("module:of tomorrow").is_none() && !is_module("firefox"));
    }

    /// Each one, with and without something to show, in each theme and language.
    #[test]
    fn nothing_is_cut_off() {
        let (now, mut text) = (Instant::now(), TextEngine::new());
        for l in Lang::ALL {
            i18n::choose(l.code());
            for cx in [busy(now, TIME), Cx::new(now, TIME)] {
                for m in ALL {
                    let one = picture(m, &cx, &Theme::dark(), &mut text, 74).unwrap();
                    assert!(text.cut.is_empty(), "{} {}: {:?}", l.code(), m.key, text.cut);
                    let other = picture(m, &cx, &Theme::light(), &mut text, 74).unwrap();
                    assert!(one != other, "{}: the same in both themes", m.key);
                }
            }
        }
        i18n::choose("en");
    }

    #[test]
    fn the_sun_card_is_not_cut_off() {
        let (now, mut text) = (Instant::now(), TextEngine::new());
        for l in Lang::ALL {
            i18n::choose(l.code());
            let mut cx = busy(now, TIME);
            for lat in [None, Some(78.0)] {
                if let (Some(lat), Some(mut p)) = (lat, cx.places.home().cloned()) {
                    p.lat = lat;
                    cx.places.set_home(now, p);
                }
                for cx in [&cx, &Cx::new(now, TIME)] {
                    let mut pm = Pixmap::new(160, 160).unwrap();
                    let r = crate::ui::Rect::new(0.0, 0.0, 160.0, 160.0);
                    widgets::draw(&mut Painter::new(pm.as_mut(), 1.0, &mut text), &Theme::dark(), cx, &mut sun::Card, r, Size::Small, None, false, None);
                    assert!(text.cut.is_empty(), "{}: {:?}", l.code(), text.cut);
                }
            }
        }
        i18n::choose("en");
    }

    #[test]
    fn drawn_again_only_when_it_is_different() {
        let now = Instant::now();
        let mut cx = busy(now, TIME);
        let all = |cx: &Cx| ALL.iter().map(|m| m.looks(cx)).collect::<Vec<_>>();
        let changed = |a: &[String], b: &[String]| ALL.iter().zip(a.iter().zip(b)).filter(|(_, (a, b))| a != b).map(|(m, _)| m.key).collect::<Vec<_>>();
        let before = all(&cx);
        cx.time += 0.4;
        assert!(changed(&before, &all(&cx)).is_empty());
        cx.time += 0.6;
        assert_eq!(changed(&before, &all(&cx)), ["clock"]);
        cx.time -= 1.0;
        cx.water.drink(now, cx.time);
        cx.battery = Some((0.3, false));
        cx.control.sound.state.mic = Some(true);
        assert_eq!(changed(&before, &all(&cx)), ["battery", "mic", "water"]);
    }

    #[test]
    fn what_a_click_does() {
        let mut cx = Cx::new(Instant::now(), TIME);
        let tap = |cx: &Cx, k: &str| of(&format!("{MARK}{k}")).unwrap().tap(cx);
        assert_eq!(tap(&cx, "mic"), None, "there is none");
        cx.control.sound.state.mic = Some(true);
        assert_eq!(tap(&cx, "mic"), Some(Action::Near(Step::Sound(sound::Do::MuteMic(false)))));
        assert_eq!(tap(&cx, "pomodoro"), Some(Action::StartPomodoro));
        cx.timer.start_pomodoro(cx.now, "");
        assert_eq!(tap(&cx, "pomodoro"), Some(Action::PauseTimer));
    }
}
