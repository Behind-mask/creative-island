//! Money in another currency, with the reference rates of the European Central Bank from
//! frankfurter.dev (no key, and nothing is sent). They change once a day; the last ones are kept,
//! so that it works without a connection, too.

use std::collections::BTreeMap;
use std::time::Instant;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::tools::{self, Ask, Tools};
use crate::draw::{Align, Icon, Rgb};
use crate::finance::Currency;
use crate::i18n::{self, t, tf};
use crate::pages::{Action, Cx};
use crate::ui::theme::Theme;
use crate::ui::{Rect, Ui};
use crate::widgets::{look, Size, Widget};

const URL: &str = "https://api.frankfurter.dev/v1/latest";
/// They are asked for again after so long (seconds); and when that did not work, after so long.
const OLD: f64 = 6.0 * 3600.0;
const RETRY: f64 = 300.0;
/// So many digits can be typed.
const DIGITS: usize = 12;
const PAD: f32 = 18.0;

/// What one euro is worth.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Rates {
    /// The day they are from: 2026-12-24.
    pub day: String,
    /// When they were read (Unix seconds).
    pub read: f64,
    pub euro: BTreeMap<String, f64>,
}

impl Rates {
    fn of(&self, code: &str) -> Option<f64> {
        if code == "EUR" { (!self.euro.is_empty()).then_some(1.0) } else { self.euro.get(code).copied() }
    }

    pub fn convert(&self, amount: f64, from: &str, to: &str) -> Option<f64> {
        Some(amount / self.of(from)? * self.of(to)?)
    }

    /// By their codes, the euro among them.
    fn codes(&self) -> Vec<&str> {
        let mut all: Vec<&str> = self.euro.keys().map(String::as_str).chain((!self.euro.is_empty()).then_some("EUR")).collect();
        all.sort();
        all
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Saved {
    pub from: String,
    /// Empty: the one of the language.
    pub to: String,
    /// As it was typed, with a point.
    pub amount: String,
    pub rates: Rates,
}

impl Default for Saved {
    fn default() -> Saved {
        Saved { from: "EUR".into(), to: String::new(), amount: "1".into(), rates: Rates::default() }
    }
}

impl Saved {
    fn to(&self) -> &str {
        match self.to.as_str() {
            "" => {
                let own = Currency::choose("").code;
                if own != self.from && (self.rates.euro.is_empty() || self.rates.of(own).is_some()) { own } else if self.from == "USD" { "EUR" } else { "USD" }
            }
            to => to,
        }
    }

    fn result(&self) -> Option<f64> {
        self.rates.convert(self.amount.parse().unwrap_or(0.0), &self.from, self.to())
    }
}

#[derive(Default)]
pub struct State {
    /// Another one is being chosen: for the upper line, or the lower.
    choosing: Option<bool>,
    tried: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Do {
    /// A digit or the point.
    Type(char),
    Back,
    Clear,
    Swap,
    /// Show the list for the upper line (true) or the lower; again: close it.
    Choose(bool),
    Take(String),
    Copy,
}

pub fn act(tools: &mut Tools, now: Instant, d: &Do) {
    match d {
        Do::Type(c) => tools.change(now, |s| {
            let a = &mut s.currency.amount;
            if a.len() < DIGITS && !(*c == '.' && a.contains('.')) && !a.split_once('.').is_some_and(|(_, p)| p.len() >= 3) {
                if a == "0" && *c != '.' {
                    a.clear();
                }
                a.push(*c);
            }
        }),
        Do::Back => tools.change(now, |s| {
            s.currency.amount.pop();
            if s.currency.amount.is_empty() {
                s.currency.amount.push('0');
            }
        }),
        Do::Clear => tools.change(now, |s| s.currency.amount = "0".into()),
        Do::Swap => tools.change(now, |s| {
            let to = s.currency.to().to_string();
            s.currency.to = std::mem::replace(&mut s.currency.from, to);
        }),
        Do::Choose(from) => tools.currency.choosing = (tools.currency.choosing != Some(*from)).then_some(*from),
        Do::Take(code) => {
            let Some(from) = tools.currency.choosing.take() else { return };
            tools.change(now, |s| {
                let c = &mut s.currency;
                let (old_from, old_to) = (c.from.clone(), c.to().to_string());
                // (the one of the other line: they change places)
                (c.from, c.to) = match from {
                    true if *code == old_to => (old_to, old_from),
                    false if *code == old_from => (old_to, old_from),
                    true => (code.clone(), old_to),
                    false => (old_from, code.clone()),
                };
            });
        }
        Do::Copy => {
            let c = &tools.saved().currency;
            if let Some(v) = c.result() {
                let text = format!("{v:.*}", digits(c.to(), v));
                tools.asks.push(Ask::Copy(text));
            }
        }
    }
}

/// Whether to ask for new ones. Saying yes once is no for a while.
pub fn due(tools: &mut Tools, time: f64) -> bool {
    let read = tools.saved().currency.rates.read;
    // (the clock may have been put back)
    let old = !(0.0..OLD).contains(&(time - read)) && !(0.0..RETRY).contains(&(time - tools.currency.tried));
    if old {
        tools.currency.tried = time;
    }
    old
}

pub fn answer(tools: &mut Tools, now: Instant, time: f64, r: Result<Rates, String>) {
    if let Ok(rates) = r {
        tools.change(now, |s| s.currency.rates = Rates { read: time, ..rates });
    }
}

/// Over the network.
pub fn ask() -> Result<Rates, String> {
    parse(&crate::place::json(URL)?).ok_or_else(|| t("net.nonsense").into())
}

fn parse(v: &Value) -> Option<Rates> {
    let euro: BTreeMap<String, f64> = v["rates"].as_object()?.iter()
        .filter(|(k, _)| k.len() == 3 && k.bytes().all(|c| c.is_ascii_uppercase()))
        .filter_map(|(k, v)| Some((k.clone(), v.as_f64().filter(|v| *v > 0.0 && v.is_finite())?))).collect();
    let good = v["base"] == "EUR" && !euro.is_empty();
    good.then(|| Rates { day: v["date"].as_str().unwrap_or_default().into(), read: 0.0, euro })
}

/// How many digits after the point: as usual there, and more for very little.
fn digits(code: &str, v: f64) -> usize {
    let usual = match code {
        "HUF" | "ISK" => 0,
        _ => Currency::from_code(code).map_or(2, |c| c.digits as usize),
    };
    if v == 0.0 || v.abs() >= 1.0 { usual } else { ((2.0 - v.abs().log10().floor()) as usize).clamp(usual, 8) }
}

/// "1,234.50", as it is written in this language.
fn show(v: f64, digits: usize) -> String {
    let (group, point) = if i18n::comma_decimals() { ('.', ',') } else { (',', '.') };
    let text = format!("{v:.digits$}");
    let (whole, part) = text.split_once('.').unwrap_or((&text, ""));
    let mut out = String::new();
    for (i, c) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i) % 3 == 0 {
            out.push(group);
        }
        out.push(c);
    }
    if !part.is_empty() {
        out.push(point);
        out.push_str(part);
    }
    out
}

/// What was typed, with its point even when nothing comes after it.
fn typed(s: &str) -> String {
    let point = if i18n::comma_decimals() { ',' } else { '.' };
    match s.split_once('.') {
        Some((a, b)) => format!("{}{point}{b}", show(a.parse().unwrap_or(0.0), 0)),
        None => show(s.parse().unwrap_or(0.0), 0),
    }
}

fn act_of(d: Do) -> Action {
    Action::Tool(tools::Do::Currency(d))
}

pub struct Card;

impl Widget for Card {
    fn draw(&mut self, ui: &mut Ui<Action>, cx: &Cx, r: Rect, _: Size) {
        let (th, accent) = (*ui.theme, ui.theme.accents.tasks);
        look::card(ui, look::whole(r), accent, 0.45);
        let (x, y, w) = (r.x + PAD, r.y + PAD, r.w - 2.0 * PAD);
        let (c, choosing) = (&cx.tools.saved().currency, cx.tools.currency.choosing);
        let result = c.result();
        let lines = [(c.from.as_str(), typed(&c.amount), true), (c.to(), result.map_or("–".into(), |v| show(v, digits(c.to(), v))), false)];
        for (i, (code, amount, from)) in lines.into_iter().enumerate() {
            let cy = y + 17.0 + 46.0 * i as f32;
            let chip = Rect::new(x, cy - 16.0, 70.0, 32.0);
            if choosing == Some(from) {
                ui.p.frame(chip.x - 2.0, chip.y - 2.0, chip.w + 4.0, chip.h + 4.0, 12.0, 2.0, accent, ui.a);
            }
            ui.button(chip, code, act_of(Do::Choose(from)));
            let room = w - 118.0;
            let size = ui.fitting(&amount, 25.0, false, room).max(8.0);
            ui.label(&amount, x + w, cy, size, false, if from { th.text } else { accent }, Some(room), Align::Right);
        }
        ui.icon_button(Icon::Exchange, x + 92.0, y + 40.0, 30.0, None, t("currency.swap"), Some(act_of(Do::Swap)));
        let one = c.rates.convert(1.0, &c.from, c.to()).map(|v| format!("1 {} = {} {}", c.from, show(v, digits(c.to(), v).max(if v < 100.0 { 4 } else { 2 })), c.to()));
        let day = chrono::NaiveDate::parse_from_str(&c.rates.day, "%Y-%m-%d").ok().map(|d| i18n::date(&d));
        let note = match (one, day) {
            (Some(one), Some(day)) => format!("{one}  ·  {}", tf("currency.day", &[("day", &day)])),
            (Some(one), None) => one,
            _ => t("currency.none").into(),
        };
        let size = ui.readable(&note, 9.0, false, w);
        ui.label(&note, x, y + 94.0, size, false, th.dim, Some(w), Align::Left);
        let (top, gap) = (y + 112.0, 6.0);
        let high = r.h - PAD - 112.0 - PAD;
        let place = |col: usize, row: usize, cols: usize, rows: usize| {
            let (cw, ch) = ((w - gap * (cols - 1) as f32) / cols as f32, (high - gap * (rows - 1) as f32) / rows as f32);
            Rect::new(x + (cw + gap) * col as f32, top + (ch + gap) * row as f32, cw, ch)
        };
        if let Some(from) = choosing {
            let chosen = if from { c.from.as_str() } else { c.to() };
            let codes = c.rates.codes();
            let rows = codes.len().div_ceil(6).max(5);
            for (i, code) in codes.into_iter().enumerate() {
                let (at, act) = (place(i % 6, i / 6, 6, rows), act_of(Do::Take(code.into())));
                if code == chosen { ui.tint_button(at, code, accent, act) } else { ui.button(at, code, act) }
            }
            return;
        }
        let point = if i18n::comma_decimals() { "," } else { "." };
        for (i, key) in ["7", "8", "9", "4", "5", "6", "1", "2", "3", "0", point].into_iter().enumerate() {
            let c = key.chars().next().map_or('.', |c| if c.is_ascii_digit() { c } else { '.' });
            ui.button(place(i % 3, i / 3, 4, 4), key, act_of(Do::Type(c)));
        }
        let mut sign = |at: Rect, icon, label: &str, act: Do| {
            ui.button(at, "", act_of(act.clone()));
            ui.hits.pop();
            ui.p.icon(icon, at.x + at.w / 2.0 - 7.0, at.y + at.h / 2.0 - 7.0, 14.0, th.text, ui.a);
            ui.click(at, label, act_of(act));
        };
        sign(place(2, 3, 4, 4), Icon::ChevronLeft, t("currency.back"), Do::Back);
        sign(place(3, 0, 4, 4), Icon::Close, t("currency.clear"), Do::Clear);
        let (a, b) = (place(3, 1, 4, 4), place(3, 3, 4, 4));
        let at = Rect::new(a.x, a.y, a.w, b.y + b.h - a.y);
        ui.p.round_rect(at.x, at.y, at.w, at.h, 10.0, accent, ui.a * if ui.hovered(at) { 0.36 } else { 0.24 });
        ui.p.icon(Icon::Clipboard, at.x + at.w / 2.0 - 9.0, at.y + at.h / 2.0 - 9.0, 18.0, accent, ui.a);
        ui.click(at, t("currency.copy"), act_of(Do::Copy));
    }

    fn glow(&self, _: &Cx, th: &Theme) -> Option<Rgb> {
        Some(th.accents.tasks)
    }

    fn looks(&self, cx: &Cx, _: Size) -> String {
        let c = &cx.tools.saved().currency;
        format!("{} {} {} {} {:?}", c.from, c.to(), c.amount, c.rates.read, cx.tools.currency.choosing)
    }

    fn refresh(&mut self, cx: &mut Cx) {
        cx.ask_rates();
    }
}

/// For the one in the Dock: from, to, and what one of the first is.
pub fn rate(cx: &Cx) -> (String, String, Option<String>) {
    let c = &cx.tools.saved().currency;
    let one = c.rates.convert(1.0, &c.from, c.to()).map(|v| show(v, digits(c.to(), v).max(if v < 100.0 { 3 } else { 0 })));
    (c.from.clone(), c.to().into(), one)
}

/// For the module's face.
pub fn face(cx: &Cx) -> (String, String) {
    let c = &cx.tools.saved().currency;
    (c.from.clone(), c.to().into())
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn rates() -> Rates {
        let v = serde_json::json!({ "amount": 1.0, "base": "EUR", "date": "2026-12-24", "rates": { "USD": 1.25, "JPY": 175.0, "IDR": 20000.0, "GBP": 0.8, "bad": 1.0, "XXX": -1.0, "YYY": "2" } });
        parse(&v).unwrap()
    }

    fn go(t: &mut Tools, all: &[Do]) {
        all.iter().for_each(|d| act(t, Instant::now(), d));
    }

    #[test]
    fn from_one_to_the_other() {
        let r = rates();
        assert_eq!(r.codes(), ["EUR", "GBP", "IDR", "JPY", "USD"], "only what makes sense");
        assert_eq!((r.convert(10.0, "EUR", "USD"), r.convert(10.0, "USD", "GBP"), r.convert(3.5, "JPY", "JPY")), (Some(12.5), Some(6.4), Some(3.5)));
        assert_eq!((r.convert(1.0, "EUR", "ZZZ"), Rates::default().convert(1.0, "EUR", "EUR")), (None, None));
        assert!(parse(&serde_json::json!({ "base": "USD", "rates": { "EUR": 0.8 } })).is_none());
        assert!(parse(&serde_json::json!({ "message": "not found" })).is_none());
    }

    #[test]
    fn typing() {
        let mut t = Tools::default();
        go(&mut t, &[Do::Clear, Do::Type('1'), Do::Type('2'), Do::Type('.'), Do::Type('.'), Do::Type('5')]);
        assert_eq!(t.saved().currency.amount, "12.5");
        go(&mut t, &[Do::Back, Do::Back, Do::Back, Do::Back, Do::Back]);
        assert_eq!(t.saved().currency.amount, "0");
        go(&mut t, &[Do::Copy]);
        assert!(t.asks.is_empty(), "no rates, nothing to copy");
        answer(&mut t, Instant::now(), 100.0, Ok(rates()));
        go(&mut t, &[Do::Type('8'), Do::Copy]);
        assert_eq!(t.asks, [Ask::Copy("10.00".into())]);
        go(&mut t, &[Do::Swap, Do::Copy]);
        assert_eq!((t.saved().currency.from.as_str(), t.asks.last()), ("USD", Some(&Ask::Copy("6.40".into()))));
        // the one of the other line: they change places
        go(&mut t, &[Do::Choose(true), Do::Take("EUR".into())]);
        assert_eq!((t.saved().currency.from.as_str(), t.saved().currency.to()), ("EUR", "USD"));
        go(&mut t, &[Do::Choose(false), Do::Take("JPY".into()), Do::Take("GBP".into())]);
        assert_eq!(t.saved().currency.to(), "JPY", "only while the list is open");
    }

    /// The last ones stay when there is no connection, and nobody is asked again at once.
    #[test]
    fn rates_are_kept() {
        let (mut t, now, start) = (Tools::default(), Instant::now(), 1_798_230_600.0);
        assert!(due(&mut t, start) && !due(&mut t, start + 1.0));
        answer(&mut t, now, start, Err("offline".into()));
        assert!(!due(&mut t, start + 200.0) && due(&mut t, start + 301.0));
        answer(&mut t, now, start + 302.0, Ok(rates()));
        assert!(!due(&mut t, start + 5.0 * 3600.0) && due(&mut t, start + 7.0 * 3600.0));
        answer(&mut t, now, start + 7.0 * 3600.0, Err("offline".into()));
        assert_eq!(t.saved().currency.rates.day, "2026-12-24");
        assert!(due(&mut t, start - 9000.0), "the clock was put back");
        // ... also in the file
        let dir = crate::store::TestDir::new("rates");
        let (mut s, _) = crate::store::Store::<tools::Saved>::load_in(&dir.0, "dock-tools", 1, |_, v| v);
        s.change(now, |s| s.currency = t.saved().currency.clone());
        s.save().unwrap();
        let (s, wrong) = crate::store::Store::<tools::Saved>::load_in(&dir.0, "dock-tools", 1, |_, v| v);
        assert!(wrong.is_none() && s.get().currency.rates.euro["USD"] == 1.25);
    }

    #[test]
    fn as_it_is_written() {
        i18n::choose("en");
        assert_eq!((show(1234567.891, 2), show(999.0, 0), typed("1234."), typed("0.05")), ("1,234,567.89".into(), "999".into(), "1,234.".into(), "0.05".into()));
        assert_eq!((digits("USD", 12.0), digits("JPY", 12.0), digits("USD", 0.0), digits("EUR", 0.00005)), (2, 0, 2, 7));
    }

    /// The real service: cargo test real_rates -- --ignored
    #[test]
    #[ignore = "asks frankfurter.dev"]
    fn real_rates() {
        let r = ask().unwrap();
        assert!(r.codes().len() > 20 && r.convert(1.0, "EUR", "USD").is_some_and(|v| (0.5..2.0).contains(&v)), "{r:?}");
    }
}
