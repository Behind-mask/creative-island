//! When to remind of what: water, the repeating note, and later what other pages have.
//! Nothing is queued while the computer sleeps or the app is closed. Each kind says when it
//! is due next; when that has passed it rings once, however long ago it was.

use std::collections::BTreeMap;

use crate::days;
use crate::dock::modules::{repeat, tools};
use crate::draw::{Icon, Rgb};
use crate::i18n::{t, tf, tn};
use crate::prayer;
use crate::pages::{clock_time, Action, Cx, PageId};
use crate::ui::theme::rgb;

pub const SNOOZE: f64 = 600.0;
const PRAYER_LATE: f64 = 600.0; // after that it is not announced any more

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Kind {
    Water,
    Note,
    /// A task begins, or is due.
    Start(u64),
    Due(u64),
    /// Several of them at once.
    Tasks,
    /// One of the five prayers: now, or in some minutes.
    Prayer(usize),
    PrayerSoon(usize),
    /// A round of the Dock's repeat timer is over.
    Repeat,
    /// The add-on has something to say.
    AddOn,
}

impl Kind {
    /// The page it is about.
    pub fn page(self) -> Option<PageId> {
        match self {
            Kind::Water => Some(PageId::Water),
            Kind::Note => Some(PageId::Reminder),
            Kind::Start(_) | Kind::Due(_) | Kind::Tasks => Some(PageId::Tasks),
            Kind::Prayer(_) | Kind::PrayerSoon(_) => Some(PageId::Prayer),
            Kind::AddOn => Some(PageId::AddOn),
            Kind::Repeat => None, // a card of the Dock, not a page
        }
    }
}

/// The hours in which repeating reminders may come, in minutes after midnight. They may go
/// past midnight; from and to the same: always.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Hours {
    pub from: u32,
    pub to: u32,
}

impl Hours {
    pub fn contains(&self, time: f64) -> bool {
        let m = days::minute(time);
        if self.from <= self.to { self.from == self.to || (self.from..self.to).contains(&m) } else { m >= self.from || m < self.to }
    }

    /// `time`, or when they begin next.
    pub fn first(&self, time: f64) -> f64 {
        if self.contains(time) {
            return time;
        }
        let today = days::at(days::date(time), self.from);
        if today >= time { today } else { days::at(days::plus(days::date(time), 1), self.from) }
    }
}

/// A reminder for the pill: a message with buttons.
pub struct Bell {
    pub kind: Kind,
    pub icon: Icon,
    pub colour: Rgb,
    pub title: String,
    pub body: String,
    /// The last one is the main one.
    pub buttons: Vec<(&'static str, Action)>,
}

pub struct Reminders {
    pub hours: Hours,
    /// Put off until then.
    snoozed: BTreeMap<Kind, f64>,
}

impl Default for Reminders {
    fn default() -> Self {
        Reminders { hours: Hours { from: 8 * 60, to: 22 * 60 }, snoozed: BTreeMap::new() }
    }
}

impl Reminders {
    pub fn snooze(&mut self, k: Kind, time: f64) {
        self.snoozed.insert(k, time + SNOOZE);
    }

    /// It was dealt with: no need to come back.
    pub fn forget(&mut self, k: Kind) {
        self.snoozed.remove(&k);
    }
}

/// None: that is over by now.
fn bell(cx: &Cx, kind: Kind) -> Option<Bell> {
    let snooze = (t("remind.snooze"), Action::Snooze(kind));
    let task = |id: u64| cx.tasks.get(id).filter(|t| t.done.is_none());
    let green = rgb(0x1F9D55);
    Some(match kind {
        Kind::Water => Bell {
            kind,
            icon: Icon::Drop,
            colour: rgb(0x1F6BFF),
            title: t("water.time").into(),
            body: tf("water.so_far", &[("have", &cx.water.litres(cx.water.today(cx.time))), ("goal", &cx.water.litres(cx.water.goal))]),
            buttons: vec![snooze, (t("water.drink"), Action::Drink)],
        },
        Kind::Note => Bell {
            kind,
            icon: Icon::Bell,
            colour: rgb(0xD9487D),
            title: cx.note.text(),
            body: tf("reminder.repeats", &[("time", &crate::i18n::duration(cx.note.minutes() as f64 * 60.0))]),
            buttons: vec![snooze, (t("done"), Action::Dismiss)],
        },
        Kind::Repeat => Bell {
            kind,
            icon: Icon::Again,
            colour: rgb(0xE8743B),
            title: t("tool.repeat").into(),
            body: repeat::words(&cx.tools.saved().repeat),
            buttons: vec![(t("stopwatch.stop"), Action::Tool(tools::Do::Repeat(repeat::Do::Stop))), (t("done"), Action::Dismiss)],
        },
        Kind::AddOn => return None, // (it brings its own words: `due`)
        Kind::Prayer(i) | Kind::PrayerSoon(i) => {
            let city = cx.places.home()?;
            let now = matches!(kind, Kind::Prayer(_));
            let stop = now && cx.prayer.long_sound;
            Bell {
                kind,
                icon: Icon::Moon,
                colour: rgb(0x2878D8),
                title: if now { tf("prayer.now", &[("name", prayer::name(i))]) } else {
                    tf("prayer.soon", &[("name", prayer::name(i)), ("time", &crate::i18n::duration(cx.prayer.before))])
                },
                body: city.name.clone(),
                buttons: vec![if stop { (t("prayer.stop"), Action::Silence) } else { (t("done"), Action::Dismiss) }],
            }
        }
        Kind::Start(id) => Bell {
            kind,
            icon: Icon::Check,
            colour: green,
            title: task(id)?.text.clone(),
            body: t("tasks.begins").into(),
            buttons: vec![snooze, (t("page.focus"), Action::FocusOn(id))],
        },
        Kind::Due(id) => {
            let task = task(id)?;
            let at = task.due.unwrap_or(cx.time);
            let late = cx.time - at > 60.0;
            Bell {
                kind,
                icon: Icon::Check,
                colour: green,
                title: task.text.clone(),
                body: if late { tf("tasks.was_due", &[("time", &clock_time(at))]) } else { t("tasks.is_due").into() },
                buttons: vec![snooze, (t("done"), Action::TaskDone(id, true))],
            }
        }
        Kind::Tasks => {
            let late: Vec<&str> = cx.tasks.list(cx.time).into_iter()
                .filter(|t| t.done.is_none() && t.due.is_some_and(|d| d <= cx.time)).map(|t| t.text.as_str()).collect();
            if late.is_empty() {
                return None;
            }
            Bell {
                kind,
                icon: Icon::Check,
                colour: green,
                title: tn("tasks.are_due", late.len() as u64),
                body: late.join(", "),
                buttons: vec![snooze, (t("tasks.show"), Action::GoTo(PageId::Tasks))],
            }
        }
    })
}

fn prayers(cx: &Cx) -> impl Iterator<Item = (Kind, f64)> {
    let city = cx.places.home().filter(|_| cx.pages.contains(&PageId::Prayer));
    let one = |soon| {
        let (i, at) = cx.prayer.bell(city?, cx.time, soon)?;
        Some((if soon { Kind::PrayerSoon(i) } else { Kind::Prayer(i) }, at))
    };
    [one(false), one(true)].into_iter().flatten()
}

/// When each kind is due, by its own plan.
fn planned(cx: &Cx) -> Vec<(Kind, f64)> {
    let h = &cx.remind.hours;
    cx.water.next(h).map(|at| (Kind::Water, at)).into_iter().chain(cx.note.next().map(|at| (Kind::Note, at)))
        .chain(prayers(cx)).chain(cx.tools.saved().repeat.next.map(|at| (Kind::Repeat, at)))
        .chain(cx.tasks.untold().map(|(id, due, at)| (if due { Kind::Due(id) } else { Kind::Start(id) }, at))).collect()
}

/// The reminders whose time has come. Asking again gives nothing until they are due again.
pub fn due(cx: &mut Cx) -> Vec<Bell> {
    let time = cx.time;
    let mut kinds: Vec<Kind> = Vec::new();
    for (k, at) in planned(cx) {
        if at > time {
            continue;
        }
        let quiet = !cx.remind.hours.contains(time);
        match k {
            Kind::Water => cx.water.rung(time),
            Kind::Note => cx.note.rung(cx.now, time, &cx.remind.hours),
            Kind::Start(id) => cx.tasks.told(cx.now, id, false),
            Kind::Due(id) => cx.tasks.told(cx.now, id, true),
            Kind::Prayer(_) | Kind::PrayerSoon(_) => {
                cx.prayer.told(cx.now, time, matches!(k, Kind::PrayerSoon(_)));
                if time - at > PRAYER_LATE {
                    continue;
                }
            }
            Kind::Repeat => repeat::rung(&mut cx.tools, cx.now, time),
            Kind::Tasks | Kind::AddOn => {}
        }
        if !quiet || !matches!(k, Kind::Water | Kind::Note) {
            kinds.push(k);
        }
    }
    // a task that is due by now need not begin first; several due ones make one reminder
    let over = |k: &Kind| matches!(k, Kind::Start(id) if kinds.contains(&Kind::Due(*id)));
    let mut kinds: Vec<Kind> = kinds.iter().copied().filter(|k| !over(k)).collect();
    if kinds.iter().filter(|k| matches!(k, Kind::Due(_))).count() > 1 {
        kinds.retain(|k| !matches!(k, Kind::Due(_)));
        kinds.push(Kind::Tasks);
    }
    let back: Vec<Kind> = cx.remind.snoozed.iter().filter(|(_, at)| **at <= time).map(|(k, _)| *k).collect();
    for k in back {
        let late = cx.remind.snoozed.remove(&k).is_some_and(|at| time - at > SNOOZE);
        if !kinds.contains(&k) && (!late || cx.remind.hours.contains(time)) {
            kinds.push(k);
        }
    }
    let mut bells: Vec<Bell> = kinds.into_iter().filter_map(|k| bell(cx, k)).collect();
    for n in cx.addon.due(time) {
        let buttons = n.buttons.iter().take(4).map(|b| (crate::addon::lasting(&b.label), crate::pages::addon::act(b))).collect();
        bells.push(Bell { kind: Kind::AddOn, icon: Icon::Clipboard, colour: rgb(0x34C759), title: n.title, body: n.text, buttons });
    }
    bells
}

/// When to ask again (Unix time).
pub fn wake(cx: &Cx) -> Option<f64> {
    planned(cx).into_iter().map(|(_, at)| at).chain(cx.remind.snoozed.values().copied()).chain(cx.addon.wake()).min_by(f64::total_cmp)
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::*;

    const DAY: f64 = 86400.0;

    /// Noon of some day, water every hour from 8 to 22.
    fn cx() -> (Cx, f64) {
        let noon = days::at(days::date(1_790_000_000.0), 12 * 60);
        let mut c = Cx::new(Instant::now(), noon);
        c.water.remind = true;
        c.water.every = 3600.0;
        c.water.rung(noon);
        (c, noon)
    }

    /// Look at the moment `time`.
    fn at(c: &mut Cx, time: f64) -> Vec<Kind> {
        c.now += Duration::from_secs(1);
        c.time = time;
        due(c).into_iter().map(|b| b.kind).collect()
    }

    #[test]
    fn hours_also_over_midnight() {
        let d = days::date(1_790_000_000.0);
        let t = |h: u32| days::at(d, h * 60);
        let day = Hours { from: 480, to: 1320 };
        assert_eq!([7, 8, 21, 22].map(|h| day.contains(t(h))), [false, true, true, false]);
        assert_eq!((day.first(t(7)), day.first(t(9)), day.first(t(23))), (t(8), t(9), days::at(days::plus(d, 1), 480)));
        let night = Hours { from: 1320, to: 360 };
        assert_eq!([5, 6, 21, 22].map(|h| night.contains(t(h))), [true, false, false, true]);
        assert!(Hours { from: 0, to: 0 }.contains(t(3)));
    }

    #[test]
    fn quiet_outside_the_active_hours() {
        let (mut c, noon) = cx();
        let mut rang = Vec::new();
        for m in 0..36 * 60 {
            let time = noon + m as f64 * 60.0;
            if !at(&mut c, time).is_empty() {
                rang.push(days::hm(days::minute(time)));
            }
        }
        assert_eq!(rang.len(), 9 + 14, "{rang:?}");
        assert_eq!((rang[0].as_str(), rang[8].as_str(), rang[9].as_str()), ("13:00", "21:00", "08:00"));
    }

    /// Someone started it: it also rings at night, and once after a long sleep.
    #[test]
    fn the_repeat_timer() {
        let (mut c, noon) = cx();
        c.water.remind = false;
        let night = noon + 12.0 * 3600.0;
        c.time = night;
        c.act(&Action::Tool(tools::Do::Repeat(repeat::Do::Every(5))));
        c.act(&Action::Tool(tools::Do::Repeat(repeat::Do::Start)));
        assert_eq!((at(&mut c, night + 299.0), wake(&c)), (vec![], Some(night + 300.0)));
        assert_eq!(at(&mut c, night + 300.0), [Kind::Repeat]);
        assert_eq!(at(&mut c, night + 301.0), []);
        assert_eq!(at(&mut c, night + 7300.0), [Kind::Repeat]);
        assert_eq!(wake(&c), Some(night + 7500.0));
        c.act(&Action::Tool(tools::Do::Repeat(repeat::Do::Stop)));
        assert_eq!((at(&mut c, night + 9000.0), wake(&c)), (vec![], None));
    }

    #[test]
    fn one_after_a_long_sleep() {
        let (mut c, noon) = cx();
        c.note.set(c.now, noon, |n| n.on = true);
        let mut all = at(&mut c, noon + 2.0 * DAY);
        all.sort();
        assert_eq!(all, [Kind::Water, Kind::Note]);
        assert_eq!(at(&mut c, noon + 2.0 * DAY + 1.0), []);
        // awake again in the night: nothing now, and nothing kept for the morning but one
        assert_eq!(at(&mut c, noon + 3.5 * DAY), []);
        assert!(wake(&c).unwrap() > c.time);
        assert_eq!(at(&mut c, noon + 3.5 * DAY + 60.0), []);
    }

    #[test]
    fn snooze() {
        let (mut c, noon) = cx();
        assert_eq!(at(&mut c, noon + 3600.0), [Kind::Water]);
        c.remind.snooze(Kind::Water, c.time);
        assert_eq!(at(&mut c, noon + 3600.0 + SNOOZE - 1.0), []);
        assert_eq!(wake(&c), Some(noon + 3600.0 + SNOOZE));
        assert_eq!(at(&mut c, noon + 3600.0 + SNOOZE), [Kind::Water]);
        assert_eq!(at(&mut c, noon + 3600.0 + SNOOZE + 1.0), []);
        // drinking calls it off
        c.remind.snooze(Kind::Water, c.time);
        c.act(&Action::Drink);
        assert_eq!(at(&mut c, noon + 3600.0 + 2.0 * SNOOZE), []);
    }

    #[test]
    fn tasks_say_when() {
        let (mut c, noon) = cx();
        c.water.remind = false;
        let add = |c: &mut Cx, start: Option<f64>, due: f64| c.tasks.save(c.now, noon, None, "x", start.map(|h| noon + h * 3600.0), Some(noon + due * 3600.0));
        let a = add(&mut c, Some(1.0), 11.0);
        assert_eq!(wake(&c), Some(noon + 3600.0));
        assert_eq!(at(&mut c, noon + 3600.0), [Kind::Start(a)]);
        assert_eq!(at(&mut c, noon + 11.0 * 3600.0), [Kind::Due(a)], "at night, too: someone chose the time");
        c.remind.snooze(Kind::Due(a), c.time);
        c.act(&Action::TaskDone(a, true));
        assert_eq!(at(&mut c, noon + 12.0 * 3600.0), [], "done meanwhile");
        let (b, _) = (add(&mut c, Some(20.0), 21.0), add(&mut c, None, 22.0));
        assert_eq!(at(&mut c, noon + 20.0 * 3600.0), [Kind::Start(b)]);
        c.time = noon + 30.0 * 3600.0;
        let all = due(&mut c);
        assert_eq!((all.len(), all[0].title.as_str(), all[0].body.as_str()), (1, "2 tasks are due", "x, x"));
        assert_eq!(at(&mut c, noon + 31.0 * 3600.0), []);
    }

    #[test]
    fn prayers_on_time_or_not_at_all() {
        let (mut c, noon) = cx();
        c.water.remind = false;
        c.pages = vec![PageId::Prayer];
        let ubud = prayer::tests::city("Ubud", "", "Bali", "ID");
        let noon = ubud.moment(ubud.day(noon), 12 * 60);
        c.places.set_home(c.now, ubud.clone());
        assert_eq!(wake(&c), None);
        prayer::tests::answered(&mut c.prayer, c.now, &ubud, noon, 3);
        c.prayer.before = 600.0;
        c.time = noon;
        assert_eq!(wake(&c), Some(noon + 60.0));
        assert_eq!(at(&mut c, noon + 60.0), [Kind::Prayer(1)]);
        assert_eq!(at(&mut c, noon + 61.0), []);
        assert_eq!(at(&mut c, noon + 3.0 * 3600.0 + 15.0 * 60.0), [Kind::PrayerSoon(2)]);
        assert_eq!(at(&mut c, noon + 9.0 * 3600.0), [], "slept through three of them");
        assert_eq!(wake(&c).map(|t| ubud.minute(t)), Some(265), "ten minutes before the first one tomorrow");
        c.pages.clear();
        assert_eq!(wake(&c), None);
    }

    #[test]
    fn no_water_after_the_goal() {
        let (mut c, noon) = cx();
        for _ in 0..10 {
            c.act(&Action::Drink);
        }
        assert_eq!(c.water.today(noon), 2000);
        assert_eq!(at(&mut c, noon + 8.0 * 3600.0), []);
        assert_eq!(days::hm(days::minute(wake(&c).unwrap())), "08:00", "tomorrow");
    }
}
