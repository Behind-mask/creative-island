//! Events from calendar links (.ics / webcal://) and files: read every 15 minutes on a thread
//! of its own, which says what the next two days bring and, for the Calendar page, what is in
//! a month. Repeating events (RRULE, EXDATE, moved or cancelled occurrences) are expanded with the `rrule` crate.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

use chrono::{Datelike, NaiveDate, NaiveDateTime, NaiveTime, TimeZone, Utc};

use crate::days;
use crate::i18n::t;
use crate::model::{AppEvent, CalendarStatus, Event, Meeting, Tx};
use crate::store::{data_dir, write_atomic};

const EVERY: Duration = Duration::from_secs(15 * 60);
const DAY: f64 = 86400.0;

/// What to do for the window.
pub enum Ask {
    /// These are the calendars; read them now.
    Links(Vec<String>),
    /// Say what is in this month (its first day), also after each time they are read.
    Month(NaiveDate),
}

/// Start reading the calendars.
pub fn start(tx: Tx, urls: Vec<String>) -> Sender<Ask> {
    let (send, recv) = channel::<Ask>();
    std::thread::Builder::new()
        .name("calendar".into())
        .spawn(move || {
            let mut all = Calendars { urls, texts: HashMap::new() };
            let (mut month, mut next) = (None, Instant::now());
            loop {
                if next <= Instant::now() {
                    let errors = all.read();
                    let meetings = all.meetings(Utc::now().timestamp() as f64);
                    let status = CalendarStatus { calendars: all.urls.len(), meetings: meetings.len(), errors };
                    if tx.send_event(AppEvent::Meetings(meetings)).is_err() {
                        return;
                    }
                    let _ = tx.send_event(AppEvent::CalendarStatus(status));
                    next = Instant::now() + EVERY;
                }
                if let Some(m) = month {
                    let (lo, hi) = weeks(m);
                    let _ = tx.send_event(AppEvent::Month(m, all.events(days::at(days::plus(lo, -7), 0), days::at(hi, 0))));
                }
                match recv.recv_timeout(next.saturating_duration_since(Instant::now())) {
                    Ok(Ask::Links(urls)) => (all.urls, next) = (urls, Instant::now()),
                    Ok(Ask::Month(m)) => month = Some(m),
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => return,
                }
            }
        })
        .expect("calendar thread");
    send
}

/// The days a page of a month shows, six weeks from a Monday: the first one and the one
/// after the last.
pub fn weeks(month: NaiveDate) -> (NaiveDate, NaiveDate) {
    let first = days::month(month, 0);
    let from = days::plus(first, -(first.weekday().num_days_from_monday() as i64));
    (from, days::plus(from, 42))
}

struct Calendars {
    urls: Vec<String>,
    /// As they were read last: without a connection the old ones stay.
    texts: HashMap<String, String>,
}

impl Calendars {
    fn read(&mut self) -> Vec<(usize, String)> {
        let mut errors = Vec::new();
        self.texts.retain(|u, _| self.urls.contains(u));
        for (i, url) in self.urls.iter().enumerate() {
            let read = match url.strip_prefix(FILE) {
                Some(name) => file_path(name).and_then(|p| std::fs::read(p).map_err(|e| e.to_string())),
                None => crate::sys::fetch(url),
            };
            match read {
                Ok(bytes) => _ = self.texts.insert(url.clone(), String::from_utf8_lossy(&bytes).into_owned()),
                Err(e) => errors.push((i, e)),
            }
        }
        errors
    }

    fn events(&self, lo: f64, hi: f64) -> Vec<Event> {
        let mut out: Vec<Event> = self.urls.iter().filter_map(|u| self.texts.get(u)).flat_map(|t| events_from_ics(t, lo, hi)).collect();
        sort(&mut out);
        out
    }

    /// The ones with a time, from yesterday to the day after tomorrow.
    fn meetings(&self, now: f64) -> Vec<Meeting> {
        self.events(now - 86400.0, now + 2.0 * 86400.0).into_iter().filter(|e| !e.all_day).map(|e| e.what).collect()
    }
}

/// Those of a whole day first.
fn sort(all: &mut [Event]) {
    all.sort_by(|a, b| a.what.start.total_cmp(&b.what.start).then(b.all_day.cmp(&a.all_day)));
}

// -- calendar files, copied into the data folder ------------------------------

const FILE: &str = "file:";
const MOST: u64 = 20 << 20;

/// The name of a calendar that came from a file, as it stands in the settings.
pub fn file_name(entry: &str) -> Option<&str> {
    entry.strip_prefix(FILE)
}

fn file_path(name: &str) -> Result<PathBuf, String> {
    if name.is_empty() || name.contains(['/', '\\', ':']) || name.starts_with('.') {
        return Err(t("calendar.bad_file").into());
    }
    Ok(data_dir().join("calendars").join(name))
}

/// Copy a calendar file into the data folder. Returns its entry for the settings.
pub fn take_file(from: &Path) -> Result<String, String> {
    let text = |e: std::io::Error| e.to_string();
    if std::fs::metadata(from).map_err(text)?.len() > MOST {
        return Err(t("calendar.bad_file").into());
    }
    let bytes = std::fs::read(from).map_err(text)?;
    if !String::from_utf8_lossy(&bytes).contains("BEGIN:VCALENDAR") {
        return Err(t("calendar.bad_file").into());
    }
    let stem = from.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let stem: String = stem.chars().map(|c| if c.is_alphanumeric() || " -_".contains(c) { c } else { '-' }).take(60).collect();
    let stem = if stem.trim().is_empty() { "calendar" } else { stem.trim() };
    for i in 1..1000 {
        let name = if i == 1 { format!("{stem}.ics") } else { format!("{stem} {i}.ics") };
        let to = file_path(&name)?;
        // the same file once more is the same calendar
        if !to.exists() || std::fs::read(&to).is_ok_and(|b| b == bytes) {
            write_atomic(&to, &bytes, true).map_err(text)?;
            return Ok(format!("{FILE}{name}"));
        }
    }
    Err(t("calendar.bad_file").into())
}

/// The calendar for events made here.
const OWN: &str = "creative-island.ics";

/// Write an event into a calendar of our own. Returns its entry for the settings.
pub fn add_event(title: &str, start: f64, end: f64) -> Result<String, String> {
    let path = file_path(OWN)?;
    let old = match std::fs::read_to_string(&path) {
        Ok(s) => s,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e.to_string()),
    };
    write_atomic(&path, with_event(&old, title, start, end).as_bytes(), true).map_err(|e| e.to_string())?;
    Ok(format!("{FILE}{OWN}"))
}

fn with_event(old: &str, title: &str, start: f64, end: f64) -> String {
    let at = |t: f64| chrono::DateTime::from_timestamp(t as i64, 0).unwrap_or_default().format("%Y%m%dT%H%M%SZ").to_string();
    let mut name = String::new();
    for c in title.chars().take(200) {
        match c {
            '\\' | ',' | ';' => name.extend(['\\', c]),
            c if c.is_control() => name.push(' '),
            c => name.push(c),
        }
    }
    let (start, end) = (at(start), at(end.max(start)));
    let n = old.matches("BEGIN:VEVENT").count();
    let event = format!("BEGIN:VEVENT\r\nUID:{start}-{n}@creative-island\r\nDTSTAMP:{start}\r\nDTSTART:{start}\r\nDTEND:{end}\r\nSUMMARY:{name}\r\nEND:VEVENT\r\n");
    const END: &str = "END:VCALENDAR";
    match old.rfind(END) {
        Some(i) => format!("{}{event}{}", &old[..i], &old[i..]),
        None => format!("BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//creative-island//EN\r\n{event}{END}\r\n"),
    }
}

/// It is no longer in the settings: our copy goes.
pub fn drop_file(entry: &str) {
    if let Some(p) = file_name(entry).and_then(|n| file_path(n).ok()) {
        let _ = std::fs::remove_file(p);
    }
}

type Params = HashMap<String, String>;
type Props = Vec<(String, Params, String)>;

/// Undo line folding, then split each line into name, parameters and value.
fn parse_lines(text: &str) -> Vec<(String, Params, String)> {
    let mut lines: Vec<String> = Vec::new();
    for raw in text.split('\n') {
        let raw = raw.strip_suffix('\r').unwrap_or(raw);
        if let Some(rest) = raw.strip_prefix(' ').or_else(|| raw.strip_prefix('\t')) {
            if let Some(last) = lines.last_mut() {
                last.push_str(rest);
                continue;
            }
        }
        lines.push(raw.to_string());
    }
    lines
        .into_iter()
        .filter_map(|l| {
            // the name and parameters end at the first ':' outside quotes
            let mut quoted = false;
            let colon = l.char_indices().find(|&(_, c)| {
                if c == '"' {
                    quoted = !quoted;
                }
                c == ':' && !quoted
            })?.0;
            let (head, value) = (&l[..colon], &l[colon + 1..]);
            let mut parts = head.split(';');
            let name = parts.next()?.trim().to_ascii_uppercase();
            let params = parts
                .filter_map(|p| {
                    let (k, v) = p.split_once('=')?;
                    Some((k.trim().to_ascii_uppercase(), v.trim_matches('"').to_string()))
                })
                .collect();
            Some((name, params, value.to_string()))
        })
        .collect()
}

fn unescape(s: &str) -> String {
    s.replace("\\n", "\n").replace("\\N", "\n").replace("\\,", ",").replace("\\;", ";").replace("\\\\", "\\")
}

fn get<'a>(p: &'a Props, name: &str) -> Option<&'a (String, Params, String)> {
    p.iter().find(|(n, _, _)| n == name)
}

/// The VEVENTs of a calendar, each as its list of properties.
fn vevents(text: &str) -> Vec<Props> {
    let mut out = Vec::new();
    let mut cur: Option<Props> = None;
    let mut depth = 0; // components inside a VEVENT (VALARM)
    for (name, params, value) in parse_lines(text) {
        match (name.as_str(), value.trim().to_ascii_uppercase().as_str()) {
            ("BEGIN", "VEVENT") if cur.is_none() => {
                cur = Some(Vec::new());
                depth = 0;
            }
            ("BEGIN", _) if cur.is_some() => depth += 1,
            ("END", "VEVENT") if depth == 0 => {
                if let Some(ev) = cur.take() {
                    out.push(ev);
                }
            }
            ("END", _) if cur.is_some() => depth -= 1,
            _ => {
                if let (Some(ev), 0) = (cur.as_mut(), depth) {
                    ev.push((name, params, value));
                }
            }
        }
    }
    out
}

/// Windows time zone names that Outlook and Teams calendars use, as IANA names.
const WIN_TZ: &[(&str, &str)] = &[
    ("India Standard Time", "Asia/Kolkata"), ("Sri Lanka Standard Time", "Asia/Colombo"),
    ("Pacific Standard Time", "America/Los_Angeles"), ("Mountain Standard Time", "America/Denver"),
    ("Central Standard Time", "America/Chicago"), ("Eastern Standard Time", "America/New_York"),
    ("GMT Standard Time", "Europe/London"), ("W. Europe Standard Time", "Europe/Berlin"),
    ("Romance Standard Time", "Europe/Paris"), ("Central Europe Standard Time", "Europe/Budapest"),
    ("Central European Standard Time", "Europe/Warsaw"), ("E. Europe Standard Time", "Europe/Chisinau"),
    ("FLE Standard Time", "Europe/Kiev"), ("GTB Standard Time", "Europe/Bucharest"),
    ("Russian Standard Time", "Europe/Moscow"), ("Arabian Standard Time", "Asia/Dubai"),
    ("Arab Standard Time", "Asia/Riyadh"), ("Pakistan Standard Time", "Asia/Karachi"),
    ("Bangladesh Standard Time", "Asia/Dhaka"), ("Nepal Standard Time", "Asia/Kathmandu"),
    ("SE Asia Standard Time", "Asia/Bangkok"), ("Singapore Standard Time", "Asia/Singapore"),
    ("China Standard Time", "Asia/Shanghai"), ("Tokyo Standard Time", "Asia/Tokyo"),
    ("Korea Standard Time", "Asia/Seoul"), ("AUS Eastern Standard Time", "Australia/Sydney"),
    ("New Zealand Standard Time", "Pacific/Auckland"), ("UTC", "UTC"), ("Coordinated Universal Time", "UTC"),
    ("South Africa Standard Time", "Africa/Johannesburg"), ("Egypt Standard Time", "Africa/Cairo"),
    ("E. South America Standard Time", "America/Sao_Paulo"), ("Canada Central Standard Time", "America/Regina"),
    ("US Mountain Standard Time", "America/Phoenix"), ("Alaskan Standard Time", "America/Anchorage"),
    ("Hawaiian Standard Time", "Pacific/Honolulu"), ("Atlantic Standard Time", "America/Halifax"),
    ("Israel Standard Time", "Asia/Jerusalem"), ("Turkey Standard Time", "Europe/Istanbul"),
    ("Arabic Standard Time", "Asia/Baghdad"), ("West Asia Standard Time", "Asia/Tashkent"),
    ("Myanmar Standard Time", "Asia/Yangon"), ("Taipei Standard Time", "Asia/Taipei"),
    ("W. Australia Standard Time", "Australia/Perth"), ("E. Africa Standard Time", "Africa/Nairobi"),
    ("W. Central Africa Standard Time", "Africa/Lagos"), ("Morocco Standard Time", "Africa/Casablanca"),
];

/// A TZID as a time zone the libraries know; None means "the computer's own time zone".
fn zone(tzid: Option<&String>) -> Option<chrono_tz::Tz> {
    let name = tzid?.trim();
    let name = name.trim_start_matches('/'); // "/Europe/Berlin" in some exports
    if let Ok(tz) = name.parse::<chrono_tz::Tz>() {
        return Some(tz);
    }
    WIN_TZ.iter().find(|(w, _)| *w == name).and_then(|(_, i)| i.parse().ok())
}

/// The day of a DATE value (an event of a whole day).
fn to_day(value: &str, params: &Params) -> Option<NaiveDate> {
    let v = value.trim();
    let date = params.get("VALUE").is_some_and(|x| x.eq_ignore_ascii_case("DATE")) || v.len() == 8;
    date.then(|| NaiveDate::parse_from_str(v.get(..8)?, "%Y%m%d").ok()).flatten()
}

/// Whole days are counted in UTC, where each has 24 hours.
fn day_unix(d: NaiveDate) -> f64 {
    d.and_time(NaiveTime::MIN).and_utc().timestamp() as f64
}

/// A DATE-TIME value as Unix seconds. None for a plain date (all-day) or nonsense.
fn to_unix(value: &str, params: &Params) -> Option<f64> {
    let v = value.trim();
    if params.get("VALUE").is_some_and(|x| x.eq_ignore_ascii_case("DATE")) || v.len() < 15 {
        return None;
    }
    let utc = v.ends_with('Z') || v.ends_with('z');
    let naive = NaiveDateTime::parse_from_str(&v[..15], "%Y%m%dT%H%M%S").ok()?;
    let ts = if utc {
        Utc.from_utc_datetime(&naive).timestamp()
    } else if let Some(tz) = zone(params.get("TZID")) {
        tz.from_local_datetime(&naive).earliest()?.timestamp()
    } else {
        chrono::Local.from_local_datetime(&naive).earliest()?.timestamp()
    };
    Some(ts as f64)
}

/// "PT1H30M"-style durations in seconds.
fn duration(s: &str) -> Option<f64> {
    let s = s.trim();
    let (neg, s) = match s.strip_prefix('-') {
        Some(r) => (true, r),
        None => (false, s.strip_prefix('+').unwrap_or(s)),
    };
    let s = s.strip_prefix('P')?;
    let (mut total, mut num) = (0.0, String::new());
    for c in s.chars() {
        match c {
            '0'..='9' => num.push(c),
            'T' => {}
            'W' | 'D' | 'H' | 'M' | 'S' => {
                let n: f64 = num.parse().ok()?;
                num.clear();
                total += n * match c {
                    'W' => 604800.0,
                    'D' => 86400.0,
                    'H' => 3600.0,
                    'M' => 60.0,
                    _ => 1.0,
                };
            }
            _ => return None,
        }
    }
    Some(if neg { -total } else { total })
}

const MEETING_HOSTS: &[&str] = &[
    "teams.microsoft.com", "teams.live.com", "zoom.us", "meet.google.com", "webex.com", "meet.jit.si",
    "whereby.com", "gotomeeting.com", "app.slack.com/huddle", "discord.gg", "chime.aws",
];

/// The first video-call link in a text.
pub fn meeting_link(text: &str) -> Option<String> {
    let mut rest = text;
    while let Some(i) = rest.find("https://") {
        let tail = &rest[i..];
        let end = tail
            .find(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"' | '\'' | '\\' | ')' | ']'))
            .unwrap_or(tail.len());
        let url = &tail[..end];
        let host_part = &url["https://".len()..];
        if MEETING_HOSTS.iter().any(|h| {
            let host = host_part.split(['/', '?', '#']).next().unwrap_or("");
            if h.contains('/') {
                host_part.starts_with(h)
            } else {
                host == *h || host.ends_with(&format!(".{h}"))
            }
        }) {
            return Some(url.to_string());
        }
        rest = &tail[end.max(1)..];
    }
    None
}

/// The DTSTART / EXDATE line again, with a time zone name the `rrule` crate understands.
fn rrule_line(name: &str, value: &str, params: &Params) -> Option<String> {
    let v = value.trim();
    if let Some(d) = to_day(v, params) {
        return Some(format!("{name}:{}T000000Z", d.format("%Y%m%d")));
    }
    v.get(..15)?;
    if v.ends_with('Z') || v.ends_with('z') {
        return Some(format!("{name}:{}Z", &v[..15]));
    }
    match zone(params.get("TZID")) {
        Some(tz) => Some(format!("{name};TZID={}:{}", tz.name(), &v[..15])),
        None => Some(format!("{name}:{}", &v[..15])), // floating: the computer's time zone
    }
}

pub fn events_from_ics(text: &str, lo: f64, hi: f64) -> Vec<Event> {
    let events = vevents(text);
    // occurrences moved or cancelled on their own: (UID, original start)
    let mut overridden: HashSet<(String, i64)> = HashSet::new();
    for ev in &events {
        if let (Some((_, _, uid)), Some((_, p, v))) = (get(ev, "UID"), get(ev, "RECURRENCE-ID")) {
            if let Some(t) = to_unix(v, p).or_else(|| to_day(v, p).map(day_unix)) {
                overridden.insert((uid.clone(), t as i64));
            }
        }
    }
    let mut out = Vec::new();
    for ev in &events {
        if get(ev, "STATUS").is_some_and(|(_, _, s)| s.trim().eq_ignore_ascii_case("CANCELLED")) {
            continue;
        }
        let Some((_, sp, sv)) = get(ev, "DTSTART") else { continue };
        let day = to_day(sv, sp);
        let Some(start) = day.map(day_unix).or_else(|| to_unix(sv, sp)) else { continue };
        let end = get(ev, "DTEND")
            .and_then(|(_, p, v)| if day.is_some() { to_day(v, p).map(day_unix) } else { to_unix(v, p) })
            .or_else(|| get(ev, "DURATION").and_then(|(_, _, d)| duration(d)).map(|d| start + d))
            .unwrap_or(start);
        let len = (end - start).max(if day.is_some() { DAY } else { 0.0 });
        let title = get(ev, "SUMMARY").map(|(_, _, s)| unescape(s)).unwrap_or_default();
        let link = ["X-GOOGLE-CONFERENCE", "X-MICROSOFT-SKYPETEAMSMEETINGURL", "URL", "LOCATION", "DESCRIPTION"]
            .iter()
            .find_map(|k| get(ev, k).and_then(|(_, _, v)| meeting_link(&unescape(v))))
            .unwrap_or_default();
        let uid = get(ev, "UID").map(|(_, _, u)| u.clone()).unwrap_or_default();
        let mut starts = vec![start];
        if let Some((_, _, rule)) = get(ev, "RRULE") {
            if get(ev, "RECURRENCE-ID").is_none() {
                starts = expand(ev, sv, sp, rule, lo - len - DAY, hi + DAY).unwrap_or(starts);
                starts.retain(|s| !overridden.contains(&(uid.clone(), *s as i64)));
            }
        }
        for s in starts {
            let (from, to) = if day.is_some() { (midnight(s), midnight(s + len)) } else { (s, s + len) };
            if to.max(from + 1.0) > lo && from < hi {
                let what = Meeting { title: title.clone(), start: from, end: to, link: link.clone() };
                out.push(Event { what, all_day: day.is_some() });
            }
        }
    }
    sort(&mut out);
    out
}

/// The midnight here of a day counted in UTC.
fn midnight(utc: f64) -> f64 {
    let day = chrono::DateTime::from_timestamp(utc as i64, 0).map(|d| d.date_naive()).unwrap_or_default();
    days::at(day, 0)
}

fn expand(ev: &Props, sv: &str, sp: &Params, rule: &str, lo: f64, hi: f64) -> Option<Vec<f64>> {
    let mut text = rrule_line("DTSTART", sv, sp)?;
    let mut rule = rule.trim().to_string();
    if to_day(sv, sp).is_some() {
        // the last day alone: the library wants a time with it
        if let Some(i) = rule.find("UNTIL=").map(|i| i + 6) {
            let end = rule[i..].find(';').map_or(rule.len(), |n| i + n);
            if end - i == 8 {
                rule.insert_str(end, "T000000Z");
            }
        }
    }
    text.push_str(&format!("\nRRULE:{rule}"));
    for (name, p, v) in ev {
        if name == "EXDATE" {
            for one in v.split(',') {
                if let Some(l) = rrule_line("EXDATE", one, p) {
                    text.push('\n');
                    text.push_str(&l);
                }
            }
        }
    }
    let set: rrule::RRuleSet = text.parse().ok()?;
    let tz = rrule::Tz::Tz(chrono_tz::UTC);
    let after = tz.timestamp_opt(lo as i64, 0).single()?;
    let before = tz.timestamp_opt(hi as i64, 0).single()?;
    let res = set.after(after).before(before).all(500);
    Some(res.dates.iter().map(|d| d.timestamp() as f64).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn events_of_our_own() {
        let t = 1_790_000_100.0;
        let one = with_event("", "Lunch, with Ana; at \\ noon\nEND:VEVENT", t, t + 3600.0);
        let two = with_event(&one, "Dentist", t + 7200.0, t + 7200.0);
        let all = events_from_ics(&two, t - 86400.0, t + 86400.0);
        let got: Vec<_> = all.iter().map(|e| (e.what.title.as_str(), e.what.start, e.what.end)).collect();
        assert_eq!(got[0], ("Lunch, with Ana; at \\ noon END:VEVENT", t, t + 3600.0));
        assert_eq!((got.len(), got[1].0), (2, "Dentist"));
        assert_eq!(two.matches("END:VCALENDAR").count(), 1);
    }

    #[test]
    fn weekly_meeting_with_exception_and_link() {
        let ics = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:a\r\nSUMMARY:Stand-up\r\n\
            DTSTART;TZID=W. Europe Standard Time:20260105T090000\r\n\
            DTEND;TZID=W. Europe Standard Time:20260105T091500\r\n\
            RRULE:FREQ=WEEKLY;BYDAY=MO\r\nEXDATE;TZID=W. Europe Standard Time:20260112T090000\r\n\
            DESCRIPTION:Join: https://teams.microsoft.com/l/meetup-join/abc?x=1 \\n more\r\n\
            BEGIN:VALARM\r\nTRIGGER:-PT5M\r\nEND:VALARM\r\nEND:VEVENT\r\n\
            BEGIN:VEVENT\r\nUID:a\r\nRECURRENCE-ID;TZID=W. Europe Standard Time:20260119T090000\r\n\
            SUMMARY:Stand-up (moved)\r\nDTSTART:20260119T100000Z\r\nDURATION:PT30M\r\nEND:VEVENT\r\n\
            END:VCALENDAR\r\n";
        // 2026-01-04 .. 2026-01-27 UTC
        let m: Vec<Meeting> = events_from_ics(ics, 1767484800.0, 1769472000.0).into_iter().map(|e| e.what).collect();
        let titles: Vec<_> = m.iter().map(|e| (e.title.as_str(), e.start as i64)).collect();
        assert_eq!(titles, vec![
            ("Stand-up", 1767600000),         // 5 Jan 08:00 UTC
            ("Stand-up (moved)", 1768816800), // 19 Jan 10:00 UTC
            ("Stand-up", 1769414400),         // 26 Jan 08:00 UTC
        ]);
        assert_eq!(m[0].end - m[0].start, 900.0);
        assert_eq!(m[0].link, "https://teams.microsoft.com/l/meetup-join/abc?x=1");
        assert_eq!(m[1].end - m[1].start, 1800.0);
    }

    #[test]
    fn whole_days() {
        let ics = "BEGIN:VEVENT\nDTSTART;VALUE=DATE:20260105\nDTEND;VALUE=DATE:20260107\nSUMMARY:Fair\nEND:VEVENT\n\
            BEGIN:VEVENT\nUID:b\nDTSTART;VALUE=DATE:20250106\nSUMMARY:Bins\nRRULE:FREQ=WEEKLY;UNTIL=20260119\n\
            EXDATE;VALUE=DATE:20260112\nEND:VEVENT\n\
            BEGIN:VEVENT\nDTSTART:20260105T100000Z\nSUMMARY:Talk\nEND:VEVENT\n";
        let d = |s: &str| days::from_key(s).unwrap();
        let (lo, hi) = weeks(d("2026-01-15"));
        assert_eq!((lo, hi), (d("2025-12-29"), d("2026-02-09")));
        let all = events_from_ics(ics, days::at(lo, 0), days::at(hi, 0));
        let short: Vec<_> = all.iter().map(|e| {
            (e.what.title.as_str(), days::key(days::date(e.what.start)), ((e.what.end - e.what.start) / 86400.0).round(), e.all_day)
        }).collect();
        assert_eq!(short, [
            ("Bins", "2025-12-29".into(), 1.0, true), ("Fair", "2026-01-05".into(), 2.0, true), ("Bins", "2026-01-05".into(), 1.0, true),
            ("Talk", "2026-01-05".into(), 0.0, false), ("Bins", "2026-01-19".into(), 1.0, true),
        ]);
        assert!(all.iter().filter(|e| e.all_day).all(|e| days::minute(e.what.start) == 0), "from midnight here");
    }

    #[test]
    fn names_of_files() {
        assert!(file_path("Team 2.ics").is_ok());
        for bad in ["", "../x.ics", "a/b.ics", "C:x.ics", ".x"] {
            assert!(file_path(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn all_day_and_cancelled_are_no_meetings() {
        let ics = "BEGIN:VEVENT\nDTSTART;VALUE=DATE:20260105\nSUMMARY:Holiday\nEND:VEVENT\n\
            BEGIN:VEVENT\nDTSTART:20260105T100000Z\nSTATUS:CANCELLED\nEND:VEVENT\n";
        let all = Calendars { urls: vec!["a".into()], texts: HashMap::from([("a".into(), ics.into())]) };
        assert!(all.meetings(1767600000.0).is_empty());
        assert_eq!(all.events(0.0, 2e9).len(), 1);
    }

    #[test]
    fn links() {
        assert_eq!(meeting_link("see https://example.com and https://us02web.zoom.us/j/123?pwd=x)").as_deref(),
            Some("https://us02web.zoom.us/j/123?pwd=x"));
        assert_eq!(meeting_link("https://notzoom.us.evil.com/x"), None);
        assert_eq!(duration("PT1H30M"), Some(5400.0));
    }
}
