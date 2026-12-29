//! Which programs use the microphone or the camera just now. Only that is looked at: nothing is listened to or
//! seen, and nothing of it is kept.
//!   Windows: where Windows itself writes it down for its privacy settings. It tells when that changes.
//!   Linux:   `pactl` for the microphone, and who has a camera's file open. Looked at every few seconds.

#[cfg_attr(windows, path = "windows.rs")]
#[cfg_attr(unix, path = "linux.rs")]
mod imp;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::model::{AppEvent, Tx};

/// The same program again within this time is no news: some let go and take it again, over and over.
const AGAIN: Duration = Duration::from_secs(60);

/// A program, and what it uses.
#[derive(Clone, Debug, PartialEq)]
pub struct User {
    /// The same for the same program.
    pub id: String,
    pub name: String,
    pub microphone: bool,
    pub camera: bool,
}

/// Looks until it is dropped.
pub struct Watch(Arc<AtomicBool>);

impl Drop for Watch {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

impl Watch {
    /// Sends `AppEvent::Sensors` when that changes; the first time only when there is one.
    pub fn start(tx: Tx) -> Watch {
        let over = Arc::new(AtomicBool::new(false));
        let ends = over.clone();
        let _ = std::thread::Builder::new().name("sensors".into()).spawn(move || {
            let mut last = Vec::new();
            imp::watch(&ends, &mut |now| {
                if now == last {
                    return true;
                }
                last = now.clone();
                tx.send_event(AppEvent::Sensors(now)).is_ok()
            });
        });
        Watch(over)
    }
}

/// One entry for each program, by its name.
fn gather(all: impl IntoIterator<Item = (String, bool)>, name: impl Fn(&str) -> Option<String>) -> Vec<User> {
    let mut out: Vec<User> = Vec::new();
    for (id, camera) in all {
        let i = match out.iter().position(|u| u.id == id) {
            Some(i) => i,
            None => {
                let Some(name) = name(&id) else { continue };
                out.push(User { id, name, microphone: false, camera: false });
                out.len() - 1
            }
        };
        out[i].camera |= camera;
        out[i].microphone |= !camera;
    }
    out.sort_by(|a, b| (&a.name, &a.id).cmp(&(&b.name, &b.id)));
    out
}

/// What is worth telling.
#[derive(Default)]
pub struct News {
    now: Vec<User>,
    /// What was told, and when it was in use the last time.
    told: Vec<(String, bool, Instant)>,
}

impl News {
    /// These use it now. Returns those that have just begun, with what they have begun to use.
    pub fn hear(&mut self, all: &[User], now: Instant) -> Vec<User> {
        let uses = |u: &User| [u.camera.then_some(true), u.microphone.then_some(false)].into_iter().flatten().collect::<Vec<_>>();
        // (those that used it until now did so until now)
        for u in &self.now {
            for t in self.told.iter_mut().filter(|t| t.0 == u.id && uses(u).contains(&t.1)) {
                t.2 = now;
            }
        }
        self.told.retain(|t| now < t.2 + AGAIN);
        let mut new = Vec::new();
        for u in all {
            let begun: Vec<bool> = uses(u).into_iter().filter(|c| !self.told.iter().any(|t| (&t.0, t.1) == (&u.id, *c))).collect();
            self.told.extend(begun.iter().map(|c| (u.id.clone(), *c, now)));
            if !begun.is_empty() {
                new.push(User { camera: begun.contains(&true), microphone: begun.contains(&false), ..u.clone() });
            }
        }
        self.now = all.to_vec();
        new
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn user(id: &str, microphone: bool, camera: bool) -> User {
        User { id: id.into(), name: id.to_uppercase(), microphone, camera }
    }

    #[test]
    fn one_entry_for_a_program() {
        let all = [("talk", false), ("talk", true), ("note", false), ("gone", true)].map(|(i, c)| (i.to_string(), c));
        let got = gather(all, |id| (id != "gone").then(|| id.to_uppercase()));
        assert_eq!(got, [user("note", true, false), user("talk", true, true)]);
    }

    #[test]
    fn told_once_until_it_has_been_quiet_for_a_while() {
        let (mut n, t) = (News::default(), Instant::now());
        let s = Duration::from_secs(1);
        assert_eq!(n.hear(&[user("talk", true, false)], t), [user("talk", true, false)]);
        assert_eq!(n.hear(&[user("talk", true, true)], t + s), [user("talk", false, true)], "now the camera, too");
        // (it is in use for long, lets go and takes it again)
        assert!(n.hear(&[], t + 500 * s).is_empty());
        assert!(n.hear(&[user("talk", true, true)], t + 510 * s).is_empty());
        assert!(n.hear(&[user("talk", false, true)], t + 511 * s).is_empty());
        assert!(n.hear(&[], t + 512 * s).is_empty());
        assert_eq!(n.hear(&[user("talk", true, true)], t + 600 * s), [user("talk", true, true)], "after a while it is news");
        assert_eq!(n.hear(&[user("talk", true, true), user("note", true, false)], t + 601 * s), [user("note", true, false)]);
    }
}
