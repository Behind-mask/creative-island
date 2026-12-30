//! A few threads that wait to help with a picture. To start some for each of its parts would take as long as many of
//! them do.

use std::panic::{catch_unwind, resume_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};

/// More than these are not quicker: the memory is not.
const MOST: usize = 5;

type Part<'a> = dyn Fn(usize) + Sync + 'a;

struct Job {
    /// Only to be used by who has taken a part: `share` waits for all of these.
    part: *const Part<'static>,
    parts: usize,
    next: AtomicUsize,
    done: AtomicUsize,
    broken: AtomicBool,
    last: Mutex<bool>,
    ended: Condvar,
}

// SAFETY: what `part` points to can be used by several threads at once (`Sync`), and is there as long as a part is
// being worked on.
unsafe impl Send for Job {}
unsafe impl Sync for Job {}

impl Job {
    /// Take parts until there are none left.
    fn help(&self) {
        loop {
            let i = self.next.fetch_add(1, Ordering::Relaxed);
            if i >= self.parts {
                return;
            }
            // SAFETY: this part is not done yet, so `share` still waits, and with it what it was given is there.
            let part = unsafe { &*self.part };
            if catch_unwind(AssertUnwindSafe(|| part(i))).is_err() {
                self.broken.store(true, Ordering::Relaxed);
            }
            if self.done.fetch_add(1, Ordering::AcqRel) + 1 == self.parts {
                *self.last.lock().unwrap() = true;
                self.ended.notify_all();
            }
        }
    }

    fn wait(&self) {
        let mut last = self.last.lock().unwrap();
        while !*last {
            last = self.ended.wait(last).unwrap();
        }
    }
}

#[derive(Default)]
struct Crew {
    jobs: Mutex<Vec<Arc<Job>>>,
    news: Condvar,
}

fn crew() -> &'static Crew {
    static CREW: OnceLock<&'static Crew> = OnceLock::new();
    CREW.get_or_init(|| {
        let crew: &'static Crew = Box::leak(Box::default());
        let n = std::thread::available_parallelism().map_or(1, |n| n.get()).saturating_sub(1).min(MOST);
        for _ in 0..n {
            // (without them it is done by who asks)
            let _ = std::thread::Builder::new().name("painter".into()).stack_size(256 * 1024).spawn(move || {
                // (who asks waits for them, and that may be a frame of something that moves)
                crate::platform::hurry(crate::platform::Haste::Some);
                loop {
                    let mut jobs = crew.jobs.lock().unwrap();
                    let job = loop {
                        jobs.retain(|j| j.next.load(Ordering::Relaxed) < j.parts);
                        match jobs.last() {
                            Some(j) => break j.clone(),
                            None => jobs = crew.news.wait(jobs).unwrap(),
                        }
                    };
                    drop(jobs);
                    job.help();
                }
            });
        }
        crew
    })
}

/// Do all of these parts, by number, on several threads. This one works, too: nobody waits for a helper that has
/// not begun.
pub fn share(parts: usize, part: &Part<'_>) {
    if parts < 2 {
        return (0..parts).for_each(part);
    }
    // SAFETY: only the lifetime changes. Nothing uses it once all parts are done, and until then this waits.
    let part = unsafe { std::mem::transmute::<*const Part<'_>, *const Part<'static>>(part) };
    let job = Arc::new(Job { part, parts, next: AtomicUsize::new(0), done: AtomicUsize::new(0), broken: AtomicBool::new(false), last: Mutex::new(false), ended: Condvar::new() });
    let crew = crew();
    crew.jobs.lock().unwrap().push(job.clone());
    crew.news.notify_all();
    job.help();
    // (all parts are taken: who comes now has nothing to do. Without helpers nobody else would take it out)
    crew.jobs.lock().unwrap().retain(|j| !Arc::ptr_eq(j, &job));
    job.wait();
    if job.broken.load(Ordering::Relaxed) {
        resume_unwind(Box::new("a part of a picture could not be painted"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_part_is_done_once() {
        std::thread::scope(|s| {
            // (several ask at once)
            for n in [1, 2, 7, 64] {
                s.spawn(move || {
                    for _ in 0..200 {
                        let all: Vec<_> = (0..n).map(|_| AtomicUsize::new(0)).collect();
                        share(n, &|i| _ = all[i].fetch_add(1, Ordering::Relaxed));
                        assert!(all.iter().all(|a| a.load(Ordering::Relaxed) == 1));
                    }
                });
            }
        });
    }

    #[test]
    fn a_broken_part_is_told_and_the_rest_is_done() {
        let done = AtomicUsize::new(0);
        let all = catch_unwind(AssertUnwindSafe(|| share(16, &|i| {
            assert!(i != 3, "on purpose");
            done.fetch_add(1, Ordering::Relaxed);
        })));
        assert!(all.is_err());
        assert_eq!(done.load(Ordering::Relaxed), 15);
        share(4, &|_| {}); // (it goes on)
    }

    #[test]
    fn nothing_is_left_behind() {
        let mine = Arc::new(());
        let of_mine = || crew().jobs.lock().unwrap().iter().filter(|j| j.parts == 77).count();
        for _ in 0..50 {
            share(77, &|_| _ = &mine);
        }
        assert_eq!(of_mine(), 0);
    }
}
