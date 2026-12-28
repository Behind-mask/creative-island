//! Widgets in the Dock (here they are called modules): live tiles between its icons. Here is what they
//! are and how the small ones look; the wide ones are in `tile.rs`. `app/dock.rs` draws them anew when
//! they change.
//!
//! A new one is a line in `ALL`, a face in `face` and what it depends on in `looks`; a wide one also
//! has these in `tile.rs`.

pub mod currency;
pub mod memo;
pub mod notes;
pub mod picker;
pub mod repeat;
pub mod sun;
pub mod tile;
pub mod tools;
pub mod wallpaper;

use chrono::{Datelike, Timelike};
use tiny_skia::Pixmap;

use super::layout::ICON;
use crate::control::sound;
use crate::days;
use crate::draw::{Icon, Painter, TextEngine};
use crate::i18n::{t, tn};
use crate::model::MediaInfo;
use crate::pages::{clock_time, control::Step, weather::sky, Action, Cx, PageId};
use crate::prayer;
use crate::shell::Program;
use crate::ui::theme::{Style, Theme};
use crate::ui::access::Said;
use crate::ui::{Hit, Is, Rect, Ui};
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
    /// One of the tools, in this size.
    Tool(Size, fn() -> Box<dyn Widget>),
}

const M: Size = Size::Medium;
const L: Size = Size::Large;

pub const ALL: &[Module] = &[
    Module { key: "clock", title: "widget.clock", page: None, card: Some(Card::Widget("clock", M)) },
    Module { key: "music", title: "page.music", page: Some(PageId::Music), card: Some(Card::Widget("music", M)) },
    Module { key: "weather", title: "page.weather", page: Some(PageId::Weather), card: Some(Card::Widget("weather", M)) },
    Module { key: "battery", title: "home.battery", page: None, card: Some(Card::Widget("battery", Size::Small)) },
    Module { key: "system", title: "home.computer", page: None, card: Some(Card::Widget("system", M)) },
    Module { key: "prayer", title: "page.prayer", page: Some(PageId::Prayer), card: Some(Card::Widget("prayer", M)) },
    Module { key: "agenda", title: "widget.agenda", page: Some(PageId::Calendar), card: Some(Card::Widget("agenda", M)) },
    Module { key: "tasks", title: "page.tasks", page: Some(PageId::Tasks), card: Some(Card::Widget("tasks", M)) },
    Module { key: "mic", title: "control.mic", page: None, card: None },
    Module { key: "pomodoro", title: "pomodoro", page: Some(PageId::Focus), card: None },
    Module { key: "water", title: "page.water", page: Some(PageId::Water), card: Some(Card::Widget("water", M)) },
    Module { key: "sun", title: "dock.sun", page: None, card: Some(Card::Sun) },
    Module { key: "picker", title: "tool.picker", page: None, card: Some(Card::Tool(M, || Box::new(picker::Card))) },
    Module { key: "currency", title: "tool.currency", page: None, card: Some(Card::Tool(L, || Box::new(currency::Card))) },
    Module { key: "memo", title: "tool.memo", page: None, card: Some(Card::Tool(M, || Box::<memo::Card>::default())) },
    Module { key: "repeat", title: "tool.repeat", page: None, card: Some(Card::Tool(M, || Box::new(repeat::Card))) },
    Module { key: "notes", title: "widget.notes", page: None, card: Some(Card::Tool(L, || Box::new(notes::Card))) },
    Module { key: "wallpaper", title: "tool.wallpaper", page: None, card: Some(Card::Tool(L, || Box::new(wallpaper::Card))) },
];

/// Whether this pin is a module, also one of a newer version.
pub fn is_module(pin: &str) -> bool {
    pin.starts_with(MARK)
}

/// The module of a pin.
pub fn of(pin: &str) -> Option<&'static Module> {
    named(pin.strip_prefix(MARK)?)
}

pub fn named(key: &str) -> Option<&'static Module> {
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
            Card::Tool(s, _) => s,
        }.points();
        Some((s.0 as f32, s.1 as f32))
    }

    /// What draws its card.
    pub fn card(&self) -> Option<(Box<dyn Widget>, Size)> {
        match self.card? {
            Card::Widget(key, size) => Some(((widgets::kind(key)?.make)(), size)),
            Card::Sun => Some((Box::new(sun::Card), Size::Small)),
            Card::Tool(s, make) => Some((make(), s)),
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
            "currency" => cx.ask_rates(),
            _ => {}
        }
    }

    /// How wide it is in the Dock; `lies`: that has room for wide ones.
    pub fn wide(&self, lies: bool) -> f32 {
        if lies { tile::width(self.key) } else { tile::HIGH }
    }

    /// Something that is different when its face has to be drawn again.
    pub fn looks(&self, cx: &Cx, lies: bool) -> String {
        if lies && tile::is_wide(self.key) {
            return tile::looks(self, cx);
        }
        let (city, tools) = (cx.places.home(), cx.tools.saved());
        match self.key {
            "clock" => crate::pages::clock_time(cx.time),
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
            "picker" => format!("{:?}", tools.colours.first()),
            "currency" => format!("{:?}", currency::face(cx)),
            "memo" => format!("{:?}", cx.tools.memo.since.map(|s| (cx.time - s).floor())),
            "repeat" => format!("{:?}", tools.repeat.left(cx.time).map(|l| ((l / 60.0).ceil(), tools.repeat.part(cx.time).map(hundred)))),
            "notes" => format!("{}", tools.notes.len()),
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

/// How it looks in the Dock, and what can be clicked on it (points of the Dock, from its corner).
pub struct Face {
    pub picture: Pixmap,
    pub hits: Vec<Hit<Action>>,
    /// In words, for screen readers: what is written on it (pixels), what else it shows, and what kind
    /// of control it is.
    pub said: Vec<Said>,
    pub about: String,
    pub is: Is,
}

/// `scale`: how many pixels are in a point of the Dock. `pointer`: where that is on it.
pub fn picture(m: &Module, cx: &Cx, th: &Theme, text: &mut TextEngine, scale: f32, lies: bool, pointer: Option<(f32, f32)>) -> Option<Face> {
    let wide = m.wide(lies);
    text.said = Some(Vec::new());
    let th = &tile::dressed(m, cx, th);
    let mut picture = Pixmap::new((wide * scale).round().max(1.0) as u32, (tile::HIGH * scale).round().max(1.0) as u32)?;
    let hits = if lies && tile::is_wide(m.key) {
        let mut p = Painter::new(picture.as_mut(), scale, text);
        let mut ui = Ui::new(&mut p, th, 1.0, pointer);
        tile::draw(m, &mut ui, cx);
        ui.hits
    } else {
        // (these are drawn on a square as large as an icon)
        let k = tile::HIGH / ICON;
        let mut p = Painter::new(picture.as_mut(), scale * k, text);
        face(m, &mut Ui::new(&mut p, th, 1.0, None), cx);
        Vec::new()
    };
    // (a microphone is on when it is not muted)
    let is = if m.key == "mic" { cx.control.sound.state.mic.map_or(Is::Button, |muted| Is::Switch(!muted)) } else { Is::Button };
    Some(Face { picture, hits, said: text.said.take().unwrap_or_default(), about: about(m, cx), is })
}

/// What its face shows without words.
fn about(m: &Module, cx: &Cx) -> String {
    match m.key {
        "clock" => clock_time(cx.time),
        "music" => cx.media.as_ref().map_or(t("music.none").into(), |m| [m.title.as_str(), m.artist.as_str()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", ")),
        "battery" => cx.battery.map_or(String::new(), widgets::look::charged),
        "system" => [("CPU", cx.load.processor), ("RAM", cx.load.memory)].into_iter().filter(|(_, v)| v.is_some()).map(|(n, v)| format!("{n} {}", widgets::look::percent(v))).collect::<Vec<_>>().join(", "),
        "water" => cx.water.litres(cx.water.today(cx.time)),
        "pomodoro" => match timer(cx) {
            Some((_, min)) if cx.timer.paused() => format!("{}, {}", tn("minutes", min.max(0) as u64), t("timer.paused")),
            Some((_, min)) => tn("minutes", min.max(0) as u64),
            None => String::new(),
        },
        _ => String::new(),
    }
}

/// On a square of `ICON` points.
fn face(m: &Module, ui: &mut Ui<Action>, cx: &Cx) {
    const MID: f32 = ICON / 2.0;
    const RING: f32 = 17.0;
    let (th, a, matte) = (*ui.theme, ui.theme.accents, ui.theme.style == Style::Matte);
    let round = tile::ROUND * ICON / tile::HIGH;
    tile::back(ui.p, &th, Rect::new(0.0, 0.0, ICON, ICON), round);
    let sign = |ui: &mut Ui<Action>, icon, c| ui.p.icon(icon, MID - 11.0, MID - 11.0, 22.0, c, 1.0);
    // a sign above, and a few letters below it
    let two = |ui: &mut Ui<Action>, icon, c, s: &str| {
        ui.p.icon(icon, MID - 8.0, 6.0, 16.0, c, 1.0);
        ui.small(s, MID, 32.0, 9.5, th.text, ICON - 5.0);
    };
    match m.key {
        "clock" => clock(ui, cx.time, MID),
        "music" => match &cx.media {
            Some(MediaInfo { art: Some(art), playing, .. }) => {
                ui.p.image(art, 0.0, 0.0, ICON, round, 1.0);
                if !playing {
                    ui.p.round_rect(0.0, 0.0, ICON, ICON, round, (0.0, 0.0, 0.0), 0.45);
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
            Some(b) => charge(ui, (MID, RING), b),
            None => sign(ui, Icon::Battery(false), th.dim),
        },
        "system" => {
            let all = [cx.load.processor, cx.load.memory].map(|v| v.unwrap_or(0.0));
            if matte {
                tile::meter(ui, Rect::new(8.5, 12.5, ICON - 17.0, 8.0), all[0], a.control);
                tile::meter(ui, Rect::new(8.5, 25.5, ICON - 17.0, 8.0), all[1], th.text);
            } else {
                ui.ring(MID, MID, RING - 1.0, 4.2, all[0], a.control);
                ui.ring(MID, MID, RING - 6.5, 4.2, all[1], th.text);
            }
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
            ui.small(t(&format!("weekday.{}", d.weekday().num_days_from_monday())), MID, 11.0, 7.5, tile::red(&th), ICON - 6.0);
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
                ui.ring(MID, MID, RING - 1.0, 4.2, v, a.focus);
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
            if matte {
                ui.p.icon(Icon::Drop, MID - 8.0, 8.0, 16.0, a.water, 1.0);
                tile::meter(ui, Rect::new(8.5, 30.0, ICON - 17.0, 7.0), v, a.water);
            } else {
                ui.ring(MID, MID, RING - 1.0, 4.2, v, a.water);
                ui.p.icon(Icon::Drop, MID - 8.0, MID - 8.0, 16.0, a.water, 1.0);
            }
        }
        "picker" => {
            if let Some(c) = cx.tools.saved().colours.first() {
                ui.p.circle(MID, MID, RING, picker::rgb(*c), 1.0);
                ui.p.frame(MID - RING, MID - RING, 2.0 * RING, 2.0 * RING, RING, 1.5, th.text, 0.35);
                // (what can be seen on it)
                let bright = 0.3 * c[0] as f32 + 0.59 * c[1] as f32 + 0.11 * c[2] as f32 > 140.0;
                ui.p.icon(Icon::Dropper, MID - 8.0, MID - 8.0, 16.0, if bright { (0.0, 0.0, 0.0) } else { (1.0, 1.0, 1.0) }, 1.0);
            } else {
                sign(ui, Icon::Dropper, a.music);
            }
        }
        "currency" => {
            let (from, to) = currency::face(cx);
            ui.small(&from, MID, 9.5, 8.5, th.dim, ICON - 6.0);
            ui.p.icon(Icon::Exchange, MID - 6.0, MID - 6.0, 12.0, a.income, 1.0);
            ui.small(&to, MID, 36.0, 8.5, th.text, ICON - 6.0);
        }
        "memo" => match cx.tools.memo.since {
            Some(s) => {
                ui.p.circle(MID, 15.0, 7.0, a.calendar, 1.0);
                ui.small(&crate::draw::mmss((cx.time - s).max(0.0).floor()), MID, 33.0, 9.5, th.text, ICON - 5.0);
            }
            None => sign(ui, Icon::Tape, tile::red(&th)),
        },
        "repeat" => {
            let s = &cx.tools.saved().repeat;
            match (s.left(cx.time), s.part(cx.time)) {
                (Some(left), Some(v)) => {
                    ui.ring(MID, MID, RING - 1.0, 4.2, v, a.focus);
                    ui.small(&((left / 60.0).ceil() as i32).to_string(), MID, MID, 11.0, th.text, 24.0);
                }
                _ => sign(ui, Icon::Again, a.focus),
            }
        }
        "notes" => match cx.tools.saved().notes.len() {
            0 => sign(ui, Icon::Pen, a.shelf),
            n => two(ui, Icon::Pen, a.shelf, &n.to_string()),
        },
        "wallpaper" => sign(ui, Icon::Picture, a.control),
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

/// A battery: how much is in it, and a small bolt while it is charging.
fn charge(ui: &mut Ui<Action>, (mid, ring): (f32, f32), b: (f32, bool)) {
    let th = *ui.theme;
    let c = if tile::low(b) { th.accents.calendar } else { th.accents.tasks };
    let mut y = mid;
    match th.style {
        Style::Matte => {
            y = 16.0;
            tile::meter(ui, Rect::new(8.5, 29.0, ICON - 17.0, 8.0), b.0, c);
        }
        Style::Glass | Style::Gradient => ui.ring(mid, mid, ring - 1.0, 4.2, b.0, c),
        // (the block itself is as full as the battery: what is not is darker)
        Style::Colour => {
            let round = tile::ROUND * ICON / tile::HIGH;
            let empty = ICON * (1.0 - b.0.clamp(0.0, 1.0));
            ui.p.push_clip(0.0, 0.0, ICON, ICON, round);
            ui.p.round_rect(0.0, 0.0, ICON, empty, 0.0, (0.0, 0.0, 0.0), 0.34);
            ui.p.pop_clip();
        }
    }
    let s = hundred(b.0).to_string();
    let size = if th.style.is_clear() { 11.5 } else { 15.0 };
    let (w, bolt) = (ui.p.text_width(&s, size, false), if b.1 { size * 0.5 } else { 0.0 });
    let x = mid - (w + bolt) / 2.0;
    ui.label(&s, x, y, size, false, th.text, None, crate::draw::Align::Left);
    if b.1 {
        let (x, k) = (x + w + size * 0.08, size * 0.05);
        ui.p.polygon(&[(6.0, -8.0), (0.0, 1.5), (3.6, 1.5), (2.4, 8.0), (8.4, -2.0), (4.8, -2.0)].map(|(px, py)| (x + px * k, y + py * k)), c, 1.0);
    }
}

/// With hands, as it is here.
fn clock(ui: &mut Ui<Action>, time: f64, mid: f32) {
    let (th, a) = (*ui.theme, ui.theme.accents);
    for i in 0..12 {
        let (sin, cos) = (i as f32 * 30.0).to_radians().sin_cos();
        ui.p.circle(mid + 16.0 * sin, mid - 16.0 * cos, if i % 3 == 0 { 1.1 } else { 0.6 }, th.dim, 1.0);
    }
    let Some(d) = days::local(time) else { return };
    let (h, m) = (d.hour() as f32, d.minute() as f32);
    let mut hand = |turn: f32, from: f32, to: f32, width: f32, c| {
        let (sin, cos) = (turn * std::f32::consts::TAU).sin_cos();
        ui.p.polyline(&[(mid + from * sin, mid - from * cos), (mid + to * sin, mid - to * cos)], width, c, 1.0);
    };
    hand((h % 12.0 + m / 60.0) / 12.0, 0.0, 8.5, 2.6, th.text);
    hand(m / 60.0, 0.0, 13.0, 2.0, th.text);
    ui.p.circle(mid, mid, 1.8, a.calendar, 1.0);
}

#[cfg(test)]
pub mod tests {
    use std::time::Instant;

    use super::*;
    use crate::i18n::{self, Lang};
    use crate::ui::theme;
    use crate::widgets::menu::contrast;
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

    /// Something in each of the tools.
    pub fn fill(cx: &mut Cx) {
        let now = cx.now;
        for c in [[250, 250, 240], [31, 107, 255], [200, 40, 90], [20, 160, 90], [240, 180, 20], [90, 60, 200], [232, 116, 59]] {
            picker::keep(&mut cx.tools, now, c);
        }
        currency::answer(&mut cx.tools, now, cx.time, Ok(currency::tests::rates()));
        cx.tools.change(now, |s| {
            (s.currency.from, s.currency.to, s.currency.amount) = ("EUR".into(), "IDR".into(), "123456789.55".into());
            s.repeat.minutes = 180;
            s.notes = (1..=12).map(|id| notes::Note { id, text: format!("Note {id}: call the dentist\n\nMilk, bread, apples and something for the evening, when everyone comes over") }).collect();
        });
        cx.tools.memo.all = (0..3).map(|i| memo::Memo { path: "a.wav".into(), made: cx.time - 80_000.0 * i as f64, seconds: 65.0 + 3000.0 * i as f64 }).collect();
        let all: Vec<std::path::PathBuf> = (0..200).map(|i| format!("/{i:03}.jpg").into()).collect();
        for (i, p) in all.iter().take(8).enumerate() {
            let mut pm = Pixmap::new(wallpaper::THUMB.0, wallpaper::THUMB.1).unwrap();
            pm.fill(tiny_skia::Color::from_rgba8(30 * i as u8, 120, 220 - 20 * i as u8, 255));
            cx.tools.wallpaper.thumbs.insert(p.clone(), (i != 5).then(|| std::sync::Arc::new(pm)));
        }
        cx.tools.change(now, |s| s.wallpaper.now = Some(all[1].clone()));
        cx.tools.wallpaper.found(all, None);
        cx.tools.asks.clear();
    }

    /// Each one, with and without something to show, in each theme and language.
    #[test]
    fn nothing_is_cut_off() {
        let (now, mut text, mut wrong) = (Instant::now(), TextEngine::new(), Vec::new());
        for l in Lang::ALL {
            i18n::choose(l.code());
            for cx in [tools_in_use(now), Cx::new(now, TIME)] {
                for m in ALL {
                    for lies in [true, false] {
                        text.cut.retain(|c| !["Stand-up", "Finish the", "Sunset", "Note 1", "Band", "Buy milk", "Reply"].iter().any(|t| c.starts_with(t)));
                        let mut before: Vec<Pixmap> = Vec::new();
                        for (name, th) in theme::all() {
                            let one = picture(m, &cx, &th, &mut text, 1.3, lies, None).unwrap();
                            text.cut.retain(|c| !["Stand-up", "Finish the", "Sunset", "Note 1", "Band", "Buy milk", "Reply"].iter().any(|t| c.starts_with(t)));
                            if !text.cut.is_empty() {
                                wrong.push(format!("{} {} {name}: {:?}", l.code(), m.key, std::mem::take(&mut text.cut)));
                            }
                            // (a block, and a cover, are the same in the dark and in the light; in the gradient theme only
                            // the plate below the tile is another)
                            assert!(th.blocks.is_some() || th.key() == (Style::Gradient, false) || !lies && m.key == "music" || !before.contains(&one.picture), "{}: {name} is as another theme", m.key);
                            assert!(one.hits.iter().all(|h| h.rect.x >= 0.0 && h.rect.y >= 0.0 && h.rect.x + h.rect.w <= m.wide(lies) && h.rect.y + h.rect.h <= tile::HIGH), "{}", m.key);
                            before.push(one.picture);
                        }
                    }
                }
            }
        }
        i18n::choose("en");
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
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

    /// Each tool's card: with nothing, with a lot, and what it says while it does something.
    #[test]
    fn the_tools_are_not_cut_off() {
        use tools::Do;
        let (now, mut text) = (Instant::now(), TextEngine::new());
        for l in Lang::ALL {
            i18n::choose(l.code());
            let mut doing = tools_in_use(now);
            for d in [Do::Repeat(repeat::Do::Start), Do::Notes(notes::Do::Delete), Do::Currency(currency::Do::Choose(true))] {
                doing.tools.act(now, TIME, &d);
            }
            doing.tools.act(now, TIME - 60.0, &Do::Memo(memo::Do::Play("a.wav".into())));
            doing.tools.memo.since = Some(TIME - 4000.0);
            for cx in [Cx::new(now, TIME), tools_in_use(now), doing] {
                for m in ALL {
                    let Some(Card::Tool(size, make)) = m.card else { continue };
                    let (w, h) = m.card_size().unwrap();
                    let mut pm = Pixmap::new(w as u32, h as u32).unwrap();
                    let r = crate::ui::Rect::new(0.0, 0.0, w, h);
                    let hits = widgets::draw(&mut Painter::new(pm.as_mut(), 1.0, &mut text), &Theme::dark(), &cx, make().as_mut(), r, size, None, false, None);
                    assert!(text.cut.is_empty(), "{} {}: {:?}", l.code(), m.key, text.cut);
                    assert!(hits.iter().all(|h| h.rect.x >= 0.0 && h.rect.y >= 0.0 && h.rect.x + h.rect.w <= w && h.rect.y + h.rect.h <= h_of(size)), "{}", m.key);
                }
            }
        }
        i18n::choose("en");
    }

    fn h_of(s: Size) -> f32 {
        s.points().1 as f32
    }

    fn tools_in_use(now: Instant) -> Cx {
        let mut cx = busy(now, TIME);
        fill(&mut cx);
        cx
    }

    /// On every tile, in each theme; on glass over a white and a black wallpaper.
    #[test]
    fn every_tile_can_be_read() {
        let now = Instant::now();
        let mut busy = tools_in_use(now);
        busy.tools.memo.since = Some(TIME - 4.0);
        busy.control.sound.state.mic = Some(true);
        busy.tools.act(now, TIME, &tools::Do::Repeat(repeat::Do::Start));
        let mut low = Cx::new(now, TIME);
        low.battery = Some((0.1, false));
        for (name, th) in theme::all() {
            for (cx, m) in [&busy, &low].into_iter().flat_map(|cx| ALL.iter().map(move |m| (cx, m))) {
                let on = tile::dressed(m, cx, &th);
                let under = if th.style.is_clear() {
                    let ((over, share), (c, a)) = (crate::glass::tint(&th), tile::surface(&th));
                    let paper = |v: f32| tile::mix(tile::mix((v, v, v), over, share), c, a);
                    vec![paper(0.0), paper(1.0), tile::mix(th.bg_top, c, a), tile::mix(th.bg_bottom, c, a)]
                } else {
                    vec![on.bg_top]
                };
                let a = on.accents;
                for under in under {
                    for (what, c) in [("text", on.text), ("dim", on.dim), ("calendar", a.calendar), ("prayer", a.prayer), ("tasks", a.tasks), ("water", a.water), ("focus", a.focus), ("control", a.control), ("income", a.income), ("shelf", a.shelf), ("music", a.music)] {
                        // (red is only a sign on glass, no letters: for what warns)
                        let least = if th.style.is_clear() && what == "calendar" { 3.0 } else { 4.5 };
                        assert!(contrast(c, under) >= least, "{name} {}: {what} {}", m.key, contrast(c, under));
                    }
                    assert!(contrast(on.text, on.control) >= 4.5 && contrast(on.text, on.control_hover) >= 4.5, "{name} {}: a key", m.key);
                }
            }
        }
    }

    #[test]
    fn drawn_again_only_when_it_is_different() {
        let now = Instant::now();
        let mut cx = busy(now, TIME);
        let all = |cx: &Cx| ALL.iter().map(|m| m.looks(cx, true)).collect::<Vec<_>>();
        let changed = |a: &[String], b: &[String]| ALL.iter().zip(a.iter().zip(b)).filter(|(_, (a, b))| a != b).map(|(m, _)| m.key).collect::<Vec<_>>();
        let before = all(&cx);
        cx.time += 0.4;
        assert!(changed(&before, &all(&cx)).is_empty());
        cx.time += 59.6;
        assert_eq!(changed(&before, &all(&cx)), ["clock"]);
        cx.time -= 60.0;
        cx.water.drink(now, cx.time);
        cx.battery = Some((0.3, false));
        cx.control.sound.state.mic = Some(true);
        assert_eq!(changed(&before, &all(&cx)), ["battery", "mic", "water"]);
        (cx.load.processor, cx.load.memory) = (Some(0.99), Some(0.01));
        assert!(changed(&before, &all(&cx)).contains(&"system"));
    }

    /// Whatever is different on one is a reason to draw it again: each looks another way with
    /// something to show than without.
    #[test]
    fn what_is_seen_is_told() {
        let (now, mut text) = (Instant::now(), TextEngine::new());
        let (full, empty) = (tools_in_use(now), Cx::new(now, TIME));
        for m in ALL {
            for lies in [true, false] {
                let mut look = |cx: &Cx| picture(m, cx, &Theme::dark(), &mut text, 1.0, lies, None).unwrap().picture;
                assert!(look(&full) == look(&empty) || m.looks(&full, lies) != m.looks(&empty, lies), "{} {lies}", m.key);
            }
        }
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
