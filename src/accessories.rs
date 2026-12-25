//! How full the batteries of mice, keyboards and headsets are, when these tell it. A thread asks the
//! system now and then: it knows, nothing is searched for.

use std::time::Duration;

use crate::battery::{Alert, Reading, Watch};
use crate::control::bluetooth::{self, Kind};
use crate::model::{AppEvent, Tx};

/// They last for days.
const EVERY: Duration = Duration::from_secs(180);

#[derive(Clone, Debug, PartialEq)]
pub struct Charge {
    pub name: String,
    pub kind: Kind,
    pub percent: u8,
}

pub fn start(tx: Tx) {
    let _ = std::thread::Builder::new().name("accessories".into()).spawn(move || {
        crate::control::prepare_thread();
        loop {
            if tx.send_event(AppEvent::Accessories(bluetooth::charges())).is_err() {
                return;
            }
            std::thread::sleep(EVERY);
        }
    });
}

/// Which of them is worth a warning: each one once, and once more at half of that.
#[derive(Default)]
pub struct Warnings(Vec<(String, Watch)>);

impl Warnings {
    pub fn update(&mut self, all: &[Charge], low: u8) -> Option<Charge> {
        let mut out = None;
        for c in all {
            if !self.0.iter().any(|(n, _)| *n == c.name) {
                self.0.push((c.name.clone(), Watch::default()));
            }
            let Some((_, w)) = self.0.iter_mut().find(|(n, _)| *n == c.name) else { continue };
            // (they don't tell whether they are charging)
            if w.update(Reading { percent: c.percent, charging: false, plugged: false }, low) == Some(Alert::Low) {
                out = out.or(Some(c.clone()));
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_is_warned_of_once() {
        let c = |name: &str, percent| Charge { name: name.into(), kind: Kind::Mouse, percent };
        let mut w = Warnings::default();
        assert_eq!(w.update(&[c("a", 81), c("b", 40)], 20), None);
        assert_eq!(w.update(&[c("a", 80), c("b", 19)], 20), Some(c("b", 19)));
        assert_eq!(w.update(&[c("a", 18), c("b", 18)], 20), Some(c("a", 18)), "that one, not again the other");
        assert_eq!(w.update(&[], 20), None);
        assert_eq!(w.update(&[c("b", 17)], 20), None, "it was only away");
        assert_eq!(w.update(&[c("b", 9)], 20), Some(c("b", 9)), "very low");
        assert_eq!(w.update(&[c("b", 95)], 20), None);
        assert_eq!(w.update(&[c("b", 15)], 20), Some(c("b", 15)), "the next time");
        assert_eq!(w.update(&[c("c", 1)], 0), None, "nobody wants it");
    }

    /// What is connected here, and how long that takes.
    #[test]
    #[ignore]
    fn real_charges() {
        crate::control::prepare_thread();
        for _ in 0..3 {
            let t = std::time::Instant::now();
            let all = bluetooth::charges();
            println!("{:?} in {:?}", all.iter().map(|c| (c.kind, c.percent)).collect::<Vec<_>>(), t.elapsed());
        }
    }
}
