//! The words of the song that plays, line by line in time. They come from LRCLIB and, when it has
//! none, from NetEase. That tells both which song it is, so nothing is asked before someone turns
//! lyrics on, and only for the song on the open Music page.

use std::collections::VecDeque;
use std::sync::mpsc::{channel, Sender};
use std::sync::Arc;

use serde_json::Value;

use crate::model::{AppEvent, MediaInfo, Tx};
use crate::net::{encode_query, Request};

const LRCLIB: &str = "https://lrclib.net";
const NETEASE: &str = "https://music.163.com";
/// The same song: at most so many seconds longer or shorter.
const CLOSE: f64 = 3.0;
const KEPT: usize = 20;

#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    /// Seconds into the song.
    pub at: f64,
    pub text: String,
    /// When each word begins, and where in the text (bytes). Empty: only the line has a time.
    words: Vec<(f64, usize)>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Lyrics {
    pub lines: Vec<Line>,
}

/// "01:02.34", "01:02:34" or "1:02", in seconds.
fn time(s: &str) -> Option<f64> {
    let (m, rest) = s.trim().split_once(':')?;
    let rest = rest.replace(':', ".");
    let plain = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit() || c == '.');
    if !plain(m) || m.contains('.') || !plain(&rest) {
        return None;
    }
    Some(m.parse::<f64>().ok()? * 60.0 + rest.parse::<f64>().ok()?)
}

/// The text of a line without its `<00:12.30>` marks, and the words those are for.
fn words(s: &str) -> (String, Vec<(f64, usize)>) {
    let (mut text, mut words, mut rest) = (String::new(), Vec::new(), s);
    while let Some(at) = rest.find('<') {
        text.push_str(&rest[..at]);
        match rest[at + 1..].find('>').and_then(|end| Some((time(&rest[at + 1..at + 1 + end])?, at + end + 2))) {
            Some((t, after)) => {
                words.push((t, text.len()));
                rest = &rest[after..];
            }
            None => {
                text.push('<');
                rest = &rest[at + 1..];
            }
        }
    }
    text.push_str(rest);
    let blank = text.len() - text.trim_start().len();
    let text = text.trim().to_string();
    for w in &mut words {
        w.1 = w.1.saturating_sub(blank).min(text.len());
    }
    (text, words)
}

impl Lyrics {
    /// Read a text in the LRC format. None: no line in it has a time.
    pub fn parse(lrc: &str) -> Option<Lyrics> {
        let (mut lines, mut offset) = (Vec::new(), 0.0);
        for raw in lrc.lines() {
            let mut rest = raw.trim_start_matches('\u{feff}').trim_start();
            let mut times = Vec::new();
            while let Some((tag, after)) = rest.strip_prefix('[').and_then(|r| r.split_once(']')) {
                if let Some(t) = time(tag) {
                    times.push(t);
                } else if let Some(ms) = tag.strip_prefix("offset:").and_then(|v| v.trim().parse::<f64>().ok()) {
                    offset = ms / 1000.0;
                } else if times.is_empty() {
                    break; // [ar:...] and the like
                }
                rest = after.trim_start();
            }
            if times.is_empty() {
                continue;
            }
            let (text, words) = words(rest);
            // (with several times the marks fit only the first)
            for (i, at) in times.into_iter().enumerate() {
                lines.push(Line { at, text: text.clone(), words: if i == 0 { words.clone() } else { Vec::new() } });
            }
        }
        for l in &mut lines {
            // a positive offset shows the words earlier
            l.at = (l.at - offset).max(0.0);
            l.words.iter_mut().for_each(|w| w.0 = (w.0 - offset).max(0.0));
        }
        lines.sort_by(|a, b| a.at.total_cmp(&b.at));
        lines.iter().any(|l| !l.text.is_empty()).then_some(Lyrics { lines })
    }

    /// The line that is sung `t` seconds into the song. None: before the first one.
    pub fn line_at(&self, t: f64) -> Option<usize> {
        self.lines.partition_point(|l| l.at <= t).checked_sub(1)
    }

    /// How much of line `i` has been sung (bytes): all of it when only the line has a time.
    pub fn sung(&self, i: usize, t: f64) -> usize {
        let l = &self.lines[i];
        match l.words.iter().position(|w| w.0 > t) {
            Some(next) => l.words[next].1,
            None => l.text.len(),
        }
    }

    /// The words of line `i`, and when each begins. When only the line has a time, they are spread
    /// over it as they are long, but not slower than anyone sings.
    pub fn words_of(&self, i: usize) -> Vec<(f64, &str)> {
        const SLOWEST: f64 = 0.45;
        let l = &self.lines[i];
        if !l.words.is_empty() {
            let ends = l.words[1..].iter().map(|w| w.1).chain([l.text.len()]);
            let marked = l.words.iter().zip(ends).filter_map(|(w, end)| Some((w.0, l.text.get(w.1..end)?.trim())));
            // (what stands before the first mark belongs to it)
            let first = l.text.get(..l.words[0].1).map(str::trim).map(|t| (l.at, t));
            return first.into_iter().chain(marked).filter(|w| !w.1.is_empty()).collect();
        }
        let words: Vec<&str> = l.text.split_whitespace().collect();
        let long = self.lines.get(i + 1).map_or(f64::MAX, |n| (n.at - l.at) * 0.8).min(words.len() as f64 * SLOWEST);
        let all: usize = words.iter().map(|w| w.chars().count() + 1).sum();
        let mut before = 0;
        words.into_iter().map(|w| {
            let at = l.at + long * before as f64 / all.max(1) as f64;
            before += w.chars().count() + 1;
            (at, w)
        }).collect()
    }
}

// -- where they come from -----------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub struct Song {
    pub title: String,
    pub artist: String,
    /// Seconds; 0: not known.
    pub length: f64,
}

impl Song {
    fn is(&self, o: &Song) -> bool {
        self.title == o.title && self.artist == o.artist && (self.length - o.length).abs() < 1.0
    }
}

/// The song whose words may be asked for. A video in a browser, without an artist, is none.
fn song(m: &MediaInfo) -> Option<Song> {
    let s = Song { title: m.title.trim().into(), artist: m.artist.trim().into(), length: m.length };
    (!s.title.is_empty() && !s.artist.is_empty()).then_some(s)
}

pub struct Ask {
    pub song: Song,
    /// Ask NetEase, too, when LRCLIB has nothing.
    pub backup: bool,
}

#[derive(Debug)]
pub struct Answer(pub Song, pub Result<Option<Lyrics>, String>);

pub fn start(tx: Tx) -> Sender<Ask> {
    let (send, recv) = channel::<Ask>();
    std::thread::Builder::new()
        .name("lyrics".into())
        .spawn(move || {
            while let Ok(mut ask) = recv.recv() {
                // someone skips through songs: only the last one counts
                while let Ok(later) = recv.try_recv() {
                    ask = later;
                }
                let found = find(&ask, LRCLIB, NETEASE);
                if tx.send_event(AppEvent::Lyrics(Answer(ask.song, found))).is_err() {
                    return;
                }
            }
        })
        .expect("lyrics thread");
    send
}

fn find(ask: &Ask, lrclib: &str, netease: &str) -> Result<Option<Lyrics>, String> {
    let first = from_lrclib(&ask.song, lrclib);
    if !ask.backup || matches!(first, Ok(Some(_))) {
        return first;
    }
    match from_netease(&ask.song, netease) {
        Ok(Some(l)) => Ok(Some(l)),
        // (when the first one could not be reached, say so)
        _ => first,
    }
}

fn json(r: Request) -> Result<Option<Value>, String> {
    let r = r.limit(2_000_000).send()?;
    if r.status == 404 {
        return Ok(None);
    }
    if !r.ok() {
        return Err(crate::i18n::tf("net.status", &[("status", &r.status.to_string())]));
    }
    serde_json::from_slice(&r.body).map(Some).map_err(|_| crate::i18n::t("net.nonsense").into())
}

fn from_lrclib(s: &Song, base: &str) -> Result<Option<Lyrics>, String> {
    let read = |v: &Value| v["syncedLyrics"].as_str().and_then(Lyrics::parse);
    if s.length > 0.0 {
        let length = s.length.round().to_string();
        let q = encode_query(&[("artist_name", &s.artist), ("track_name", &s.title), ("duration", &length)]);
        if let Some(l) = json(Request::get(&format!("{base}/api/get?{q}")))?.as_ref().and_then(read) {
            return Ok(Some(l));
        }
    }
    let q = encode_query(&[("artist_name", &s.artist), ("track_name", &s.title)]);
    let all = json(Request::get(&format!("{base}/api/search?{q}")))?.unwrap_or_default();
    let fits = |v: &&Value| s.length <= 0.0 || v["duration"].as_f64().is_some_and(|d| (d - s.length).abs() <= CLOSE);
    Ok(all.as_array().into_iter().flatten().filter(fits).find_map(read))
}

/// Only letters and digits, small: for comparing names.
fn plain(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

fn from_netease(s: &Song, base: &str) -> Result<Option<Lyrics>, String> {
    // it answers only what looks like its own page
    let get = |url: String| json(Request::get(&url).header("Referer", "https://music.163.com/").header("User-Agent", "Mozilla/5.0"));
    let q = encode_query(&[("s", &format!("{} {}", s.title, s.artist)), ("type", "1"), ("limit", "10")]);
    let found = get(format!("{base}/api/search/get?{q}"))?.unwrap_or_default();
    let title = plain(&s.title);
    let fits = |v: &&Value| {
        let (name, long) = (plain(v["name"].as_str().unwrap_or("")), v["duration"].as_f64().unwrap_or(0.0) / 1000.0);
        let named = !name.is_empty() && (name.contains(&title) || title.contains(&name));
        named && (s.length <= 0.0 || (long - s.length).abs() <= CLOSE)
    };
    let Some(id) = found["result"]["songs"].as_array().into_iter().flatten().find(fits).and_then(|v| v["id"].as_u64()) else {
        return Ok(None);
    };
    let q = encode_query(&[("id", &id.to_string()), ("lv", "1"), ("kv", "1"), ("tv", "-1")]);
    let text = get(format!("{base}/api/song/lyric?{q}"))?.unwrap_or_default();
    Ok(text["lrc"]["lyric"].as_str().and_then(|l| Lyrics::parse(&without_credits(l))))
}

/// NetEase begins with who wrote the song: "[00:00.000] 作词 : Someone".
fn without_credits(lrc: &str) -> String {
    let credit = |l: &&str| {
        let text = l.rsplit(']').next().unwrap_or("");
        text.split_once([':', '：']).is_some_and(|(who, _)| {
            let who = who.trim();
            who.chars().count() <= 12 && who.chars().any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c))
        })
    };
    lrc.lines().filter(|l| !credit(l)).collect::<Vec<_>>().join("\n")
}

// -- what the page shows ------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub enum State {
    Busy,
    Found(Arc<Lyrics>),
    None,
    Failed(String),
}

#[derive(Default)]
pub struct Shelf {
    pub on: bool,
    pub backup: bool,
    songs: VecDeque<(Song, State)>, // the latest first
}

impl Shelf {
    pub fn of(&self, m: &MediaInfo) -> Option<&State> {
        let s = song(m).filter(|_| self.on)?;
        self.songs.iter().find(|(o, _)| s.is(o)).map(|(_, state)| state)
    }

    /// The question for this song, if it has not been asked yet.
    pub fn due(&mut self, m: Option<&MediaInfo>) -> Option<Ask> {
        let s = song(m?).filter(|_| self.on)?;
        if self.songs.iter().any(|(o, _)| s.is(o)) {
            return None;
        }
        self.songs.push_front((s.clone(), State::Busy));
        self.songs.truncate(KEPT);
        Some(Ask { song: s, backup: self.backup })
    }

    pub fn answer(&mut self, Answer(song, found): Answer) {
        let state = match found {
            Ok(Some(l)) => State::Found(Arc::new(l)),
            Ok(None) => State::None,
            Err(e) => State::Failed(e),
        };
        // questions passed over for this one may come again
        self.songs.retain(|(o, s)| song.is(o) || *s != State::Busy);
        if let Some(e) = self.songs.iter_mut().find(|(o, _)| song.is(o)) {
            e.1 = state;
        }
    }

    /// Ask again for what could not be had.
    pub fn retry(&mut self) {
        self.songs.retain(|(_, s)| matches!(s, State::Busy | State::Found(_)));
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::net::tests::{reply, server};

    pub fn sample() -> Lyrics {
        Lyrics::parse("[00:10.00]The first line\n[01:08.00]<01:08.00>Every <01:09.00>word <01:30.00>in time\n[01:40.00]\n[02:00.00]And the last one").unwrap()
    }

    #[test]
    fn reads_lrc() {
        let l = Lyrics::parse("\u{feff}[ar:Someone]\n[ti:x]\n[00:12.50] First\r\n[00:20][01:20.5]Twice\n[00:30:25]Hundredths\nno time\n[00:40.00]\n[bad]x").unwrap();
        let all: Vec<(f64, &str)> = l.lines.iter().map(|l| (l.at, l.text.as_str())).collect();
        assert_eq!(all, [(12.5, "First"), (20.0, "Twice"), (30.25, "Hundredths"), (40.0, ""), (80.5, "Twice")]);
        assert_eq!(Lyrics::parse("just words\n[ar:me]\n[00:01.00]"), None);
        let l = Lyrics::parse("[offset:+500]\n[00:10.00]a\n[00:00.20]b").unwrap();
        assert_eq!([l.lines[0].at, l.lines[1].at], [0.0, 9.5]);
        assert_eq!(Lyrics::parse("[00:01.00]a < b [x] <3").unwrap().lines[0].text, "a < b [x] <3");
    }

    #[test]
    fn the_line_and_word_at_a_time() {
        let l = sample();
        assert_eq!([0.0, 9.99, 10.0, 67.0, 68.0, 99.0, 100.0, 500.0].map(|t| l.line_at(t)),
                   [None, None, Some(0), Some(0), Some(1), Some(1), Some(2), Some(3)]);
        assert_eq!(l.lines[1].text, "Every word in time");
        assert_eq!([68.5, 69.5, 95.0].map(|t| &l.lines[1].text[..l.sung(1, t)]), ["Every ", "Every word ", "Every word in time"]);
        assert_eq!(l.sung(0, 10.0), l.lines[0].text.len());
        assert_eq!(l.words_of(1), [(68.0, "Every"), (69.0, "word"), (90.0, "in time")]);
        let even = l.words_of(0);
        assert_eq!(even.iter().map(|w| w.1).collect::<Vec<_>>(), ["The", "first", "line"]);
        assert!(even[0].0 == 10.0 && even[1].0 > 10.0 && even[2].0 < 12.0, "{even:?}");
        assert!(l.words_of(2).is_empty());
    }

    fn song() -> Song {
        Song { title: "Rain & Sun".into(), artist: "Ána".into(), length: 200.0 }
    }

    #[test]
    fn the_backup_only_when_it_may() {
        let (first, asked) = server(|_, s| reply(s, "404 Not Found", "{}"));
        let (second, also) = server(|req, s| {
            if req.contains("/lyric?") {
                assert!(req.contains("id=7&"), "{req}");
                reply(s, "200 OK", r#"{"lrc":{"lyric":"[00:00.000] 作词 : Someone\n[00:05.00]Hello: you"}}"#)
            } else {
                assert!(req.contains("Referer: https://music.163.com/"));
                reply(s, "200 OK", r#"{"result":{"songs":[{"id":1,"name":"Other","duration":200000},{"id":2,"name":"Rain & Sun","duration":90000},{"id":7,"name":"Rain & Sun (Live)","duration":201000}]}}"#)
            }
        });
        assert_eq!(find(&Ask { song: song(), backup: false }, &first, &second), Ok(None));
        assert_eq!(also.try_iter().count(), 0, "it was not asked");
        let l = find(&Ask { song: song(), backup: true }, &first, &second).unwrap().unwrap();
        assert_eq!((l.lines.len(), l.lines[0].text.as_str()), (1, "Hello: you"));
        assert_eq!(also.try_iter().count(), 2);
        let all: Vec<String> = asked.try_iter().collect();
        assert!(all[0].starts_with("GET /api/get?artist_name=%C3%81na&track_name=Rain%20%26%20Sun&duration=200 "), "{}", all[0]);
    }

    #[test]
    fn the_right_one_of_several() {
        let (url, _g) = server(|req, s| {
            if req.starts_with("GET /api/get") {
                return reply(s, "200 OK", r#"{"syncedLyrics":null,"plainLyrics":"x"}"#);
            }
            reply(s, "200 OK", r#"[{"duration":90,"syncedLyrics":"[00:01.00]short"},{"duration":201.5,"syncedLyrics":null},{"duration":202,"syncedLyrics":"[00:01.00]right"}]"#)
        });
        let l = find(&Ask { song: song(), backup: false }, &url, "").unwrap().unwrap();
        assert_eq!(l.lines[0].text, "right");
        let (bad, _g) = server(|_, s| reply(s, "500 Oops", ""));
        assert!(find(&Ask { song: song(), backup: true }, &bad, &bad).is_err());
    }

    #[test]
    fn asks_once_and_only_when_on() {
        let m = |title: &str, artist: &str| MediaInfo {
            title: title.into(), artist: artist.into(), app: "x".into(), playing: true, length: 200.0, position: 0.0,
            position_at: std::time::Instant::now(), can_next: true, can_prev: true, can_seek: true, art: None, cover: None,
        };
        let (a, b, video) = (m("A", "x"), m("B", "x"), m("Clip", ""));
        let mut s = Shelf::default();
        assert!(s.due(Some(&a)).is_none(), "off");
        s.on = true;
        assert!(s.due(None).is_none() && s.due(Some(&video)).is_none());
        let first = s.due(Some(&a)).unwrap();
        assert!(s.due(Some(&a)).is_none() && s.of(&a) == Some(&State::Busy));
        s.due(Some(&b)).unwrap();
        s.answer(Answer(first.song.clone(), Ok(None)));
        assert!(s.of(&a) == Some(&State::None) && s.of(&b).is_none());
        s.retry();
        assert!(s.due(Some(&a)).is_some());
        s.answer(Answer(first.song, Ok(Some(sample()))));
        assert!(matches!(s.of(&a), Some(State::Found(_))));
        s.on = false;
        assert!(s.of(&a).is_none());
    }
}
