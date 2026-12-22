//! The app: one window at the top centre of the main screen, the tray menu, and the
//! backends feeding the pill. Clicks pass through the window except on the pill itself:
//! the pointer is looked at ~30 times a second while the pill is on screen.

use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::time::{Duration, Instant};

use tiny_skia::Pixmap;
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition};
use winit::event::{ElementState, MouseButton, StartCause, TouchPhase, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow};
use winit::window::{Window, WindowId, WindowLevel};

use crate::draw::{Painter, TextEngine};
use crate::island::{Island, Outcome, WIN_H, WIN_W};
use crate::model::{AppEvent, Command, MediaCmd, MediaInfo, Meeting, Tx};
use crate::settings::{self, Settings};
use crate::tray::Tray;
use crate::{battery, brightness, calendar, media, platform, sys, volume};

const POLL: Duration = Duration::from_millis(33);
const POLL_FAR: Duration = Duration::from_millis(150); // the pointer is well away from the pill
const SLOW: Duration = Duration::from_secs(1);

pub struct App {
    tx: Tx,
    settings: Settings,
    settings_mtime: Option<std::time::SystemTime>,
    window: Option<Arc<Window>>,
    presenter: Option<platform::Presenter>,
    pixmap: Option<Pixmap>,
    island: Island,
    text: TextEngine,
    media_tx: Option<Sender<MediaCmd>>,
    cal_tx: Option<Sender<Vec<String>>>,
    tray: Option<Tray>,
    media: Option<MediaInfo>,
    meetings: Vec<Meeting>,
    battery: battery::Watch,
    shown: bool,
    click_through: bool,
    cursor: Option<(f32, f32)>, // last pointer position inside the window (points)
    win_pos: (f64, f64),        // window's top-left, physical
    placed_at: Option<(f64, f64)>, // where we last asked the window to be
    scale: f64,
    next_poll: Instant,
    next_slow: Instant,
    slow_count: u32,
    pending: Vec<Command>,
    quit: bool,
    stats: Option<Stats>, // CREATIVE_ISLAND_DEBUG=1: how often it wakes and draws
}

#[derive(Default)]
struct Stats {
    since: Option<Instant>,
    wakes: u32,
    renders: u32,
    exposes: u32,
    moving: u32,
    polls: u32,
    slow_ms: f64,
    render_ms: f64,
}

impl App {
    pub fn new(tx: Tx, first: Option<Command>) -> App {
        let (settings, err) = Settings::load();
        if let Some(e) = err {
            eprintln!("creative-island: {e} (using the defaults)");
        }
        let now = Instant::now();
        App {
            tx,
            settings_mtime: settings::modified(),
            settings,
            window: None,
            presenter: None,
            pixmap: None,
            island: Island::new(),
            text: TextEngine::new(),
            media_tx: None,
            cal_tx: None,
            tray: None,
            media: None,
            meetings: Vec::new(),
            battery: battery::Watch::default(),
            shown: false,
            click_through: true,
            cursor: None,
            win_pos: (0.0, 0.0),
            placed_at: None,
            scale: 1.0,
            next_poll: now,
            next_slow: now,
            slow_count: 0,
            pending: first.into_iter().collect(),
            quit: false,
            stats: std::env::var_os("CREATIVE_ISLAND_DEBUG").map(|_| Stats::default()),
        }
    }

    fn start(&mut self, el: &ActiveEventLoop) {
        let attrs = Window::default_attributes()
            .with_title("creative-island")
            .with_decorations(false)
            .with_resizable(false)
            .with_inner_size(LogicalSize::new(WIN_W as f64, WIN_H as f64))
            .with_window_level(WindowLevel::AlwaysOnTop)
            .with_visible(false)
            .with_active(false);
        // the place is given up front: window managers place a window when it first shows
        let attrs = match Self::top_centre(el) {
            Some((x, y)) => {
                self.win_pos = (x, y);
                self.placed_at = Some((x, y));
                attrs.with_position(PhysicalPosition::new(x, y))
            }
            None => attrs,
        };
        let attrs = platform::window_attributes(attrs);
        let window = match el.create_window(attrs) {
            Ok(w) => Arc::new(w),
            Err(e) => {
                eprintln!("creative-island: could not open the window: {e}");
                el.exit();
                return;
            }
        };
        platform::prepare_window(&window);
        self.scale = window.scale_factor();
        self.presenter = platform::Presenter::new(window.clone());
        if self.presenter.is_none() {
            eprintln!("creative-island: could not draw on the window");
        }
        self.window = Some(window);
        self.place(el);

        self.media_tx = media::start(self.tx.clone());
        volume::start(self.tx.clone());
        brightness::start(self.tx.clone());
        battery::start(self.tx.clone());
        self.cal_tx = Some(calendar::start(self.tx.clone(), self.settings.calendars.clone()));
        match Tray::new(self.tx.clone(), &self.settings, sys::autostart_enabled()) {
            Ok(t) => self.tray = Some(t),
            Err(e) => eprintln!("creative-island: no tray icon: {e}"),
        }
        self.apply_settings(None);
        for c in std::mem::take(&mut self.pending) {
            self.command(c, el);
        }
    }

    /// The window's top-left corner (pixels) at the top centre of the main screen.
    fn top_centre(el: &ActiveEventLoop) -> Option<(f64, f64)> {
        let mon = el.primary_monitor().or_else(|| el.available_monitors().next())?;
        let (mp, ms, scale) = (mon.position(), mon.size(), mon.scale_factor());
        let width = (WIN_W as f64 * scale).round();
        Some((mp.x as f64 + ((ms.width as f64 - width) / 2.0).round(), mp.y as f64))
    }

    /// Keep the window at the top centre of the main screen (screens come and go).
    fn place(&mut self, el: &ActiveEventLoop) {
        let Some(w) = &self.window else { return };
        let Some((x, y)) = Self::top_centre(el) else { return };
        // only when the screens changed: if the window manager keeps the window somewhere
        // else (below a top panel, say), that is where it stays
        if Some((x, y)) != self.placed_at {
            w.set_outer_position(PhysicalPosition::new(x, y));
            self.placed_at = Some((x, y));
            self.win_pos = (x, y);
        }
    }

    fn apply_settings(&mut self, old: Option<&Settings>) {
        let s = &self.settings;
        self.island.always_show = s.always_show;
        self.island.timer_minutes = s.timers();
        self.island.plan = s.plan();
        self.island.top = s.top_gap.clamp(0.0, 60.0);
        self.island.set_media(if s.show_media { self.media.clone() } else { None });
        self.island.meetings = if s.show_meetings { self.meetings.clone() } else { Vec::new() };
        if !s.hide_in_fullscreen {
            self.island.fullscreen = false;
        }
        self.island.touch();
        if old.is_some_and(|o| o.calendars != s.calendars) {
            if let Some(c) = &self.cal_tx {
                let _ = c.send(s.calendars.clone());
            }
        }
        if let Some(t) = &self.tray {
            t.sync(s, sys::autostart_enabled());
        }
    }

    fn save(&mut self) {
        if let Err(e) = self.settings.save() {
            eprintln!("creative-island: could not save the settings: {e}");
        }
        self.settings_mtime = settings::modified();
    }

    fn announce(&mut self, title: &str, body: &str, icon: &str, colour: &str) {
        self.island.announce(title, body, icon, colour, &mut self.text);
    }

    fn command(&mut self, c: Command, _el: &ActiveEventLoop) {
        match c {
            Command::Timer(s) => self.island.start_timer(s),
            Command::CancelTimer => self.island.cancel_timer(),
            Command::PauseTimer => self.island.pause_timer(),
            Command::Pomodoro => self.island.start_pomodoro(),
            Command::PomodoroSkip => self.island.skip_phase(),
            Command::Level { kind, value } => self.island.level(&kind, value, false),
            Command::Announce { title, body, icon, colour } => self.announce(&title, &body, &icon, &colour),
            Command::OpenSettings => {
                if !settings::path().exists() {
                    self.save();
                }
                sys::open_text_file(&settings::path());
            }
            Command::Quit => self.quit = true,
        }
    }

    fn menu(&mut self, id: &str, el: &ActiveEventLoop) {
        if let Some(secs) = id.strip_prefix("timer:") {
            match secs.parse::<f64>() {
                Ok(s) => self.island.start_timer(s),
                Err(_) if secs == "pause" => self.island.pause_timer(),
                Err(_) => self.island.cancel_timer(),
            }
            return;
        }
        if let Some(name) = id.strip_prefix("set:") {
            let old = self.settings.clone();
            let s = &mut self.settings;
            let flag = match name {
                "show_media" => &mut s.show_media,
                "show_volume" => &mut s.show_volume,
                "show_brightness" => &mut s.show_brightness,
                "show_battery" => &mut s.show_battery,
                "show_meetings" => &mut s.show_meetings,
                "always_show" => &mut s.always_show,
                "hide_in_fullscreen" => &mut s.hide_in_fullscreen,
                "timer_sound" => &mut s.timer_sound,
                _ => return,
            };
            *flag = !*flag;
            self.save();
            self.apply_settings(Some(&old));
            return;
        }
        match id {
            "pomodoro:start" => self.island.start_pomodoro(),
            "pomodoro:skip" => self.island.skip_phase(),
            "cal:add" => {
                let text = arboard::Clipboard::new().and_then(|mut c| c.get_text()).unwrap_or_default();
                let url = text.trim().to_string();
                let ok = (url.starts_with("https://") || url.starts_with("http://") || url.starts_with("webcal://"))
                    && !url.contains(char::is_whitespace);
                if !ok {
                    self.announce("No calendar link on the clipboard", "Copy your calendar's .ics link first", "calendar", "");
                } else if self.settings.calendars.contains(&url) {
                    self.announce("Calendar already added", "Reading it again now", "calendar", "");
                    self.refresh_calendars();
                } else {
                    let old = self.settings.clone();
                    self.settings.calendars.push(url);
                    self.settings.show_meetings = true;
                    self.save();
                    self.apply_settings(Some(&old));
                    self.announce("Calendar added", "Your meetings will show here", "calendar", "");
                }
            }
            "cal:refresh" => self.refresh_calendars(),
            "cal:clear" => {
                let old = self.settings.clone();
                self.settings.calendars.clear();
                self.save();
                self.apply_settings(Some(&old));
            }
            "autostart" => {
                let on = !sys::autostart_enabled();
                if let Err(e) = sys::set_autostart(on) {
                    self.announce("Could not change Start at login", &e, "", "");
                }
                if let Some(t) = &self.tray {
                    t.sync(&self.settings, sys::autostart_enabled());
                }
            }
            "settings" => self.command(Command::OpenSettings, el),
            "quit" => self.quit = true,
            _ => {}
        }
    }

    fn refresh_calendars(&self) {
        if let Some(c) = &self.cal_tx {
            let _ = c.send(self.settings.calendars.clone());
        }
    }

    /// Once a second: the settings file, full-screen programs, the screen layout.
    fn slow(&mut self, el: &ActiveEventLoop) {
        self.slow_count = self.slow_count.wrapping_add(1);
        let m = settings::modified();
        if m != self.settings_mtime {
            self.settings_mtime = m;
            let (s, err) = Settings::load();
            match err {
                Some(e) => self.announce("Settings file has a mistake", &e, "", ""),
                None => {
                    let old = std::mem::replace(&mut self.settings, s);
                    self.apply_settings(Some(&old));
                }
            }
        }
        if self.settings.hide_in_fullscreen {
            let fs = platform::fullscreen_app(self.window.as_deref());
            if fs != self.island.fullscreen {
                self.island.fullscreen = fs;
                self.island.touch();
            }
        }
        if self.slow_count % 5 == 0 {
            self.place(el);
        }
    }

    /// Where the pointer is; clicks go to the pill only while the pointer is on it.
    /// Returns whether the pointer is near the window (then look again soon).
    fn poll_pointer(&mut self, now: Instant) -> bool {
        let Some(w) = self.window.clone() else { return false };
        let local = platform::cursor_position(self.scale).map(|(x, y)| {
            (((x - self.win_pos.0) / self.scale) as f32, ((y - self.win_pos.1) / self.scale) as f32)
        });
        let inside_window = local.filter(|(x, y)| (0.0..WIN_W).contains(x) && (0.0..WIN_H).contains(y));
        self.island.set_pointer(inside_window, now);
        let on_pill = inside_window.is_some_and(|(x, y)| self.island.hit_pill(x, y));
        if on_pill == self.click_through {
            self.click_through = !on_pill;
            platform::set_click_through(&w, self.click_through);
        }
        local.is_some_and(|(x, y)| (-150.0..WIN_W + 150.0).contains(&x) && y < WIN_H + 150.0)
    }

    /// Paint and show the pill; `full`: send the whole window (it was just shown or exposed).
    fn render(&mut self, full: bool) {
        let (Some(w), Some(presenter)) = (&self.window, &mut self.presenter) else { return };
        let size = w.inner_size();
        if size.width == 0 || size.height == 0 {
            return;
        }
        if self.pixmap.as_ref().is_none_or(|p| p.width() != size.width || p.height() != size.height) {
            self.pixmap = Pixmap::new(size.width, size.height);
        }
        let Some(pm) = self.pixmap.as_mut() else { return };
        let t = Instant::now();
        let scale = size.width as f32 / WIN_W;
        let mut p = Painter { pm: pm.as_mut(), scale, text: &mut self.text };
        let (x, y, w, h) = self.island.draw(&mut p);
        let px = |v: f32| (v * scale).max(0.0);
        let damage = if full {
            (0, 0, size.width, size.height)
        } else {
            (px(x).floor() as u32, px(y).floor() as u32, px(w).ceil() as u32 + 2, px(h).ceil() as u32 + 2)
        };
        presenter.present(pm, damage);
        if let Some(st) = &mut self.stats {
            st.renders += 1;
            st.render_ms += t.elapsed().as_secs_f64() * 1000.0;
        }
    }

    fn click(&mut self, x: f32, y: f32, touch: bool) {
        match self.island.click(x, y, touch) {
            Some(Outcome::Media(c)) => {
                if let Some(m) = &self.media_tx {
                    let _ = m.send(c);
                }
            }
            Some(Outcome::OpenUrl(u)) => sys::open_url(&u),
            None => {}
        }
    }
}

impl ApplicationHandler<AppEvent> for App {
    fn new_events(&mut self, el: &ActiveEventLoop, cause: StartCause) {
        if cause == StartCause::Init && self.window.is_none() {
            self.start(el);
        }
    }

    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.window.is_none() {
            self.start(el);
        }
    }

    fn window_event(&mut self, _el: &ActiveEventLoop, _id: WindowId, ev: WindowEvent) {
        match ev {
            WindowEvent::RedrawRequested => {
                if let Some(st) = &mut self.stats {
                    st.exposes += 1;
                }
                self.render(true)
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.cursor = Some(((position.x / self.scale) as f32, (position.y / self.scale) as f32));
            }
            WindowEvent::CursorLeft { .. } => self.cursor = None,
            WindowEvent::MouseInput { state: ElementState::Released, button: MouseButton::Left, .. } => {
                if let Some((x, y)) = self.cursor {
                    self.click(x, y, false);
                }
            }
            WindowEvent::Touch(t) if t.phase == TouchPhase::Ended => {
                self.click((t.location.x / self.scale) as f32, (t.location.y / self.scale) as f32, true);
            }
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                self.scale = scale_factor;
                self.island.touch();
            }
            WindowEvent::Moved(p) => self.win_pos = (p.x as f64, p.y as f64),
            _ => {}
        }
    }

    fn user_event(&mut self, el: &ActiveEventLoop, ev: AppEvent) {
        match ev {
            AppEvent::Media(m) => {
                self.media = m;
                if self.settings.show_media {
                    self.island.set_media(self.media.clone());
                }
            }
            AppEvent::Volume { level, muted } => {
                if self.settings.show_volume {
                    self.island.level("volume", level, muted);
                }
            }
            AppEvent::Brightness(level) => {
                if self.settings.show_brightness {
                    self.island.level("brightness", level, false);
                }
            }
            AppEvent::Battery(r) => {
                let alert = self.battery.update(r, self.settings.battery_low);
                if let Some(a) = alert.filter(|_| self.settings.show_battery) {
                    self.island.battery(a, r);
                }
            }
            AppEvent::Meetings(m) => {
                self.meetings = m;
                if self.settings.show_meetings {
                    self.island.meetings = self.meetings.clone();
                    self.island.touch();
                }
            }
            AppEvent::CalendarStatus(s) => {
                if let Some(t) = &self.tray {
                    t.calendar_status(&s);
                }
            }
            AppEvent::Menu(id) => self.menu(&id, el),
            AppEvent::Command(c) => self.command(c, el),
        }
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        if self.quit {
            el.exit();
            return;
        }
        let now = Instant::now();
        if let Some(st) = &mut self.stats {
            st.wakes += 1;
            let since = *st.since.get_or_insert(now);
            if now >= since + Duration::from_secs(10) {
                eprintln!(
                    "creative-island: 10 s: {} wake-ups, {} pointer checks, {} frames ({} moving, {} asked by the system, {:.1} ms drawing), {:.1} ms in the 1 s checks",
                    st.wakes, st.polls, st.renders, st.moving, st.exposes, st.render_ms, st.slow_ms
                );
                *st = Stats { since: Some(now), ..Stats::default() };
            }
        }
        if now >= self.next_slow {
            self.slow(el);
            self.next_slow = now + SLOW;
            if self.stats.is_some() {
                eprintln!("creative-island: {}", self.island.debug_state());
            }
            if let Some(st) = &mut self.stats {
                st.slow_ms += now.elapsed().as_secs_f64() * 1000.0;
            }
        }
        if self.shown && now >= self.next_poll {
            let near = self.poll_pointer(now);
            self.next_poll = now + if near { POLL } else { POLL_FAR };
            if let Some(st) = &mut self.stats {
                st.polls += 1;
            }
        }
        let mut step = self.island.step(now);
        if let Some((title, body, colour)) = step.notice.take() {
            self.announce(&title, &body, "alarm", colour);
            // look again before drawing, so the message is the first thing to show
            let (chime, opened) = (step.chime, step.opened);
            step = self.island.step(now);
            step.chime |= chime;
            step.opened |= opened;
        }
        if let Some(st) = &mut self.stats {
            st.moving += (step.moving && step.redraw) as u32;
        }
        if step.chime && self.settings.timer_sound {
            sys::chime();
        }
        if step.opened {
            if let Some(m) = &self.media_tx {
                let _ = m.send(MediaCmd::Refresh);
            }
        }
        if step.visible != self.shown {
            self.shown = step.visible;
            if let Some(w) = self.window.clone() {
                if self.shown {
                    self.render(true);
                    w.set_visible(true);
                    platform::prepare_window(&w); // some systems reset these when showing
                    platform::set_click_through(&w, self.click_through);
                    self.next_poll = now;
                } else {
                    w.set_visible(false);
                    self.cursor = None;
                }
            }
        } else if step.redraw && self.shown {
            self.render(false);
        }
        let mut wake = step.wake.min(self.next_slow);
        if self.shown {
            wake = wake.min(self.next_poll);
        }
        el.set_control_flow(ControlFlow::WaitUntil(wake.max(now + Duration::from_millis(4))));
    }
}
