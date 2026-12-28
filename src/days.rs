//! Days and times of day where the computer is. Moments are Unix seconds, days are dates.

use chrono::{DateTime, Datelike, Duration, Local, NaiveDate, NaiveTime, TimeZone, Timelike};

pub fn local(t: f64) -> Option<DateTime<Local>> {
    Local.timestamp_opt(t.floor() as i64, 0).earliest()
}

/// The day a moment is on.
pub fn date(t: f64) -> NaiveDate {
    local(t).map(|d| d.date_naive()).unwrap_or_default()
}

/// A time of day (minutes after midnight) on a day. One the clock change leaves out: an
/// hour later.
pub fn at(d: NaiveDate, minutes: u32) -> f64 {
    let day = d.and_time(NaiveTime::MIN) + Duration::minutes(minutes as i64);
    let find = |t| Local.from_local_datetime(&t).earliest();
    find(day).or_else(|| find(day + Duration::hours(1))).map_or(0.0, |t| t.timestamp() as f64)
}

/// The day `n` days on.
pub fn plus(d: NaiveDate, n: i64) -> NaiveDate {
    d.checked_add_signed(Duration::days(n)).unwrap_or(d)
}

/// Minutes after midnight.
pub fn minute(t: f64) -> u32 {
    local(t).map_or(0, |d| d.hour() * 60 + d.minute())
}

/// The way days stand in the files: "2026-12-22".
pub fn key(d: NaiveDate) -> String {
    d.format("%Y-%m-%d").to_string()
}

pub fn from_key(s: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(s, "%Y-%m-%d").ok()
}

/// "14:05", whatever the system writes: for files, and what is read again. (`clock::show` is for the eye.)
pub fn hm(minutes: u32) -> String {
    format!("{:02}:{:02}", minutes / 60 % 24, minutes % 60)
}

/// "14:05", "4.05", "1405" or "2:05 PM" as minutes after midnight.
pub fn parse_hm(s: &str) -> Option<u32> {
    let s = s.trim();
    let small = s.to_ascii_lowercase();
    let half = ["am", "a.m.", "pm", "p.m."].iter().position(|w| small.ends_with(w)).map(|i| (i > 1, &s[..s.len() - if i % 2 == 0 { 2 } else { 4 }]));
    if let Some((after, rest)) = half {
        let m = parse_hm(rest).filter(|m| (60..13 * 60).contains(m))?;
        return Some(m % (12 * 60) + if after { 12 * 60 } else { 0 });
    }
    let (h, m) = match s.split_once([':', '.']) {
        Some(p) => p,
        None if s.len() == 4 && s.is_ascii() => s.split_at(2),
        None => return None,
    };
    let number = |s: &str| s.chars().all(|c| c.is_ascii_digit()).then(|| s.parse::<u32>().ok()).flatten();
    let (h, m) = (number(h)?, number(m)?);
    (h < 24 && m < 60).then_some(h * 60 + m)
}

/// The first of the month `n` months on.
pub fn month(d: NaiveDate, n: i32) -> NaiveDate {
    let m = d.year() * 12 + d.month0() as i32 + n;
    NaiveDate::from_ymd_opt(m.div_euclid(12), m.rem_euclid(12) as u32 + 1, 1).unwrap_or(d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn there_and_back() {
        let d = NaiveDate::from_ymd_opt(2026, 12, 31).unwrap();
        let t = at(d, 23 * 60 + 5);
        assert_eq!((date(t), minute(t)), (d, 1385));
        assert_eq!((date(at(d, 0)), date(at(d, 0) - 1.0)), (d, plus(d, -1)));
        assert_eq!(from_key(&key(d)), Some(d));
        assert_eq!((key(month(d, 1)), key(month(d, -12))), ("2027-01-01".into(), "2025-12-01".into()));
    }

    #[test]
    fn times_of_day() {
        assert_eq!(["04:35", "4.05", " 1405 ", "24:00", "7", "x:10", "+1:10"].map(parse_hm),
                   [Some(275), Some(245), Some(845), None, None, None, None]);
        assert_eq!(hm(275), "04:35");
        for (s, m) in [("10:39 PM", 1359), ("10:39pm", 1359), ("12:05 a.m.", 5), ("12:00 PM", 720), ("1:00 AM", 60)] {
            assert_eq!(parse_hm(s), Some(m), "{s}");
        }
        assert_eq!([parse_hm("13:00 PM"), parse_hm("0:30 AM"), parse_hm("PM")], [None; 3]);
    }
}
