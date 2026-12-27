//! Stage Manager's window: the stacks at the side of the main screen. What goes where is decided in
//! `crate::stage`; here it is done.

use std::collections::HashMap;
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use tiny_skia::Pixmap;
use winit::event::{ElementState, MouseButton, TouchPhase, WindowEvent};
use winit::event_loop::ActiveEventLoop;
use winit::window::WindowId;

use super::App;
use crate::dock::layout::Edge;
use crate::i18n::t;
use crate::platform::{self, reserve::Reserved, thumbs::Picture};
use crate::shell::{self, Area, Do, State, Watch};
use crate::stage::{give_back, Guard, Move, Room, Stack, Stage, WIDE};
use crate::store::Store;
use crate::surface::{Place, Surface};
use crate::ui::{hit_at, theme, Rect};

/// Screens come and go, and so do things at their edges.
const LOOK: Duration = Duration::from_secs(1);
/// Whether a window went where it was sent.
const AGAIN: Duration = Duration::from_millis(1000);
/// The least time between two pictures of the side.
const FRAME: Duration = Duration::from_millis(50);

enum Job {
    Move(Move),
    Front(u64),
}

/// Moves windows one after the other: a program that is busy must not hold up the app.
struct Mover {
    jobs: Option<Sender<Job>>,
    thread: Option<JoinHandle<()>>,
    /// Where those are otherwise that were maximised.
    learned: Arc<Mutex<Vec<(u64, Area)>>>,
}

impl Mover {
    fn start() -> Result<Mover, String> {
        let (send, jobs) = channel();
        let learned = Arc::new(Mutex::new(Vec::new()));
        let tell = learned.clone();
        let run = move || for j in jobs {
            match j {
                Job::Move(m) if m.out => {
                    if let (Some(a), Ok(mut l)) = (shell::put_out(m.id, m.to, m.full), tell.lock()) {
                        l.push((m.id, a));
                    }
                }
                Job::Move(m) => shell::put_in(m.id, m.to, m.full, m.small),
                Job::Front(id) => shell::act(Do::Show(id)),
            }
        };
        let thread = std::thread::Builder::new().name("stage".into()).spawn(run).map_err(|e| e.to_string())?;
        Ok(Mover { jobs: Some(send), thread: Some(thread), learned })
    }

    fn ask(&self, j: Job) {
        if let Some(s) = &self.jobs {
            let _ = s.send(j);
        }
    }

    fn learned(&self) -> Vec<(u64, Area)> {
        self.learned.lock().map(|mut l| std::mem::take(&mut *l)).unwrap_or_default()
    }

    /// Wait until all is done.
    fn finish(&mut self) {
        self.jobs = None;
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

pub struct Staged {
    stage: Stage,
    mover: Mover,
    guard: Guard,
    _watch: Watch,
    window: WindowId,
    // (it belongs to the window)
    reserved: Option<Reserved>,
    pictures: Vec<(u64, Picture)>,
    /// What windows look like, where we paint that.
    looks: HashMap<u64, Arc<Pixmap>>,
    screens: Vec<Area>,
    main: Option<(Area, f64)>,
    room: Option<Room>,
    looked: Option<Instant>,
    /// Something has moved: see then where it is.
    again: Option<Instant>,
    /// There is news of the windows.
    news: bool,
    stacks: Vec<Stack>,
    /// The theme it was drawn in.
    look: Option<(theme::Style, bool)>,
    dirty: bool,
    drawn: Option<Instant>,
    pressed: Option<String>,
}

impl App {
    /// Follow the setting, and do what is due. Returns when to be called again.
    pub(super) fn run_stage(&mut self, el: &ActiveEventLoop, now: Instant) -> Option<Instant> {
        self.no_stage &= self.settings.stage;
        let wanted = self.settings.stage && !self.no_stage;
        if wanted != self.stage.is_some() {
            if !wanted {
                self.close_stage();
            } else if let Err(e) = self.open_stage(el) {
                self.no_stage = true; // (not again and again)
                self.announce(t("stage.failed"), &e, "", "");
            }
        }
        let mut d = self.stage.take()?;
        let wake = self.run_staged(el, &mut d, now);
        self.stage = Some(d);
        wake
    }

    fn open_stage(&mut self, el: &ActiveEventLoop) -> Result<(), String> {
        let guard = Guard::start()?;
        let (mut list, wrong) = Store::<crate::stage::List>::load("stage", 1);
        // (without a place to write it down, nobody could bring the windows back)
        if let Some(w) = wrong {
            return Err(w);
        }
        give_back(&list.get().all, None);
        list.change(Instant::now(), |l| l.all.clear());
        list.save()?;
        let mover = Mover::start()?;
        let s = Surface::overlay(el, "creative-island stage", None)?;
        let window = s.id();
        self.surfaces.insert(window, s);
        self.stage = Some(Staged {
            stage: Stage::new(list), mover, guard, _watch: Watch::start(self.tx.clone()), window, reserved: None, pictures: Vec::new(), looks: HashMap::new(),
            screens: Vec::new(), main: None, room: None, looked: None, again: None, news: false, stacks: Vec::new(), look: None, dirty: true, drawn: None, pressed: None,
        });
        Ok(())
    }

    /// All windows go back. Returns when they have been told.
    pub(super) fn close_stage(&mut self) {
        let Some(mut d) = self.stage.take() else { return };
        d.mover.finish();
        for (id, a) in d.mover.learned() {
            d.stage.small(id, a, Instant::now());
        }
        give_back(&d.stage.end(), d.room.as_ref());
        if let Err(e) = d.stage.list.save() {
            eprintln!("creative-island: {e}");
        }
        d.pictures.clear();
        d.reserved = None;
        self.surfaces.remove(&d.window);
    }

    fn run_staged(&mut self, el: &ActiveEventLoop, d: &mut Staged, now: Instant) -> Option<Instant> {
        // (at the side where the Dock is not)
        let edge = if self.settings.dock && self.settings.dock_edge == "left" { Edge::Right } else { Edge::Left };
        if d.looked.is_none_or(|t| now >= t + LOOK) {
            d.looked = Some(now);
            self.look_at_screens(el, d, edge, now);
            if !d.guard.awake() {
                match Guard::start() {
                    Ok(g) => d.guard = g,
                    Err(e) => eprintln!("creative-island: nobody looks after the windows: {e}"),
                }
            }
        }
        let (room, (_, scale)) = (d.room?, d.main?);
        for (id, a) in d.mover.learned() {
            d.stage.small(id, a, now);
            d.news = true;
        }
        if d.news || d.again.is_some_and(|t| now >= t) {
            (d.news, d.again) = (false, None);
            self.follow_windows(d, &room, now);
        } else if let Err(e) = d.stage.list.flush(now) {
            eprintln!("creative-island: {e}");
        }
        let left = if edge == Edge::Left { room.free.x - (WIDE as f64 * scale).ceil() as i32 } else { room.free.x + room.free.w };
        let wide = (WIDE as f64 * scale).ceil() as i32;
        let high = room.free.h as f32 / scale as f32;
        let stacks = d.stage.stacks(&room, high);
        if stacks != d.stacks {
            let there = |id: &u64| stacks.iter().any(|s| s.windows[0] == *id);
            d.pictures.retain(|(id, _)| there(id));
            d.looks.retain(|id, _| there(id));
            (d.stacks, d.dirty) = (stacks, true);
        }
        let theme = theme::choose(&self.settings.style, &self.settings.theme, self.system_dark);
        let look = Some(theme.key());
        d.dirty |= look != d.look;
        d.look = look;
        let show = !d.stacks.is_empty() && !d.stage.covered(&room) && self.standby.is_none();
        let s = self.surfaces.get_mut(&d.window)?;
        s.scale = scale;
        s.place(Place { x: left, y: room.free.y, w: wide as u32, h: room.free.h.max(1) as u32 });
        d.dirty |= s.is_due();
        let mut wake = [d.looked.map(|t| t + LOOK), d.again].into_iter().flatten().min();
        if !show {
            if s.shown {
                s.show(false);
                d.dirty = true;
            }
            return wake;
        }
        let comes = !s.shown;
        if comes && cfg!(unix) {
            s.show(true);
        }
        if comes || d.dirty {
            match d.drawn.map(|t| t + FRAME).filter(|t| now < *t && !comes) {
                Some(t) => wake = wake.map(|w| w.min(t)),
                None => {
                    (d.dirty, d.drawn) = (false, Some(now));
                    let (stage, stacks, looks) = (&mut d.stage, &d.stacks, &d.looks);
                    s.paint(true, &mut self.text, |p, _, size| {
                        stage.draw(p, &theme, stacks, size, &|id| looks.get(&id).cloned());
                        (0.0, 0.0, size.0, size.1)
                    });
                    // (on Linux a part of the windows that wait lies below, and nobody sees it)
                    let areas = if cfg!(unix) { vec![Rect::new(0.0, 0.0, WIDE, high)] } else { d.stage.hits.iter().map(|h| h.rect).collect() };
                    s.click_areas(&areas, false);
                }
            }
        }
        if comes && cfg!(windows) {
            s.show(true);
        }
        let px = |v: f32| (v as f64 * scale).round() as i32;
        for (id, r) in Stage::pictures(&d.stacks, high) {
            if !d.pictures.iter().any(|(i, _)| *i == id) {
                d.pictures.extend(Picture::new(&s.window, id, &self.tx).map(|p| (id, p)));
            }
            if let Some((_, p)) = d.pictures.iter_mut().find(|(i, _)| *i == id) {
                p.place(px(r.x), px(r.y), px(r.w), px(r.h));
            }
        }
        wake
    }

    fn look_at_screens(&mut self, el: &ActiveEventLoop, d: &mut Staged, edge: Edge, now: Instant) {
        let area = |m: &winit::monitor::MonitorHandle| {
            let (p, s) = (m.position(), m.size());
            Area { x: p.x, y: p.y, w: s.width as i32, h: s.height as i32 }
        };
        let screens: Vec<Area> = el.available_monitors().map(|m| area(&m)).collect();
        let Some(main) = el.primary_monitor().or_else(|| el.available_monitors().next()) else { return };
        let (screen, scale) = (area(&main), main.scale_factor());
        let wide = (WIDE as f64 * scale).ceil() as i32;
        if let Some(s) = self.surfaces.get(&d.window) {
            d.reserved = d.reserved.take().or_else(|| Reserved::new(&s.window));
        }
        if let Some(r) = &mut d.reserved {
            r.set(screen, edge, wide, now);
        }
        let all = super::dock::with_own_room(platform::work_area(screen), screen, edge, if d.reserved.is_some() { wide } else { 0 });
        let free = Area { x: if edge == Edge::Left { all.x + wide } else { all.x }, w: (all.w - wide).max(1), ..all };
        let room = Room { screen, free };
        if d.room != Some(room) || d.screens != screens {
            d.news = true;
        }
        (d.screens, d.main, d.room) = (screens, Some((screen, scale)), Some(room));
    }

    /// Send the windows where they belong now.
    fn follow_windows(&mut self, d: &mut Staged, room: &Room, now: Instant) {
        let mut moves = d.stage.follow(room, &d.screens, now);
        if moves.is_empty() {
            return;
        }
        // written down first: only then can they always be brought back
        if let Err(e) = d.stage.list.save() {
            eprintln!("creative-island: {e}");
        }
        moves.sort_by_key(|m| m.out);
        moves.into_iter().for_each(|m| d.mover.ask(Job::Move(m)));
        d.again = Some(now + AGAIN);
    }

    pub(super) fn stage_shell_is(&mut self, s: &State) {
        if let Some(d) = &mut self.stage {
            d.stage.set(s.clone());
            d.news = true;
        }
    }

    pub(super) fn stage_thumb_is(&mut self, id: u64, p: &Arc<Pixmap>) {
        if let Some(d) = self.stage.as_mut().filter(|d| d.stacks.iter().any(|s| s.windows[0] == id)) {
            d.looks.insert(id, p.clone());
            d.dirty = true;
        }
    }

    pub(super) fn is_stage(&self, id: WindowId) -> bool {
        self.stage.as_ref().is_some_and(|d| d.window == id)
    }

    pub(super) fn stage_event(&mut self, ev: WindowEvent) {
        let now = Instant::now();
        let Some(d) = &mut self.stage else { return };
        let Some(s) = self.surfaces.get_mut(&d.window) else { return };
        let scale = s.scale;
        let points = |x: f64, y: f64| ((x / scale) as f32, (y / scale) as f32);
        let under = |d: &Staged| d.stage.pointer.and_then(|(x, y)| hit_at(&d.stage.hits, x, y).map(|h| h.action(x, y)));
        let was = under(d);
        let mut chosen = None;
        match ev {
            WindowEvent::RedrawRequested => d.dirty = true,
            WindowEvent::Resized(_) => {
                s.click_areas_again();
                d.dirty |= !s.as_painted();
            }
            WindowEvent::ScaleFactorChanged { .. } => {
                s.place_again();
                d.dirty = true;
            }
            WindowEvent::Moved(p) => s.pos = (p.x as f64, p.y as f64),
            WindowEvent::CursorMoved { position: p, .. } => d.stage.pointer = Some(points(p.x, p.y)),
            WindowEvent::CursorLeft { .. } => d.stage.pointer = None,
            WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Left, .. } => d.pressed = was.clone(),
            WindowEvent::MouseInput { state: ElementState::Released, button: MouseButton::Left, .. } => {
                chosen = d.pressed.take().filter(|p| was.as_ref() == Some(p));
            }
            WindowEvent::Touch(f) => {
                d.stage.pointer = Some(points(f.location.x, f.location.y));
                match f.phase {
                    TouchPhase::Started => d.pressed = under(d),
                    TouchPhase::Moved => {}
                    TouchPhase::Ended => {
                        chosen = d.pressed.take().filter(|p| under(d).as_ref() == Some(p));
                        d.stage.pointer = None;
                    }
                    TouchPhase::Cancelled => (d.pressed, d.stage.pointer) = (None, None),
                }
            }
            _ => return,
        }
        d.dirty |= under(d) != was;
        let Some(program) = chosen else { return };
        if let (Some(id), Some(room)) = (d.stage.choose(&program, now), d.room) {
            // (they are there before one of them comes to the front)
            let Some(mut d) = self.stage.take() else { return };
            self.follow_windows(&mut d, &room, now);
            d.mover.ask(Job::Front(id));
            self.stage = Some(d);
        }
    }
}
