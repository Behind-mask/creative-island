//! The five prayer times of your city. Indonesia: Kemenag's times through myQuran. Malaysia:
//! JAKIM's times for one of its zones. Everywhere else, or if you like: five times by hand.
//! Kept in prayer.json, so that they are there without a connection.

use std::collections::BTreeMap;
use std::time::Instant;

use chrono::{Datelike, NaiveDate};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::days;
use crate::i18n::t;
use crate::place::{json, Place};
use crate::store::Store;

/// Fajr, Dhuhr, Asr, Maghrib and Isha in minutes after midnight (Isha may be past it).
pub type Times = [u32; 5];

const AGAIN: f64 = 120.0; // nothing for today
const LATER: f64 = 6.0 * 3600.0; // only the days to come are missing
const AHEAD: i64 = 2;
const OLD: i64 = 7; // so many days a time still serves when newer ones can't be had

pub fn name(i: usize) -> &'static str {
    t(["prayer.fajr", "prayer.dhuhr", "prayer.asr", "prayer.maghrib", "prayer.isha"][i])
}

/// JAKIM's zones: the state, the code and what is in it. In each state the one with its
/// capital comes first.
const ZONES: &[(&str, &str, &str)] = &[
    ("Johor", "JHR02", "Johor Bahru, Kota Tinggi, Mersing, Kulai"),
    ("Johor", "JHR01", "Pulau Aur, Pulau Pemanggil"),
    ("Johor", "JHR03", "Kluang, Pontian"),
    ("Johor", "JHR04", "Batu Pahat, Muar, Segamat, Gemas, Tangkak"),
    ("Kedah", "KDH01", "Kota Setar, Alor Setar, Kubang Pasu, Pokok Sena"),
    ("Kedah", "KDH02", "Kuala Muda, Sungai Petani, Yan, Pendang"),
    ("Kedah", "KDH03", "Padang Terap, Sik"),
    ("Kedah", "KDH04", "Baling"),
    ("Kedah", "KDH05", "Bandar Baharu, Kulim"),
    ("Kedah", "KDH06", "Langkawi"),
    ("Kedah", "KDH07", "Gunung Jerai"),
    ("Kelantan", "KTN01", "Kota Bharu, Bachok, Machang, Pasir Mas, Pasir Puteh, Tanah Merah, Tumpat, Kuala Krai, Mukim Chiku"),
    ("Kelantan", "KTN02", "Gua Musang, Jeli, Lojing"),
    ("Melaka", "MLK01", "Melaka"),
    ("Negeri Sembilan", "NGS03", "Seremban, Port Dickson"),
    ("Negeri Sembilan", "NGS01", "Tampin, Jempol"),
    ("Negeri Sembilan", "NGS02", "Jelebu, Kuala Pilah, Rembau"),
    ("Pahang", "PHG02", "Kuantan, Pekan, Muadzam Shah"),
    ("Pahang", "PHG01", "Pulau Tioman"),
    ("Pahang", "PHG03", "Jerantut, Temerloh, Maran, Bera, Chenor, Jengka"),
    ("Pahang", "PHG04", "Bentong, Lipis, Raub"),
    ("Pahang", "PHG05", "Genting Sempah, Janda Baik, Bukit Tinggi"),
    ("Pahang", "PHG06", "Cameron Highlands, Genting Highlands, Bukit Fraser"),
    ("Pahang", "PHG07", "Rompin, Endau"),
    ("Perlis", "PLS01", "Kangar, Padang Besar, Arau"),
    ("Pulau Pinang", "PNG01", "Pulau Pinang"),
    ("Perak", "PRK02", "Ipoh, Kuala Kangsar, Sungai Siput, Batu Gajah, Kampar, Kinta"),
    ("Perak", "PRK01", "Tapah, Slim River, Tanjung Malim"),
    ("Perak", "PRK03", "Lenggong, Pengkalan Hulu, Grik, Gerik"),
    ("Perak", "PRK04", "Temengor, Belum"),
    ("Perak", "PRK05", "Teluk Intan, Kampung Gajah, Bagan Datuk, Seri Iskandar, Beruas, Parit, Lumut, Sitiawan, Pulau Pangkor, Manjung"),
    ("Perak", "PRK06", "Taiping, Selama, Bagan Serai, Parit Buntar"),
    ("Perak", "PRK07", "Bukit Larut"),
    ("Sabah", "SBH07", "Kota Kinabalu, Ranau, Kota Belud, Tuaran, Penampang, Papar, Putatan"),
    ("Sabah", "SBH01", "Sandakan, Bukit Garam, Semawang, Temanggong, Tambisan, Sukau"),
    ("Sabah", "SBH02", "Beluran, Telupid, Pinangah, Terusan, Kuamut"),
    ("Sabah", "SBH03", "Lahad Datu, Silabukan, Kunak, Sahabat, Semporna, Tungku"),
    ("Sabah", "SBH04", "Tawau, Balong, Merotai, Kalabakan"),
    ("Sabah", "SBH05", "Kudat, Kota Marudu, Pitas, Pulau Banggi"),
    ("Sabah", "SBH06", "Gunung Kinabalu"),
    ("Sabah", "SBH08", "Keningau, Pensiangan, Tambunan, Nabawan"),
    ("Sabah", "SBH09", "Beaufort, Kuala Penyu, Sipitang, Tenom, Long Pasia, Membakut, Weston"),
    ("Selangor", "SGR01", "Shah Alam, Gombak, Petaling, Sepang, Hulu Langat, Hulu Selangor"),
    ("Selangor", "SGR02", "Kuala Selangor, Sabak Bernam"),
    ("Selangor", "SGR03", "Klang, Kuala Langat"),
    ("Sarawak", "SWK08", "Kuching, Bau, Lundu, Sematan"),
    ("Sarawak", "SWK01", "Limbang, Lawas, Sundar, Trusan"),
    ("Sarawak", "SWK02", "Miri, Niah, Bekenu, Sibuti, Marudi"),
    ("Sarawak", "SWK03", "Bintulu, Pandan, Belaga, Suai, Tatau, Sebauh"),
    ("Sarawak", "SWK04", "Sibu, Mukah, Dalat, Song, Igan, Oya, Balingian, Kanowit, Kapit"),
    ("Sarawak", "SWK05", "Sarikei, Matu, Julau, Rajang, Daro, Bintangor, Belawai"),
    ("Sarawak", "SWK06", "Sri Aman, Lubok Antu, Roban, Debak, Kabong, Lingga, Engkelili, Betong, Spaoh, Pusa, Saratok"),
    ("Sarawak", "SWK07", "Samarahan, Serian, Simunjan, Sebuyau, Meludam"),
    ("Sarawak", "SWK09", "Kampung Patarikan"),
    ("Terengganu", "TRG01", "Kuala Terengganu, Marang, Kuala Nerus"),
    ("Terengganu", "TRG02", "Besut, Setiu"),
    ("Terengganu", "TRG03", "Hulu Terengganu"),
    ("Terengganu", "TRG04", "Dungun, Kemaman"),
    ("Kuala Lumpur", "WLY01", "Kuala Lumpur, Putrajaya"),
    ("Labuan", "WLY02", "Labuan"),
];

/// Letters only, without words like "Kabupaten", to compare names from two services.
fn plain(s: &str) -> String {
    let leave = ["KABUPATEN", "KAB", "KOTA", "KOTAMADYA", "ADMINISTRASI", "ADM", "REGENCY", "CITY", "DAERAH", "DISTRICT"];
    let words: String = s.to_uppercase().chars().map(|c| if c.is_alphanumeric() { c } else { ' ' }).collect();
    let kept: String = words.split_whitespace().filter(|w| !leave.contains(w)).collect();
    if kept.is_empty() { words.split_whitespace().collect() } else { kept }
}

/// The zone a place in Malaysia most likely is in.
pub fn zone(p: &Place) -> &'static str {
    let region = plain(&p.region);
    let own = |s: &str| match s {
        "Melaka" => region.contains("MELAKA") || region.contains("MALACCA"),
        "Pulau Pinang" => region.contains("PINANG") || region.contains("PENANG"),
        "Kuala Lumpur" => region.contains("KUALALUMPUR") || region.contains("PUTRAJAYA"),
        s => region.contains(&plain(s)),
    };
    let state: Vec<_> = ZONES.iter().filter(|(s, ..)| own(s)).collect();
    for name in [&p.name, &p.district] {
        let name = plain(name);
        let inside = |z: &&&(&str, &str, &str)| z.2.split(", ").any(|x| plain(x) == name);
        if let Some(z) = state.iter().find(inside) {
            return z.1;
        }
    }
    state.first().map_or("WLY01", |z| z.1)
}

/// What a zone is called: its code and what is in it.
pub fn zone_name(code: &str) -> Option<&'static str> {
    ZONES.iter().find(|z| z.1 == code).map(|z| z.2)
}

/// The zones one could mean instead: the state's, in the order of their codes.
fn zone_beside(code: &str, by: i32) -> &'static str {
    let state = ZONES.iter().find(|z| z.1 == code).unwrap_or(&ZONES[0]).0;
    let mut all: Vec<&'static str> = ZONES.iter().filter(|z| z.0 == state).map(|z| z.1).collect();
    all.sort_unstable();
    let i = all.iter().position(|c| *c == code).unwrap_or(0) as i32;
    all[(i + by).rem_euclid(all.len() as i32) as usize]
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Source {
    /// Kemenag's times.
    Indonesia,
    /// JAKIM's times.
    Malaysia,
    Hand,
}

pub fn source(p: &Place) -> Source {
    match p.code.as_str() {
        "ID" => Source::Indonesia,
        "MY" => Source::Malaysia,
        _ => Source::Hand,
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Table {
    /// "KAB. GIANYAR", "SGR03"
    pub area: String,
    /// By "2026-12-22".
    pub days: BTreeMap<String, Times>,
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Saved {
    /// Someone has set it up: only then does it remind.
    on: bool,
    hand: Option<Times>,
    /// Another zone than the likely one, for one city.
    zone: Option<(String, String)>,
    /// Which city and zone the table is for.
    key: String,
    table: Table,
    /// Reminded until then (Unix time): of prayers, and of those to come.
    told: f64,
    told_soon: f64,
}

/// What is next at a moment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Next {
    pub which: usize,
    pub at: f64,
    /// When the one before was.
    pub since: f64,
}

pub struct Prayer {
    file: Store<Saved>,
    asked: Option<(String, f64)>,
    pub wrong: Option<String>,
    // from the settings
    pub remind: bool,
    /// Also so many seconds before; 0: not.
    pub before: f64,
    /// A reminder plays something that takes a while.
    pub long_sound: bool,
    /// It is playing.
    pub sounding: bool,
}

impl Default for Prayer {
    fn default() -> Self {
        Prayer { file: Store::default(), asked: None, wrong: None, remind: true, before: 0.0, long_sound: false, sounding: false }
    }
}

/// What to ask for.
#[derive(Clone, Debug, PartialEq)]
pub struct Query {
    pub key: String,
    pub place: Place,
    zone: String,
    month: NaiveDate,
}

impl Prayer {
    pub fn load(&mut self, file: Store<Saved>) {
        self.file = file;
    }

    pub fn file(&mut self) -> &mut Store<Saved> {
        &mut self.file
    }

    pub fn on(&self) -> bool {
        self.file.get().on
    }

    pub fn turn_on(&mut self, now: Instant, time: f64) {
        self.file.change(now, |s| (s.on, s.told, s.told_soon) = (true, time, time));
    }

    pub fn hand(&self) -> Option<Times> {
        self.file.get().hand
    }

    pub fn set_hand(&mut self, now: Instant, time: f64, times: Option<Times>) {
        self.file.change(now, |s| (s.hand, s.told, s.told_soon) = (times, time, time));
    }

    /// The zone of a city in Malaysia, or an empty text.
    pub fn zone(&self, p: &Place) -> String {
        if source(p) != Source::Malaysia {
            return String::new();
        }
        match &self.file.get().zone {
            Some((at, z)) if *at == p.at() => z.clone(),
            _ => zone(p).into(),
        }
    }

    pub fn turn_zone(&mut self, now: Instant, p: &Place, by: i32) {
        let to = zone_beside(&self.zone(p), by);
        self.file.change(now, |s| s.zone = Some((p.at(), to.into())));
    }

    fn key(&self, p: &Place) -> String {
        format!("{} {}", p.at(), self.zone(p))
    }

    /// The area its times are for, when they come from a service.
    pub fn area(&self, p: &Place) -> Option<&str> {
        let s = self.file.get();
        (s.hand.is_none() && s.key == self.key(p) && !s.table.area.is_empty()).then_some(s.table.area.as_str())
    }

    /// The times of a day there. Without them, those of the last day that has some.
    pub fn times(&self, p: &Place, d: NaiveDate) -> Option<Times> {
        let s = self.file.get();
        s.hand.or_else(|| {
            let ours = s.key == self.key(p);
            (0..=OLD).find_map(|i| s.table.days.get(&days::key(days::plus(d, -i)))).copied().filter(|_| ours)
        })
    }

    /// Yesterday's, today's and tomorrow's prayers as moments.
    fn around(&self, p: &Place, time: f64) -> Vec<(usize, f64)> {
        let today = p.day(time);
        let one = |i| {
            let d = days::plus(today, i);
            // (yesterday's are of no use to a service any more)
            let times = self.times(p, d).or_else(|| self.times(p, today));
            times.into_iter().flat_map(move |t| (0..5).map(move |k| (k, p.moment(d, t[k]))))
        };
        (-1..=1).flat_map(one).collect()
    }

    pub fn next(&self, p: &Place, time: f64) -> Option<Next> {
        let all = self.around(p, time);
        let i = all.iter().position(|(_, at)| *at > time)?;
        Some(Next { which: all[i].0, at: all[i].1, since: all[i.checked_sub(1)?].1 })
    }

    /// The reminder to give: the last one that was missed, or the next one. `soon`: the one
    /// some minutes before.
    pub fn bell(&self, p: &Place, time: f64, soon: bool) -> Option<(usize, f64)> {
        let s = self.file.get();
        if !s.on || !self.remind || soon && self.before <= 0.0 {
            return None;
        }
        let (told, by) = if soon { (s.told_soon, self.before) } else { (s.told, 0.0) };
        let all = self.around(p, time);
        let mut all = all.into_iter().map(|(i, at)| (i, at - by));
        let mut missed = None;
        let next = all.find(|b| {
            if b.1 <= time && b.1 > told {
                missed = Some(*b);
            }
            b.1 > time
        });
        missed.or(next)
    }

    pub fn told(&mut self, now: Instant, time: f64, soon: bool) {
        self.file.change(now, |s| if soon { s.told_soon = time } else { s.told = time });
    }

    /// Whether to ask a service for times now; then it counts as asked.
    pub fn due(&mut self, p: &Place, time: f64) -> Option<Query> {
        let s = self.file.get();
        if !s.on || s.hand.is_some() || source(p) == Source::Hand {
            return None;
        }
        let key = self.key(p);
        let ago = self.asked.as_ref().filter(|a| a.0 == key).map_or(f64::MAX, |a| time - a.1);
        if (0.0..AGAIN).contains(&ago) {
            return None;
        }
        let today = p.day(time);
        let has = |d| s.key == key && s.table.days.contains_key(&days::key(d));
        let ahead = days::plus(today, AHEAD);
        let day = match (has(today), has(ahead)) {
            (false, _) => today,
            (true, false) if !(0.0..LATER).contains(&ago) => ahead,
            _ => return None,
        };
        self.asked = Some((key.clone(), time));
        Some(Query { zone: self.zone(p), place: p.clone(), month: days::month(day, 0), key })
    }

    pub fn again(&mut self) {
        (self.asked, self.wrong) = (None, None);
    }

    pub fn answer(&mut self, now: Instant, time: f64, q: &Query, table: Result<Table, String>) {
        if self.asked.as_ref().is_some_and(|a| a.0 != q.key) {
            return; // for a city that was left meanwhile
        }
        match table {
            Ok(new) => {
                self.wrong = None;
                let old = days::key(days::plus(q.place.day(time), -OLD));
                self.file.change(now, |s| {
                    if s.key != q.key {
                        (s.key, s.table) = (q.key.clone(), Table::default());
                    }
                    s.table.area = new.area;
                    s.table.days.extend(new.days);
                    s.table.days.retain(|d, _| *d >= old);
                });
            }
            Err(e) => self.wrong = Some(e),
        }
    }
}

/// Five times in their order. The last may be past midnight.
fn in_order(mut t: Times) -> Option<Times> {
    if t[4] < t[3] && t[4] < 6 * 60 {
        t[4] += 24 * 60;
    }
    t.windows(2).all(|w| w[0] < w[1]).then_some(t)
}

/// "04:35 12:01 15:25 18:10 19:25", also with commas, and as "4:35 AM".
pub fn parse_hand(text: &str) -> Option<Times> {
    let mut words: Vec<String> = Vec::new();
    for w in text.split(|c: char| c.is_whitespace() || c == ',' || c == ';').filter(|w| !w.is_empty()) {
        // ("AM" belongs to what stands before it)
        match words.last_mut().filter(|_| w.starts_with(|c: char| c.is_ascii_alphabetic())) {
            Some(last) => *last += w,
            None => words.push(w.into()),
        }
    }
    let all: Vec<u32> = words.iter().map(|w| days::parse_hm(w)).collect::<Option<_>>()?;
    in_order(all.try_into().ok()?)
}

/// These times to be changed by hand: as the system writes them, where we can read that again.
pub fn to_change(times: Times) -> String {
    let shown = times.map(clock).join(" ");
    if parse_hand(&shown) == Some(times) { shown } else { times.map(days::hm).join(" ") }
}

pub fn clock(minutes: u32) -> String {
    crate::clock::show(minutes % (24 * 60))
}

// -- the services --------------------------------------------------------------

pub fn ask(q: &Query) -> Result<Table, String> {
    let table = match source(&q.place) {
        Source::Indonesia => {
            let area = regency(&q.place)?;
            let v = json(&format!("https://api.myquran.com/v3/sholat/jadwal/{}/{}", area.0, q.month.format("%Y-%m")))?;
            Table { area: area.1, days: kemenag(&v) }
        }
        Source::Malaysia => {
            let v = json(&format!("https://www.e-solat.gov.my/index.php?r=esolatApi/takwimsolat&period=year&zone={}", q.zone))?;
            Table { area: q.zone.clone(), days: jakim(&v) }
        }
        Source::Hand => return Err(t("net.nonsense").into()),
    };
    if table.days.is_empty() { Err(t("net.nonsense").into()) } else { Ok(table) }
}

/// Its regency at myQuran: number and name.
fn regency(p: &Place) -> Result<(String, String), String> {
    // the names there are Indonesian
    let id = p.id;
    let own = (id > 0).then(|| json(&format!("https://geocoding-api.open-meteo.com/v1/get?id={id}&language=id"))).transpose()?;
    let own = own.unwrap_or_default();
    let field = |k: &str| own[k].as_str().unwrap_or_default().to_string();
    let names = [field("admin2"), p.district.clone(), field("name"), p.name.clone(), field("admin1"), p.region.clone()];
    let all = json("https://api.myquran.com/v3/sholat/kabkota/semua")?;
    find_regency(&all, &names).ok_or_else(|| t("prayer.no_area").into())
}

fn find_regency(all: &Value, names: &[String]) -> Option<(String, String)> {
    let all: Vec<(&str, &str)> = all["data"].as_array()?.iter().filter_map(|a| Some((a["id"].as_str()?, a["lokasi"].as_str()?))).collect();
    let safe = |id: &str| !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric());
    for name in names.iter().filter(|n| !n.is_empty()) {
        let mut want = plain(name);
        if want.starts_with("JAKARTA") || want.ends_with("JAKARTA") {
            want = "JAKARTA".into(); // one for the five cities
        }
        let city = name.to_uppercase().contains("KOTA");
        let mut same: Vec<_> = all.iter().filter(|(id, n)| safe(id) && plain(n) == want).collect();
        // the regency and the city around which it lies often share the name
        same.sort_by_key(|(_, n)| n.starts_with("KOTA") != city);
        if let Some((id, n)) = same.first() {
            return Some((id.to_string(), n.to_string()));
        }
    }
    None
}

fn row(v: &Value, names: [&str; 5]) -> Option<Times> {
    let mut out = [0; 5];
    for (o, n) in out.iter_mut().zip(names) {
        *o = days::parse_hm(v[n].as_str()?.trim().get(..5)?)?;
    }
    in_order(out)
}

fn kemenag(v: &Value) -> BTreeMap<String, Times> {
    let days = v["data"]["jadwal"].as_object().into_iter().flatten();
    days.filter_map(|(d, r)| Some((days::key(days::from_key(d)?), row(r, ["subuh", "dzuhur", "ashar", "maghrib", "isya"])?))).collect()
}

/// "01-Dis-2026"
fn jakim_day(s: &str) -> Option<NaiveDate> {
    let mut parts = s.split('-');
    let (d, m, y) = (parts.next()?, parts.next()?, parts.next()?);
    let months = [&["Jan"][..], &["Feb"], &["Mac", "Mar"], &["Apr"], &["Mei", "May"], &["Jun"], &["Jul"], &["Ogo", "Aug"], &["Sep"], &["Okt", "Oct"], &["Nov"], &["Dis", "Dec"]];
    let m = months.iter().position(|names| names.iter().any(|n| m.starts_with(n)))?;
    NaiveDate::from_ymd_opt(y.parse().ok()?, m as u32 + 1, d.parse().ok()?)
}

fn jakim(v: &Value) -> BTreeMap<String, Times> {
    let days = v["prayerTime"].as_array().into_iter().flatten();
    days.filter_map(|r| {
        let d = jakim_day(r["date"].as_str()?).filter(|d| (2020..2200).contains(&d.year()))?;
        Some((days::key(d), row(r, ["fajr", "dhuhr", "asr", "maghrib", "isha"])?))
    }).collect()
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn city(name: &str, district: &str, region: &str, code: &str) -> Place {
        let zone = if code == "MY" { "Asia/Kuala_Lumpur" } else { "Asia/Makassar" };
        Place { name: name.into(), district: district.into(), region: region.into(), code: code.into(), zone: zone.into(), ..Place::default() }
    }

    const TIMES: Times = [275, 721, 925, 1090, 1165]; // 04:35 12:01 15:25 18:10 19:25

    /// As if the service had answered for the days from yesterday on.
    pub fn answered(pr: &mut Prayer, now: Instant, p: &Place, time: f64, days_: i64) {
        pr.turn_on(now, time);
        let q = pr.due(p, time).expect("asks");
        let days = (0..days_).map(|i| (days::key(days::plus(p.day(time), i)), TIMES)).collect();
        pr.answer(now, time, &q, Ok(Table { area: "KAB. GIANYAR".into(), days }));
    }

    /// Needs the internet: cargo test services_answer -- --ignored --nocapture
    #[test]
    #[ignore]
    fn services_answer() {
        use crate::{days, place, weather};
        let time = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs_f64();
        for (name, code) in [("Ubud", "ID"), ("Bandung", "ID"), ("Jakarta", "ID"), ("Klang", "MY"), ("Paris", "FR")] {
            let p = place::find(name).unwrap().into_iter().find(|p| p.code == code).unwrap();
            let f = weather::ask(&p).unwrap();
            println!("{name}: {} {} {}", p.whereabouts(), p.zone, weather::degrees(f.now));
            assert!(f.from(p.day(time)).count() >= 5);
            let mut pr = Prayer::default();
            pr.turn_on(Instant::now(), time);
            let Some(q) = pr.due(&p, time) else { continue };
            let table = ask(&q).unwrap();
            println!("  {} {:?}", table.area, table.days[&days::key(p.day(time))].map(clock));
        }
    }

    #[test]
    fn regencies() {
        let all = serde_json::json!({"data": [{"id": "a1", "lokasi": "KAB. BANDUNG"}, {"id": "b2", "lokasi": "KOTA BANDUNG"}, {"id": "../x", "lokasi": "KAB. SIAK"},
            {"id": "c3", "lokasi": "KAB. GIANYAR"}, {"id": "d4", "lokasi": "KOTA JAKARTA"}, {"id": "e5", "lokasi": "KAB. KOTABARU"}]});
        let find = |n: &[&str]| find_regency(&all, &n.iter().map(|s| s.to_string()).collect::<Vec<_>>()).map(|a| a.0);
        assert_eq!(find(&["Kabupaten Bandung"]).as_deref(), Some("a1"));
        assert_eq!(find(&["Kota Bandung"]).as_deref(), Some("b2"));
        assert_eq!(find(&["", "Kabupaten Gianyar", "Ubud"]).as_deref(), Some("c3"));
        assert_eq!(find(&["Jakarta Pusat"]).as_deref(), Some("d4"));
        assert_eq!(find(&["Kabupaten Kotabaru"]).as_deref(), Some("e5"));
        assert_eq!(find(&["Kabupaten Siak"]), None, "not a number to put in an address");
    }

    #[test]
    fn zones() {
        let z = |n, d, r| zone(&city(n, d, r, "MY"));
        assert_eq!(z("Klang", "Klang", "Selangor"), "SGR03");
        assert_eq!(z("Ipoh", "Daerah Kinta", "Perak"), "PRK02");
        assert_eq!(z("Kota Bharu", "Kota Bharu", "Kelantan"), "KTN01");
        assert_eq!(z("Georgetown", "Daerah Timur Laut", "Pulau Pinang"), "PNG01");
        assert_eq!(z("Kuala Lumpur", "", "Kuala Lumpur"), "WLY01");
        assert_eq!(z("Somewhere", "Hulu Selangor", "Selangor"), "SGR01");
        assert_eq!((zone_beside("SGR03", 1), zone_beside("SGR01", -1), zone_beside("MLK01", 1)), ("SGR01", "SGR03", "MLK01"));
        let mut codes: Vec<_> = ZONES.iter().map(|z| z.1).collect();
        codes.sort_unstable();
        codes.dedup();
        assert_eq!(codes.len(), ZONES.len());
    }

    #[test]
    fn answers() {
        let v = serde_json::json!({"data": {"jadwal": {
            "2026-12-22": {"subuh": "04:14", "dzuhur": "11:55", "ashar": "15:21", "maghrib": "18:09", "isya": "19:24"}, "2026-12-23": {"subuh": "04:14"}}}});
        assert_eq!(kemenag(&v), BTreeMap::from([("2026-12-22".into(), [254, 715, 921, 1089, 1164])]));
        let v = serde_json::json!({"prayerTime": [{"date": "31-Ogo-2026", "fajr": "05:52:00", "dhuhr": "13:12:00", "asr": "16:30:00", "maghrib": "19:11:00", "isha": "20:20:00"}]});
        assert_eq!(jakim(&v), BTreeMap::from([("2026-08-31".into(), [352, 792, 990, 1151, 1220])]));
        assert!(["01-Mac-2026", "01-Mei-2026", "01-Okt-2026", "01-Dis-2026"].iter().all(|d| jakim_day(d).is_some()));
        assert!(jakim(&serde_json::json!({"status": "NO_RECORD!"})).is_empty());
    }

    #[test]
    fn by_hand() {
        assert_eq!(parse_hand(" 4:35, 12:01 15:25 18:10  19:25"), Some(TIMES));
        assert_eq!(parse_hand("4:35 AM, 12:01 pm 3:25PM 6:10 PM 7:25 PM"), parse_hand("04:35 12:01 15:25 18:10 19:25"));
        // what stands in the field at first can be saved as it is, however the system writes it
        let times = parse_hand("04:35 12:01 15:25 18:10 19:25").unwrap();
        for (pattern, am, pm, first) in [("HH:mm", "", "", "04:35 "), ("h:mm tt", "AM", "PM", "4:35 AM "), ("h:mm tt", "a. m.", "p. m.", "4:35 a. m. "), ("hh:mm tt", "ص", "م", "04:35 "), ("tt h:mm", "AM", "PM", "04:35 ")] {
            crate::clock::use_form(crate::clock::Form::from_pattern(pattern, am, pm).unwrap());
            let text = to_change(times);
            assert!(text.starts_with(first) && parse_hand(&text) == Some(times), "{pattern}: {text}");
        }
        crate::clock::use_form(Default::default());
        assert!(parse_hand("AM 04:35 12:01 15:25 18:10").is_none());
        assert_eq!(parse_hand("02:30 13:20 17:40 21:50 00:10").map(|t| clock(t[4])).as_deref(), Some("00:10"));
        for bad in ["", "04:35 12:01 15:25 18:10", "04:35 12:01 15:25 18:10 25:00", "12:01 04:35 15:25 18:10 19:25"] {
            assert_eq!(parse_hand(bad), None, "{bad}");
        }
    }

    #[test]
    fn next_and_reminders() {
        let (mut pr, now, p) = (Prayer::default(), Instant::now(), city("Ubud", "", "Bali", "ID"));
        let d = days::from_key("2026-12-22").unwrap();
        let at = |h: u32, m: u32| p.moment(d, h * 60 + m);
        let noon = at(12, 0);
        assert!(pr.due(&p, noon).is_none(), "nobody asked for it");
        answered(&mut pr, now, &p, noon, 1);
        let n = pr.next(&p, noon).unwrap();
        assert_eq!((n.which, n.at, n.since), (1, at(12, 1), at(4, 35)));
        assert_eq!(pr.next(&p, at(20, 0)).unwrap(), Next { which: 0, at: at(28, 35), since: at(19, 25) }, "tomorrow like today");
        assert_eq!(pr.next(&p, at(1, 0)).unwrap().since, at(0, 0) - (4.0 * 60.0 + 35.0) * 60.0, "yesterday's last");

        assert_eq!(pr.bell(&p, noon, false), Some((1, at(12, 1))));
        assert_eq!(pr.bell(&p, noon, true), None);
        pr.told(now, at(12, 1), false);
        assert_eq!(pr.bell(&p, at(12, 1), false), Some((2, at(15, 25))));
        assert_eq!(pr.bell(&p, at(18, 30), false), Some((3, at(18, 10))), "the last one that was missed");
        pr.before = 600.0;
        assert_eq!(pr.bell(&p, at(15, 0), true), Some((2, at(15, 15))));
        pr.remind = false;
        assert_eq!(pr.bell(&p, noon, false), None);
    }

    #[test]
    fn asks_for_the_next_month_in_time() {
        let (mut pr, now, mut p) = (Prayer::default(), Instant::now(), city("Ubud", "", "Bali", "ID"));
        let time = p.moment(days::from_key("2026-12-28").unwrap(), 600);
        answered(&mut pr, now, &p, time, 4); // up to the 31st
        assert!(pr.due(&p, time + 200.0).is_none());
        let q = pr.due(&p, time + 2.0 * 86400.0).unwrap();
        assert_eq!(days::key(q.month), "2027-01-01");
        pr.answer(now, time, &q, Err("offline".into()));
        assert!(pr.due(&p, time + 2.0 * 86400.0 + 600.0).is_none(), "not every two minutes");
        assert!(pr.times(&p, days::from_key("2027-01-03").unwrap()).is_some() && pr.times(&p, days::from_key("2027-01-20").unwrap()).is_none());
        // another city: nothing of the old one
        p.lat = 5.0;
        assert!(pr.times(&p, p.day(time)).is_none() && pr.due(&p, time + 2.0 * 86400.0 + 600.0).is_some());
        pr.answer(now, time, &q, Ok(Table::default()));
        assert!(pr.wrong.is_some(), "too late");
        pr.set_hand(now, time, Some(TIMES));
        assert_eq!((pr.times(&p, p.day(time)), pr.due(&p, time + 9e6)), (Some(TIMES), None));
    }
}
