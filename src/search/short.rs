//! Short words of one's own: "gh" for a web page, "sp" for a program, "adr" for a text. One is made by
//! typing "gh = github.com", or with Tab on a result. They are kept in the settings: the word, and what
//! it means: a key (as `Item::key`), an address, or "text:" and a text.

use super::{by_key, icon, rank::plain, rank::Wanted, Act, Item, Known};
use crate::draw::Icon;
use crate::i18n::{t, tf};

const LONG: usize = 20;
/// Stands in an address for what is typed after the word.
const REST: &str = "{q}";

/// Whether it can be one: no sum, no address, no sentence.
fn is_word(w: &str) -> bool {
    (1..=LONG).contains(&w.chars().count()) && w.chars().any(char::is_alphabetic) && w.chars().all(|c| c.is_alphanumeric() || c == '-' || c == '_')
}

/// "github.com/x" is an address, "see you." is none.
fn address(s: &str) -> Option<String> {
    if s.contains(char::is_whitespace) {
        return None;
    }
    if ["https://", "http://"].iter().any(|b| s.strip_prefix(b).is_some_and(|r| !r.is_empty())) {
        return Some(s.into());
    }
    let host = s.split(['/', '?', '#']).next()?.split(':').next()?;
    let (name, last) = host.rsplit_once('.')?;
    let good = !name.is_empty() && last.len() >= 2 && last.chars().all(|c| c.is_ascii_alphabetic()) && host.chars().all(|c| c.is_alphanumeric() || c == '.' || c == '-');
    good.then(|| format!("https://{s}"))
}

/// A long text in a few words.
fn brief(s: &str) -> String {
    if s.chars().count() <= 60 { s.into() } else { s.chars().take(59).chain(['…']).collect() }
}

/// An offer to remember `word`; `to`: what it is to mean, and `name` how to call that.
pub fn offer(word: &str, to: &str, name: &str, k: &Known) -> Option<Item> {
    // (it is said when it means something already)
    let now = k.words.iter().find(|(w, t)| is_same(w, word) && *t != to).map(|(_, t)| tf("search.learn_instead", &[("to", &told(t))]));
    let how = if to.starts_with("text:") { "search.learn_copies" } else { "search.learn_opens" };
    is_word(word).then(|| Item {
        key: String::new(), title: tf(how, &[("word", word), ("to", name)]), about: now.unwrap_or_default(), kind: t("search.words"), sign: icon(Icon::Plus), act: Act::Learn(word.into(), to.into()),
    })
}

/// "gh = github.com": what that can mean.
pub fn offers(typed: &str, k: &Known) -> Vec<Item> {
    let Some((word, to)) = typed.split_once('=').map(|(w, to)| (w.trim(), to.trim())).filter(|(_, to)| !to.is_empty()) else { return Vec::new() };
    let page = address(to).and_then(|a| offer(word, &a, to, k));
    let best = Wanted::new(to).and_then(|w| k.apps.iter().filter_map(|p| Some((w.fits(&p.name)?, p))).filter(|(v, _)| *v >= 800).max_by_key(|(v, _)| *v));
    let program = best.and_then(|(_, p)| offer(word, &p.key, &p.name, k));
    page.into_iter().chain(program).chain(offer(word, &format!("text:{to}"), &brief(to), k)).collect()
}

/// What a word means; `rest`: what was typed after it.
fn item(word: &str, to: &str, rest: &str, k: &Known) -> Option<Item> {
    let kind = t("search.words");
    if let Some(text) = to.strip_prefix("text:") {
        return Some(Item { key: String::new(), title: brief(text), about: format!("“{word}”"), kind, sign: icon(Icon::Clipboard), act: Act::Copy(text.into()) });
    }
    if to.starts_with("https://") || to.starts_with("http://") {
        let q = crate::net::encode_query(&[("", rest)]);
        let url = to.replace(REST, q.trim_start_matches('='));
        let host = to.split("://").nth(1).and_then(|r| r.split(['/', '?', '#']).next()).unwrap_or(to).trim_start_matches("www.");
        let title = if rest.is_empty() { host.into() } else { format!("{host}: {rest}") };
        return Some(Item { key: String::new(), title, about: format!("“{word}” · {}", brief(to)), kind, sign: icon(Icon::ChevronRight), act: Act::Url(url) });
    }
    by_key(to, k)
}

/// The word that was typed, with something behind it if it takes that.
pub fn meant(typed: &str, k: &Known) -> Option<Item> {
    let (first, rest) = typed.split_once(char::is_whitespace).map_or((typed, ""), |(a, b)| (a, b.trim()));
    let (word, to) = k.words.iter().find(|(w, _)| plain(w) == plain(first))?;
    if !rest.is_empty() && !(to.starts_with("http") && to.contains(REST)) {
        return None;
    }
    item(word, to, rest, k)
}

/// The words that begin with this.
pub fn begun<'a>(typed: &'a str, k: &'a Known) -> impl Iterator<Item = Item> + 'a {
    let small = plain(typed);
    k.words.iter().filter(move |(w, _)| plain(w).starts_with(&small)).filter_map(|(w, to)| item(w, to, "", k))
}

/// The word that something was found with, or can be.
pub fn word_of<'a>(i: &Item, k: &'a Known) -> Option<&'a str> {
    // (of two addresses that fit, the longer one)
    k.words.iter().filter(|(_, to)| match &i.act {
        Act::Copy(s) => to.strip_prefix("text:") == Some(s),
        Act::Url(u) => to.split_once(REST).map_or(u == *to, |(a, _)| u.starts_with(a)),
        _ => !i.key.is_empty() && **to == i.key,
    }).max_by_key(|(_, to)| to.len()).map(|(w, _)| w.as_str())
}

/// The same word, however it is written: "GH" is "gh".
pub fn is_same(a: &str, b: &str) -> bool {
    plain(a) == plain(b)
}

/// The word that was typed just now, if it means the same as this one.
pub fn said<'a>(typed: &str, other: &str, k: &'a Known) -> Option<&'a str> {
    let first = typed.split_whitespace().next()?;
    k.words.iter().find(|(w, to)| is_same(w, first) && k.words.get(other) == Some(to)).map(|(w, _)| w.as_str())
}

/// How the settings show what a word means.
pub fn told(to: &str) -> String {
    let s = to.strip_prefix("text:").map(|t| format!("“{t}”")).unwrap_or_else(|| {
        let file = to.strip_prefix("file:").map(|f| f.rsplit(['/', '\\']).next().unwrap_or(f));
        file.or(to.strip_prefix("id:").map(|i| i.split(['_', '!']).next().unwrap_or(i))).or(to.strip_prefix("do:")).unwrap_or(to).into()
    });
    brief(&s)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::search::view::tests::known;

    #[test]
    fn made_by_typing() {
        let k = known();
        let to = |s: &str| offers(s, &k).into_iter().map(|i| i.act).collect::<Vec<_>>();
        let learn = |w: &str, to: &str| Act::Learn(w.into(), to.into());
        assert_eq!(to("gh = github.com/me"), [learn("gh", "https://github.com/me"), learn("gh", "text:github.com/me")]);
        assert_eq!(to("sp=spotify"), [learn("sp", "file:C:\\Apps\\spotify.exe"), learn("sp", "text:spotify")]);
        assert_eq!(to("adr = 1 Long Road, Far = Away"), [learn("adr", "text:1 Long Road, Far = Away")]);
        for s in ["7*12 =", "5 = 5", "gh =", "two words = x", "https://a.example/?a=b", "a.b = c", "x"] {
            assert!(to(s).is_empty(), "{s}");
        }
        assert_eq!([address("see you."), address("1.5"), address("a b.com"), address("https://")], [None, None, None, None]);
    }

    #[test]
    fn what_they_do() {
        let mut k = known();
        k.words = [("w", "https://en.wikipedia.org/w/index.php?search={q}"), ("sp", "file:C:\\Apps\\spotify.exe"), ("adr", "text:1 Long Road"), ("gone", "file:C:\\gone.exe")]
            .map(|(a, b)| (a.to_string(), b.to_string())).into();
        let act = |s: &str| meant(s, &k).map(|i| i.act);
        assert_eq!(act("w grey cats & co"), Some(Act::Url("https://en.wikipedia.org/w/index.php?search=grey%20cats%20%26%20co".into())));
        assert_eq!(act("W"), Some(Act::Url("https://en.wikipedia.org/w/index.php?search=".into())));
        assert_eq!(act("sp"), Some(Act::Open("file:C:\\Apps\\spotify.exe".into())));
        assert_eq!([act("sp more"), act("gone"), act("s")], [None, None, None], "it takes nothing more; it is gone; it is another");
        assert_eq!(act("adr"), Some(Act::Copy("1 Long Road".into())));
        assert_eq!(begun("a", &k).count(), 1);
        for w in ["w", "sp", "adr"] {
            assert_eq!(word_of(&meant(w, &k).unwrap(), &k), Some(w));
        }
        // one address within another; the same word written in another way
        k.words = [("GH", "https://github.com"), ("gm", "https://github.com/me")].map(|(a, b)| (a.to_string(), b.to_string())).into();
        assert_eq!(word_of(&meant("gm", &k).unwrap(), &k), Some("gm"));
        assert!(offers("gh = x.org", &k)[0].about.contains("https://github.com") && offers("other = x.org", &k)[0].about.is_empty());
        k.words.insert("zz".into(), "https://github.com".into());
        assert_eq!(said("zz", "GH", &k), Some("zz"));
        assert_eq!(["file:C:\\Apps\\a.exe", "do:lock", "text:x", "https://a.example"].map(told), ["a.exe", "lock", "“x”", "https://a.example"]);
    }
}
