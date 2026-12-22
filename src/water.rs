//! How much water was drunk each day, in water.json.

use std::collections::BTreeMap;
use std::time::Instant;

use serde::{Deserialize, Serialize};

use crate::days;
use crate::i18n::{decimal, tf};
use crate::remind::Hours;
use crate::store::Store;

const KEPT: i64 = 400; // days

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Log {
    /// Millilitres by day ("2026-12-22").
    days: BTreeMap<String, u32>,
    /// The last glass (Unix time).
    last: f64,
}

pub struct Water {
    file: Store<Log>,
    /// Millilitres.
    pub goal: u32,
    pub glass: u32,
    pub remind: bool,
    /// Seconds.
    pub every: f64,
    /// Reminders count from here: the last one, or when the app was started.
    from: f64,
}

impl Water {
    pub fn new(time: f64) -> Water {
        Water { file: Store::default(), goal: 2000, glass: 200, remind: false, every: 3600.0, from: time }
    }

    pub fn load(&mut self, file: Store<Log>) {
        self.file = file;
    }

    pub fn file(&mut self) -> &mut Store<Log> {
        &mut self.file
    }

    fn on(&self, day: chrono::NaiveDate) -> u32 {
        self.file.get().days.get(&days::key(day)).copied().unwrap_or(0)
    }

    /// Millilitres so far today.
    pub fn today(&self, time: f64) -> u32 {
        self.on(days::date(time))
    }

    /// The last seven days, today at the end.
    pub fn week(&self, time: f64) -> [u32; 7] {
        std::array::from_fn(|i| self.on(days::plus(days::date(time), i as i64 - 6)))
    }

    /// Part of the goal, from 0 to 1.
    pub fn part(&self, time: f64) -> f32 {
        (self.today(time) as f32 / self.goal.max(1) as f32).min(1.0)
    }

    /// Someone uses it.
    pub fn used(&self, time: f64) -> bool {
        self.remind || self.week(time).iter().any(|ml| *ml > 0)
    }

    pub fn drink(&mut self, now: Instant, time: f64) {
        let (day, glass) = (days::date(time), self.glass);
        let oldest = days::key(days::plus(day, -KEPT));
        self.file.change(now, |l| {
            let ml = l.days.entry(days::key(day)).or_default();
            *ml = ml.saturating_add(glass);
            l.last = time;
            l.days.retain(|d, _| *d >= oldest);
        });
    }

    /// Remind or don't; when it begins, it counts from now.
    pub fn set_reminders(&mut self, on: bool, time: f64) {
        if on && !self.remind {
            self.from = time;
        }
        self.remind = on;
    }

    /// When to remind next.
    pub fn next(&self, hours: &Hours) -> Option<f64> {
        if !self.remind {
            return None;
        }
        let at = hours.first(self.from.max(self.file.get().last) + self.every.max(60.0));
        let day = days::date(at);
        // enough for that day: from the next one on
        Some(if self.on(day) >= self.goal { hours.first(days::at(days::plus(day, 1), hours.from)) } else { at })
    }

    /// It was reminded of now (or should have been, and it is night).
    pub fn rung(&mut self, time: f64) {
        self.from = time;
    }

    /// "1.2 L"
    pub fn litres(&self, ml: u32) -> String {
        tf("water.litres", &[("n", &decimal((ml as f64 / 100.0).round() / 10.0))])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::TestDir;

    #[test]
    fn a_new_day_begins_at_midnight() {
        let dir = TestDir::new("water");
        let (now, late) = (Instant::now(), days::at(days::date(1_790_000_000.0), 23 * 60 + 59));
        let mut w = Water::new(late);
        w.load(Store::load_in(&dir.0, "water", 1, |_, v| v).0);
        w.drink(now, late);
        w.drink(now, late + 30.0);
        w.drink(now, late + 90.0);
        assert_eq!((w.today(late), w.today(late + 90.0)), (400, 200));
        drop(w);
        let mut w = Water::new(late);
        w.load(Store::load_in(&dir.0, "water", 1, |_, v| v).0);
        assert_eq!(w.week(late + 90.0), [0, 0, 0, 0, 0, 400, 200]);
        assert_eq!(w.part(late), 0.2);
        assert_eq!((w.litres(1250), w.litres(2000)), ("1.3 L".into(), "2 L".into()));
        // days long past are let go of
        w.drink(now, late + 500.0 * 86400.0);
        assert_eq!(w.file.get().days.len(), 1);
    }
}
