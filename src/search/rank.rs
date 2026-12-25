//! How well something fits what is typed: whole names, their beginnings, initials, and names with a
//! small typing mistake. What someone opens often comes first.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// Half of what was opened so long ago (seconds) still counts.
const FORGETS: f64 = 14.0 * 86400.0;
/// So many are remembered.
const MOST: usize = 300;

/// Small letters, without their accents: "É" is found with "e".
pub fn plain(s: &str) -> String {
    s.chars().flat_map(char::to_lowercase).map(|c| match c {
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' => 'a',
        'ç' | 'ć' | 'č' => 'c',
        'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ě' => 'e',
        'ì' | 'í' | 'î' | 'ï' | 'ī' | 'ı' => 'i',
        'ñ' | 'ń' => 'n',
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'ō' => 'o',
        'ù' | 'ú' | 'û' | 'ü' | 'ū' => 'u',
        'ý' | 'ÿ' => 'y',
        'š' | 'ś' => 's',
        'ž' | 'ź' | 'ż' => 'z',
        'ё' => 'е',
        'أ' | 'إ' | 'آ' => 'ا',
        c => c,
    }).filter(|c| *c != '\u{307}').collect()
}

/// The words of a name as it is written: also those within "VisualStudio".
fn words(name: &str) -> Vec<String> {
    let (mut all, mut now, mut small) = (Vec::new(), String::new(), false);
    for c in name.chars() {
        if !c.is_alphanumeric() || c.is_uppercase() && small {
            all.extend((!now.is_empty()).then(|| std::mem::take(&mut now)));
        }
        if c.is_alphanumeric() {
            now.push(c);
        }
        small = c.is_lowercase();
    }
    all.extend((!now.is_empty()).then_some(now));
    all.iter().map(|w| plain(w)).collect()
}

/// How many letters are wrong, missing, too many, or changed places; None: more than `most`.
fn mistakes(a: &[char], b: &[char], most: usize) -> Option<usize> {
    if a.len().abs_diff(b.len()) > most {
        return None;
    }
    let mut rows = [vec![0; b.len() + 1], (0..=b.len()).collect::<Vec<usize>>(), vec![0; b.len() + 1]];
    for i in 1..=a.len() {
        rows[2][0] = i;
        for j in 1..=b.len() {
            let same = (a[i - 1] != b[j - 1]) as usize;
            let mut n = (rows[1][j] + 1).min(rows[2][j - 1] + 1).min(rows[1][j - 1] + same);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                n = n.min(rows[0][j - 2] + 1);
            }
            rows[2][j] = n;
        }
        if rows[2].iter().all(|n| *n > most) {
            return None;
        }
        rows.rotate_left(1);
    }
    Some(rows[1][b.len()]).filter(|n| *n <= most)
}

/// Something that is searched for, made ready once for all names.
pub struct Wanted {
    all: String,
    parts: Vec<String>,
}

impl Wanted {
    pub fn new(s: &str) -> Option<Wanted> {
        let all = plain(s.trim());
        let parts: Vec<String> = all.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(String::from).collect();
        (!all.is_empty()).then_some(Wanted { all, parts })
    }

    /// The larger, the better; None: it does not fit. At most 1000.
    pub fn fits(&self, name: &str) -> Option<i32> {
        let small = plain(name);
        let short = |v: i32| v - (small.chars().count() as i32).min(60) / 2;
        if small == self.all {
            return Some(1000);
        }
        if small.starts_with(&self.all) {
            return Some(short(900));
        }
        let words = words(name);
        let whole: String = words.concat();
        let wanted: String = self.parts.concat();
        // (each word begins one of the name's; in its order is better)
        if !self.parts.is_empty() && self.parts.iter().all(|w| words.iter().any(|n| n.starts_with(w))) {
            let first = words.iter().position(|n| n.starts_with(&self.parts[0])).unwrap_or(0) as i32;
            return Some(short(800 - 10 * first.min(5)));
        }
        let long = wanted.chars().count();
        if long > 1 {
            let first: String = words.iter().filter_map(|w| w.chars().next()).collect();
            if first.starts_with(&wanted) {
                return Some(short(760));
            }
            // ("vscode", "ppoint": the beginnings of the words, one after the other)
            if initials(&words, &wanted) {
                return Some(short(700));
            }
            if long > 2 && (small.contains(&self.all) || whole.contains(&wanted)) {
                return Some(short(600));
            }
        }
        let most = match long {
            0..=3 => 0,
            4..=7 => 1,
            _ => 2,
        };
        if most == 0 {
            return None;
        }
        let typed: Vec<char> = wanted.chars().collect();
        let near = |of: &str| {
            let of: Vec<char> = of.chars().collect();
            // (only its beginning may be typed yet; the first letter is almost never the wrong one)
            // (of a short word that would be half of all there is: only the whole one counts)
            let ends = if typed.len() < 6 { of.len() } else { typed.len().saturating_sub(most) }..=(typed.len() + most).min(of.len());
            // (a whole word is meant more likely than the beginning of one)
            (of.first() == typed.first()).then(|| ends.filter_map(|n| Some(60 * mistakes(&typed, &of[..n], most)? as i32 + if n < of.len() { 35 } else { 0 })).min()).flatten()
        };
        words.iter().chain([&whole]).filter_map(|w| near(w)).min().map(|n| short(480 - n))
    }
}

/// Whether `s` is made of the beginnings of these words, in their order, without leaving out the first.
fn initials(words: &[String], s: &str) -> bool {
    let Some((first, rest)) = words.split_first() else { return s.is_empty() };
    if s.is_empty() {
        return true;
    }
    let same = first.chars().zip(s.chars()).take_while(|(a, b)| a == b).count();
    (1..=same).rev().any(|n| {
        let left = &s[s.char_indices().nth(n).map_or(s.len(), |(i, _)| i)..];
        // (a word in between may be left out)
        left.is_empty() || (0..rest.len()).any(|i| initials(&rest[i..], left))
    })
}

/// What was opened: how often, and when the last time (Unix seconds).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Used {
    pub all: BTreeMap<String, (f64, f64)>,
}

impl Used {
    fn now(&(n, at): &(f64, f64), time: f64) -> f64 {
        n * 0.5f64.powf((time - at).max(0.0) / FORGETS)
    }

    pub fn note(&mut self, key: &str, time: f64) {
        let e = self.all.entry(key.into()).or_insert((0.0, time));
        *e = (Used::now(e, time) + 1.0, time);
        while self.all.len() > MOST {
            let Some(least) = self.all.iter().min_by(|a, b| Used::now(a.1, time).total_cmp(&Used::now(b.1, time))).map(|(k, _)| k.clone()) else { return };
            self.all.remove(&least);
        }
    }

    /// What that is worth, up to 130.
    pub fn bonus(&self, key: &str, time: f64) -> i32 {
        self.all.get(key).map_or(0, |e| (45.0 * (1.0 + Used::now(e, time)).ln()).min(130.0) as i32)
    }

    /// The keys, what is used most first.
    pub fn often(&self, time: f64) -> Vec<&str> {
        let mut all: Vec<_> = self.all.iter().map(|(k, e)| (Used::now(e, time), k.as_str())).filter(|(n, _)| *n > 0.05).collect();
        all.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(b.1)));
        all.into_iter().map(|(_, k)| k).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn best<'a>(wanted: &str, names: &[&'a str]) -> Vec<&'a str> {
        let w = Wanted::new(wanted).unwrap();
        let mut all: Vec<_> = names.iter().filter_map(|n| Some((w.fits(n)?, *n))).collect();
        all.sort_by_key(|(v, _)| -v);
        all.into_iter().map(|(_, n)| n).collect()
    }

    const ALL: &[&str] = &["Visual Studio Code", "Visual Studio Installer", "Word", "WordPad", "PowerPoint", "Microsoft Edge", "Microsoft Excel", "Paint", "Google Chrome", "Calculator", "Café Player", "Settings", "BitChord", "Spotify", "File Explorer", "OneNote"];

    #[test]
    fn the_best_comes_first() {
        for (typed, want) in [
            ("word", "Word"), ("wo", "Word"), ("vsc", "Visual Studio Code"), ("code", "Visual Studio Code"), ("vscode", "Visual Studio Code"), ("studio inst", "Visual Studio Installer"),
            ("edge", "Microsoft Edge"), ("chrome", "Google Chrome"), ("gc", "Google Chrome"), ("cafe", "Café Player"), ("ppoint", "PowerPoint"), ("chord", "BitChord"), ("note", "OneNote"), ("CALC", "Calculator"),
            // typing mistakes: one too few, one too many, a wrong one, two that changed places
            ("chrme", "Google Chrome"), ("spottify", "Spotify"), ("calculater", "Calculator"), ("piant", "Paint"), ("exel", "Microsoft Excel"), ("setings", "Settings"),
        ] {
            assert_eq!(best(typed, ALL).first(), Some(&want), "{typed}: {:?}", best(typed, ALL));
        }
        assert!(best("xq", ALL).is_empty() && best("zzzzzz", ALL).is_empty() && Wanted::new("  ").is_none());
        // short words are taken as they are
        assert!(!best("pai", ALL).contains(&"Word"));
        assert_eq!(best("calc", &["Reset the cache", "Calculator"]), ["Calculator"]);
    }

    #[test]
    fn what_is_opened_often_moves_up() {
        let (mut u, day) = (Used::default(), 86400.0);
        for i in 0..5 {
            u.note("pad", i as f64 * day);
        }
        let t = 5.0 * day;
        assert!(u.bonus("pad", t) > 50 && u.bonus("other", t) == 0);
        assert!(u.bonus("pad", t + 60.0 * day) < u.bonus("pad", t) / 3, "that is long ago");
        u.note("new", t);
        assert_eq!(u.often(t), ["pad", "new"]);
        for i in 0..400 {
            u.note(&format!("k{i}"), t + 1.0);
        }
        assert!(u.all.len() == MOST && u.all.contains_key("pad"), "the least used ones go");
        assert!((0..2000).fold(Used::default(), |mut u, _| { u.note("a", t); u }).bonus("a", t) <= 130);
    }
}
