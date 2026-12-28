//! Where the windows of programs were the last time: a card that grows out of an icon goes there at once,
//! before there is a window.
//!
//! Only four numbers are kept, on this computer, and only for programs that are pinned to the Dock.

use std::collections::{BTreeMap, HashMap};
use std::time::Instant;

use serde::{Deserialize, Serialize};

use crate::shell::{Area, State};
use crate::store::Store;

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub struct List {
    /// Left, top, width and height, by the program's key.
    places: BTreeMap<String, [i32; 4]>,
}

#[derive(Default)]
pub struct Places {
    list: Store<List>,
    /// Of those that are open now: written when they go, not each time someone moves one.
    open: HashMap<String, Area>,
}

/// Keys are the same in small and in large letters.
fn plain(key: &str) -> String {
    key.to_ascii_lowercase()
}

/// Whether a window can be there on these screens: its middle is on one, and most of it.
fn fits(a: Area, screens: &[Area]) -> bool {
    let common = |s: &Area| {
        let (w, h) = ((a.x + a.w).min(s.x + s.w) - a.x.max(s.x), (a.y + a.h).min(s.y + s.h) - a.y.max(s.y));
        w.max(0) as i64 * h.max(0) as i64
    };
    a.w >= 120 && a.h >= 60 && a.w < 30_000 && a.h < 30_000 && screens.iter().map(common).max().unwrap_or(0) * 3 >= a.w as i64 * a.h as i64 * 2
}

impl Places {
    pub fn load() -> Places {
        let (list, wrong) = Store::load("dock-places", 1);
        if let Some(e) = wrong {
            eprintln!("creative-island: {e}");
        }
        Places { list, open: HashMap::new() }
    }

    /// Where this program's window was, if one can be there now.
    pub fn of(&self, key: &str, screens: &[Area]) -> Option<Area> {
        let [x, y, w, h] = *self.list.get().places.get(&plain(key))?;
        Some(Area { x, y, w, h }).filter(|a| fits(*a, screens))
    }

    /// How things stand now. `pins`: the keys of the programs that count.
    pub fn look(&mut self, s: &State, pins: &[String], screens: &[Area]) {
        for key in pins {
            // (one that fills a screen without being maximised plays a film, or is a game)
            let good = |a: Area, full: bool| fits(a, screens) && (full || !screens.contains(&a));
            let first = s.windows.iter().find(|w| w.program.eq_ignore_ascii_case(key) && !w.minimised && good(w.area, w.full));
            if let Some(w) = first {
                self.open.insert(plain(key), w.area);
            }
        }
        let runs = |key: &String| s.windows.iter().any(|w| w.program.eq_ignore_ascii_case(key));
        let gone: Vec<String> = self.open.keys().filter(|k| !runs(k) || !self.list.get().places.contains_key(*k)).cloned().collect();
        self.write(&gone, pins);
        self.open.retain(|k, _| runs(k) && pins.iter().any(|p| p.eq_ignore_ascii_case(k)));
    }

    /// Only these are pinned: nothing is known of any other.
    pub fn forget(&mut self, pins: &[String]) {
        self.open.retain(|k, _| pins.iter().any(|p| p.eq_ignore_ascii_case(k)));
        self.write(&[], pins);
    }

    /// Write down where these are; and forget those that are not pinned any more.
    fn write(&mut self, keys: &[String], pins: &[String]) {
        let pinned = |k: &String| pins.iter().any(|p| p.eq_ignore_ascii_case(k));
        let new: Vec<(String, [i32; 4])> = keys.iter().filter_map(|k| self.open.get(k).map(|a| (k.clone(), [a.x, a.y, a.w, a.h])))
            .filter(|(k, a)| self.list.get().places.get(k) != Some(a)).collect();
        if new.is_empty() && self.list.get().places.keys().all(pinned) {
            return;
        }
        self.list.change(Instant::now(), |l| {
            l.places.extend(new);
            l.places.retain(|k, _| pinned(k));
        });
        if let Err(e) = self.list.save() {
            eprintln!("creative-island: {e}");
        }
    }
}

/// The app ends while programs are open.
impl Drop for Places {
    fn drop(&mut self) {
        let all: Vec<String> = self.open.keys().cloned().collect();
        let pins: Vec<String> = self.list.get().places.keys().chain(&all).cloned().collect();
        self.write(&all, &pins);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell::tests::{state, win};
    use crate::store::TestDir;

    const SCREEN: Area = Area { x: 0, y: 0, w: 1920, h: 1200 };

    fn at(d: &TestDir) -> Places {
        Places { list: Store::load_in(&d.0, "dock-places", 1, |_, v| v).0, open: HashMap::new() }
    }

    fn one(area: Area) -> State {
        let mut s = state(vec![win(1, "file:A", false)], None);
        s.windows[0].area = area;
        s
    }

    #[test]
    fn it_is_where_it_was_left() {
        let (d, pins) = (TestDir::new("dock-places"), ["file:a".to_string()]);
        let (a, b) = (Area { x: 10, y: 20, w: 800, h: 500 }, Area { x: 300, y: 20, w: 900, h: 500 });
        let mut p = at(&d);
        assert_eq!(p.of("file:a", &[SCREEN]), None);
        p.look(&one(a), &pins, &[SCREEN]);
        assert_eq!(p.of("FILE:A", &[SCREEN]), Some(a), "the first time at once");
        p.look(&one(b), &pins, &[SCREEN]);
        assert_eq!(at(&d).of("file:a", &[SCREEN]), Some(a), "not each time it is moved");
        p.look(&State::default(), &pins, &[SCREEN]);
        assert_eq!(at(&d).of("file:a", &[SCREEN]), Some(b));
        // the app ends before the program does
        p.look(&one(a), &pins, &[SCREEN]);
        drop(p);
        assert_eq!(at(&d).of("file:a", &[SCREEN]), Some(a));
        // its screen is not there any more
        assert_eq!(at(&d).of("file:a", &[Area { x: 5000, ..SCREEN }]), None);
    }

    #[test]
    fn what_is_not_kept() {
        let (d, mut s) = (TestDir::new("dock-places-not"), one(Area { x: 10, y: 20, w: 800, h: 500 }));
        let mut p = at(&d);
        p.look(&s, &["file:b".to_string()], &[SCREEN]);
        assert_eq!(p.of("file:a", &[SCREEN]), None, "it is not pinned");
        // put away, or a film on the whole screen; but maximised is a place
        let pins = ["file:a".to_string()];
        s.windows[0].minimised = true;
        p.look(&s, &pins, &[SCREEN]);
        assert_eq!(p.of("file:a", &[SCREEN]), None);
        p.look(&one(SCREEN), &pins, &[SCREEN]);
        assert_eq!(p.of("file:a", &[SCREEN]), None);
        let mut full = one(SCREEN);
        full.windows[0].full = true;
        p.look(&full, &pins, &[SCREEN]);
        assert_eq!(p.of("file:a", &[SCREEN]), Some(SCREEN));
        // no longer pinned: forgotten, also when nobody looks at windows
        p.look(&full, &[], &[SCREEN]);
        assert_eq!(at(&d).of("file:a", &[SCREEN]), None);
        p.look(&full, &pins, &[SCREEN]);
        assert!(at(&d).of("file:a", &[SCREEN]).is_some());
        p.forget(&pins);
        assert!(at(&d).of("file:a", &[SCREEN]).is_some());
        p.forget(&[]);
        drop(p);
        assert_eq!(at(&d).of("file:a", &[SCREEN]), None);
        let mut p = at(&d);
        let mut other = one(Area { x: 1, y: 2, w: 800, h: 500 });
        other.windows[0].program = "file:c".into();
        p.look(&other, &["file:c".to_string()], &[SCREEN]);
        assert_eq!((p.of("file:a", &[SCREEN]), p.of("file:c", &[SCREEN]).is_some()), (None, true));
    }
}
