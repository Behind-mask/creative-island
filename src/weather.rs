//! The weather now and in the next days, from Open-Meteo. Kept in weather.json, to show
//! something at once and without a connection.

use std::collections::BTreeMap;
use std::time::Instant;

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::days;
use crate::draw::Icon;
use crate::i18n::t;
use crate::place::{self, Place};
use crate::store::Store;

const FRESH: f64 = 30.0 * 60.0;
const AGAIN: f64 = 2.0 * 60.0; // after a failure
const KEPT: f64 = 7.0 * 86400.0;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Day {
    /// "2026-12-22"
    date: String,
    pub code: u8,
    pub low: f64,
    pub high: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Forecast {
    /// When it was read (Unix time).
    pub read: f64,
    pub now: f64,
    pub feels: f64,
    pub code: u8,
    pub light: bool,
    days: Vec<Day>,
}

impl Forecast {
    /// From today on, there.
    pub fn from(&self, today: NaiveDate) -> impl Iterator<Item = (NaiveDate, &Day)> {
        self.days.iter().filter_map(|d| Some((days::from_key(&d.date)?, d))).filter(move |(d, _)| *d >= today)
    }
}

/// The icon and words for a WMO weather code.
pub fn look(code: u8, light: bool) -> (Icon, &'static str) {
    let (icon, key) = match code {
        0 => (if light { Icon::Sun } else { Icon::Moon }, "weather.clear"),
        1 | 2 => (Icon::Cloud, "weather.partly"),
        45 | 48 => (Icon::Fog, "weather.fog"),
        51..=57 => (Icon::Rain, "weather.drizzle"),
        61..=67 => (Icon::Rain, "weather.rain"),
        71..=77 | 85 | 86 => (Icon::Snow, "weather.snow"),
        80..=82 => (Icon::Rain, "weather.showers"),
        95..=99 => (Icon::Storm, "weather.storm"),
        _ => (Icon::Cloud, "weather.cloudy"),
    };
    (icon, t(key))
}

/// "27°"
pub fn degrees(v: f64) -> String {
    format!("{:.0}°", if v.abs() < 0.5 { 0.0 } else { v })
}

#[derive(Default)]
pub struct Weather {
    file: Store<BTreeMap<String, Forecast>>,
    asked: BTreeMap<String, f64>,
    /// Why the last one did not come.
    pub wrong: Option<String>,
}

impl Weather {
    pub fn load(&mut self, file: Store<BTreeMap<String, Forecast>>) {
        self.file = file;
    }

    pub fn file(&mut self) -> &mut Store<BTreeMap<String, Forecast>> {
        &mut self.file
    }

    /// Its forecast, unless that is too old to say anything about today.
    pub fn at(&self, p: &Place, time: f64) -> Option<&Forecast> {
        self.file.get().get(&p.at()).filter(|f| f.from(p.day(time)).next().is_some())
    }

    /// Whether to ask for it now; then it counts as asked.
    pub fn due(&mut self, p: &Place, time: f64) -> bool {
        let key = p.at();
        let old = self.file.get().get(&key).is_none_or(|f| !(0.0..FRESH).contains(&(time - f.read)));
        let waits = self.asked.get(&key).is_some_and(|a| (0.0..AGAIN).contains(&(time - a)));
        if old && !waits {
            self.asked.insert(key, time);
        }
        old && !waits
    }

    /// Ask again at once.
    pub fn again(&mut self) {
        self.asked.clear();
        self.wrong = None;
    }

    pub fn answer(&mut self, now: Instant, time: f64, p: &Place, f: Result<Forecast, String>) {
        match f {
            Ok(f) => {
                self.wrong = None;
                self.file.change(now, |all| {
                    all.retain(|_, f| time - f.read < KEPT);
                    all.insert(p.at(), Forecast { read: time, ..f });
                });
            }
            Err(e) => self.wrong = Some(e),
        }
    }
}

pub fn ask(p: &Place) -> Result<Forecast, String> {
    let v = place::json(&format!(
        "https://api.open-meteo.com/v1/forecast?{}&current=temperature_2m,apparent_temperature,weather_code,is_day\
         &daily=weather_code,temperature_2m_max,temperature_2m_min&timezone=auto&forecast_days=7",
        p.at()
    ))?;
    parse(&v).ok_or_else(|| t("net.nonsense").into())
}

fn parse(v: &Value) -> Option<Forecast> {
    let (c, d) = (&v["current"], &v["daily"]);
    let day = |(i, date): (usize, &Value)| {
        Some(Day {
            date: date.as_str()?.into(),
            code: d["weather_code"][i].as_u64()? as u8,
            low: d["temperature_2m_min"][i].as_f64()?,
            high: d["temperature_2m_max"][i].as_f64()?,
        })
    };
    let now = c["temperature_2m"].as_f64()?;
    Some(Forecast {
        read: 0.0,
        now,
        feels: c["apparent_temperature"].as_f64().unwrap_or(now),
        code: c["weather_code"].as_u64()? as u8,
        light: c["is_day"].as_u64() != Some(0),
        days: Some(d["time"].as_array()?.iter().enumerate().filter_map(day).collect::<Vec<_>>()).filter(|d| !d.is_empty())?,
    })
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// 27° in the sun, from a day on.
    pub fn sample(from: NaiveDate) -> Forecast {
        let day = |i: i64, code, low, high| Day { date: days::key(days::plus(from, i)), code, low, high };
        Forecast { read: 0.0, now: 27.4, feels: 30.2, code: 0, light: true,
                   days: vec![day(0, 0, 24.0, 31.0), day(1, 61, 23.6, 29.0), day(2, 95, 22.0, 27.0), day(3, 2, 23.0, 30.0), day(4, 3, 22.0, 30.0)] }
    }

    #[test]
    fn reads_the_answer() {
        let v: Value = serde_json::json!({
            "current": {"time": "2026-12-22T19:45", "temperature_2m": 26.4, "apparent_temperature": 31.0, "weather_code": 3, "is_day": 0},
            "daily": {"time": ["2026-12-22", "2026-12-23"], "weather_code": [61, null], "temperature_2m_max": [30.1, 29.0], "temperature_2m_min": [24.0, 23.0]},
        });
        let f = parse(&v).unwrap();
        assert_eq!((f.now, f.feels, f.code, f.light, f.days.len()), (26.4, 31.0, 3, false, 1), "a day without a value is left out");
        assert!(parse(&serde_json::json!({"error": true})).is_none());
        assert_eq!((degrees(-0.4), degrees(26.5)), ("0°".into(), "26°".into()));
    }

    #[test]
    fn asks_when_it_is_old() {
        let (mut w, now, p) = (Weather::default(), Instant::now(), Place::default());
        let t = 1_790_000_000.0;
        assert!(w.due(&p, t) && !w.due(&p, t + 1.0));
        w.answer(now, t, &p, Err("offline".into()));
        assert!(!w.due(&p, t + 60.0) && w.due(&p, t + 130.0));
        w.answer(now, t + 130.0, &p, Ok(sample(days::date(t))));
        assert!(!w.due(&p, t + 1200.0) && w.wrong.is_none());
        assert!(w.due(&p, t + 2000.0));
        assert!(w.at(&p, t + 4.0 * 86400.0).is_some() && w.at(&p, t + 5.0 * 86400.0).is_none(), "days gone by say nothing");
    }
}
