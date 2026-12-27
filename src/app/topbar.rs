//! The windows of the top bar and its menu.

use std::time::{Duration, Instant};

use winit::event::{ElementState, MouseButton, TouchPhase, WindowEvent};
use winit::event_loop::ActiveEventLoop;
use winit::window::WindowId;

use super::App;
use crate::control::{self, power};
use crate::days;
use crate::i18n::{near_day, t};
use crate::model::{AppEvent, Tx};
use crate::pages::{clock_time, PageId};
use crate::platform::{self, reserve::{Reserved, Side}};
use crate::shell::{self, Area, Program, State, Watch};
use crate::surface::{Place, Surface};
use crate::sysinfo::Net;
use crate::topbar::{self, Act, Facts, Menu, Press, AROUND, HIGH, NOTCH};
use crate::ui::{hit_at, theme, Hit, Rect};

/// How often it looks (a little less than a second: the app wakes up once a second anyway).
const LOOK: Duration = Duration::from_millis(950);
/// ... whether someone clicked beside the menu.
const BESIDE: Duration = Duration::from_millis(70);

pub(super) struct Bar {
    id: WindowId,
    _watch: Watch,
    /// The room it has, and the window that holds it.
    reserved: Option<(WindowId, Reserved)>,
    screen: Option<(Area, f64)>,
    state: State,
    net: Net,
    facts: Facts,
    hits: Vec<Hit<Press>>,
    pointer: Option<(f32, f32)>,
    pressed: Option<Press>,
    menu: Option<Open>,
    /// The menu is to be opened, or closed.
    toggle: bool,
    looked: Option<Instant>,
    /// The notch was put above it: with these two on the screen.
    above: Option<(bool, bool)>,
    /// The theme it was drawn in.
    look: Option<(theme::Style, bool)>,
    dirty: bool,
}

struct Open {
    id: WindowId,
    menu: Menu,
}

/// Do this beside the app; only what went wrong is told.
pub(super) fn beside(tx: &Tx, f: impl FnOnce() -> Result<(), String> + Send + 'static) {
    let tx = tx.clone();
    let _ = std::thread::Builder::new().name("system".into()).spawn(move || {
        if let Err(e) = f() {
            let _ = tx.send_event(AppEvent::Failed(e));
        }
    });
}

impl App {
    /// The system's own list of what runs.
    pub(super) fn task_manager(&mut self) {
        if !crate::sys::task_manager() {
            self.announce(t("top.no_tasks"), t("top.no_tasks_hint"), "info", "");
        }
    }

    /// Follow the setting, and do what is due. Returns when to be called again.
    pub(super) fn run_topbar(&mut self, el: &ActiveEventLoop, now: Instant) -> Option<Instant> {
        self.no_topbar &= self.settings.topbar;
        let wanted = self.settings.topbar && !self.no_topbar;
        if wanted != self.topbar.is_some() {
            if !wanted {
                self.close_topbar();
            } else {
                match Surface::overlay(el, "creative-island top bar", None) {
                    Ok(s) => {
                        let id = s.id();
                        platform::as_panel(&s.window);
                        self.surfaces.insert(id, s);
                        self.topbar = Some(Bar {
                            id, _watch: Watch::start(self.tx.clone()), reserved: None, screen: None, state: State::default(), net: Net::default(), facts: Facts::default(),
                            hits: Vec::new(), pointer: None, pressed: None, menu: None, toggle: false, looked: None, above: None, look: None, dirty: true,
                        });
                    }
                    Err(e) => {
                        self.no_topbar = true; // (not again and again)
                        eprintln!("creative-island: could not open the top bar: {e}");
                    }
                }
            }
        }
        let mut b = self.topbar.take()?;
        let wake = self.run_bar(el, &mut b, now);
        self.topbar = Some(b);
        Some(wake)
    }

    pub(super) fn close_topbar(&mut self) {
        let Some(mut b) = self.topbar.take() else { return };
        self.close_bar_menu(&mut b);
        b.reserved = None;
        self.surfaces.remove(&b.id);
        if let Some(n) = self.notch_mut() {
            n.may_go_back();
        }
    }

    fn run_bar(&mut self, el: &ActiveEventLoop, b: &mut Bar, now: Instant) -> Instant {
        if b.looked.is_none_or(|t| now >= t + LOOK) {
            b.looked = Some(now);
            self.look_at_bar(el, b, now);
        }
        let theme = theme::choose(&self.settings.style, &self.settings.theme, self.system_dark);
        let look = Some(theme.key());
        if b.look != look {
            (b.look, b.dirty) = (look, true);
            b.menu.iter_mut().for_each(|m| m.menu.dirty = true);
        }
        if std::mem::take(&mut b.toggle) {
            if b.menu.is_some() { self.close_bar_menu(b) } else { self.open_bar_menu(el, b, now) }
        }
        let mut wake = b.looked.map_or(now, |t| t + LOOK);
        if let Some(m) = &mut b.menu {
            if now >= m.menu.ends() || self.clicked_beside(b) {
                self.close_bar_menu(b);
            } else {
                wake = wake.min(now + BESIDE);
                self.follow_bar_menu(b);
            }
        }
        if b.dirty || self.surfaces.get(&b.id).is_some_and(|s| s.is_due()) {
            self.paint_bar(b);
        }
        wake
    }

    /// Where it belongs, whether it is to be seen, and what is on it.
    fn look_at_bar(&mut self, el: &ActiveEventLoop, b: &mut Bar, now: Instant) {
        let Some(mon) = el.primary_monitor().or_else(|| el.available_monitors().next()) else { return };
        let (p, s, scale) = (mon.position(), mon.size(), mon.scale_factor());
        let screen = Area { x: p.x, y: p.y, w: s.width as i32, h: s.height as i32 };
        let high = (HIGH as f64 * scale).round() as i32;
        self.bar_facts(b);
        let Some(s) = self.surfaces.get_mut(&b.id) else { return };
        if b.screen != Some((screen, scale)) {
            (b.screen, b.dirty) = (Some((screen, scale)), true);
            s.scale = scale;
            s.again();
            s.place(Place { x: screen.x, y: screen.y, w: screen.w as u32, h: high as u32 });
            s.click_areas(&[Rect::new(0.0, 0.0, (screen.w as f64 / scale) as f32, HIGH)], false);
        }
        s.keep_place();
        s.go_back();
        // (a film has the whole screen)
        let shown = !self.island.fullscreen;
        if shown != s.shown {
            if shown && cfg!(windows) {
                self.paint_bar(b);
            }
            let Some(s) = self.surfaces.get_mut(&b.id) else { return };
            s.show(shown);
            b.dirty = true;
            if !shown {
                self.close_bar_menu(b);
            }
        }
        // (on Linux the notch reserves it: it would be pushed away from what another window reserves)
        let holds = if cfg!(windows) { self.surfaces.get(&b.id) } else { self.notch().filter(|n| n.shown) };
        if let Some(s) = holds {
            b.reserved = b.reserved.take().filter(|r| r.0 == s.id()).or_else(|| Some((s.id(), Reserved::new(&s.window)?)));
            if let Some((_, r)) = &mut b.reserved {
                r.set(screen, Side::Top, high, now);
            }
        }
        // the notch is above it, and stays at the edge of the screen
        let above = Some((shown, self.notch().is_some_and(|n| n.shown)));
        if above != b.above {
            b.above = above;
            if let Some(n) = self.notch_mut() {
                platform::raise(&n.window);
                n.may_go_back();
            }
        }
    }

    fn bar_facts(&mut self, b: &mut Bar) {
        let cx = &mut self.island.cx;
        let percent = |v: Option<f32>| v.map(|v| (v * 100.0).round() as u32);
        let (link, speed) = b.net.look(cx.now);
        let day = days::date(cx.time);
        // (never "today")
        let day = near_day(day, days::plus(day, -9));
        let mut f = Facts {
            app: b.state.front.and_then(|id| b.state.windows.iter().find(|w| w.id == id)).map(|w| b.state.programs.iter().find(|p| p.key == w.program).map(|p| p.name.clone()).unwrap_or_default()).unwrap_or_default(),
            link, battery: cx.battery.map(|(v, on)| ((v * 100.0).round() as u32, on)), clock: format!("{day}  {}", clock_time(cx.time)), ..Facts::default()
        };
        if self.settings.topbar_load {
            cx.load.look(cx.now);
            (f.load, f.net) = ((percent(cx.load.processor), percent(cx.load.memory)), speed);
        }
        if f != b.facts {
            (b.facts, b.dirty) = (f, true);
        }
    }

    fn paint_bar(&mut self, b: &mut Bar) {
        b.dirty = false;
        let theme = theme::choose(&self.settings.style, &self.settings.theme, self.system_dark);
        let middle = NOTCH * self.size() as f32;
        let Some(s) = self.surfaces.get_mut(&b.id) else { return };
        let took = s.paint(true, &mut self.text, |p, _, (w, h)| {
            b.hits = topbar::draw(p, &theme, &b.facts, w, middle, b.pointer, b.menu.is_some());
            (0.0, 0.0, w, h)
        });
        if let Some(took) = took {
            self.count_frame(took);
        }
    }

    // -- its menu ------------------------------------------------------------

    /// All that has a window, but for ourselves.
    fn others(state: &State) -> Vec<Program> {
        let own = |p: &&Program| !p.key.to_lowercase().replace('_', "-").contains("creative-island");
        state.programs.iter().filter(own).cloned().collect()
    }

    fn menu_place(b: &Bar, m: &Menu) -> Option<Place> {
        let (screen, scale) = b.screen?;
        let (w, h) = m.size();
        let px = |v: f32| (v as f64 * scale).round() as i32;
        // (its plate is right below the bar)
        Some(Place { x: screen.x + px(2.0), y: screen.y + px(HIGH + 4.0 - AROUND), w: px(w) as u32, h: px(h) as u32 })
    }

    fn open_bar_menu(&mut self, el: &ActiveEventLoop, b: &mut Bar, now: Instant) {
        let c = &self.island.cx.control;
        let menu = Menu::new(App::others(&b.state), !c.known || c.state.can_sleep, now);
        let (Some(at), Some((_, scale))) = (App::menu_place(b, &menu), b.screen) else { return };
        match Surface::overlay(el, "creative-island system menu", Some(at)) {
            Ok(mut s) => {
                s.scale = scale;
                s.keep_place();
                let id = s.id();
                self.surfaces.insert(id, s);
                let mut o = Open { id, menu };
                if cfg!(windows) {
                    self.paint_bar_menu(&mut o);
                }
                if let Some(s) = self.surfaces.get_mut(&id) {
                    s.show(true);
                    s.click_areas(&[o.menu.plate()], false);
                }
                o.menu.dirty = true;
                (b.menu, b.dirty) = (Some(o), true);
            }
            Err(e) => eprintln!("creative-island: could not open the system menu: {e}"),
        }
    }

    fn close_bar_menu(&mut self, b: &mut Bar) {
        if let Some(m) = b.menu.take() {
            self.surfaces.remove(&m.id);
            b.dirty = true;
        }
    }

    /// Each of its pages has its own size.
    fn follow_bar_menu(&mut self, b: &mut Bar) {
        let programs = App::others(&b.state);
        let Some(m) = &mut b.menu else { return };
        m.menu.set_programs(programs);
        if !m.menu.dirty {
            return;
        }
        let at = b.menu.as_ref().and_then(|m| App::menu_place(b, &m.menu));
        let Some(m) = &mut b.menu else { return };
        if let (Some(at), Some(s)) = (at, self.surfaces.get_mut(&m.id)) {
            s.place(at);
            s.click_areas(&[m.menu.plate()], false);
        }
        self.paint_bar_menu(m);
    }

    fn paint_bar_menu(&mut self, m: &mut Open) {
        let theme = theme::choose(&self.settings.style, &self.settings.theme, self.system_dark);
        if let Some(s) = self.surfaces.get_mut(&m.id) {
            s.paint(true, &mut self.text, |p, _, _| m.menu.draw(p, &theme));
        }
    }

    /// (on the bar itself, a click does something else)
    fn clicked_beside(&self, b: &Bar) -> bool {
        self.pressed_beside(|w| w == b.id || b.menu.as_ref().is_some_and(|m| w == m.id))
    }

    /// A mouse button is down, and not on one of these windows of ours.
    pub(super) fn pressed_beside(&self, these: impl Fn(WindowId) -> bool) -> bool {
        if !platform::button_held() {
            return false;
        }
        let Some((x, y)) = platform::cursor_position(self.scale()) else { return false };
        !self.surfaces.iter().any(|(id, s)| s.shown && these(*id) && {
            let size = s.window.inner_size();
            let (x, y) = (x - s.pos.0, y - s.pos.1);
            x >= 0.0 && y >= 0.0 && x < size.width as f64 && y < size.height as f64
        })
    }

    fn bar_act(&mut self, state: &State, a: Act) {
        match a {
            Act::TaskManager => self.task_manager(),
            Act::Settings => self.show_section = Some(crate::settings_window::Section::Desktop),
            Act::Lock => self.ask_control(control::Ask::Do(control::Do::Lock)),
            Act::Sleep => self.ask_control(control::Ask::Do(control::Do::Sleep)),
            Act::End(e) => {
                // (the system may not wait for us)
                self.island.cx.keep();
                beside(&self.tx, move || power::end(e));
            }
            Act::Kill(key) => {
                let all: Vec<u64> = state.of(&key).map(|w| w.id).collect();
                beside(&self.tx, move || shell::kill(&all));
            }
        }
    }

    // -- events --------------------------------------------------------------

    pub(super) fn topbar_shell_is(&mut self, s: &State) {
        if let Some(b) = &mut self.topbar {
            b.state = s.clone();
            b.looked = None; // (it shows at once who is in front)
        }
    }

    pub(super) fn is_topbar(&self, id: WindowId) -> bool {
        self.topbar.as_ref().is_some_and(|b| b.id == id || b.menu.as_ref().is_some_and(|m| m.id == id))
    }

    pub(super) fn topbar_event(&mut self, id: WindowId, ev: WindowEvent) {
        let Some(mut b) = self.topbar.take() else { return };
        if b.id == id {
            self.event_on_bar(&mut b, ev);
        } else if let Some(Some(m)) = b.menu.as_mut().map(|m| self.event_on_bar_menu(m, ev)) {
            self.close_bar_menu(&mut b);
            if let Some(a) = m {
                self.bar_act(&b.state, a);
            }
        }
        self.topbar = Some(b);
    }

    fn event_on_bar(&mut self, b: &mut Bar, ev: WindowEvent) {
        let Some(s) = self.surfaces.get_mut(&b.id) else { return };
        let scale = s.scale;
        let points = |x: f64, y: f64| Some(((x / scale) as f32, (y / scale) as f32));
        let at = |b: &Bar| b.pointer.and_then(|(x, y)| hit_at(&b.hits, x, y).map(|h| h.action(x, y)));
        let was = at(b);
        match ev {
            WindowEvent::RedrawRequested => b.dirty = true,
            WindowEvent::Resized(_) => {
                s.click_areas_again();
                b.dirty |= !s.as_painted();
            }
            WindowEvent::ScaleFactorChanged { .. } => (b.screen, b.looked) = (None, None),
            WindowEvent::Moved(p) => s.pos = (p.x as f64, p.y as f64),
            WindowEvent::CursorMoved { position: p, .. } => b.pointer = points(p.x, p.y),
            WindowEvent::CursorLeft { .. } => b.pointer = None,
            WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Left, .. } => b.pressed = was,
            WindowEvent::MouseInput { state: ElementState::Released, button: MouseButton::Left, .. } => {
                if let Some(p) = b.pressed.take().filter(|p| was == Some(*p)) {
                    self.bar_pressed(b, p);
                }
            }
            WindowEvent::Touch(f) if f.phase == TouchPhase::Ended => {
                b.pointer = points(f.location.x, f.location.y);
                if let Some(p) = at(b) {
                    self.bar_pressed(b, p);
                }
                b.pointer = None;
            }
            _ => {}
        }
        b.dirty |= at(b) != was;
    }

    fn bar_pressed(&mut self, b: &mut Bar, p: Press) {
        match p {
            Press::Menu => b.toggle = true,
            Press::Load => self.task_manager(),
            Press::Controls if self.island.has(PageId::Control) => self.island.toggle_control(),
            Press::Calendar if self.island.has(PageId::Calendar) => self.island.open_on(PageId::Calendar),
            _ => {}
        }
        if p != Press::Menu {
            self.close_bar_menu(b);
        }
    }

    /// `Some`: it goes, and this is to be done.
    fn event_on_bar_menu(&mut self, m: &mut Open, ev: WindowEvent) -> Option<Option<Act>> {
        let now = Instant::now();
        let s = self.surfaces.get_mut(&m.id)?;
        let scale = s.scale;
        let points = |x: f64, y: f64| Some(((x / scale) as f32, (y / scale) as f32));
        match ev {
            WindowEvent::RedrawRequested | WindowEvent::Resized(_) => m.menu.dirty = true,
            WindowEvent::Moved(p) => s.pos = (p.x as f64, p.y as f64),
            WindowEvent::CursorMoved { position: p, .. } => m.menu.moved(points(p.x, p.y), now),
            WindowEvent::CursorLeft { .. } => m.menu.moved(None, now),
            WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Left, .. } => m.menu.press(),
            WindowEvent::MouseInput { state: ElementState::Released, button: MouseButton::Left, .. } => return m.menu.release(),
            WindowEvent::Touch(f) => {
                m.menu.moved(points(f.location.x, f.location.y), now);
                match f.phase {
                    TouchPhase::Started => m.menu.press(),
                    TouchPhase::Ended => return m.menu.release(),
                    _ => {}
                }
            }
            _ => {}
        }
        None
    }

    pub(super) fn toggle_topbar(&mut self) {
        let on = !self.settings.topbar;
        self.change_settings(crate::settings::Settings { topbar: on, ..self.settings.clone() });
    }
}

