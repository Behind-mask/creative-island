//! Cities: your own one, which Weather, Prayer and Home share, and up to five more with a
//! star. Kept in places.json.

use std::time::Instant;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::i18n;
use crate::net::{encode_query, Request};
use crate::store::Store;

pub const STARS: usize = 5;

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Place {
    pub name: String,
    /// The regency or district, and the province or state it is in.
    pub district: String,
    pub region: String,
    pub country: String,
    /// "ID"
    pub code: String,
    pub lat: f64,
    pub lon: f64,
    /// "Asia/Jakarta"
    pub zone: String,
    /// Its number at Open-Meteo (from GeoNames); 0: not from there.
    pub id: u64,
}

impl Place {
    /// About a kilometre: near enough for the weather, and all that is ever sent.
    pub fn at(&self) -> String {
        format!("latitude={:.2}&longitude={:.2}", self.lat, self.lon)
    }

    pub fn same(&self, o: &Place) -> bool {
        self.at() == o.at()
    }

    /// "Kabupaten Gianyar, Bali, Indonesia"
    pub fn whereabouts(&self) -> String {
        let mut parts: Vec<&str> = Vec::new();
        for p in [&self.district, &self.region, &self.country] {
            if !p.is_empty() && *p != self.name && !parts.contains(&p.as_str()) {
                parts.push(p);
            }
        }
        parts.join(", ")
    }

    /// The day there.
    pub fn day(&self, time: f64) -> chrono::NaiveDate {
        match self.zone.parse::<chrono_tz::Tz>() {
            Ok(z) => chrono::DateTime::from_timestamp(time as i64, 0).map(|d| d.with_timezone(&z).date_naive()).unwrap_or_default(),
            Err(_) => crate::days::date(time),
        }
    }

    /// The minute of the day there.
    pub fn minute(&self, time: f64) -> u32 {
        use chrono::Timelike;
        match (self.zone.parse::<chrono_tz::Tz>(), chrono::DateTime::from_timestamp(time as i64, 0)) {
            (Ok(z), Some(d)) => d.with_timezone(&z).hour() * 60 + d.with_timezone(&z).minute(),
            _ => crate::days::minute(time),
        }
    }

    /// A time of day there as a moment.
    pub fn moment(&self, d: chrono::NaiveDate, minutes: u32) -> f64 {
        use chrono::TimeZone;
        let Ok(z) = self.zone.parse::<chrono_tz::Tz>() else { return crate::days::at(d, minutes) };
        let day = d.and_time(chrono::NaiveTime::MIN) + chrono::Duration::minutes(minutes as i64);
        let find = |t| z.from_local_datetime(&t).earliest();
        find(day).or_else(|| find(day + chrono::Duration::hours(1))).map_or(0.0, |t| t.timestamp() as f64)
    }
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Saved {
    home: Option<Place>,
    stars: Vec<Place>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Search {
    #[default]
    None,
    Busy,
    Found(Vec<Place>),
    Failed(String),
}

#[derive(Default)]
pub struct Places {
    file: Store<Saved>,
    pub search: Search,
    /// What was looked for last: other answers come too late.
    pub text: String,
    /// Another city than your own that Weather shows.
    pub other: Option<Place>,
}

impl Places {
    pub fn load(&mut self, file: Store<Saved>) {
        self.file = file;
    }

    pub fn file(&mut self) -> &mut Store<Saved> {
        &mut self.file
    }

    pub fn home(&self) -> Option<&Place> {
        self.file.get().home.as_ref()
    }

    /// Your own city and the starred ones.
    pub fn all(&self) -> Vec<&Place> {
        let s = self.file.get();
        let stars = s.stars.iter().filter(|p| !s.home.as_ref().is_some_and(|h| h.same(p)));
        s.home.iter().chain(stars).collect()
    }

    /// The one Weather shows.
    pub fn shown(&self) -> Option<&Place> {
        self.other.as_ref().or(self.home())
    }

    pub fn is_home(&self, p: &Place) -> bool {
        self.home().is_some_and(|h| h.same(p))
    }

    pub fn starred(&self, p: &Place) -> bool {
        self.file.get().stars.iter().any(|s| s.same(p))
    }

    pub fn full(&self) -> bool {
        self.file.get().stars.len() >= STARS
    }

    pub fn set_home(&mut self, now: Instant, p: Place) {
        self.file.change(now, |s| s.home = Some(p));
    }

    /// Give it a star, or take it away.
    pub fn star(&mut self, now: Instant, p: &Place) {
        self.file.change(now, |s| {
            let n = s.stars.len();
            s.stars.retain(|x| !x.same(p));
            if s.stars.len() == n && n < STARS {
                s.stars.push(p.clone());
            }
        });
    }
}

// -- asking for them -----------------------------------------------------------

/// Get JSON from a web address.
pub fn json(url: &str) -> Result<Value, String> {
    let r = Request::get(url).send()?;
    if !r.ok() {
        return Err(i18n::tf("net.status", &[("status", &r.status.to_string())]));
    }
    serde_json::from_slice(&r.body).map_err(|_| i18n::t("net.nonsense").into())
}

fn text(v: &Value, key: &str) -> String {
    v[key].as_str().unwrap_or_default().trim().to_string()
}

fn places(v: &Value) -> Vec<Place> {
    let one = |p: &Value| {
        Some(Place {
            name: Some(text(p, "name")).filter(|n| !n.is_empty())?,
            district: text(p, "admin2"),
            region: text(p, "admin1"),
            country: text(p, "country"),
            code: text(p, "country_code").to_uppercase(),
            lat: p["latitude"].as_f64()?,
            lon: p["longitude"].as_f64()?,
            zone: text(p, "timezone"),
            id: p["id"].as_u64().unwrap_or(0),
        })
    };
    v["results"].as_array().map(|a| a.iter().filter_map(one).collect()).unwrap_or_default()
}

/// Cities, towns and villages of this name (Open-Meteo, from GeoNames).
pub fn find(name: &str) -> Result<Vec<Place>, String> {
    let lang = i18n::current().code();
    let query = encode_query(&[("name", name.trim()), ("count", "9"), ("language", lang)]);
    json(&format!("https://geocoding-api.open-meteo.com/v1/search?{query}")).map(|v| places(&v))
}

/// The city this computer's internet address belongs to (BigDataCloud).
pub fn here() -> Result<Place, String> {
    let lang = i18n::current().code();
    let v = json(&format!("https://api.bigdatacloud.net/data/reverse-geocode-client?localityLanguage={lang}"))?;
    let p = from_address(&v).ok_or_else(|| i18n::t("place.not_found"))?;
    // the other service knows its time zone and district
    let found = find(&p.name).unwrap_or_default();
    Ok(nearest(found, &p).unwrap_or(p))
}

fn from_address(v: &Value) -> Option<Place> {
    let name = [text(v, "city"), text(v, "locality"), text(v, "principalSubdivision")].into_iter().find(|n| !n.is_empty())?;
    Some(Place {
        name, region: text(v, "principalSubdivision"), country: text(v, "countryName"), code: text(v, "countryCode"),
        lat: v["latitude"].as_f64()?, lon: v["longitude"].as_f64()?, ..Place::default()
    })
}

/// The one within half a degree or so.
fn nearest(all: Vec<Place>, to: &Place) -> Option<Place> {
    let far = |p: &Place| (p.lat - to.lat).abs().max((p.lon - to.lon).abs());
    all.into_iter().filter(|p| far(p) < 0.6).min_by(|a, b| far(a).total_cmp(&far(b)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place(name: &str, lat: f64) -> Place {
        Place { name: name.into(), lat, zone: "Asia/Makassar".into(), ..Place::default() }
    }

    #[test]
    fn home_and_five_stars() {
        let (mut p, now) = (Places::default(), Instant::now());
        for i in 0..7 {
            p.star(now, &place(&i.to_string(), i as f64));
        }
        assert_eq!((p.all().len(), p.full()), (5, true));
        p.set_home(now, place("3", 3.0));
        assert_eq!(p.all().iter().map(|p| p.name.as_str()).collect::<String>(), "30124", "your own first, and once");
        p.star(now, &place("3", 3.0));
        assert!(!p.starred(&place("3", 3.001)) && !p.full());
    }

    #[test]
    fn answers() {
        let v = serde_json::json!({"results": [
            {"name": "Ubud", "latitude": -8.5098, "longitude": 115.2654, "country_code": "ID", "country": "Indonesia",
             "admin1": "Bali", "admin2": "Kabupaten Gianyar", "timezone": "Asia/Makassar"},
            {"name": "", "latitude": 1.0, "longitude": 1.0}, {"name": "x"}]});
        let all = places(&v);
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].whereabouts(), "Kabupaten Gianyar, Bali, Indonesia");
        assert_eq!(all[0].at(), "latitude=-8.51&longitude=115.27");
        assert!(places(&serde_json::json!({"generationtime_ms": 0.5})).is_empty());
        let here = from_address(&serde_json::json!({"latitude": -8.6, "longitude": 115.2, "city": "", "locality": "Denpasar",
            "principalSubdivision": "Bali", "countryCode": "ID", "countryName": "Indonesia"})).unwrap();
        assert_eq!(here.name, "Denpasar");
        assert_eq!(nearest(all, &here).unwrap().name, "Ubud");
    }

    #[test]
    fn times_there() {
        let p = place("Ubud", -8.5);
        let d = crate::days::from_key("2026-12-22").unwrap();
        let t = p.moment(d, 60); // eight hours ahead of UTC
        assert_eq!((t, p.day(t), p.day(t - 3700.0)), (1_797_872_400.0, d, crate::days::plus(d, -1)));
    }
}
