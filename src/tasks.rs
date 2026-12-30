//! The to-do list, in tasks.json.

use std::cmp::Ordering;
use std::time::Instant;

use serde::{Deserialize, Serialize};

use crate::days;
use crate::store::Store;

const KEPT: f64 = 30.0 * 86400.0; // done ones stay in the file this long

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Task {
    pub id: u64,
    pub text: String,
    /// Unix time, as the others.
    pub start: Option<f64>,
    pub due: Option<f64>,
    pub done: Option<f64>,
    /// It was sent to the add-on.
    pub sent: bool,
    /// Said so already.
    told_start: bool,
    told_due: bool,
}

#[derive(Default)]
pub struct Tasks {
    file: Store<Vec<Task>>,
}

/// The sooner first, those without a time last.
fn sooner(a: Option<f64>, b: Option<f64>) -> Ordering {
    a.unwrap_or(f64::INFINITY).total_cmp(&b.unwrap_or(f64::INFINITY))
}

impl Tasks {
    pub fn load(&mut self, file: Store<Vec<Task>>) {
        self.file = file;
    }

    pub fn file(&mut self) -> &mut Store<Vec<Task>> {
        &mut self.file
    }

    /// All that are kept, also those done days ago.
    pub fn all(&self) -> &[Task] {
        self.file.get()
    }

    pub fn get(&self, id: u64) -> Option<&Task> {
        self.file.get().iter().find(|t| t.id == id)
    }

    /// Open ones in the order they are due, then those done today.
    pub fn list(&self, time: f64) -> Vec<&Task> {
        let today = days::date(time);
        let mut all: Vec<&Task> = self.file.get().iter().filter(|t| t.done.is_none_or(|d| days::date(d) == today)).collect();
        all.sort_by(|a, b| {
            (a.done.is_some().cmp(&b.done.is_some())).then(sooner(a.due, b.due)).then(sooner(a.start, b.start)).then(a.id.cmp(&b.id))
        });
        all
    }

    /// (done today, all of today's)
    pub fn count(&self, time: f64) -> (usize, usize) {
        let all = self.list(time);
        (all.iter().filter(|t| t.done.is_some()).count(), all.len())
    }

    /// Those due (or beginning, without a due time) on a day, open or not.
    pub fn on(&self, day: chrono::NaiveDate) -> impl Iterator<Item = (&Task, f64)> {
        self.file.get().iter().filter_map(|t| Some((t, t.due.or(t.start)?))).filter(move |(_, at)| days::date(*at) == day)
    }

    /// Write a new one, or change the one with this id. Returns its id.
    pub fn save(&mut self, now: Instant, time: f64, id: Option<u64>, text: &str, start: Option<f64>, due: Option<f64>) -> u64 {
        self.file.change(now, |all| {
            all.retain(|t| t.done.is_none_or(|d| d > time - KEPT));
            let i = id.and_then(|id| all.iter().position(|t| t.id == id)).unwrap_or_else(|| {
                let id = all.iter().map(|t| t.id).max().unwrap_or(0) + 1;
                all.push(Task { id, ..Task::default() });
                all.len() - 1
            });
            let t = &mut all[i];
            t.text = text.trim().into();
            // a new time is told anew, one that is over already is not
            for (at, was, told) in [(start, &mut t.start, &mut t.told_start), (due, &mut t.due, &mut t.told_due)] {
                if at != *was {
                    (*was, *told) = (at, at.is_some_and(|at| at <= time));
                }
            }
            t.id
        })
    }

    pub fn delete(&mut self, now: Instant, id: u64) {
        self.file.change(now, |all| all.retain(|t| t.id != id));
    }

    pub fn set_done(&mut self, now: Instant, time: f64, id: u64, done: bool) {
        self.file.change(now, |all| {
            if let Some(t) = all.iter_mut().find(|t| t.id == id) {
                t.done = done.then_some(time);
            }
        });
    }

    /// The add-on has it, too.
    pub fn set_sent(&mut self, now: Instant, id: u64) {
        self.file.change(now, |all| if let Some(t) = all.iter_mut().find(|t| t.id == id) { t.sent = true });
    }

    /// (task, whether it is its due time, when): what is still to be said of open ones.
    pub fn untold(&self) -> impl Iterator<Item = (u64, bool, f64)> {
        self.file.get().iter().filter(|t| t.done.is_none()).flat_map(|t| {
            let start = t.start.filter(|_| !t.told_start).map(|at| (t.id, false, at));
            start.into_iter().chain(t.due.filter(|_| !t.told_due).map(|at| (t.id, true, at)))
        })
    }

    /// It was said.
    pub fn told(&mut self, now: Instant, id: u64, due: bool) {
        self.file.change(now, |all| {
            if let Some(t) = all.iter_mut().find(|t| t.id == id) {
                if due { (t.told_due, t.told_start) = (true, true) } else { t.told_start = true }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::TestDir;

    const T: f64 = 1_790_000_000.0;

    fn names(t: &Tasks, time: f64) -> String {
        t.list(time).iter().map(|t| t.text.as_str()).collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn order_and_a_new_day() {
        let dir = TestDir::new("tasks");
        let now = Instant::now();
        let load = || Store::load_in(&dir.0, "tasks", 1, |_, v| v).0;
        let mut t = Tasks::default();
        t.load(load());
        let a = t.save(now, T, None, " any ", None, None);
        t.save(now, T, None, "later", None, Some(T + 9000.0));
        let b = t.save(now, T, None, "soon", Some(T), Some(T + 60.0));
        assert_eq!(names(&t, T), "soon later any");
        t.set_done(now, T, b, true);
        assert_eq!((names(&t, T).as_str(), t.count(T)), ("later any soon", (1, 3)));
        t.set_done(now, T, a, true);
        t.set_done(now, T, a, false);
        drop(t);
        let mut t = Tasks::default();
        t.load(load());
        assert_eq!((names(&t, T + 86400.0).as_str(), t.count(T + 86400.0)), ("later any", (0, 2)), "yesterday's are gone");
        t.delete(now, a);
        t.save(now, T + 31.0 * 86400.0, None, "x", None, None);
        assert_eq!(t.file.get().len(), 2, "gone from the file, too");
    }

    #[test]
    fn says_each_time_once() {
        let now = Instant::now();
        let mut t = Tasks::default();
        let id = t.save(now, T, None, "a", Some(T + 10.0), Some(T + 20.0));
        assert_eq!(t.untold().collect::<Vec<_>>(), [(id, false, T + 10.0), (id, true, T + 20.0)]);
        t.told(now, id, false);
        t.save(now, T + 11.0, Some(id), "b", Some(T + 10.0), Some(T + 20.0));
        assert_eq!(t.untold().collect::<Vec<_>>(), [(id, true, T + 20.0)]);
        t.told(now, id, true);
        t.save(now, T + 30.0, Some(id), "b", Some(T + 25.0), Some(T + 90.0));
        assert_eq!(t.untold().collect::<Vec<_>>(), [(id, true, T + 90.0)], "what is over already is not news");
        t.set_done(now, T, id, true);
        assert_eq!(t.untold().count(), 0);
    }
}
