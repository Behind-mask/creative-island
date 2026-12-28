//! Answers while someone types: sums, measures, money and what time it is elsewhere. Nothing is asked
//! for on the network here: the exchange rates are those that the currency tool keeps.

use crate::i18n::{decimal, t, tf, words};

#[derive(Clone, Debug, PartialEq)]
pub struct Answer {
    /// "= 12", "6.21 mi".
    pub title: String,
    /// What it is about: "10 km".
    pub about: String,
    /// Into the clipboard.
    pub copy: String,
    /// It may as well be the name of something else: that goes first.
    pub maybe: bool,
}

/// Its names, the first as it is written; how many of the smallest are in it; and which it can be
/// changed into: those of the same number.
type Unit = (&'static [&'static str], f64, u8);

const UNITS: &[Unit] = &[
    (&["mm"], 0.001, 0), (&["cm"], 0.01, 0), (&["m", "meter", "metre", "meters", "metres", "metro", "metros"], 1.0, 0), (&["km", "kilometers", "kilometres", "kilometros"], 1000.0, 0),
    (&["in", "inch", "inches", "\"", "″"], 0.0254, 0), (&["ft", "foot", "feet", "'", "′"], 0.3048, 0), (&["yd", "yard", "yards"], 0.9144, 0), (&["mi", "mile", "miles", "milla", "millas", "milha", "milhas"], 1609.344, 0),
    (&["mg"], 0.001, 1), (&["g", "gram", "grams", "gramos", "gramas"], 1.0, 1), (&["kg", "kilo", "kilos"], 1000.0, 1), (&["t", "ton", "tons", "tonne", "tonnes"], 1e6, 1),
    (&["oz", "ounce", "ounces"], 28.349523125, 1), (&["lb", "lbs", "pound", "pounds"], 453.59237, 1),
    (&["ml"], 0.001, 2), (&["l", "liter", "litre", "liters", "litres", "litro", "litros"], 1.0, 2), (&["gal", "gallon", "gallons"], 3.785411784, 2), (&["cup", "cups"], 0.2365882365, 2), (&["fl oz", "floz"], 0.0295735295625, 2),
    (&["km/h", "kmh", "kph"], 1.0 / 3.6, 3), (&["m/s"], 1.0, 3), (&["mph"], 0.44704, 3), (&["kn", "knot", "knots"], 0.514444, 3),
    (&["B", "byte", "bytes"], 1.0, 4), (&["KB"], 1e3, 4), (&["MB"], 1e6, 4), (&["GB"], 1e9, 4), (&["TB"], 1e12, 4), (&["KiB"], 1024.0, 4), (&["MiB"], 1048576.0, 4), (&["GiB"], 1073741824.0, 4),
    (&["s", "sec", "seconds"], 1.0, 5), (&["min", "minutes"], 60.0, 5), (&["h", "hours", "hour"], 3600.0, 5), (&["d", "days", "day"], 86400.0, 5), (&["weeks", "week"], 604800.0, 5),
    (&["°C", "c", "celsius", "°c"], 0.0, 6), (&["°F", "f", "fahrenheit", "°f"], 1.0, 6), (&["K", "kelvin"], 2.0, 6),
];

fn unit(s: &str) -> Option<&'static Unit> {
    // (as it is written goes first: "m" is no "M")
    UNITS.iter().find(|u| u.0.contains(&s)).or_else(|| UNITS.iter().find(|u| u.0.iter().any(|n| n.eq_ignore_ascii_case(s))))
}

fn change(v: f64, from: &Unit, to: &Unit) -> f64 {
    if from.2 != 6 {
        return v * from.1 / to.1;
    }
    let c = match from.1 as u8 {
        0 => v,
        1 => (v - 32.0) / 1.8,
        _ => v - 273.15,
    };
    match to.1 as u8 {
        0 => c,
        1 => c * 1.8 + 32.0,
        _ => c + 273.15,
    }
}

/// A few digits that count.
fn short(v: f64) -> String {
    if v == 0.0 {
        return "0".into();
    }
    let digits = (4 - v.abs().log10().floor() as i32).clamp(0, 15);
    let k = 10f64.powi(digits);
    decimal((v * k).round() / k)
}

/// "10 km", "10km", "$10", "10": the number, and what comes with it.
fn amount(s: &str) -> Option<(f64, String)> {
    let s = s.trim();
    let from = s.find(|c: char| c.is_ascii_digit())?;
    let (sign, rest) = s.split_at(from);
    let end = rest.find(|c: char| !(c.is_ascii_digit() || c == '.' || c == ',')).unwrap_or(rest.len());
    let (minus, sign) = match sign.trim().strip_prefix('-') {
        Some(r) => (-1.0, r.trim()),
        None => (1.0, sign.trim()),
    };
    let v: f64 = crate::commands::work_out(&rest[..end]).ok()?.replace(',', ".").parse().ok()?;
    let after = rest[end..].trim();
    (sign.is_empty() || after.is_empty()).then(|| (minus * v, if after.is_empty() { sign } else { after }.to_string()))
}

fn money(s: &str) -> String {
    match s {
        "$" | "dollar" | "dollars" => "USD".into(),
        "€" | "euro" | "euros" => "EUR".into(),
        "£" => "GBP".into(),
        "¥" => "JPY".into(),
        "₹" | "rupee" | "rupees" => "INR".into(),
        "₽" => "RUB".into(),
        "R$" => "BRL".into(),
        s => s.to_uppercase(),
    }
}

/// What stands before and after "in", "to", "=" and the like.
fn halves(s: &str) -> Option<(String, String)> {
    let parts: Vec<&str> = s.split_whitespace().collect();
    // (the last of them: "10 in in cm")
    let before = parts.len().checked_sub(1)?;
    let i = parts[..before].iter().rposition(|p| ["->", "→", "="].contains(p) || words("search.in").iter().any(|w| w.eq_ignore_ascii_case(p)))?;
    (i > 0).then(|| (parts[..i].join(" "), parts[i + 1..].join(" ")))
}

fn measure(s: &str) -> Option<Answer> {
    let (from, to) = halves(s)?;
    let (v, name) = amount(&from)?;
    let (a, b) = (unit(&name)?, unit(&to)?);
    (a.2 == b.2 && a.0 != b.0).then(|| {
        let n = short(change(v, a, b));
        Answer { title: format!("{n} {}", b.0[0]), about: format!("{} {}", short(v), a.0[0]), copy: n, maybe: false }
    })
}

/// `convert`: an amount from one currency to another. Without a second one: into `own`.
fn exchange(s: &str, own: &str, convert: &dyn Fn(f64, &str, &str) -> Option<f64>) -> Option<Answer> {
    let (from, to) = halves(s).unwrap_or_else(|| (s.to_string(), own.to_string()));
    let (v, name) = amount(&from)?;
    if name.is_empty() {
        return None;
    }
    let (a, b) = (money(&name), money(&to));
    if a == b || a.chars().count() != 3 || b.chars().count() != 3 {
        return None;
    }
    let got = convert(v, &a, &b)?;
    let n = if got.abs() < 1.0 { short(got) } else { decimal((got * 100.0).round() / 100.0) };
    Some(Answer { title: format!("{n} {b}"), about: format!("{} {a}", short(v)), copy: n, maybe: false })
}

/// The time in a city that has a time zone of its own.
fn elsewhere(s: &str, time: f64) -> Option<Answer> {
    let wanted = super::rank::plain(s.trim());
    if wanted.chars().count() < 4 {
        return None;
    }
    let of = |z: &chrono_tz::Tz| z.name().rsplit('/').next().unwrap_or_default().replace('_', " ");
    // ("tokyo", "time in tokyo")
    let zone = chrono_tz::TZ_VARIANTS.iter().filter(|z| {
            // (the others are old names: "US/Central", "Mexico/General")
            let n = z.name();
            n.matches('/').count() == 1 && ["Africa/", "America/", "Asia/", "Atlantic/", "Australia/", "Europe/", "Indian/", "Pacific/"].iter().any(|p| n.starts_with(p)) && !["Australia/North", "Australia/South", "Australia/West"].contains(&n)
        })
        .filter(|z| {
            let c = of(z).to_lowercase();
            c.chars().count() > 3 && (wanted == c || wanted.strip_suffix(&c).is_some_and(|b| b.ends_with(' ') && b.split_whitespace().any(|w| words("search.time_words").contains(&w))))
        }).min_by_key(|z| z.name().len())?;
    let there = chrono::DateTime::from_timestamp(time as i64, 0)?.with_timezone(zone);
    let clock = crate::clock::show(chrono::Timelike::hour(&there) * 60 + chrono::Timelike::minute(&there));
    Some(Answer { title: clock.clone(), about: format!("{} · {}", tf("search.time_in", &[("city", &of(zone))]), crate::i18n::date(&there.date_naive())), copy: clock, maybe: !wanted.contains(' ') })
}

/// "2026-12-25", "25/12/26": nobody wants to know what is left of that.
fn is_date(s: &str) -> bool {
    ['-', '/'].into_iter().any(|c| {
        let p: Vec<&str> = s.split(c).collect();
        p.len() == 3 && p.iter().all(|n| (1..=4).contains(&n.len()) && n.chars().all(|c| c.is_ascii_digit())) && (p[0].len() == 4 || p[2].len() == 4 || p.iter().all(|n| n.len() == 2))
    })
}

fn sum(s: &str) -> Option<Answer> {
    let sum = s.trim_end_matches('=').trim();
    if is_date(sum) {
        return None;
    }
    let is = sum.contains(|c: char| c.is_ascii_digit()) && sum.chars().all(|c| !c.is_alphabetic() || matches!(c, 'x' | 'X')) && sum.trim_start_matches(['-', '(']).contains(['+', '-', '*', '/', '×', '÷', '^', '%', '−', 'x', 'X']);
    let v = crate::commands::work_out(sum).ok().filter(|_| is)?;
    Some(Answer { title: format!("= {v}"), about: sum.into(), copy: v, maybe: false })
}

pub fn answer(s: &str, time: f64, own: &str, convert: &dyn Fn(f64, &str, &str) -> Option<f64>) -> Option<Answer> {
    let s = s.trim();
    // (nobody types a page of numbers)
    if s.len() > 200 {
        return None;
    }
    sum(s).or_else(|| measure(s)).or_else(|| exchange(s, own, convert)).or_else(|| elsewhere(s, time))
}

/// It may be about money: the rates are to be there.
pub fn wants_rates(s: &str) -> bool {
    amount(s).is_some_and(|(_, n)| !n.is_empty())
}

pub fn label() -> &'static str {
    t("search.answer")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n;

    fn get(s: &str) -> Option<String> {
        let rate = |v: f64, a: &str, b: &str| match (a, b) {
            ("USD", "EUR") => Some(v * 0.8),
            ("EUR", "USD") => Some(v * 1.25),
            _ => None,
        };
        answer(s, 1_798_230_600.0, "EUR", &rate).map(|a| a.title)
    }

    #[test]
    fn while_typing() {
        i18n::choose("en");
        for (s, want) in [
            ("7*12", "= 84"), ("2+2=", "= 4"), ("3 x 4", "= 12"), ("15% * 80", "= 12"), ("(1+2)*3", "= 9"),
            ("10 km in mi", "6.2137 mi"), ("10km to miles", "6.2137 mi"), ("5 ft in cm", "152.4 cm"), ("10 in in cm", "25.4 cm"), ("100 f to c", "37.778 °C"), ("0 c in f", "32 °F"), ("-40 c in f", "-40 °F"),
            ("2 kg in lb", "4.4092 lb"), ("1 GB in MB", "1000 MB"), ("90 min in h", "1.5 h"), ("120 km/h in mph", "74.565 mph"),
            ("10 usd in eur", "8 EUR"), ("$10", "8 EUR"), ("€20 to usd", "25 USD"), ("10 usd", "8 EUR"),
            ("tokyo", "05:30"), ("time in tokyo", "05:30"), ("London", "20:30"), ("new york", "15:30"),
            ("10 cm in in", "3.937 in"), ("1 byte in GB", "0.000000001 GB"), ("100/10/2", "= 5"),
        ] {
            assert_eq!(get(s).as_deref(), Some(want), "{s}");
        }
        for s in ["", "7", "word", "2024", "km", "10 km", "10 km in kg", "10 xyz in eur", "1/0", "report 2026", "a-b", "3d", "-", "12-", "10 in", "mp3 to wav", "my tokyo trip", "2026-12-25 notes", "2026-12-25", "25/12/2026", "25-12-26", "center", "central", "general", "pacific", "west"] {
            assert_eq!(get(s), None, "{s}");
        }
    }

    #[test]
    fn in_every_language() {
        for l in i18n::Lang::ALL {
            i18n::choose(l.code());
            let to = words("search.in")[0];
            assert!(get(&format!("10 km {to} mi")).is_some_and(|a| a.starts_with('6')), "{l:?}");
        }
        i18n::choose("en");
    }
}
