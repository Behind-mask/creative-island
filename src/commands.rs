//! What Ask does by itself, without a key and without the network: sums that end in "=", and a
//! few orders such as "open Spotify", "volume 40" and "timer 10 minutes".

use crate::i18n::{self, decimal, t, words};
use crate::model::MediaCmd;

#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    /// The result, or why there is none.
    Sum(Result<String, String>),
    /// A program: its name and how to start it.
    Open(crate::apps::App),
    Volume(f64),
    Mute(bool),
    /// Seconds.
    Timer(f64),
    Media(MediaCmd),
}

/// The order in `text`. None: a question for someone who can answer it.
pub fn read(text: &str, apps: impl FnOnce(&str) -> Option<crate::apps::App>) -> Option<Command> {
    let text = text.trim();
    if let Some(sum) = text.strip_suffix('=') {
        return (sum.contains(|c: char| c.is_ascii_digit()) && !sum.contains(char::is_alphabetic) || sum_words(sum)).then(|| Command::Sum(work_out(sum)));
    }
    let small = text.trim_end_matches(['.', '!']).to_lowercase();
    let alone = |key: &str| words(key).iter().any(|w| w.to_lowercase() == small);
    let after = |key: &str| {
        words(key).iter().filter_map(|w| small.strip_prefix(&w.to_lowercase())?.strip_prefix(' ')).map(|r| r.trim().to_string()).find(|r| !r.is_empty())
    };
    for (key, what) in [
        ("command.play", Command::Media(MediaCmd::PlayPause)), ("command.next", Command::Media(MediaCmd::Next)),
        ("command.previous", Command::Media(MediaCmd::Previous)), ("command.mute", Command::Mute(true)), ("command.unmute", Command::Mute(false)),
    ] {
        if alone(key) {
            return Some(what);
        }
    }
    if let Some(rest) = after("command.volume") {
        // "volume 40", "volume to 40 %"
        let n = rest.trim_end_matches('%').trim();
        let n = n.rsplit(' ').next().unwrap_or(n);
        let filler = rest.split_whitespace().filter(|w| !w.contains(|c: char| c.is_ascii_digit()) && *w != "%").count() <= 1;
        return n.parse::<f64>().ok().filter(|v| filler && (0.0..=100.0).contains(v)).map(Command::Volume);
    }
    if let Some(rest) = after("command.timer") {
        return length(&rest).map(Command::Timer);
    }
    if let Some(name) = after("command.open") {
        return apps(&name).map(Command::Open);
    }
    None
}

/// "10 minutes", "1 hour 30 minutes", "90 s", "10" (minutes). In seconds.
fn length(text: &str) -> Option<f64> {
    let (mut total, mut number, mut any) = (0.0, None::<f64>, false);
    // a letter after a digit begins a new word: "10min"
    let mut spaced = String::new();
    let mut digit = false;
    for c in text.chars() {
        if digit && c.is_alphabetic() {
            spaced.push(' ');
        }
        digit = c.is_ascii_digit();
        spaced.push(c);
    }
    for w in spaced.split_whitespace() {
        if let Ok(n) = w.replace(',', ".").parse::<f64>() {
            if number.replace(n).is_some() || !n.is_finite() || n < 0.0 {
                return None;
            }
            continue;
        }
        let unit = [("command.seconds", 1.0), ("command.minutes", 60.0), ("command.hours", 3600.0)].into_iter()
            .find(|(key, _)| words(key).iter().any(|x| x.to_lowercase() == w))?.1;
        total += number.take()? * unit;
        any = true;
    }
    match number {
        Some(n) if !any => total = n * 60.0,
        Some(_) => return None,
        None => {}
    }
    (total >= 1.0 && total <= crate::timer::MAX).then_some(total.round())
}

// -- sums ---------------------------------------------------------------------

/// Only "x" between numbers is a letter with a meaning here: "3 x 4".
fn sum_words(s: &str) -> bool {
    s.contains(|c: char| c.is_ascii_digit()) && s.chars().filter(|c| c.is_alphabetic()).all(|c| matches!(c, 'x' | 'X'))
}

struct Sum<'a> {
    rest: &'a str,
    depth: u32,
}

pub fn work_out(s: &str) -> Result<String, String> {
    let wrong = || t("sum.wrong").to_string();
    let mut sum = Sum { rest: s, depth: 0 };
    let v = sum.add().ok_or_else(wrong)?;
    if sum.next().is_some() {
        return Err(wrong());
    }
    if v.is_nan() {
        return Err(t("sum.by_zero").into());
    }
    if v.is_infinite() {
        return Err(t("sum.too_large").into());
    }
    Ok(show(v))
}

/// Twelve digits that count: more would show how the computer rounds.
fn show(v: f64) -> String {
    let v: f64 = format!("{v:.11e}").parse().unwrap_or(v);
    if v == 0.0 {
        "0".into()
    } else if v.abs() >= 1e15 || v.abs() < 1e-9 {
        let s = format!("{v:e}");
        if i18n::comma_decimals() { s.replace('.', ",") } else { s }
    } else {
        decimal(v)
    }
}

impl Sum<'_> {
    fn next(&mut self) -> Option<char> {
        self.rest = self.rest.trim_start();
        self.rest.chars().next()
    }

    fn take(&mut self, any: &[char]) -> Option<char> {
        let c = self.next().filter(|c| any.contains(c))?;
        self.rest = &self.rest[c.len_utf8()..];
        Some(c)
    }

    fn add(&mut self) -> Option<f64> {
        let mut v = self.times()?;
        while let Some(op) = self.take(&['+', '-', '−', '–']) {
            let b = self.times()?;
            v = if op == '+' { v + b } else { v - b };
        }
        Some(v)
    }

    fn times(&mut self) -> Option<f64> {
        let mut v = self.sign()?;
        while let Some(op) = self.take(&['*', '×', '·', 'x', 'X', '/', '÷', ':']) {
            let b = self.sign()?;
            v = match op {
                '/' | '÷' | ':' if b == 0.0 => f64::NAN,
                '/' | '÷' | ':' => v / b,
                _ => v * b,
            };
        }
        Some(v)
    }

    fn sign(&mut self) -> Option<f64> {
        self.depth += 1;
        if self.depth > 200 {
            return None;
        }
        let v = match self.take(&['-', '−', '–', '+']) {
            Some('+') => self.sign(),
            Some(_) => self.sign().map(|v| -v),
            None => self.power(),
        };
        self.depth -= 1;
        v
    }

    /// Goes before a sign and is worked out from the right: -2^2 is -4, 2^3^2 is 512.
    fn power(&mut self) -> Option<f64> {
        let mut v = self.number()?;
        while self.take(&['%']).is_some() {
            v /= 100.0;
        }
        if self.take(&['^']).is_some() {
            let b = self.sign()?;
            v = if v == 0.0 && b < 0.0 { f64::NAN } else { v.powf(b) };
        }
        Some(v)
    }

    fn number(&mut self) -> Option<f64> {
        if self.take(&['(']).is_some() {
            let v = self.add()?;
            return self.take(&[')']).map(|_| v);
        }
        self.next()?;
        let end = self.rest.find(|c: char| !(c.is_ascii_digit() || c == '.' || c == ',')).unwrap_or(self.rest.len());
        let (n, rest) = self.rest.split_at(end);
        self.rest = rest;
        number(n)
    }
}

/// A number as people of the language write it: "1.234,5" or "1,234.5".
fn number(s: &str) -> Option<f64> {
    let (group, point) = if i18n::comma_decimals() { ('.', ',') } else { (',', '.') };
    let count = |c| s.matches(c).count();
    let mut parts = s.split(group);
    let grouped = parts.next().is_some_and(|p| (1..=3).contains(&p.len()) && !p.starts_with('0'))
        && parts.all(|p| p.split(point).next().is_some_and(|w| w.len() == 3));
    let plain = if count(group) == 0 {
        s.replace(point, ".")
    } else if grouped && (count(point) == 0 || s.rfind(group) < s.find(point)) {
        s.replace(group, "").replace(point, ".")
    } else if count(group) == 1 && count(point) == 0 {
        s.replace(group, ".") // the other way of writing it
    } else {
        return None;
    };
    plain.chars().any(|c| c.is_ascii_digit()).then(|| plain.parse().ok()).flatten()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apps::App;

    fn nothing(_: &str) -> Option<App> {
        None
    }

    #[test]
    fn sums() {
        i18n::choose("en");
        let ok = |s: &str| work_out(s).unwrap_or_else(|e| panic!("{s}: {e}"));
        for (s, want) in [
            ("2+3*4", "14"), ("(2+3)*4", "20"), ("10-4-3", "3"), ("100/10/2", "5"), ("-2^2", "-4"), ("2^3^2", "512"), ("2^-1", "0.5"), ("0.1+0.2", "0.3"),
            ("1,000 * 3", "3000"), ("1,234.5+1", "1235.5"), ("3 x 4 ÷ 2", "6"), ("200*15%", "30"), ("--3", "3"), ("7", "7"), ("10^20", "1e20"), ("1/3", "0.333333333333"),
            ("5-5", "0"), ("2(", ""), ("1.5.2", ""), ("", ""), ("()", ""), ("2+", ""), ("2 3", ""), ("1,00,000", ""),
        ] {
            if want.is_empty() { assert_eq!(work_out(s), Err(t("sum.wrong").into()), "{s}") } else { assert_eq!(ok(s), want, "{s}") }
        }
        for s in ["1/0", "5/(3-3)", "0^-1", "1+1/0"] {
            assert_eq!(work_out(s), Err(t("sum.by_zero").into()), "{s}");
        }
        assert_eq!(work_out("10^400"), Err(t("sum.too_large").into()));
        assert!(work_out(&"(".repeat(100_000)).is_err());
        assert!(work_out(&"-".repeat(100_000)).is_err());
        i18n::choose("es");
        assert_eq!([ok("1,5+1"), ok("1.000*2,5"), ok("2.5*2")], ["2,5", "2500", "5"]);
        i18n::choose("en");
    }

    #[test]
    fn orders_in_every_language() {
        for l in i18n::Lang::ALL {
            i18n::choose(l.code());
            let read = |s: String| read(&s, |n| Some(App { name: n.into(), start: String::new() }));
            let word = |k: &str| words(k)[0];
            assert_eq!(read(format!("{} Spotify", word("command.open"))), Some(Command::Open(App { name: "spotify".into(), start: String::new() })), "{l:?}");
            assert_eq!(read(format!("{} 40", word("command.volume"))), Some(Command::Volume(40.0)), "{l:?}");
            assert_eq!(read(format!("{} 10 {}", word("command.timer"), word("command.minutes"))), Some(Command::Timer(600.0)), "{l:?}");
            assert_eq!(read(word("command.next").into()), Some(Command::Media(MediaCmd::Next)), "{l:?}");
            assert_eq!(read(word("command.play").into()), Some(Command::Media(MediaCmd::PlayPause)), "{l:?}");
            assert_eq!(read("volume 40%".into()), Some(Command::Volume(40.0)), "English everywhere");
        }
        i18n::choose("en");
    }

    #[test]
    fn questions_stay_questions() {
        i18n::choose("en");
        for s in ["what is 2+2?", "volume of a sphere", "volume 400", "timer", "timer for eggs", "open the door for me", "next week's plan", "x = 5, y =", "a=", "=", ""] {
            assert_eq!(read(s, nothing), None, "{s}");
        }
        assert_eq!(read("6*7 =", nothing), Some(Command::Sum(Ok("42".into()))));
        assert_eq!(read("1/0=", nothing), Some(Command::Sum(Err(t("sum.by_zero").into()))));
        let timer = |s: &str| read(s, nothing);
        assert_eq!(timer("Timer 10"), Some(Command::Timer(600.0)));
        assert_eq!(timer("timer 1 hour 30 minutes"), Some(Command::Timer(5400.0)));
        assert_eq!(timer("timer 90s"), Some(Command::Timer(90.0)));
        assert_eq!([timer("timer 0"), timer("timer 5 5"), timer("timer 1 hour 30")], [None, None, None]);
        assert_eq!(read("Volume to 25 %", nothing), Some(Command::Volume(25.0)));
    }
}
