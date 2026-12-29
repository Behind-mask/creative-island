//! What Windows has to do for `crate::launch`: a program that is started grows out of its icon.
//!
//! Its window can't be hidden: only the program itself may do that, and we put nothing into other programs. But
//! we hear that it was made before it is shown, and Windows takes two pictures of the screen until it is to be
//! seen. So its opening animation is turned off in time, and if the card does not cover it, the veil goes
//! before it.
//!
//! All of this only listens while a program starts.

use std::collections::HashSet;

use windows::Win32::Foundation::{CloseHandle, FILETIME};
use windows::Win32::Graphics::Dwm::DWMWA_CLOAKED;
use windows::Win32::Graphics::Gdi::MonitorFromWindow;
use windows::Win32::System::SystemInformation::GetSystemTimePreciseAsFileTime;
use windows::Win32::System::Threading::{GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
use windows::Win32::UI::Input::KeyboardAndMouse::VK_MBUTTON;
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, IsZoomed, EVENT_OBJECT_CREATE, EVENT_OBJECT_SHOW, EVENT_SYSTEM_DESKTOPSWITCH, GWL_STYLE, GW_OWNER, WS_CHILD,
};

use super::*;
use crate::launch::{covers, is_framed, kind, Kind, Launch, Now, Start, Traits, FADES};

/// It is looked for so long whether a new window belongs to the program: some say it only then.
const UNSURE: Duration = Duration::from_millis(400);
/// A new window that is not its own is in front for so long: then it is to be seen.
const STRANGE: Duration = Duration::from_millis(150);
/// Windows of programs that were started before this one may come so long.
const EARLIER: Duration = Duration::from_secs(10);

#[derive(Clone, Copy, Debug, PartialEq)]
enum Heard {
    Made,
    Shown,
    /// Windows shows another desktop, or its own question on an empty one.
    Elsewhere,
}

thread_local! {
    static NEW: RefCell<Vec<(u64, Heard)>> = const { RefCell::new(Vec::new()) };
}

unsafe extern "system" fn appears(_: HWINEVENTHOOK, what: u32, h: HWND, object: i32, child: i32, _: u32, _: u32) {
    let new = match what {
        EVENT_SYSTEM_DESKTOPSWITCH => Heard::Elsewhere,
        // (parts of windows are made and shown all the time)
        _ if object != OBJID_WINDOW.0 || child != 0 || style(h).0 & WS_CHILD.0 != 0 => return,
        EVENT_OBJECT_CREATE => Heard::Made,
        EVENT_OBJECT_SHOW | EVENT_OBJECT_UNCLOAKED => Heard::Shown,
        _ => return,
    };
    NEW.with_borrow_mut(|n| n.push((h.0 as u64, new)));
    // (waiting for a message does not end by itself when this is called)
    let _ = unsafe { PostThreadMessageW(GetCurrentThreadId(), WM_APP, WPARAM(0), LPARAM(0)) };
}

/// A card that is laid out already, for a program that is likely to be started.
pub(super) struct Primed {
    launch: Launch,
    card: card::Played,
    since: Instant,
}

/// A program that starts.
pub(super) struct Starting {
    launch: Launch,
    start: Start,
    card: Option<card::Played>,
    /// Where the card goes.
    to: Area,
    window: Option<u64>,
    /// When it was started, as Windows counts for its processes.
    clock: u64,
    /// What was to be seen then, and what was in front.
    there: HashSet<u64>,
    front: u64,
    /// A new window that is not its own is in front, since then.
    strange: Option<(u64, Instant)>,
    /// New windows that may be its own, and since when.
    unsure: Vec<(u64, Instant)>,
    /// A button of the mouse was down when it was last looked.
    down: bool,
    _hooks: [Hook; 3],
}

/// All that has to do with programs that start.
#[derive(Default)]
pub(super) struct Starts {
    one: Option<Starting>,
    primed: Option<Primed>,
    /// Cards that fade, and since when.
    fading: Vec<(card::Table, Instant)>,
    /// Those started just before.
    earlier: Vec<(String, Instant)>,
    /// The timer to look again, and when it is due.
    tick: Option<(usize, Instant)>,
}

impl Starts {
    /// The card that was laid out beforehand is of no use any more.
    pub(super) fn no_card_waits(&mut self) {
        self.primed = None;
    }

    /// The window that nobody is to see yet.
    pub fn veiled(&self) -> Option<u64> {
        self.one.as_ref().filter(|s| s.start.is_veiled(Instant::now())).and_then(|s| s.window)
    }

    /// Whether there is a program for which the veil may be needed.
    pub fn any(&self) -> bool {
        self.one.is_some()
    }

    /// Show the card right behind these windows of ours, or before all while it is near its icon.
    pub fn show_behind(&self, after: &[u64]) {
        if let Some(c) = self.one.as_ref().and_then(|s| s.card.as_ref()) {
            c.table.sky.show(if c.front { &[] } else { after }, None);
        }
    }

    /// What the card is on.
    pub fn sky(&self) -> Option<u64> {
        self.one.as_ref()?.card.as_ref().map(|c| c.table.sky.0.0 as u64)
    }

    /// What the Dock is told of it.
    pub fn flies(&self) -> Option<Flies> {
        let s = self.one.as_ref()?;
        s.start.flies(Instant::now()).map(|(way, brings)| Flies { id: s.launch.id, way, icon: s.launch.icon, brings })
    }

    pub fn ticked(&mut self, timer: usize) {
        self.tick.take_if(|t| t.0 == timer);
    }

    /// Look again in so long. (One timer is enough.)
    fn look_again(&mut self, wait: Duration) {
        let due = Instant::now() + wait;
        if self.tick.is_some_and(|t| t.1 <= due) {
            return;
        }
        if let Some((old, _)) = self.tick.take() {
            let _ = unsafe { KillTimer(None, old) };
        }
        let new = unsafe { SetTimer(None, 0, wait.as_millis() as u32, None) };
        self.tick = (new != 0).then_some((new, due));
    }
}

impl Worker {
    /// Someone is about to start this program: its card is laid out, so that it is there with the click.
    pub(super) fn prime(&mut self, l: Launch) {
        let same = |p: &Primed| (&p.launch.key, p.launch.place, &p.launch.face) == (&l.key, l.place, &l.face);
        if let Some(p) = self.starts.primed.as_mut().filter(|p| same(p)) {
            p.since = Instant::now();
            return;
        }
        self.unprime();
        let Some(place) = l.place.filter(|_| self.starts.one.is_none() && self.may_start()) else { return };
        if let Some(card) = self.plain_card(&l, place, l.icon) {
            self.starts.primed = Some(Primed { launch: l, card, since: Instant::now() });
            self.starts.look_again(KEPT);
        }
    }

    pub(super) fn unprime(&mut self) {
        if let Some(p) = self.starts.primed.take() {
            self.keep(p.card.table);
        }
    }

    fn may_start(&self) -> bool {
        self.idle() && self.layout.look == Look::Card && allowed()
    }

    /// A card with the program's icon, at rest in that.
    fn plain_card(&mut self, l: &Launch, at: Area, icon: Area) -> Option<card::Played> {
        let r = RECT { left: at.x, top: at.y, right: at.x + at.w, bottom: at.y + at.h };
        let point = point_at(&r);
        let shot = Shot { canvas: Canvas::new(1, 1)?, turned: None, edge: self.layout.edge, look: Look::Card, at, point, taken: Instant::now(), room: None };
        self.lay_card(&shot, card::Shows::Icon, icon, l.face.as_ref().map(|f| &*f.0), Way::Out, false)
    }

    /// It is started now.
    pub(super) fn begin(&mut self, l: Launch) {
        let now = Instant::now();
        self.check_deck();
        // (what was laid out for this one)
        let primed = self.starts.primed.take_if(|p| (&p.launch.key, p.launch.place) == (&l.key, l.place));
        // (two at once: the last one has the card)
        if let Some(s) = &self.starts.one {
            self.starts.earlier.push((s.launch.key.clone(), now));
            self.drop_start();
        }
        if self.layout.look != Look::Card || !allowed() {
            if let Some(p) = primed {
                self.keep(p.card.table);
            }
            return;
        }
        // (first of all: its window may come soon)
        crate::control::prepare_thread();
        NEW.take();
        let hook = |from, to| Hook(unsafe { SetWinEventHook(from, to, None, Some(appears), 0, 0, WINEVENT_OUTOFCONTEXT) });
        let hooks = [hook(EVENT_OBJECT_CREATE, EVENT_OBJECT_SHOW), hook(EVENT_OBJECT_UNCLOAKED, EVENT_OBJECT_UNCLOAKED), hook(EVENT_SYSTEM_DESKTOPSWITCH, EVENT_SYSTEM_DESKTOPSWITCH)];
        let clock = number(unsafe { GetSystemTimePreciseAsFileTime() });
        self.unprime();
        // (a quick one has its window while a card is laid out: that would be taken for an old one)
        let there = primed.is_none().then(seen_now);
        let card = l.place.filter(|_| self.may_start()).and_then(|place| match primed {
            Some(mut p) => {
                // (the pointer makes the icon larger, or smaller)
                if p.launch.icon != l.icon {
                    let _ = self.deck.as_ref()?.aim(&mut p.card, l.icon, place, Way::Out);
                }
                Some(p.card)
            }
            None => self.plain_card(&l, place, l.icon),
        });
        let mut s = Starting {
            start: Start::new(card.is_some(), now), to: l.place.unwrap_or_default(), launch: l, card, window: None, clock, there: HashSet::new(),
            front: unsafe { GetForegroundWindow() }.0 as u64, strange: None, unsure: Vec::new(), down: is_down(), _hooks: hooks,
        };
        if let (Some(c), Some(d)) = (&mut s.card, &self.deck) {
            let _ = d.steer(c, Way::Out);
            let _ = d.fade(&c.table, 1.0);
        }
        // (the card is on its way: this takes a moment)
        s.there = there.unwrap_or_else(seen_now);
        self.starts.one = Some(s);
        self.report();
        // (what is on the veil takes a moment)
        if self.idle() {
            self.prepare();
            self.look();
        }
    }

    /// Its icon was clicked again.
    pub(super) fn recall(&mut self, id: u64) {
        let Some(s) = self.starts.one.as_mut().filter(|s| s.launch.id == id) else { return };
        let what = s.start.recall(twice(), Instant::now());
        self.start_does(what);
    }

    /// Someone does something else: the card goes at once, and the window is just shown.
    pub(super) fn start_gives_way(&mut self) {
        self.unprime();
        let Some(s) = &mut self.starts.one else { return };
        let what = s.start.gives_way();
        self.start_does(what);
        self.starts.one = None;
    }

    /// The same, and what follows needs the veil for itself.
    pub(super) fn drop_start(&mut self) {
        let one = self.starts.any();
        self.start_gives_way();
        if one {
            self.cover();
        }
    }

    /// Its card fades, or goes back.
    fn start_does(&mut self, what: Option<Now>) {
        let (Some(what), Some(s)) = (what, &mut self.starts.one) else { return };
        // (where the icon is now)
        let icon = self.aims.iter().find(|a| a.0 == s.launch.id).map_or(s.launch.rests, |a| a.1);
        match (what, &self.deck) {
            (Now::Back, Some(d)) => {
                s.launch.icon = icon;
                if let Some(c) = &mut s.card {
                    let _ = d.call_back(c, icon);
                }
            }
            (Now::Fade, Some(d)) => {
                if let Some(c) = s.card.take() {
                    let _ = d.vanish(&c.table);
                    self.starts.fading.push((c.table, Instant::now()));
                }
            }
            _ => {
                if let Some(c) = s.card.take() {
                    self.keep(c.table);
                }
            }
        }
    }

    /// All that is new for a program that starts. First of all: each picture of the screen counts.
    pub(super) fn listen_for_start(&mut self, news: &[(u64, News)]) {
        if self.starts.one.is_some() {
            self.hear_windows();
            self.hear_people(news);
            self.watch_window();
        }
        self.pass_time();
    }

    /// New windows: one of them may be the one.
    fn hear_windows(&mut self) {
        let now = Instant::now();
        for (id, heard) in NEW.take() {
            let Some(s) = &mut self.starts.one else { return };
            match heard {
                // (its question whether that program may do everything is not to be covered)
                Heard::Elsewhere => {
                    let what = s.start.steps_aside(now);
                    self.start_does(what);
                }
                Heard::Made if s.window.is_none() && looks_framed(handle(id)) && s.is_its(id) => {
                    s.start.lives();
                    self.calm_one(id);
                }
                Heard::Made => {}
                Heard::Shown => {
                    s.unsure.retain(|u| u.0 != id);
                    s.unsure.push((id, now));
                }
            }
        }
        let Some(s) = &mut self.starts.one else { return };
        s.unsure.retain(|u| now < u.1 + UNSURE);
        let all: Vec<u64> = s.unsure.iter().map(|u| u.0).collect();
        for id in all {
            let Some(s) = self.starts.one.as_mut().filter(|s| s.window.is_none()) else { return };
            let h = handle(id);
            if away(id) || cloaked(h) || s.there.contains(&id) {
                // (it opens put away: there is nothing to fly to)
                if unsafe { IsIconic(h) }.as_bool() && !s.there.contains(&id) && looks_framed(h) && s.is_its(id) {
                    let what = s.start.goes_home(now);
                    self.start_does(what);
                }
                continue;
            }
            // (Windows says in a window of our own when it can't start a program)
            if is_ours(h) {
                if is_called(h, &["#32770"]) {
                    let what = s.start.steps_aside(now);
                    self.start_does(what);
                }
                continue;
            }
            let Some(at) = visible(h).filter(|a| !is_parked(*a)) else { continue };
            match kind(&traits(h, at)) {
                Kind::Main if s.is_its(id) => {
                    self.meet(id, at);
                    return;
                }
                Kind::Other if s.is_its(id) && !is_ghost(h, at) => {
                    let what = s.start.steps_aside(now);
                    self.start_does(what);
                }
                _ => {}
            }
        }
    }

    /// Its window is there.
    fn meet(&mut self, id: u64, at: Area) {
        let now = Instant::now();
        // (something else flies: that is not held up)
        let busy = !self.idle();
        let Some(s) = &mut self.starts.one else { return };
        let behind = s.card.as_ref().zip(self.deck.as_ref()).and_then(|(c, d)| d.place(c).ok()).is_some_and(|p| covers(p, at));
        // (one that is always on top is before the card: only the veil helps, which goes before it again)
        let behind = behind && !is_on_top(id);
        if busy || !s.start.meets(behind, self.calm.has(id), now) {
            return self.start_gives_way();
        }
        (s.window, s.to) = (Some(id), at);
        self.behind.retain(|b| b.0 != id);
        // (first of all the veil: then there is time)
        self.cover();
        self.calm_one(id);
        let Some(s) = &mut self.starts.one else { return };
        if let (Some(c), Some(d)) = (&mut s.card, &self.deck) {
            let _ = d.send(c, at);
        } else {
            let icon = self.aims.iter().find(|a| a.0 == s.launch.id).map_or(s.launch.rests, |a| a.1);
            s.launch.icon = icon;
            let launch = s.launch.clone();
            let card = self.plain_card(&launch, at, icon);
            let Some(mut c) = card else { return self.start_gives_way() };
            if let Some(d) = &self.deck {
                let _ = d.steer(&mut c, Way::Out);
                let _ = d.fade(&c.table, 1.0);
            }
            if let Some(s) = &mut self.starts.one {
                s.card = Some(c);
                // (laying it out took a moment)
                s.start.sent(false, Instant::now());
            }
        }
        let after = if self.up { self.above_veil().to_vec() } else { self.layout.over.clone() };
        self.starts.show_behind(&after);
        let _ = self.ask_picture(Ask::Take { id, seen: None, icon: None, back: true, opens: true, edge: self.layout.edge, look: Look::Card });
    }

    /// Whether this is the picture of a window that has just opened; then it is on its card now.
    pub(super) fn start_picture(&mut self, id: u64, shot: &Option<Shot>) -> bool {
        let Some(s) = self.starts.one.as_mut().filter(|s| s.window == Some(id)) else { return false };
        // (it lets nobody take one, or has painted nothing: then it is shown when its time is up. One is enough:
        // another would fade in anew)
        if !s.start.wants_picture() {
            return true;
        }
        if let (Some(shot), Some(c), Some(d)) = (shot.as_ref().filter(|s| !s.is_empty()), &mut s.card, &self.deck) {
            if d.show_app(c, &shot.canvas).is_ok() {
                s.start.pictured(Instant::now());
            }
        }
        true
    }

    /// Someone uses the mouse, or another window.
    fn hear_people(&mut self, news: &[(u64, News)]) {
        let Some(s) = &mut self.starts.one else { return };
        let down = is_down();
        let pressed = down && !std::mem::replace(&mut s.down, down);
        let (x, y) = pointer();
        let icon = s.launch.icon;
        // (on its icon it is for the Dock to say what that means)
        let on_icon = (icon.x..icon.x + icon.w).contains(&x) && (icon.y..icon.y + icon.h).contains(&y);
        let mut acts = pressed && !on_icon;
        for (id, what) in news.iter().filter(|n| Some(n.0) != s.window) {
            let h = handle(*id);
            acts |= match what {
                News::Went | News::Back | News::Comes => self.calm.has(*id) && !s.is_its(*id),
                // (started with the keyboard, which the Dock gives back now)
                News::Front if is_ours(handle(s.front)) && !is_ours(h) => {
                    s.front = *id;
                    false
                }
                News::Front if *id == s.front || is_ours(h) => false,
                News::Front => s.there.contains(id) && !s.is_its(*id),
            };
        }
        // (a new one may say only in a moment that it belongs to the program, or to one that was started before)
        let front = unsafe { GetForegroundWindow() };
        let id = front.0 as u64;
        let known = id == 0 || id == s.front || Some(id) == s.window || s.there.contains(&id) || is_ours(front) || away(id) || cloaked(front);
        let expected = |s: &Starting| s.is_its(id) || is_called(front, &["ForegroundStaging"]) || self.starts.earlier.iter().any(|e| belongs(id, &e.0));
        if known || expected(s) {
            s.strange = None;
        } else {
            let since = s.strange.filter(|t| t.0 == id).map_or_else(Instant::now, |t| t.1);
            s.strange = Some((id, since));
            acts |= since.elapsed() >= STRANGE;
        }
        // (Windows shows another desktop: those that were here are not)
        acts |= s.window.is_some() && s.there.iter().any(|id| is_elsewhere(*id));
        if acts {
            self.start_gives_way();
        }
    }

    /// It may be put elsewhere while it opens, or hide itself.
    fn watch_window(&mut self) {
        let now = Instant::now();
        let Some(s) = &mut self.starts.one else { return };
        let hidden = s.window.is_some_and(|id| away(id) || !unsafe { IsWindow(Some(handle(id))) }.as_bool());
        let at = s.window.filter(|_| !hidden).and_then(|id| visible(handle(id))).filter(|a| a.w > 0 && a.h > 0 && !is_parked(*a));
        if let (Some(at), Some(d), Some(c)) = (at, &self.deck, &mut s.card) {
            let near = |a: i32, b: i32| (a - b).abs() <= 2;
            if !(near(at.x, s.to.x) && near(at.y, s.to.y) && near(at.w, s.to.w) && near(at.h, s.to.h)) {
                let behind = d.place(c).is_ok_and(|p| covers(p, at)) && !s.window.is_some_and(is_on_top);
                s.to = at;
                let _ = d.send(c, at);
                s.start.sent(behind, now);
            }
        }
        let what = s.start.step(hidden, now);
        self.start_does(what);
        if self.starts.one.as_ref().is_some_and(|s| s.start.is_over()) {
            self.starts.one = None;
        }
    }

    /// Limits, and what has faded.
    fn pass_time(&mut self) {
        let done = |t: &(card::Table, Instant)| t.1.elapsed() >= FADES + Duration::from_millis(20);
        while let Some(i) = self.starts.fading.iter().position(done) {
            let (table, _) = self.starts.fading.swap_remove(i);
            self.keep(table);
        }
        if self.starts.primed.as_ref().is_some_and(|p| p.since.elapsed() >= KEPT) {
            self.unprime();
        }
        self.starts.earlier.retain(|e| e.1.elapsed() < EARLIER);
        let steers = match (&mut self.starts.one, &self.deck) {
            (Some(Starting { card: Some(c), .. }), Some(d)) => {
                let way = if c.is_open() { Way::Out } else { Way::In };
                d.steer(c, way).unwrap_or(false)
            }
            _ => false,
        };
        if steers {
            let after = if self.up { self.above_veil().to_vec() } else { self.layout.over.clone() };
            self.starts.show_behind(&after);
        }
        let due = [
            self.starts.one.as_ref().map(|s| s.start.due()),
            (!self.starts.fading.is_empty()).then_some(Duration::from_millis(15)),
            self.starts.primed.as_ref().map(|p| KEPT.saturating_sub(p.since.elapsed()) + Duration::from_millis(10)),
        ].into_iter().flatten().min();
        if let Some(d) = due {
            self.starts.look_again(d);
        }
    }

    /// Windows does not animate this one: from the outside that is possible before it is shown.
    fn calm_one(&mut self, id: u64) {
        if ENDS.load(Ordering::SeqCst) || self.calm.has(id) {
            return;
        }
        if let Err(e) = self.calm.follow([id].into_iter(), &self.note, &Real) {
            eprintln!("creative-island: a new window opens as Windows does it: {e}");
        }
        // (the app may have ended meanwhile)
        if ENDS.load(Ordering::SeqCst) {
            give_back(&self.note, &Real);
        }
    }

    /// Nothing is left of any of it.
    pub(super) fn end_starts(&mut self) {
        self.starts = Starts::default();
    }
}

impl Starting {
    /// Whether this window is one of the program that was started, or of what that has started in turn: a new
    /// process with a window in front.
    fn is_its(&self, id: u64) -> bool {
        belongs(id, &self.launch.key) || self.window.is_none() && self.is_heir(id)
    }

    fn is_heir(&self, id: u64) -> bool {
        let other = || self.launch.others.iter().any(|k| belongs(id, k));
        unsafe { GetForegroundWindow() }.0 as u64 == id && born(handle(id)).is_some_and(|t| t > self.clock) && !other()
    }
}

/// As the Dock tells programs from each other.
fn belongs(id: u64, key: &str) -> bool {
    crate::shell::whose(id).is_some_and(|k| k.eq_ignore_ascii_case(key))
}

fn number(t: FILETIME) -> u64 {
    (t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64
}

/// When the process of this window was started.
fn born(h: HWND) -> Option<u64> {
    let mut pid = 0;
    let (mut begun, mut none) = (FILETIME::default(), [FILETIME::default(); 3]);
    let [a, b, c] = &mut none;
    unsafe {
        GetWindowThreadProcessId(h, Some(&mut pid));
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let known = GetProcessTimes(p, &mut begun, a, b, c);
        let _ = CloseHandle(p);
        known.ok()?;
    }
    Some(number(begun))
}

fn style(h: HWND) -> (u32, u32) {
    unsafe { (GetWindowLongW(h, GWL_STYLE) as u32, GetWindowLongW(h, GWL_EXSTYLE) as u32) }
}

fn is_owned(h: HWND) -> bool {
    unsafe { GetWindow(h, GW_OWNER) }.is_ok_and(|o| !o.is_invalid())
}

fn looks_framed(h: HWND) -> bool {
    let (style, ex) = style(h);
    is_framed(style, ex, is_owned(h))
}

fn traits(h: HWND, area: Area) -> Traits {
    let (style, ex) = style(h);
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    let _ = unsafe { GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut info) };
    Traits { style, ex, owned: is_owned(h), maximised: unsafe { IsZoomed(h) }.as_bool(), area, screen: super::area(info.rcMonitor) }
}

fn cloaked(h: HWND) -> bool {
    let mut how = 0u32;
    unsafe { DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut how as *mut _ as *mut _, 4) }.is_ok() && how != 0
}

/// All windows someone could see now: none of them is new.
fn seen_now() -> HashSet<u64> {
    unsafe extern "system" fn one(h: HWND, all: LPARAM) -> BOOL {
        if !away(h.0 as u64) && !cloaked(h) {
            // SAFETY: `all` is the set below, which outlives the call.
            unsafe { &mut *(all.0 as *mut HashSet<u64>) }.insert(h.0 as u64);
        }
        true.into()
    }
    let mut all = HashSet::new();
    let _ = unsafe { EnumWindows(Some(one), LPARAM(&mut all as *mut _ as isize)) };
    all
}

/// Whether any button of the mouse is down.
fn is_down() -> bool {
    [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON].iter().any(|k| unsafe { GetAsyncKeyState(k.0 as i32) } < 0)
}

/// Pixels in a point there.
fn point_at(r: &RECT) -> f32 {
    use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
    let (mut x, mut y) = (96, 96);
    let _ = unsafe { GetDpiForMonitor(MonitorFromRect(r, MONITOR_DEFAULTTONEAREST), MDT_EFFECTIVE_DPI, &mut x, &mut y) };
    x.max(96) as f32 / 96.0
}

#[cfg(test)]
#[path = "launch_windows_tests.rs"]
mod tests;
