//! Meetings from calendar links (.ics / webcal://): read every 15 minutes on a thread of its
//! own. Only timed events of the next two days matter here (no all-day events). Repeating
//! events (RRULE, EXDATE, moved or cancelled occurrences) are expanded with the `rrule` crate.

use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::time::Duration;

use chrono::{NaiveDateTime, TimeZone, Utc};

use crate::model::{AppEvent, Meeting, Tx};

const EVERY: Duration = Duration::from_secs(15 * 60);

/// Start reading the calendars. Send a new list of links (or the same one) to read again now.
pub fn start(tx: Tx, urls: Vec<String>) -> Sender<Vec<String>> {
    let (send, recv) = channel::<Vec<String>>();
    std::thread::Builder::new()
        .name("calendar".into())
        .spawn(move || {
            let mut urls = urls;
            loop {
                let (meetings, errors) = read_all(&urls);
                let status = if urls.is_empty() {
                    "No calendar yet".to_string()
                } else if errors.is_empty() {
                    format!("{} calendar(s), {} meeting(s) ahead", urls.len(), meetings.len())
                } else {
                    errors.join("; ")
                };
                if tx.send_event(AppEvent::Meetings(meetings)).is_err() {
                    return;
                }
                let _ = tx.send_event(AppEvent::CalendarStatus(status));
                match recv.recv_timeout(EVERY) {
                    Ok(new) => urls = new,
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => return,
                }
            }
        })
        .expect("calendar thread");
    send
}

fn read_all(urls: &[String]) -> (Vec<Meeting>, Vec<String>) {
    let now = Utc::now().timestamp() as f64;
    let (lo, hi) = (now - 86400.0, now + 2.0 * 86400.0);
    let mut out = Vec::new();
    let mut errors = Vec::new();
    for (i, url) in urls.iter().enumerate() {
        match crate::sys::fetch(url) {
            Ok(bytes) => out.extend(meetings_from_ics(&String::from_utf8_lossy(&bytes), lo, hi)),
            Err(e) => errors.push(format!("calendar {}: {e}", i + 1)),
        }
    }
    out.sort_by(|a, b| a.start.total_cmp(&b.start));
    (out, errors)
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
    if v.len() < 15 || params.get("VALUE").is_some_and(|x| x.eq_ignore_ascii_case("DATE")) {
        return None;
    }
    if v.ends_with('Z') || v.ends_with('z') {
        return Some(format!("{name}:{}Z", &v[..15]));
    }
    match zone(params.get("TZID")) {
        Some(tz) => Some(format!("{name};TZID={}:{}", tz.name(), &v[..15])),
        None => Some(format!("{name}:{}", &v[..15])), // floating: the computer's time zone
    }
}

pub fn meetings_from_ics(text: &str, lo: f64, hi: f64) -> Vec<Meeting> {
    let events = vevents(text);
    // occurrences moved or cancelled on their own: (UID, original start)
    let mut overridden: HashSet<(String, i64)> = HashSet::new();
    for ev in &events {
        if let (Some((_, _, uid)), Some((_, p, v))) = (get(ev, "UID"), get(ev, "RECURRENCE-ID")) {
            if let Some(t) = to_unix(v, p) {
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
        let Some(start) = to_unix(sv, sp) else { continue }; // all-day: not a meeting
        let end = get(ev, "DTEND")
            .and_then(|(_, p, v)| to_unix(v, p))
            .or_else(|| get(ev, "DURATION").and_then(|(_, _, d)| duration(d)).map(|d| start + d))
            .unwrap_or(start);
        let len = (end - start).max(0.0);
        let title = get(ev, "SUMMARY").map(|(_, _, s)| unescape(s)).unwrap_or_default();
        let title = if title.trim().is_empty() { "Busy".to_string() } else { title };
        let link = ["X-GOOGLE-CONFERENCE", "X-MICROSOFT-SKYPETEAMSMEETINGURL", "URL", "LOCATION", "DESCRIPTION"]
            .iter()
            .find_map(|k| get(ev, k).and_then(|(_, _, v)| meeting_link(&unescape(v))))
            .unwrap_or_default();
        let uid = get(ev, "UID").map(|(_, _, u)| u.clone()).unwrap_or_default();
        let mut starts = vec![start];
        if let Some((_, _, rule)) = get(ev, "RRULE") {
            if get(ev, "RECURRENCE-ID").is_none() {
                starts = expand(ev, sv, sp, rule, lo - len, hi).unwrap_or(starts);
                starts.retain(|s| !overridden.contains(&(uid.clone(), *s as i64)));
            }
        }
        for s in starts {
            if s + len > lo && s < hi {
                out.push(Meeting { title: title.clone(), start: s, end: s + len, link: link.clone() });
            }
        }
    }
    out.sort_by(|a, b| a.start.total_cmp(&b.start));
    out
}

fn expand(ev: &Props, sv: &str, sp: &Params, rule: &str, lo: f64, hi: f64) -> Option<Vec<f64>> {
    let mut text = rrule_line("DTSTART", sv, sp)?;
    text.push_str(&format!("\nRRULE:{}", rule.trim()));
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
        let m = meetings_from_ics(ics, 1767484800.0, 1769472000.0);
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
    fn all_day_and_cancelled_are_skipped() {
        let ics = "BEGIN:VEVENT\nDTSTART;VALUE=DATE:20260105\nSUMMARY:Holiday\nEND:VEVENT\n\
            BEGIN:VEVENT\nDTSTART:20260105T100000Z\nSTATUS:CANCELLED\nEND:VEVENT\n";
        assert!(meetings_from_ics(ics, 0.0, 2e9).is_empty());
    }

    #[test]
    fn links() {
        assert_eq!(meeting_link("see https://example.com and https://us02web.zoom.us/j/123?pwd=x)").as_deref(),
            Some("https://us02web.zoom.us/j/123?pwd=x"));
        assert_eq!(meeting_link("https://notzoom.us.evil.com/x"), None);
        assert_eq!(duration("PT1H30M"), Some(5400.0));
    }
}
