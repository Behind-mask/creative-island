//! Control Center. First the overview: Wi-Fi and Bluetooth with what they are connected to,
//! airplane mode, locking and sleeping, and a tall slider for each screen and the volume.
//! Behind Wi-Fi and Bluetooth is a list each: what is connected, what is known, what is new.
//! Behind the volume are the outputs and the volume of each program.

mod bluetooth;
mod list;
mod sound;
mod wifi;

use std::time::Duration;

use super::{Action, Cx, Outcome, Page, PageId};
use crate::control::radio::Kind;
use crate::control::sound as audio;
use crate::control::wifi::Ssid;
use crate::control::{Do, Near};
use crate::draw::{Align, Icon, Rgb};
use crate::i18n::{t, tf};
use crate::sys::Panel;
use crate::ui::textfield::TextField;
use crate::ui::{Axis, Rect, Ui};

const OVERVIEW: (f32, f32) = (690.0, 300.0);
const DETAILS: (f32, f32) = (690.0, 392.0);
const GAP: f32 = 10.0;
/// The lower row of the overview.
const SMALL_H: f32 = 78.0;
/// A small tile of its own is no narrower.
const ALONE: f32 = 70.0;
const HEAD: f32 = 46.0;
/// More screens than this have no room side by side.
const SCREENS: usize = 3;
/// The room a field takes below its row.
const FORM: f32 = 46.0;
const SPIN: Duration = Duration::from_millis(16);

/// What a click in the lists does.
#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    Open(Kind),
    Back,
    /// Search again.
    Again,
    Network(Ssid),
    /// Try the password that was typed.
    Join,
    /// Show the password, or hide it.
    See(bool),
    Cancel,
    /// Disconnect from the Wi-Fi network.
    Leave,
    /// Connect, disconnect or pair it, whatever it offers.
    Device(String),
    /// The answer to a question while pairing.
    Say(bool),
    Panel(Panel),
    /// The outputs and the programs' volumes.
    OpenSound,
    Sound(audio::Do),
}

/// Nothing to list: why, and what can be done about it.
struct Blank {
    icon: Icon,
    title: &'static str,
    text: String,
    button: Option<(&'static str, Step)>,
}

#[derive(Default)]
pub struct Control {
    /// This would cut the connection: waiting for a yes.
    sure: Option<Do>,
    scroll: list::Scroll,
    form: Option<wifi::Form>,
    /// The device that asks for a code, and the field for that.
    asked: Option<String>,
    code: Option<TextField>,
    /// What moves by itself: the middles of the rings, and the field with the caret.
    spins: Vec<(f32, f32)>,
    typing: Option<Rect>,
    /// It said "Searching…" then.
    searching: bool,
}

/// Wi-Fi or Bluetooth: its own words and pictures.
struct Side {
    kind: Kind,
    icon: Icon,
    name: &'static str,
    on: bool,
    switch: Do,
    /// What it is connected to.
    sub: String,
    list: bool,
}

fn side(cx: &Cx, kind: Kind) -> Option<Side> {
    let s = &cx.control.state;
    let (on, name) = match kind {
        Kind::Wifi => (s.radios.wifi?, "control.wifi"),
        Kind::Bluetooth => (s.radios.bluetooth?, "control.bluetooth"),
    };
    let used = match (kind, s.devices.as_slice()) {
        (Kind::Wifi, _) if s.network.is_none() && cx.control.wifi.joining.is_some() => Some(t("control.connecting").to_string()),
        (Kind::Wifi, _) => s.network.clone(),
        (_, []) => None,
        (_, [one]) => Some(one.clone()),
        (_, [one, more @ ..]) => Some(tf("bluetooth.more", &[("name", one), ("n", &more.len().to_string())])),
    };
    let list = match kind {
        Kind::Wifi => s.lists.wifi,
        Kind::Bluetooth => s.lists.bluetooth,
    };
    Some(Side {
        kind,
        icon: if kind == Kind::Wifi { Icon::Wifi(on) } else { Icon::Bluetooth },
        name: t(name),
        on,
        switch: if kind == Kind::Wifi { Do::Wifi(!on) } else { Do::Bluetooth(!on) },
        sub: match used {
            _ if !on => t("control.off").into(),
            Some(u) => u,
            None if list => t("control.not_connected").into(),
            None => t("control.on").into(),
        },
        list,
    })
}

fn searching(cx: &Cx, kind: Kind) -> bool {
    let c = &cx.control;
    match kind {
        Kind::Wifi => c.wifi.searching(cx.now),
        Kind::Bluetooth => c.bluetooth.searching || c.bluetooth.list.is_none(),
    }
}

/// A slider of the overview.
struct Level {
    icon: Icon,
    name: String,
    /// Only where the pictures don't tell the sliders apart.
    named: bool,
    value: f32,
    /// None: the volume.
    screen: Option<u32>,
    /// What a click on its picture does.
    tap: Option<(&'static str, Action)>,
    /// There is a list behind it.
    more: bool,
}

fn levels(cx: &Cx) -> Vec<Level> {
    let several = cx.control.state.screens.len() > 1;
    let screens = cx.control.state.screens.iter().take(SCREENS).enumerate().map(|(i, s)| Level {
        icon: Icon::Sun,
        name: match (s.built_in, s.name.as_str()) {
            (true, _) => t("control.brightness").to_string(),
            (false, "") => tf("control.screen", &[("n", &(i + 1).to_string())]),
            (false, name) => name.to_string(),
        },
        named: several,
        value: s.level,
        screen: Some(s.id),
        tap: None,
        more: false,
    });
    let volume = cx.volume.map(|(level, muted)| Level {
        icon: Icon::speaker(level as f64 * 100.0, muted),
        name: t("music.volume").to_string(),
        named: false,
        value: if muted { 0.0 } else { level },
        screen: None,
        tap: Some((t(if muted { "music.unmute" } else { "music.mute" }), Action::Mute(!muted))),
        more: !cx.control.sound.state.outputs.is_empty(),
    });
    screens.chain(volume).collect()
}

fn percent(v: f32) -> String {
    tf("percent", &[("n", &(v * 100.0).round().to_string())])
}

/// A tall slider whose filling is the value. What is written on it is dark on the filling and
/// light on the rest, also where the edge runs through it.
fn draw_level(ui: &mut Ui<Action>, r: Rect, l: &Level) {
    const ROUND: f32 = 26.0;
    let th = *ui.theme;
    let v = l.value.clamp(0.0, 1.0);
    let words = |ui: &mut Ui<Action>, fg: Rgb| {
        let cx = r.x + r.w / 2.0;
        if l.more {
            // the arrow beside it, both in the middle together
            let (n, arrow) = (percent(v), 11.0);
            let w = ui.p.text_width(&n, 11.5, false);
            let x = cx - (w + 3.0 + arrow) / 2.0;
            ui.label(&n, x, r.y + 22.0, 11.5, false, fg, None, Align::Left);
            ui.p.icon(Icon::ChevronRight, x + w + 3.0, r.y + 22.0 - arrow / 2.0, arrow, fg, ui.a);
        } else {
            ui.small(&percent(v), cx, r.y + 22.0, 11.5, fg, r.w - 12.0);
        }
        if l.named {
            let size = (8.0 * (r.w - 13.0) / ui.p.text_width(&l.name, 8.0, false).max(1.0)).clamp(6.5, 8.0);
            // (a monitor's own name may be cut off: it is not ours to shorten)
            ui.label(&l.name, cx, r.y + 40.0, size, false, fg, Some(r.w - 12.0), Align::Center);
        }
        ui.p.icon(l.icon, cx - 11.0, r.y + r.h - 41.0, 22.0, fg, ui.a);
    };
    let back = if ui.hovered(r) { th.control_hover } else { th.control };
    ui.p.round_rect(r.x, r.y, r.w, r.h, ROUND, back, ui.a);
    words(ui, th.text);
    let top = r.y + r.h * (1.0 - v);
    if v > 0.0 {
        let a = ui.a;
        ui.p.below(r.x, r.y, r.w, r.h, top, |p| {
            p.round_rect(r.x, r.y, r.w, r.h, ROUND, th.level, a);
            words(&mut Ui::new(p, &th, a, None), th.on_level);
        });
    }
    let screen = l.screen;
    ui.drag(r, Axis::Vertical, &l.name, move |v| match screen {
        Some(id) => Action::Control(Do::Screen(id, v)),
        None => Action::Volume(v),
    });
    if let Some((label, act)) = &l.tap {
        ui.click(Rect::new(r.x + r.w / 2.0 - 18.0, r.y + r.h - 48.0, 36.0, 36.0), label, act.clone());
    }
    if l.more {
        ui.click(Rect::new(r.x + 8.0, r.y + 4.0, r.w - 16.0, 36.0), &tf("control.list", &[("name", t("control.sound"))]), Action::Near(Step::OpenSound));
    }
}

impl Control {
    /// The large tile of Wi-Fi or Bluetooth: its round picture switches it, the rest opens
    /// the list.
    fn draw_side(&self, ui: &mut Ui<Action>, r: Rect, s: &Side) {
        const D: f32 = 48.0;
        let th = *ui.theme;
        let round = Rect::new(r.x + 14.0, r.y + 14.0, D, D);
        let whole = if s.list { Action::Near(Step::Open(s.kind)) } else { Action::Control(s.switch) };
        let over = ui.hovered(r) && !(s.list && ui.hovered(round));
        ui.p.round_rect(r.x, r.y, r.w, r.h, 26.0, if over { th.control_hover } else { th.control }, ui.a);
        // (named by what it does, when that is not the switch)
        let list = tf("control.list", &[("name", s.name)]);
        ui.click(r, if s.list { &list } else { s.name }, whole);
        let (cx, cy) = (round.x + D / 2.0, round.y + D / 2.0);
        let hover = if s.list && ui.hovered(round) { 0.85 } else { 1.0 };
        let (back, fg) = if s.on { (th.accents.control, th.on_accent) } else { (th.faint, th.text) };
        ui.p.circle(cx, cy, D / 2.0, back, ui.a * hover);
        ui.p.icon(s.icon, cx - 12.0, cy - 12.0, 24.0, fg, ui.a);
        if s.list {
            ui.click(round, s.name, Action::Control(s.switch));
            ui.p.icon(Icon::ChevronRight, r.x + r.w - 32.0, cy - 8.0, 16.0, th.dim, ui.a);
        }
        let w = r.w - 32.0;
        ui.name(s.name, r.x + 16.0, r.y + r.h - 40.0, 12.0, th.text, w);
        let size = (9.5 * (w - 1.0) / ui.p.text_width(&s.sub, 9.5, false).max(1.0)).clamp(6.5, 9.5);
        ui.label(&s.sub, r.x + 16.0, r.y + r.h - 20.0, size, false, if s.on { th.text } else { th.dim }, Some(w), Align::Left);
    }

    /// Only the picture, on a round button.
    fn draw_small(&self, ui: &mut Ui<Action>, r: Rect, icon: Icon, name: &str, on: Option<bool>, act: Action) {
        let th = *ui.theme;
        ui.p.round_rect(r.x, r.y, r.w, r.h, 22.0, if ui.hovered(r) { th.control_hover } else { th.control }, ui.a);
        let (cx, cy) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
        let (back, fg) = if on == Some(true) { (th.accents.focus, th.on_accent) } else { (th.faint, th.text) };
        ui.p.circle(cx, cy, 22.0, back, ui.a);
        ui.p.icon(icon, cx - 11.0, cy - 11.0, 22.0, fg, ui.a);
        ui.click(r, name, act);
    }

    /// The overview before the first answer: everything has its place already, so that nothing
    /// jumps when it comes.
    fn draw_ghosts(&self, ui: &mut Ui<Action>, cx: &Cx, area: Rect) {
        const ONE: f32 = 92.0;
        let th = *ui.theme;
        let mut ghost = |x: f32, y: f32, w: f32, h: f32, round: f32| {
            ui.p.round_rect(x, y, w, h, round, th.control, 0.45 * ui.a);
        };
        let left = area.w - 2.0 * (ONE + GAP);
        let (big, two, three) = (area.h - SMALL_H - GAP, (left - GAP) / 2.0, (left - 2.0 * GAP) / 3.0);
        for i in 0..2 {
            ghost(area.x + i as f32 * (two + GAP), area.y, two, big, 26.0);
        }
        for i in 0..3 {
            ghost(area.x + i as f32 * (three + GAP), area.y + big + GAP, three, SMALL_H, 22.0);
        }
        ghost(area.x + left + GAP, area.y, ONE, area.h, 26.0);
        let last = Rect::new(area.x + area.w - ONE, area.y, ONE, area.h);
        // (the volume is known from the start)
        match levels(cx).iter().find(|l| l.screen.is_none()) {
            Some(volume) => draw_level(ui, last, volume),
            None => ghost(last.x, last.y, last.w, last.h, 26.0),
        }
        for i in 0..2 {
            ui.p.circle(area.x + i as f32 * (two + GAP) + 38.0, area.y + 38.0, 24.0, th.faint, 0.45 * ui.a);
        }
    }

    fn draw_overview(&mut self, ui: &mut Ui<Action>, cx: &Cx, area: Rect) {
        let levels = levels(cx);
        let n = levels.len() as f32;
        let one = match levels.len() {
            0..=2 => 92.0,
            3 => 84.0,
            _ => 74.0,
        };
        let right = if levels.is_empty() { 0.0 } else { n * one + n * GAP };
        for (i, l) in levels.iter().enumerate() {
            let x = area.x + area.w - right + GAP + i as f32 * (one + GAP);
            draw_level(ui, Rect::new(x, area.y, one, area.h), l);
        }
        let left = Rect::new(area.x, area.y, area.w - right, area.h);
        if let Some(d) = self.sure {
            return self.draw_question(ui, left, d);
        }
        let sides: Vec<Side> = [Kind::Wifi, Kind::Bluetooth].into_iter().filter_map(|k| side(cx, k)).collect();
        let big = if sides.is_empty() { 0.0 } else { left.h - SMALL_H - GAP };
        let across = |n: usize| (left.w - GAP * (n - 1) as f32) / n.max(1) as f32;
        for (i, s) in sides.iter().enumerate() {
            let w = across(sides.len());
            self.draw_side(ui, Rect::new(left.x + i as f32 * (w + GAP), left.y, w, big), s);
        }
        let state = &cx.control.state;
        let plane = state.radios.airplane();
        let small = [
            plane.map(|on| (Icon::Airplane, "control.airplane", plane, Action::Control(Do::Airplane(!on)))),
            cx.control.sound.state.mic.map(|muted| {
                let (icon, name) = if muted { (Icon::MicOff, "control.mic_muted") } else { (Icon::Mic, "control.mic") };
                (icon, name, Some(muted), Action::Near(Step::Sound(audio::Do::MuteMic(!muted))))
            }),
            Some(match cx.notifications {
                true => (Icon::Bell, "control.notifications", Some(false), Action::Notifications(false)),
                false => (Icon::BellOff, "control.quiet", Some(true), Action::Notifications(true)),
            }),
            Some((Icon::Crop, "capture", None, Action::Capture)),
            Some((Icon::Mirror, "mirror", None, Action::GoTo(PageId::Mirror))),
            Some((Icon::Lock, "control.lock", None, Action::Control(Do::Lock))),
            state.can_sleep.then_some((Icon::Moon, "control.sleep", None, Action::Control(Do::Sleep))),
        ];
        let small: Vec<_> = small.into_iter().flatten().collect();
        // too narrow: the last ones share a place, two by two
        let mut pairs = 0;
        while across(small.len() - pairs) < ALONE && (pairs + 1) * 2 <= small.len() {
            pairs += 1;
        }
        let w = across(small.len() - pairs);
        // (one that is left and still too narrow has no round button)
        let round = if w < ALONE { 0 } else { small.len() - 2 * pairs };
        let alone = if w < ALONE { small.len() - 2 * pairs } else { 0 };
        let y = if big > 0.0 { left.y + big + GAP } else { left.y + (left.h - SMALL_H) / 2.0 };
        let half = (SMALL_H - 6.0) / 2.0;
        for (i, (icon, name, on, act)) in small.into_iter().enumerate() {
            let first = round + alone;
            let (column, below) = if i < first { (i, false) } else { (first + (i - first) / 2, (i - first) % 2 == 1) };
            let x = left.x + column as f32 * (w + GAP);
            if i < round {
                self.draw_small(ui, Rect::new(x, y, w, SMALL_H), icon, t(name), on, act);
            } else {
                let h = if i < first { SMALL_H } else { half };
                self.draw_half(ui, Rect::new(x, if below { y + half + 6.0 } else { y }, w, h), icon, t(name), on, act);
            }
        }
    }

    /// Only the picture, on the tile itself.
    fn draw_half(&self, ui: &mut Ui<Action>, r: Rect, icon: Icon, name: &str, on: Option<bool>, act: Action) {
        let th = *ui.theme;
        let (back, fg) = match on {
            Some(true) => (th.accents.focus, th.on_accent),
            _ => (if ui.hovered(r) { th.control_hover } else { th.control }, th.text),
        };
        ui.p.round_rect(r.x, r.y, r.w, r.h, (r.h / 2.0).min(22.0), back, ui.a);
        ui.p.icon(icon, r.x + r.w / 2.0 - 8.0, r.y + r.h / 2.0 - 8.0, 16.0, fg, ui.a);
        ui.click(r, name, act);
    }

    fn draw_question(&self, ui: &mut Ui<Action>, r: Rect, d: Do) {
        let th = *ui.theme;
        ui.p.round_rect(r.x, r.y, r.w, r.h, 26.0, th.control, ui.a);
        let (cx, mid) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
        ui.p.circle(cx, mid - 62.0, 24.0, th.accents.calendar, 0.24 * ui.a);
        ui.p.icon(Icon::Wifi(false), cx - 12.0, mid - 74.0, 24.0, th.accents.calendar, ui.a);
        let w = r.w - 32.0;
        let size = (13.0 * (w - 1.0) / ui.p.text_width(t("control.cut"), 13.0, true).max(1.0)).clamp(9.0, 13.0);
        ui.label(t("control.cut"), cx, mid - 18.0, size, true, th.text, Some(w), Align::Center);
        ui.small(t("control.cut_why"), cx, mid + 6.0, 9.5, th.dim, w);
        let b = ((w - GAP) / 2.0).min(150.0);
        let y = mid + 34.0;
        let keep = Rect::new(cx - b - GAP / 2.0, y, b, 36.0);
        ui.p.round_rect(keep.x, keep.y, keep.w, keep.h, 18.0, th.faint, ui.a * if ui.hovered(keep) { 0.7 } else { 1.0 });
        ui.label(t("control.keep"), keep.x + b / 2.0, y + 18.0, 9.5, true, th.text, Some(b - 12.0), Align::Center);
        ui.click(keep, t("control.keep"), Action::ControlSure(None));
        ui.filled_button(Rect::new(cx + GAP / 2.0, y, b, 36.0), t("control.turn_off"), th.accents.calendar, Some(Action::ControlSure(Some(d))));
    }

    fn draw_details(&mut self, ui: &mut Ui<Action>, cx: &Cx, area: Rect, s: &Side) {
        let th = *ui.theme;
        let act = |s: Step| Some(Action::Near(s));
        let cy = area.y + 17.0;
        // (the shell turns them)
        let mut spins = Vec::new();
        let mut busy = Vec::new();
        ui.icon_button(Icon::ChevronLeft, area.x + 16.0, cy, 32.0, None, t("control.back"), act(Step::Back));
        let end = area.x + 44.0 + ui.label(s.name, area.x + 44.0, cy, 14.0, true, th.text, None, Align::Left);
        ui.switch(area.x + area.w - 4.0, cy, s.on, s.name, Some(Action::Control(s.switch)));
        let searching = s.on && self.sure.is_none() && searching(cx, s.kind);
        if searching {
            spins.push((end + 22.0, cy));
            ui.label(t("control.searching"), end + 38.0, cy, 9.5, false, th.dim, None, Align::Left);
        }
        let mut right = area.x + area.w - 60.0;
        if s.on && self.sure.is_none() {
            if !searching {
                ui.icon_button(Icon::Again, right - 14.0, cy, 28.0, None, t("control.search"), act(Step::Again));
                right -= 36.0;
            }
            if cfg!(windows) {
                let panel = if s.kind == Kind::Wifi { Panel::Wifi } else { Panel::Bluetooth };
                ui.icon_button(Icon::Gear, right - 14.0, cy, 28.0, None, t("control.settings"), act(Step::Panel(panel)));
            }
        }
        let place = Rect::new(area.x, area.y + HEAD, area.w, area.h - HEAD);
        let (mut typing, form) = (None, &mut self.form);
        if let Some(d) = self.sure {
            self.scroll.away();
            self.draw_question(ui, place, d);
        } else if !s.on {
            self.scroll.away();
            let text = t(if s.kind == Kind::Wifi { "wifi.off_hint" } else { "bluetooth.off_hint" });
            let title = tf("control.is_off", &[("name", s.name)]);
            draw_blank(ui, place, s.icon, &title, text, Some((t("control.turn_on"), Action::Control(s.switch))));
        } else {
            let (groups, blank) = match s.kind {
                Kind::Wifi => wifi::groups(cx, form.as_ref()),
                Kind::Bluetooth => bluetooth::groups(cx),
            };
            // (a row above an explanation takes only its own room)
            let rows = if blank.is_some() && !groups.is_empty() { Rect { h: 25.0 + list::ROW, ..place } } else { place };
            if groups.is_empty() && blank.is_none() {
                self.scroll.away();
                list::draw_ghosts(ui, place);
            } else if groups.is_empty() {
                self.scroll.away();
            } else {
                let code = &mut self.code;
                list::draw(ui, &mut self.scroll, rows, &groups, &mut |ui, r| match (s.kind, form.as_mut()) {
                    (Kind::Wifi, Some(f)) => typing = Some(wifi::form(ui, f, cx, r)),
                    (Kind::Wifi, None) => {}
                    (Kind::Bluetooth, _) => typing = bluetooth::question(ui, code.as_mut(), cx, r),
                }, &mut |x, cy| busy.push((x, cy)));
                // (a row that is half out of sight does without)
                let half = crate::pages::SPINNER / 2.0;
                spins.extend(busy.into_iter().filter(|(_, cy)| cy - half >= rows.y && cy + half <= rows.y + rows.h));
            }
            if let Some(b) = blank {
                let from = if groups.is_empty() { 0.0 } else { rows.h + GAP };
                let below = Rect { y: place.y + from, h: place.h - from, ..place };
                draw_blank(ui, below, b.icon, b.title, &b.text, b.button.map(|(l, s)| (l, Action::Near(s))));
            }
        }
        (self.spins, self.typing, self.searching) = (spins, typing, searching);
    }

    fn draw_sound(&mut self, ui: &mut Ui<Action>, cx: &Cx, area: Rect) {
        let th = *ui.theme;
        let cy = area.y + 17.0;
        ui.icon_button(Icon::ChevronLeft, area.x + 16.0, cy, 32.0, None, t("control.back"), Some(Action::Near(Step::Back)));
        let end = area.x + 44.0 + ui.label(t("control.sound"), area.x + 44.0, cy, 14.0, true, th.text, None, Align::Left);
        let mut right = area.x + area.w - 4.0;
        if cfg!(windows) {
            ui.icon_button(Icon::Gear, right - 14.0, cy, 28.0, None, t("control.settings"), Some(Action::Near(Step::Panel(Panel::Sound))));
            right -= 40.0;
        }
        if let Some((level, muted)) = cx.volume {
            let shown = if muted { 0.0 } else { level };
            let word = t(if muted { "music.unmute" } else { "music.mute" });
            ui.icon_button(Icon::speaker(level as f64 * 100.0, muted), end + 34.0, cy, 28.0, None, word, Some(Action::Mute(!muted)));
            ui.label(&percent(shown), right, cy, 9.5, false, th.dim, None, Align::Right);
            let x = end + 56.0;
            ui.slider(Rect::new(x, cy - 10.0, right - 42.0 - x, 20.0), Axis::Horizontal, shown, None, th.level, t("music.volume"), Action::Volume);
        }
        let place = Rect::new(area.x, area.y + HEAD, area.w, area.h - HEAD);
        let groups = sound::groups(cx);
        if groups.is_empty() {
            self.scroll.away();
            draw_blank(ui, place, Icon::Speaker(0), t("control.no_output"), "", None);
        } else {
            list::draw(ui, &mut self.scroll, place, &groups, &mut |_, _| {}, &mut |_, _| {});
        }
    }

    fn close_list(&mut self, cx: &mut Cx) {
        (cx.control.open, cx.control.sound.open) = (None, false);
        self.scroll = list::Scroll::default();
        (self.form, self.code, self.asked) = (None, None, None);
        self.spins.clear();
        self.typing = None;
    }

    fn step(&mut self, s: Step, cx: &mut Cx) -> Option<Outcome> {
        match s {
            Step::Open(k) => {
                self.close_list(cx);
                self.sure = None;
                cx.control.open = Some(k);
            }
            Step::Back => {
                self.sure = None;
                self.close_list(cx);
            }
            Step::Again => match cx.control.open? {
                Kind::Wifi => cx.control.wifi.again(),
                Kind::Bluetooth => cx.control.bluetooth.again(),
            },
            Step::Network(ssid) => return wifi::choose(self, ssid, cx),
            Step::Join => return wifi::send(self, cx),
            Step::See(on) => {
                if let Some(f) = &mut self.form {
                    f.field.hidden = !on;
                    f.field.focus(true);
                }
            }
            Step::Cancel => {
                self.form = None;
                (cx.control.wifi.fault, cx.control.wifi.hold) = (None, false);
            }
            Step::Leave => {
                cx.control.hurry();
                return Some(Outcome::Near(Near::Wifi(crate::control::wifi::Ask::Leave)));
            }
            Step::Device(id) => return bluetooth::choose(id, cx),
            Step::Say(yes) => return bluetooth::say(self, yes, cx),
            Step::Panel(p) => return Some(Outcome::Panel(p)),
            Step::OpenSound => {
                self.close_list(cx);
                self.sure = None;
                cx.control.sound.open = true;
            }
            Step::Sound(d) => {
                cx.control.sound.expect(cx.now, &d);
                return Some(Outcome::Near(Near::Sound(audio::Ask::Do(d))));
            }
        }
        None
    }
}

/// A picture, a line in bold, some words and a button in the middle.
fn draw_blank(ui: &mut Ui<Action>, r: Rect, icon: Icon, title: &str, text: &str, button: Option<(&str, Action)>) {
    let th = *ui.theme;
    ui.p.round_rect(r.x, r.y, r.w, r.h, 18.0, th.control, 0.55 * ui.a);
    let (cx, w) = (r.x + r.w / 2.0, (r.w - 60.0).min(440.0));
    let lines = ui.p.wrapped(text, w, 3, 9.5);
    // (less air where there is less room)
    let tall = r.h > 210.0;
    let (d, gap) = if tall { (52.0, 14.0) } else { (38.0, 9.0) };
    let all = d + gap + 20.0 + lines.len() as f32 * 17.0 + if button.is_some() { gap + 34.0 } else { 0.0 };
    let mut y = r.y + (r.h - all) / 2.0;
    ui.p.circle(cx, y + d / 2.0, d / 2.0, th.faint, 0.8 * ui.a);
    ui.p.icon(icon, cx - d * 0.23, y + d * 0.27, d * 0.46, th.text, ui.a);
    y += d + gap;
    ui.label(title, cx, y + 8.0, 12.0, true, th.text, Some(w), Align::Center);
    y += 20.0;
    for (i, line) in lines.iter().enumerate() {
        ui.label(line, cx, y + 8.0 + 17.0 * i as f32, 9.5, false, th.dim, Some(w), Align::Center);
    }
    y += lines.len() as f32 * 17.0 + gap;
    if let Some((label, act)) = button {
        let bw = (ui.p.text_width(label, 9.5, true) + 36.0).max(110.0);
        ui.filled_button(Rect::new(cx - bw / 2.0, y, bw, 34.0), label, th.accents.control, Some(act));
    }
}

impl Page for Control {
    fn id(&self) -> PageId {
        PageId::Control
    }

    fn size(&self, cx: &Cx) -> (f32, f32) {
        if cx.control.open.is_some() || cx.control.sound.open { DETAILS } else { OVERVIEW }
    }

    fn largest(&self, _cx: &Cx) -> (f32, f32) {
        DETAILS
    }

    fn draw(&mut self, ui: &mut Ui<Action>, cx: &Cx, area: Rect) {
        self.spins.clear();
        (self.typing, self.searching) = (None, false);
        wifi::settle(self, cx);
        bluetooth::settle(self, cx);
        match cx.control.open.and_then(|k| side(cx, k)) {
            Some(s) => self.draw_details(ui, cx, area, &s),
            None if cx.control.sound.open => self.draw_sound(ui, cx, area),
            None if !cx.control.known => self.draw_ghosts(ui, cx, area),
            None => self.draw_overview(ui, cx, area),
        }
    }

    fn act(&mut self, a: Action, cx: &mut Cx) -> Option<Outcome> {
        let d = match a {
            Action::Control(d) if cx.control.cuts_off(d) => {
                self.sure = Some(d);
                (self.form, cx.control.wifi.hold) = (None, false);
                return None;
            }
            Action::Control(d) => d,
            Action::ControlSure(d) => {
                self.sure = None;
                d?
            }
            Action::Near(s) => return self.step(s, cx),
            Action::Capture => return Some(Outcome::Capture),
            Action::Notifications(on) => {
                cx.notifications = on;
                return Some(Outcome::Notifications(on));
            }
            a => return super::set_volume(a, cx),
        };
        self.sure = None;
        cx.control.expect(cx.now, d);
        Some(Outcome::Control(d))
    }

    fn left(&mut self, cx: &mut Cx) {
        self.sure = None;
        self.close_list(cx);
    }

    fn fields(&mut self, _cx: &Cx) -> Vec<&mut TextField> {
        self.form.iter_mut().filter(|f| !f.sent).map(|f| &mut f.field).chain(self.code.iter_mut()).collect()
    }

    fn submitted(&mut self, cx: &mut Cx) -> Option<Outcome> {
        self.step(if self.code.is_some() { Step::Say(true) } else { Step::Join }, cx)
    }

    fn escaped(&mut self, cx: &mut Cx) -> Option<Outcome> {
        self.step(if self.code.is_some() { Step::Say(false) } else { Step::Cancel }, cx)
    }

    fn scroll(&mut self, at: (f32, f32), by: f32) -> Option<bool> {
        self.scroll.by(at, by)
    }

    fn holds(&self, cx: &Cx) -> bool {
        // (closing would call the pairing off)
        bluetooth::asked(cx).is_some() || cx.control.bluetooth.pairing()
    }

    fn moving_parts(&self, cx: &Cx, _area: Rect) -> Vec<Rect> {
        // (a search that is over needs the whole page once more)
        if self.searching && !cx.control.open.is_some_and(|k| searching(cx, k)) {
            return Vec::new();
        }
        self.typing.into_iter().collect()
    }

    fn spinners(&self, cx: &Cx) -> Vec<(f32, f32)> {
        let over = self.searching && !cx.control.open.is_some_and(|k| searching(cx, k));
        if over { Vec::new() } else { self.spins.clone() }
    }

    fn frame_every(&self, _cx: &Cx) -> Option<Duration> {
        let caret = self.form.as_ref().and_then(|f| f.field.frame_every()).or(self.code.as_ref().and_then(|f| f.frame_every()));
        if self.spins.is_empty() { caret } else { Some(SPIN) }
    }
}
