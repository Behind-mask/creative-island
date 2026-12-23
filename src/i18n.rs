//! The app's texts in seven languages: one file each in `src/lang`, built in.
//!
//! `t("key")` gives a text, `tf` fills in its {names}, `tn` picks the form for a number. A
//! text missing in a language comes in English. Except for the English ones, the texts were
//! written by a machine and still need a reader who speaks the language.

use std::collections::HashMap;
use std::sync::OnceLock;

use serde::Deserialize;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lang {
    En,
    Id,
    Ms,
    Ar,
    Ru,
    Es,
    Pt,
}

impl Lang {
    pub const ALL: [Lang; 7] = [Lang::En, Lang::Id, Lang::Ms, Lang::Ar, Lang::Ru, Lang::Es, Lang::Pt];

    pub fn code(self) -> &'static str {
        ["en", "id", "ms", "ar", "ru", "es", "pt"][self as usize]
    }

    /// What its speakers call it.
    pub fn name(self) -> &'static str {
        ["English", "Bahasa Indonesia", "Bahasa Melayu", "العربية", "Русский", "Español", "Português"][self as usize]
    }

    /// Its English name, for those who are told in English what to do.
    pub fn english(self) -> &'static str {
        ["English", "Indonesian", "Malay", "Arabic", "Russian", "Spanish", "Portuguese"][self as usize]
    }

    /// From a code or a longer name: "pt", "pt-BR", "ar_EG.UTF-8".
    pub fn from_tag(tag: &str) -> Option<Lang> {
        let code = tag.split(['-', '_', '.', '@']).next().unwrap_or("").to_lowercase();
        let code = if code == "in" { "id" } else { &code }; // an old code for Indonesian
        Lang::ALL.into_iter().find(|l| l.code() == code)
    }

    fn texts(self) -> &'static Texts {
        static ALL: [OnceLock<Texts>; 7] = [const { OnceLock::new() }; 7];
        ALL[self as usize].get_or_init(|| serde_json::from_str(self.file()).unwrap_or_default())
    }

    fn file(self) -> &'static str {
        match self {
            Lang::En => include_str!("lang/en.json"),
            Lang::Id => include_str!("lang/id.json"),
            Lang::Ms => include_str!("lang/ms.json"),
            Lang::Ar => include_str!("lang/ar.json"),
            Lang::Ru => include_str!("lang/ru.json"),
            Lang::Es => include_str!("lang/es.json"),
            Lang::Pt => include_str!("lang/pt.json"),
        }
    }

    /// Which form goes with a whole number, by the rules of the Unicode CLDR.
    fn form(self, n: u64) -> &'static str {
        let (n10, n100) = (n % 10, n % 100);
        match self {
            Lang::Id | Lang::Ms => "other",
            Lang::En | Lang::Es | Lang::Pt => if n == 1 { "one" } else { "other" },
            Lang::Ru => match (n10, n100) {
                (1, h) if h != 11 => "one",
                (2..=4, h) if !(12..=14).contains(&h) => "few",
                _ => "many",
            },
            Lang::Ar => match (n, n100) {
                (0, _) => "zero",
                (1, _) => "one",
                (2, _) => "two",
                (_, 3..=10) => "few",
                (_, 11..=99) => "many",
                _ => "other",
            },
        }
    }
}

type Texts = HashMap<String, Text>;

#[derive(Deserialize)]
#[serde(untagged)]
enum Text {
    One(String),
    Forms(HashMap<String, String>),
}

// Threads of the app share the language; tests run side by side and must not.
#[cfg(not(test))]
mod now {
    use super::Lang;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static NOW: AtomicUsize = AtomicUsize::new(0);

    pub fn get() -> Lang {
        Lang::ALL[NOW.load(Ordering::Relaxed)]
    }

    pub fn set(l: Lang) {
        NOW.store(l as usize, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod now {
    use super::Lang;
    use std::cell::Cell;

    thread_local!(static NOW: Cell<Lang> = const { Cell::new(Lang::En) });

    pub fn get() -> Lang {
        NOW.get()
    }

    pub fn set(l: Lang) {
        NOW.set(l);
    }
}

/// The language in use.
pub fn current() -> Lang {
    now::get()
}

/// Use a language: "system" or a code. Whether that changed anything.
pub fn choose(setting: &str) -> bool {
    let new = Lang::from_tag(setting).unwrap_or_else(system);
    let changed = new != current();
    now::set(new);
    changed
}

/// The system's language, English when it is none of ours.
pub fn system() -> Lang {
    static SYSTEM: OnceLock<Lang> = OnceLock::new();
    *SYSTEM.get_or_init(|| system_tag().and_then(|t| Lang::from_tag(&t)).unwrap_or(Lang::En))
}

#[cfg(unix)]
fn system_tag() -> Option<String> {
    ["LC_ALL", "LC_MESSAGES", "LANG"].iter().find_map(|k| std::env::var(k).ok().filter(|v| !v.is_empty()))
}

#[cfg(windows)]
fn system_tag() -> Option<String> {
    let mut name = [0u16; 85]; // LOCALE_NAME_MAX_LENGTH
    let n = unsafe { windows::Win32::Globalization::GetUserDefaultLocaleName(&mut name) };
    (n > 1).then(|| String::from_utf16_lossy(&name[..n as usize - 1]))
}

fn find(key: &str) -> Option<(Lang, &'static Text)> {
    [current(), Lang::En].into_iter().find_map(|l| l.texts().get(key).map(|t| (l, t)))
}

/// A text in the language in use.
pub fn t(key: &str) -> &'static str {
    match find(key) {
        Some((_, Text::One(s))) => s,
        Some((_, Text::Forms(f))) => f.get("other").map_or("", String::as_str),
        None => {
            debug_assert!(false, "no text {key}");
            ""
        }
    }
}

/// The words a text lists, with commas between them: the language's own and the English ones.
pub fn words(key: &str) -> Vec<&'static str> {
    let of = |l: Lang| match l.texts().get(key) {
        Some(Text::One(s)) => s.split(',').map(str::trim).filter(|w| !w.is_empty()).collect(),
        _ => Vec::new(),
    };
    let mut all: Vec<&'static str> = of(current());
    if current() != Lang::En {
        all.extend(of(Lang::En));
    }
    all
}

/// The language writes 1.000,5 and not 1,000.5.
pub fn comma_decimals() -> bool {
    matches!(current(), Lang::Id | Lang::Ru | Lang::Es | Lang::Pt)
}

fn fill(text: &str, values: &[(&str, &str)]) -> String {
    let mut out = String::with_capacity(text.len() + 16);
    let mut rest = text;
    // (once from left to right: a value may have braces of its own)
    while let Some(at) = rest.find('{') {
        out.push_str(&rest[..at]);
        let value = rest[at..].find('}').and_then(|end| {
            values.iter().find(|(n, _)| *n == &rest[at + 1..at + end]).map(|(_, v)| (*v, at + end + 1))
        });
        match value {
            Some((v, after)) => {
                out.push_str(v);
                rest = &rest[after..];
            }
            None => {
                out.push('{');
                rest = &rest[at + 1..];
            }
        }
    }
    out + rest
}

/// A text with its {names} filled in.
pub fn tf(key: &str, values: &[(&str, &str)]) -> String {
    fill(t(key), values)
}

/// The text for a number of things: "{n} minutes".
pub fn tn(key: &str, n: u64) -> String {
    let text = match find(key) {
        Some((l, Text::Forms(f))) => f.get(l.form(n)).or(f.get("other")).map_or("", String::as_str),
        _ => t(key),
    };
    fill(text, &[("n", &n.to_string())])
}

/// A length of time in words: "45 seconds", "5 minutes", "1 hour"; "1:30" for the rest.
pub fn duration(seconds: f64) -> String {
    let s = seconds.round().max(0.0) as u64;
    match (s / 3600, s / 60, s % 60) {
        (h, _, 0) if h > 0 && s % 3600 == 0 => tn("hours", h),
        (_, 0, s) => tn("seconds", s),
        (_, m, 0) => tn("minutes", m),
        _ => crate::draw::mmss(seconds),
    }
}

/// "25 min", "1.5 min"; shorter than a minute: "10 seconds"
pub fn minutes(m: f64) -> String {
    if m < 1.0 { duration((m * 60.0).round()) } else { tf("timer.min", &[("n", &decimal((m * 100.0).round() / 100.0))]) }
}

/// A number with the comma or point of the language.
pub fn decimal(v: f64) -> String {
    let s = v.to_string();
    if comma_decimals() { s.replace('.', ",") } else { s }
}

/// A day close by: "Today", "Tomorrow", else "Thu 24 Dec".
pub fn near_day(d: chrono::NaiveDate, today: chrono::NaiveDate) -> String {
    use chrono::Datelike;
    match (d - today).num_days() {
        0 => t("today").into(),
        1 => t("tomorrow").into(),
        _ => {
            let weekday = t(&format!("weekday.{}", d.weekday().num_days_from_monday()));
            let month = t(&format!("month.{}", d.month()));
            tf("date.short", &[("weekday", weekday), ("day", &d.day().to_string()), ("month", month)])
        }
    }
}

/// A day, the way it stands in the notch's header: "Tue 22 Dec 2026".
pub fn date(d: &impl chrono::Datelike) -> String {
    let weekday = t(&format!("weekday.{}", d.weekday().num_days_from_monday()));
    let month = t(&format!("month.{}", d.month()));
    tf("date.header", &[("weekday", weekday), ("day", &d.day().to_string()), ("month", month), ("year", &d.year().to_string())])
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    fn names(s: &str) -> BTreeSet<&str> {
        s.split('{').skip(1).filter_map(|r| r.split('}').next()).collect()
    }

    #[test]
    fn every_language_has_every_text() {
        let en = Lang::En.texts();
        assert!(en.len() > 100);
        for l in Lang::ALL {
            let texts: Texts = serde_json::from_str(l.file()).unwrap_or_else(|e| panic!("{}: {e}", l.code()));
            // (a key given twice would be lost without a word)
            let lines = l.file().lines().filter(|s| s.starts_with("  \"")).count();
            assert_eq!(lines, texts.len(), "{}: a key is there twice", l.code());
            for k in en.keys() {
                assert!(texts.contains_key(k), "{} lacks {k}", l.code());
            }
            for (k, text) in &texts {
                match (text, en.get(k).unwrap_or_else(|| panic!("{}: nobody uses {k}", l.code()))) {
                    (Text::One(a), Text::One(b)) => {
                        assert!(!a.trim().is_empty(), "{} {k}", l.code());
                        assert_eq!(names(a), names(b), "{} {k}", l.code());
                    }
                    (Text::Forms(a), Text::Forms(_)) => {
                        let needed: BTreeSet<&str> = (0..200).map(|n| l.form(n)).chain(["other"]).collect();
                        let have: BTreeSet<&str> = a.keys().map(String::as_str).collect();
                        assert_eq!(have, needed, "{} {k}", l.code());
                        for (form, s) in a {
                            // "one minute" may do without the number
                            let bare = matches!(form.as_str(), "zero" | "one" | "two") && names(s).is_empty();
                            assert!(bare || names(s) == BTreeSet::from(["n"]), "{} {k} {form}", l.code());
                        }
                    }
                    _ => panic!("{} {k}: with forms in one language, without in the other", l.code()),
                }
            }
        }
    }

    /// The first letter decides the direction of a line.
    #[test]
    fn arabic_lines_begin_in_arabic() {
        let arabic = |c: char| ('\u{600}'..='\u{6ff}').contains(&c);
        for (k, text) in Lang::Ar.texts() {
            let all: Vec<&String> = match text {
                Text::One(s) => vec![s],
                Text::Forms(f) => f.values().collect(),
            };
            for s in all {
                let mut plain = String::new();
                let mut depth = 0;
                for c in s.chars() {
                    match c {
                        '{' => depth += 1,
                        '}' => depth -= 1,
                        c if depth == 0 => plain.push(c),
                        _ => {}
                    }
                }
                if let Some(c) = plain.chars().find(|c| c.is_alphabetic()) {
                    assert!(arabic(c), "{k}: {s}");
                }
            }
        }
    }

    #[test]
    fn forms_of_numbers() {
        let forms = |l: Lang, n: &[u64]| n.iter().map(|n| l.form(*n)).collect::<Vec<_>>();
        assert_eq!(forms(Lang::Ru, &[1, 2, 5, 11, 12, 21, 22, 25, 111]),
                   ["one", "few", "many", "many", "many", "one", "few", "many", "many"]);
        assert_eq!(forms(Lang::Ar, &[0, 1, 2, 3, 10, 11, 99, 100, 102, 103, 111]),
                   ["zero", "one", "two", "few", "few", "many", "many", "other", "other", "few", "many"]);
        assert_eq!(forms(Lang::Id, &[0, 1, 2]), ["other"; 3]);
        choose("ru");
        assert_eq!([1, 3, 5].map(|n| tn("minutes", n)), ["1 минута", "3 минуты", "5 минут"]);
        choose("en");
        assert_eq!([1, 3].map(|n| tn("minutes", n)), ["1 minute", "3 minutes"]);
        assert_eq!([45.0, 60.0, 90.0, 3600.0, 5400.0].map(duration), ["45 seconds", "1 minute", "1:30", "1 hour", "90 minutes"]);
    }

    #[test]
    fn finds_the_language() {
        for (tag, l) in [
            ("en_IN", Some(Lang::En)), ("pt-BR", Some(Lang::Pt)), ("ar_EG.UTF-8", Some(Lang::Ar)), ("in_ID", Some(Lang::Id)),
            ("ms@latin", Some(Lang::Ms)), ("RU", Some(Lang::Ru)), ("de_DE", None), ("C", None), ("", None), ("system", None),
        ] {
            assert_eq!(Lang::from_tag(tag), l, "{tag}");
        }
        assert!(choose("es") && !choose("es") && current() == Lang::Es);
    }

    #[test]
    fn fills_in() {
        assert_eq!(fill("{a} and {b}, {c} {", &[("a", "{b}"), ("b", "2")]), "{b} and 2, {c} {");
        let d = chrono::NaiveDate::from_ymd_opt(2026, 12, 22).unwrap();
        assert_eq!(date(&d), "Tue 22 Dec 2026");
        choose("es");
        assert_eq!(date(&d), "mar 22 dic 2026");
    }
}
