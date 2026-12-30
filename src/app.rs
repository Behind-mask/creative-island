//! The app: the notch at the top centre of the main screen, other windows, the tray menu, and
//! the backends feeding the pill. Clicks pass through the window except on the pill itself:
//! the pointer is looked at ~30 times a second while the pill is on screen.

mod backdrop;
mod by_keyboard;
mod clips;
mod dock;
mod stage;
mod standby;
mod teleprompter;
mod search;
mod tools;
mod topbar;
mod update;
mod widgets;
mod writing;

use std::collections::HashMap;
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

use winit::application::ApplicationHandler;
use winit::dpi::{LogicalPosition, LogicalSize, PhysicalPosition, PhysicalSize};
use winit::event::{ElementState, Ime, KeyEvent, MouseButton, MouseScrollDelta, StartCause, TouchPhase, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow};
use winit::keyboard::{Key, KeyCode, ModifiersState, NamedKey, PhysicalKey};
use winit::window::WindowId;

use crate::capture::{self, loupe::Loupe, select::{Done, Select}, After, Over};
use crate::dock::modules::tools::News;
use crate::draw::{Icon, TextEngine};
use crate::hotkeys::{Fault, Hotkeys, Shortcut};
use crate::i18n::{self, t};
use crate::island::Island;
use crate::model::{AppEvent, CalendarStatus, Command, MediaCmd, MediaInfo, Meeting, Tx};
use crate::pages::{Action, Outcome, PageId};
use crate::settings::{self, Settings};
use crate::settings_window::{self, Ask, SettingsWindow, Shown};
use crate::surface::{Place, Surface};
use crate::tray::{self, Item, Tray};
use crate::ui::{textfield::Clip, theme};
use crate::{battery, brightness, calendar, control, media, platform, sys, sysinfo, volume};

const POLL: Duration = Duration::from_millis(33);
const POLL_FAR: Duration = Duration::from_millis(150); // the pointer is well away from the pill, or rests
/// Windows' own tool for pictures of the screen, as notifications name it.
const SNIPPER: &str = "Microsoft.ScreenSketch";
const POINTER_RESTS: Duration = Duration::from_secs(1);
const SLOW: Duration = Duration::from_secs(1);
/// The Control Center is looked up this many of these after the start: it is to be ready, but not in
/// the way of what is shown first.
const WARMS: u32 = 3;
const BATTERY_EVERY: u32 = 30; // slow checks
const FOCUS_SETTLES: Duration = Duration::from_millis(150);
/// A window that has just opened makes sure of the keyboard for so long, and so often.
const OPENS: Duration = Duration::from_millis(600);
const OPENS_LOOK: Duration = Duration::from_millis(80);

pub struct App {
    tx: Tx,
    settings: Settings,
    settings_mtime: Option<std::time::SystemTime>,
    surfaces: HashMap<WindowId, Surface>,
    notch: Option<WindowId>,
    /// The screen it is on; and whether a program fills one, whichever.
    notch_on: Option<crate::shell::Area>,
    filled: bool,
    island: Island,
    text: TextEngine,
    media_tx: Option<Sender<MediaCmd>>,
    volume_tx: Option<Sender<volume::Set>>,
    cal_tx: Option<Sender<calendar::Ask>>,
    online_tx: Option<Sender<crate::online::Ask>>,
    addon_tx: Option<std::sync::mpsc::Sender<crate::addon::Call>>,
    control_tx: Option<Sender<control::Ask>>,
    wifi_tx: Option<Sender<control::wifi::Ask>>,
    bluetooth_tx: Option<Sender<control::bluetooth::Ask>>,
    sound_tx: Option<Sender<control::sound::Ask>>,
    notify: Option<crate::notify::Watch>,
    sensors: Option<crate::sensors::Watch>,
    /// Pictures of the screen that Windows takes; and when the last one came.
    #[cfg(windows)]
    shots: Option<capture::theirs::Watch>,
    shot_at: Option<Instant>,
    /// The system lets us list what programs have told.
    notes_readable: bool,
    camera: Option<((u32, u32), crate::mirror::Camera)>, // on, for pictures of this size
    tray: Option<Tray>,
    dock: Option<dock::Docks>,
    /// When it was last looked whether the folder with icons has changed.
    dock_looked: Option<Instant>,
    no_dock: bool, // its window could not be made
    widgets: widgets::Host,
    standby: Option<standby::Standby>,
    teleprompter: Option<teleprompter::Shows>,
    prompter_held: bool, // the mouse button is down on it
    stage: Option<stage::Staged>,
    no_stage: bool, // it could not begin
    topbar: Option<topbar::Bar>,
    no_topbar: bool,
    search: search::Search,
    backdrop: backdrop::Backdrop,
    /// The notch or the Dock has just been drawn while it moves.
    moves: bool,
    /// How much we go before other programs just now.
    haste: platform::Haste,
    media: Option<MediaInfo>,
    meetings: Vec<Meeting>,
    battery: battery::Watch,
    cursor: Option<(f32, f32)>, // last pointer position inside the notch's window (points)
    next_poll: Instant,
    /// Where the pointer was the last time, and since when it has been there.
    pointer_rests: Option<((f64, f64), Instant)>,
    next_slow: Instant,
    /// When there is something to do next, and whether anything was told to us since we looked.
    wake: Instant,
    told: bool,
    slow_count: u32,
    meter: crate::audio_meter::Meter,
    warnings: crate::accessories::Warnings,
    pending: Vec<Command>,
    quit: bool,
    hotkeys: Option<Hotkeys>,
    key_faults: Vec<Fault>,
    keys_wait: bool, // off while a new one is chosen
    settings_window: Option<(WindowId, SettingsWindow)>,
    settings_glass: bool, // what is behind the Settings is to be looked up before they are drawn
    show_section: Option<settings_window::Section>, // open the Settings there
    select: Option<(WindowId, Over)>, // someone chooses what to take a picture of, or a colour
    pick_at: Option<Instant>, // ... is to be asked for a colour then
    writes: Option<writing::Writes>, // a note is open to write
    recorder: Option<crate::dock::modules::memo::Recorder>,
    memo_sound: Option<crate::sound::Player>, // of the voice memo that plays
    settings_frame: Instant, // its next one, while the caret blinks
    autostart: bool,
    calendars: CalendarStatus,
    sound: Option<crate::sound::Player>, // of a prayer
    month: Option<chrono::NaiveDate>, // the one the calendars were asked for
    system_dark: Option<bool>, // how the desktop is
    watching_theme: bool,
    keyboard: bool,             // we asked for it, for the notch
    holder: by_keyboard::Holder, // ... and for a Dock or a widget
    input_method: bool,         // ... and someone types there
    maybe_lost: Option<Instant>, // look then whether another window has it
    mods: ModifiersState,
    clipboard: Clipboard,
    /// Where agents that write code tell what they do.
    agents: Option<crate::agents::door::Door>,
    clip_watch: Option<crate::clipboard::Watch>,
    clips: clips::Clips,
    lyrics_tx: Option<Sender<crate::lyrics::Song>>,
    /// Whether there is a key for this service; None while that is being looked up.
    ask_key: Option<(&'static str, Option<crate::ask::Kept>)>,
    updates: crate::update::Updates,
    stats: Option<Stats>, // CREATIVE_ISLAND_DEBUG=1: how often it wakes and draws
}

/// The system's clipboard, opened when it is first needed. It stays open: on X11 the
/// program that copied something hands it over.
struct Clipboard(Option<arboard::Clipboard>);

impl Clipboard {
    fn open(&mut self) -> Option<&mut arboard::Clipboard> {
        if self.0.is_none() {
            self.0 = arboard::Clipboard::new().ok();
        }
        self.0.as_mut()
    }
}

impl Clip for Clipboard {
    fn get(&mut self) -> Option<String> {
        self.open()?.get_text().ok()
    }

    fn set(&mut self, text: String) {
        if let Some(c) = self.open() {
            let _ = c.set_text(text);
        }
    }
}

impl Clipboard {
    fn set_picture(&mut self, p: &tiny_skia::Pixmap) -> bool {
        let img = arboard::ImageData { width: p.width() as usize, height: p.height() as usize, bytes: p.data().into() };
        self.open().is_some_and(|c| c.set_image(img).is_ok())
    }

    fn set_png(&mut self, png: &[u8]) {
        let Some(img) = crate::clipboard::pixels(png) else { return };
        let img = arboard::ImageData { width: img.width() as usize, height: img.height() as usize, bytes: img.into_raw().into() };
        if let Some(c) = self.open() {
            let _ = c.set_image(img);
        }
    }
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
    worst_ms: f64,
    draw_ms: f64, // of that, making the picture; the rest is handing it to the screen
    draw_worst_ms: f64,
    draw_late: u32,
    late: u32, // frames that took over 8 ms
    /// The frames while the pill moves: when each was on the screen, how long it took, the pill's width.
    motion: Vec<(Instant, f64, f32)>,
}

/// One movement in numbers: how even its frames came, and how far the first ones went.
fn motion(all: &[(Instant, f64, f32)]) -> String {
    let gaps: Vec<f64> = all.windows(2).map(|w| (w[1].0 - w[0].0).as_secs_f64() * 1000.0).collect();
    let most = |v: &mut dyn Iterator<Item = f64>| v.fold(0.0, f64::max);
    let far = (all[all.len() - 1].2 - all[0].2).abs().max(1.0);
    let steps: Vec<String> = all.windows(2).take(5).map(|w| format!("{:.0}", (w[1].2 - w[0].2).abs() / far * 100.0)).collect();
    format!(
        "{} frames, {:.1} ms apart, {:.1} ms the longest, {} over 20 ms; a frame took up to {:.1} ms; first steps {} % of the way",
        all.len(), gaps.iter().sum::<f64>() / gaps.len().max(1) as f64, most(&mut gaps.iter().copied()), gaps.iter().filter(|g| **g > 20.0).count(),
        most(&mut all.iter().map(|f| f.1)), steps.join(" ")
    )
}

/// The window manager may give the keyboard to another window after ours has shown: ask again.
/// Returns when to look the next time.
fn make_sure_of_keyboard(s: &Surface, since: Instant, now: Instant) -> Option<Instant> {
    if now >= since + OPENS {
        return None;
    }
    if !platform::has_keyboard(&s.window) {
        platform::take_keyboard(&s.window);
    }
    Some(now + OPENS_LOOK)
}

impl App {
    pub fn new(tx: Tx, first: Option<Command>, updated: bool) -> App {
        let (settings, err) = Settings::load();
        if let Some(e) = err {
            eprintln!("creative-island: {e} (using the defaults)");
        }
        i18n::choose(&settings.language);
        crate::clock::look();
        let now = Instant::now();
        App {
            tx,
            settings_mtime: settings::modified(),
            settings,
            surfaces: HashMap::new(),
            notch: None,
            notch_on: None,
            filled: false,
            island: Island::new(),
            text: TextEngine::new(),
            media_tx: None,
            volume_tx: None,
            cal_tx: None,
            online_tx: None, addon_tx: None,
            control_tx: None,
            wifi_tx: None,
            bluetooth_tx: None,
            sound_tx: None,
            notify: None,
            sensors: None,
            #[cfg(windows)]
            shots: None,
            shot_at: None, notes_readable: false,
            camera: None,
            tray: None,
            dock: None,
            dock_looked: None,
            no_dock: false,
            widgets: Default::default(),
            standby: None,
            teleprompter: None,
            prompter_held: false,
            stage: None,
            no_stage: false,
            topbar: None,
            no_topbar: false,
            search: search::Search::default(),
            backdrop: Default::default(),
            moves: false,
            haste: platform::Haste::None,
            media: None,
            meetings: Vec::new(),
            battery: battery::Watch::default(),
            cursor: None,
            next_poll: now,
            pointer_rests: None,
            next_slow: now,
            wake: now,
            told: true,
            slow_count: 0,
            meter: crate::audio_meter::Meter::new(),
            warnings: Default::default(),
            pending: first.into_iter().collect(),
            quit: false,
            hotkeys: None,
            key_faults: Vec::new(),
            keys_wait: false,
            settings_window: None,
            settings_glass: true,
            show_section: None,
            select: None,
            pick_at: None,
            writes: None,
            recorder: None,
            memo_sound: None,
            settings_frame: now,
            autostart: false,
            calendars: CalendarStatus::default(),
            sound: None,
            month: None,
            system_dark: None,
            watching_theme: false,
            keyboard: false,
            holder: Default::default(),
            input_method: false,
            maybe_lost: None,
            mods: ModifiersState::empty(),
            clipboard: Clipboard(None),
            agents: None,
            clip_watch: None,
            clips: Default::default(),
            lyrics_tx: None,
            ask_key: None,
            updates: crate::update::Updates::new(updated),
            stats: std::env::var_os("CREATIVE_ISLAND_DEBUG").map(|_| Stats::default()),
        }
    }

    /// The notch's window.
    fn notch(&self) -> Option<&Surface> {
        self.surfaces.get(&self.notch?)
    }

    fn notch_mut(&mut self) -> Option<&mut Surface> {
        self.surfaces.get_mut(&self.notch?)
    }

    /// How much larger than usual someone wants the notch: all of it is worked out in points, and
    /// these are so much larger then. So everything is as sharp as before.
    fn size(&self) -> f64 {
        let p = self.settings.notch_size;
        if p.is_finite() { (p / 100.0).clamp(0.7, 1.6) } else { 1.0 }
    }

    /// Pixels in a point of the notch.
    fn scale(&self) -> f64 {
        self.notch().map_or(1.0, |n| n.scale)
    }

    fn start(&mut self, el: &ActiveEventLoop) {
        // Nobody here reads raw input; and while a window of a program that asks for it has the keyboard,
        // Windows leaves out that program's own keyboard hook: the Windows key would open Start there.
        el.listen_device_events(winit::event_loop::DeviceEvents::Never);
        self.island.fixed_window = !platform::RESIZES;
        let at = self.top_centre(el);
        let mut surface = match Surface::overlay(el, "creative-island", at) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("creative-island: could not open the window: {e}");
                el.exit();
                return;
            }
        };
        surface.accessible(el, &self.tx);
        self.system_dark = platform::is_dark().or(surface.window.theme().map(|t| t == winit::window::Theme::Dark));
        surface.scale *= self.size();
        self.notch = Some(surface.id());
        self.surfaces.insert(surface.id(), surface);
        self.place(el);

        self.media_tx = media::start(self.tx.clone());
        self.volume_tx = Some(volume::start(self.tx.clone()));
        platform::watch_level_popup();
        brightness::start(self.tx.clone());
        battery::start(self.tx.clone());
        crate::accessories::start(self.tx.clone());
        self.cal_tx = Some(calendar::start(self.tx.clone(), self.settings.calendars.clone()));
        self.autostart = sys::autostart_enabled();
        match Tray::new(self.tx.clone()) {
            Ok(t) => self.tray = Some(t),
            Err(e) => eprintln!("creative-island: no tray icon: {e}"),
        }
        self.hotkeys = Some(Hotkeys::new(self.tx.clone()));
        self.apply_settings(None);
        for w in self.island.cx.load().into_iter().chain(self.load_widgets()) {
            eprintln!("creative-island: {w}");
        }
        crate::clipboard::read_kept(std::mem::take(&mut self.island.cx.clips.to_read), self.tx.clone());
        self.island.warm_up(self.scale() as f32, &mut self.text);
        for c in std::mem::take(&mut self.pending) {
            self.command(c, el);
        }
    }

    /// The window at the top centre of the computer's own screen, as large as the island needs it now.
    fn top_centre(&mut self, el: &ActiveEventLoop) -> Option<Place> {
        let all = platform::screens::all(el);
        let mon = platform::screens::own(&all)?;
        self.notch_on = Some(mon.area);
        let (on, scale) = (mon.area, mon.scale * self.size());
        self.island.max_w = on.w as f32 / scale as f32 - 16.0;
        self.island.max_h = on.h as f32 / scale as f32 - 24.0;
        let (w, h) = self.island.window_size();
        // an even width, so that the middle stays the middle
        let w = ((w as f64 * scale / 2.0).ceil() as u32 * 2).min(on.w as u32);
        let h = (h as f64 * scale).ceil() as u32;
        Some(Place { x: on.x + (on.w - w as i32) / 2, y: on.y, w, h })
    }

    fn resize_notch(&mut self) {
        let size = self.size();
        if let Some(n) = self.notch_mut() {
            n.scale = n.window.scale_factor() * size;
            n.again();
        }
        self.text.forget();
    }

    /// Keep the window at the top centre of its screen (screens come and go) and as
    /// large as it has to be.
    fn place(&mut self, el: &ActiveEventLoop) {
        let Some(at) = self.top_centre(el) else { return };
        if let Some(n) = self.notch_mut() {
            n.place(at);
        }
    }

    fn apply_settings(&mut self, old: Option<&Settings>) {
        let s = &self.settings;
        platform::replace_level_popup(s.show_volume || s.show_brightness);
        self.island.clock = s.shows_clock();
        self.island.glances = s.glances;
        self.island.cx.work = s.home_layout == "work";
        let cx = &mut self.island.cx;
        cx.vinyl = s.music_look != "cover";
        cx.cassette = s.music_look == "cassette";
        cx.lyrics.on = s.lyrics;
        cx.lyrics.pill = s.lyrics && s.pill_lyrics;
        if old.is_some_and(|o| o.lyrics != s.lyrics) {
            cx.lyrics.retry();
        }
        cx.finance.currency = crate::finance::Currency::choose(&s.currency);
        cx.clips.turn(s.clipboard_history);
        crate::clipboard::read_kept(std::mem::take(&mut cx.clips.to_read), self.tx.clone());
        if s.clipboard_history && self.clip_watch.is_none() {
            self.clip_watch = Some(crate::clipboard::Watch::start(self.tx.clone()));
        }
        if let Some(w) = &self.clip_watch {
            w.turn(s.clipboard_history);
        }
        let p = crate::ask::provider(&s.ask_provider);
        let model = s.ask_models.get(p.key()).filter(|m| !m.trim().is_empty()).map_or(p.model(), |m| m.trim());
        cx.talk.choose(p, model.into());
        self.island.set_idle_times(s.idle.times());
        self.widgets.all_dirty();
        self.island.set_theme(theme::choose(&s.style, &s.theme, self.system_dark));
        if s.theme == "system" && !self.watching_theme {
            self.watching_theme = true;
            platform::watch_theme(self.tx.clone());
        }
        self.island.set_plan(s.plan());
        let cx = &mut self.island.cx;
        (cx.water.goal, cx.water.glass) = (s.water_goal.clamp(100.0, 20_000.0) as u32, s.water_glass.clamp(10.0, 5000.0) as u32);
        cx.water.every = s.water_every.max(1.0) * 60.0;
        cx.water.set_reminders(s.water_reminders, crate::island::unix_now());
        cx.remind.hours = s.hours();
        (cx.prayer.remind, cx.prayer.before) = (s.prayer_reminders, s.prayer_before.clamp(0.0, 120.0) * 60.0);
        cx.prayer.long_sound = s.prayer_file().is_some();
        cx.notifications = s.show_notifications;
        cx.quiet.clone_from(&s.notifications_quiet);
        self.island.top = s.top_gap.clamp(0.0, 60.0);
        self.island.set_media(if s.show_media { self.media.clone() } else { None });
        self.island.cx.meetings = if s.show_meetings { self.meetings.clone() } else { Vec::new() };
        self.island.cx.calendar.any = !s.calendars.is_empty();
        if !s.show_meetings {
            self.island.cx.calendar.events.clear();
        }
        self.month = None; // ask again
        #[cfg(windows)]
        if s.show_screenshots != self.shots.is_some() {
            self.shots = s.show_screenshots.then(|| {
                capture::theirs::forget(Duration::ZERO);
                capture::theirs::Watch::start(self.tx.clone())
            });
        }
        if s.show_sensors != self.sensors.is_some() {
            self.sensors = s.show_sensors.then(|| crate::sensors::Watch::start(self.tx.clone()));
            if !s.show_sensors {
                self.island.sensors(Vec::new(), &mut self.text);
            }
        }
        if s.show_notifications != self.notify.is_some() {
            self.notify = s.show_notifications.then(|| crate::notify::Watch::start(self.tx.clone()));
            self.notes_readable = false;
            if !s.show_notifications {
                self.island.set_notes(Vec::new());
            }
        }
        if !s.show_notifications || old.is_some_and(|o| o.notification_text && !s.notification_text) {
            self.island.no_notes();
        }
        self.island.open_on_hover = s.open_on != "click";
        self.island.open_last_page = s.open_last_page;
        self.island.arrows = crate::island::Arrows::named(&s.page_arrows);
        self.island.dots = s.page_dots;
        self.island.cx.agents.always.clone_from(&s.agent_always);
        let mut hidden = s.hidden_pages.clone();
        if !s.any_agent() {
            hidden.push(PageId::Agents.key().into());
        }
        if s.add_on.is_empty() {
            hidden.push(PageId::AddOn.key().into());
        }
        self.island.cx.addon.call(&s.add_on_name, &s.add_on_front);
        (self.island.cx.addon.saves, self.island.cx.addon.repo, self.island.cx.addon.tasks) = (s.add_on_saves.clone(), crate::addon::repository(&s.add_on_repo), s.add_on_tasks.clone());
        self.island.task_shown = crate::addon::Shown::named(&s.add_on_task_shown, s.add_on_task_every);
        self.island.cx.addon.set(&s.add_on, &s.add_on_keeps);
        self.island.arrange_pages(&s.page_order, &hidden, if s.open_last_page { &s.last_page } else { "" });
        // (someone who has hidden the page keeps Windows' own)
        self.watch_keys();
        if self.settings.any_agent() != self.agents.is_some() {
            self.agents = None;
            if self.settings.any_agent() {
                let tx = self.tx.clone();
                match crate::agents::door::Door::open(&crate::store::data_dir(), move |h| tx.send_event(AppEvent::Agent(h)).is_ok()) {
                    Ok(d) => self.agents = Some(d),
                    Err(e) => self.announce(t("page.agents"), &e, "info", ""),
                }
            }
        }
        let s = &self.settings;
        // (not each time: someone may hold one just now)
        if old.is_none_or(|o| o.control_tiles != s.control_tiles) {
            self.island.set_tiles(&s.control_tiles);
        }
        if old.is_none_or(|o| (&o.home_daily, &o.home_work) != (&s.home_daily, &s.home_work)) {
            self.island.set_home(&s.home_daily, &s.home_work);
        }
        if !s.hide_in_fullscreen && self.standby.is_none() {
            (self.island.fullscreen, self.filled) = (false, false);
        }
        self.island.touch();
        if old.is_some_and(|o| o.notch_size != s.notch_size) {
            self.resize_notch();
        }
        let s = &self.settings;
        if old.is_some_and(|o| o.calendars != s.calendars) {
            if let Some(c) = &self.cal_tx {
                let _ = c.send(calendar::Ask::Links(s.calendars.clone()));
            }
        }
        if i18n::choose(&s.language) {
            if let Some(t) = &mut self.tray {
                t.rename();
            }
            if let Some(w) = self.settings_window.as_ref().and_then(|(id, _)| self.surfaces.get(id)) {
                w.window.set_title(t("settings.title"));
            }
        }
        if old.is_none_or(|o| (&o.shortcuts, o.search) != (&s.shortcuts, s.search)) {
            self.apply_shortcuts();
            for (_, why) in &self.key_faults {
                eprintln!("creative-island: {why}");
            }
            // (the Settings window says so itself)
            if let (Some((_, why)), None) = (self.key_faults.first().cloned(), &self.settings_window) {
                self.announce(t("key.unavailable"), &why, "", "");
            }
        }
        if old.is_some_and(|o| (&o.style, &o.theme) != (&self.settings.style, &self.settings.theme)) {
            self.windows_again();
        }
        self.refresh_settings_window();
    }

    /// Tell the system which keys are ours: none while the Settings wait for a new shortcut.
    fn watch_keys(&self) {
        let (s, free) = (&self.settings, !self.keys_wait);
        let keys = platform::Keys {
            win_a: free && s.control_win_a && self.island.has(PageId::Control), win_s: free && s.search && s.search_win_s, win_v: free && s.clipboard_history && s.clipboard_win_v, win_n: free && s.show_notifications && s.notifications_win_n && self.notes_readable && self.island.has(PageId::Notes), win: free && s.search && s.search_win,
            locks: s.show_keys, catch: self.keys_wait,
        };
        platform::watch_keys(keys, &self.tx);
    }

    fn apply_shortcuts(&mut self) {
        if let Some(h) = &mut self.hotkeys {
            let mut keys = self.settings.shortcuts.clone();
            if !self.settings.search {
                keys.insert("search".into(), String::new());
            }
            self.key_faults = h.apply(&keys);
        }
    }

    /// Use changed settings and keep them.
    fn change_settings(&mut self, mut new: Settings) {
        self.connect_agents(&mut new);
        for gone in self.settings.calendars.iter().filter(|c| !new.calendars.contains(c)) {
            calendar::drop_file(gone);
        }
        let old = std::mem::replace(&mut self.settings, new);
        self.save();
        self.apply_settings(Some(&old));
    }

    /// Write in the agents' own settings what was turned on or off here.
    fn connect_agents(&mut self, new: &mut Settings) {
        for tool in crate::agents::Tool::ALL {
            let on = *new.agent(tool);
            if on == *self.settings.agent(tool) {
                continue;
            }
            if let Err(e) = crate::agents::hooks::set(tool, on) {
                *new.agent(tool) = !on;
                self.announce(tool.name(), &e, "info", "");
            } else if !on {
                self.island.cx.agents.forget(tool);
            }
        }
    }

    /// Whether it was a calendar link (it may be there already).
    fn add_calendar(&mut self, text: &str) -> bool {
        let path = std::path::Path::new(text.trim().trim_start_matches("file://"));
        if path.is_absolute() && path.extension().is_some_and(|e| e.eq_ignore_ascii_case("ics")) {
            self.import_calendar(path);
            return true;
        }
        let Some(url) = settings::calendar_link(text) else {
            self.announce(t("calendar.bad_link"), t("calendar.bad_link_hint"), "calendar", "");
            return false;
        };
        self.new_calendar(url);
        true
    }

    /// Play this file, or stop what is playing.
    fn play(&mut self, file: Option<&str>) {
        self.sound = None; // (stops it)
        self.sound = file.map(|f| {
            let tx = self.tx.clone();
            crate::sound::Player::start(f.as_ref(), move |r| _ = tx.send_event(AppEvent::SoundOver(r)))
        });
        self.island.cx.prayer.sounding = self.sound.is_some();
        self.island.touch();
        self.refresh_settings_window();
    }

    fn import_calendar(&mut self, path: &std::path::Path) {
        match calendar::take_file(path) {
            Ok(entry) => self.new_calendar(entry),
            Err(e) => self.announce(t("pick.failed"), &e, "calendar", ""),
        }
    }

    fn new_calendar(&mut self, url: String) {
        if self.settings.calendars.contains(&url) {
            self.announce(t("calendar.known"), t("calendar.known_hint"), "calendar", "");
            self.refresh_calendars();
        } else {
            let mut new = self.settings.clone();
            new.calendars.push(url);
            new.show_meetings = true;
            self.change_settings(new);
            self.announce(t("calendar.added"), t("calendar.added_hint"), "calendar", "");
        }
    }

    /// An event from Ask goes into a calendar of our own.
    fn add_event(&mut self, p: &crate::ask::Plan) {
        let start = p.start.or(p.end).unwrap_or_else(crate::island::unix_now);
        let end = p.end.filter(|e| *e > start).unwrap_or(start + 3600.0);
        match calendar::add_event(&p.title, start, end) {
            Ok(entry) if self.settings.calendars.contains(&entry) => self.refresh_calendars(),
            Ok(entry) => {
                let mut new = self.settings.clone();
                new.calendars.push(entry);
                new.show_meetings = true;
                self.change_settings(new);
            }
            Err(e) => self.announce(t("calendar.bad_file"), &e, "calendar", ""),
        }
    }

    /// The service that answers questions.
    fn provider(&self) -> &'static dyn crate::ask::Provider {
        crate::ask::provider(&self.settings.ask_provider)
    }

    fn set_autostart(&mut self, on: bool) {
        if let Err(e) = sys::set_autostart(on) {
            self.announce(t("error.autostart"), &e, "", "");
        }
        self.autostart = sys::autostart_enabled();
        self.refresh_settings_window();
    }

    // -- a picture of the screen ------------------------------------------

    /// Lay a frozen picture over the screen the pointer is on, to choose from.
    fn capture(&mut self, el: &ActiveEventLoop) {
        if self.select.is_some() {
            return;
        }
        self.island.close();
        if capture::by_desktop() {
            return capture::ask_desktop(self.tx.clone());
        }
        self.freeze(el, false);
    }

    /// ... to take a colour from.
    fn pick_colour(&mut self, el: &ActiveEventLoop) {
        if self.select.is_some() {
            return;
        }
        self.island.close();
        if capture::by_desktop() {
            return capture::ask_colour(self.tx.clone());
        }
        self.freeze(el, true);
    }

    /// The screen the pointer is on.
    fn pointers_screen(&self, el: &ActiveEventLoop) -> Option<platform::screens::Screen> {
        let pointer = platform::cursor_position(self.scale());
        let mut all = platform::screens::all(el);
        // (the main one is the first)
        let at = pointer.and_then(|p| all.iter().position(|s| s.has(p))).unwrap_or(0);
        (at < all.len()).then(|| all.swap_remove(at))
    }

    fn freeze(&mut self, el: &ActiveEventLoop, colour: bool) {
        let pointer = platform::cursor_position(self.scale());
        let Some(mon) = self.pointers_screen(el) else { return };
        let at = Place { x: mon.area.x, y: mon.area.y, w: mon.area.w as u32, h: mon.area.h as u32 };
        // our own pill is not to be on it
        let pill = self.notch().filter(|n| n.shown).map(|n| n.window.clone());
        if let Some(w) = &pill {
            platform::leave_out(w, true);
        }
        let shot = capture::take(at);
        if let Some(w) = &pill {
            platform::leave_out(w, false);
        }
        let made = shot.and_then(|shot| Surface::overlay(el, "creative-island", Some(at)).map(|s| (shot, s)));
        match made {
            Ok((shot, mut s)) => {
                s.scale = mon.scale;
                s.keep_place();
                let (sw, sh) = (at.w as f32 / s.scale as f32, at.h as f32 / s.scale as f32);
                let from = pointer.map_or((0, 0), |(x, y)| (x as i32 - at.x, y as i32 - at.y));
                let scale = s.scale as f32;
                let over = if colour { Over::Colour(Box::new(Loupe::new(shot.image, scale, from))) } else { Over::Area(Box::new(Select::new(shot, scale, from))) };
                self.select = Some((s.id(), over));
                let (window, id) = (s.window.clone(), s.id());
                self.surfaces.insert(id, s);
                self.paint_select(true);
                if let Some(s) = self.surfaces.get_mut(&id) {
                    s.show(true);
                    s.click_areas(&[crate::ui::Rect::new(0.0, 0.0, sw, sh)], false);
                }
                window.set_cursor(winit::window::CursorIcon::Crosshair);
                window.set_cursor_visible(!colour);
                platform::take_keyboard(&window);
            }
            Err(e) => self.announce(t(if colour { "picker.failed" } else { "capture.failed" }), &e, "crop", ""),
        }
    }

    fn paint_select(&mut self, full: bool) {
        let theme = theme::choose(&self.settings.style, &self.settings.theme, self.system_dark);
        let Some((id, sel)) = &mut self.select else { return };
        let Some(s) = self.surfaces.get_mut(id) else { return };
        s.paint(full, &mut self.text, |p, full, _| sel.draw(p, &theme, full));
    }

    fn select_event(&mut self, ev: WindowEvent) {
        let Some((id, sel)) = &mut self.select else { return };
        let (mut done, mut again) = (None, false);
        match ev {
            WindowEvent::RedrawRequested => return self.paint_select(true),
            WindowEvent::ScaleFactorChanged { .. } | WindowEvent::Resized(_) => {
                if let Some(s) = self.surfaces.get(id) {
                    s.keep_place();
                }
                return self.paint_select(true);
            }
            WindowEvent::CursorMoved { position, .. } => again = sel.moved((position.x as i32, position.y as i32)),
            WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Left, .. } => {
                // (it may not have been given the keyboard at first)
                if let Some(s) = self.surfaces.get(id).filter(|s| !platform::has_keyboard(&s.window)) {
                    platform::take_keyboard(&s.window);
                }
                sel.press();
            }
            WindowEvent::MouseInput { state: ElementState::Released, button: MouseButton::Left, .. } => (done, again) = (sel.release(), true),
            WindowEvent::MouseInput { state: ElementState::Released, button: MouseButton::Right, .. } | WindowEvent::CloseRequested => done = Some(Done::Cancel),
            WindowEvent::Touch(t) => {
                again = sel.moved((t.location.x as i32, t.location.y as i32));
                match t.phase {
                    TouchPhase::Started => sel.press(),
                    TouchPhase::Moved => {}
                    TouchPhase::Ended => (done, again) = (sel.release(), true),
                    TouchPhase::Cancelled => done = Some(Done::Cancel),
                }
            }
            WindowEvent::KeyboardInput { event, is_synthetic: false, .. } if event.state == ElementState::Pressed => (done, again) = sel.key(&event.logical_key),
            _ => {}
        }
        if again && done.is_none() {
            self.paint_select(false);
        }
        let Some(done) = done else { return };
        let Some((id, sel)) = self.select.take() else { return };
        if let Some(s) = self.surfaces.remove(&id) {
            platform::release_keyboard(&s.window);
        }
        match (done, sel) {
            (Done::Take(area), Over::Area(sel)) => capture::save(sel.into_image(), area, self.tx.clone()),
            (Done::Colour(c), _) => self.tool_news(News::Colour(Ok(Some(c)))),
            _ => {}
        }
    }

    /// (there the system has no list that can be read)
    #[cfg(unix)]
    fn keep_note(&mut self, n: &crate::notify::Note) {
        let mut all = self.island.cx.notes.clone();
        let id = all.iter().map(|k| k.id).max().unwrap_or(0) + 1;
        all.insert(0, crate::notify::Kept { id, note: n.clone(), time: self.island.cx.time });
        all.truncate(crate::notify::MOST);
        self.island.set_notes(all);
    }

    fn captured(&mut self, p: capture::Picture) {
        let copied = if p.theirs { p.copied } else { self.clipboard.set_picture(&p.image) };
        let keep = if p.draft { (t("capture.save"), After::Save(p.path.clone())) } else { (t("capture.folder"), After::Folder(p.path.clone())) };
        let buttons = vec![
            (t("capture.text"), Action::After(After::Read(p.path.clone()))),
            (keep.0, Action::After(keep.1)),
            (t("capture.edit"), Action::After(After::Edit(p.path.clone()))),
        ];
        let body = t(if p.draft { "capture.drag" } else if copied { "capture.drag_both" } else { "capture.drag_saved" });
        if p.theirs {
            // (Windows' tool says so, too)
            self.island.forget_notes_of(SNIPPER);
            self.shot_at = Some(Instant::now());
        }
        self.island.shot(p.small, p.path, body, buttons, &mut self.text);
    }

    fn after(&mut self, a: After) {
        match a {
            After::Folder(p) => sys::show_in_folder(&p),
            After::Edit(p) => sys::edit_picture(&p),
            #[cfg(windows)]
            After::Save(p) => match capture::theirs::save(&p) {
                Ok(at) => self.announce(t("capture"), &at.file_name().unwrap_or_default().to_string_lossy(), "crop", ""),
                Err(e) => self.announce(t("capture.failed"), &e, "crop", ""),
            },
            #[cfg(unix)]
            After::Save(_) => {}
            After::Read(p) => capture::read_text(p, self.tx.clone()),
            After::Copy(text) => {
                self.clipboard.set(text);
                self.announce(t("clip.copied"), "", "clipboard", "");
            }
            After::Search(text) => sys::open_url(&capture::search_page(&text)),
            After::Translate(text) => sys::open_url(&capture::translate_page(&text)),
            After::Page(url) => sys::open_url(&url),
            After::Update => self.install_update(),
            After::UseCopy(path) => self.use_copy(&path),
        }
    }

    // -- the Settings window ----------------------------------------------

    fn open_settings(&mut self, el: &ActiveEventLoop) {
        if let Some(s) = self.settings_window.as_ref().and_then(|(id, _)| self.surfaces.get(id)) {
            s.window.set_minimized(false);
            s.window.focus_window();
            return;
        }
        match Surface::ordinary(el, t("settings.title"), settings_window::SIZE, settings_window::MIN_SIZE, &self.tx) {
            Ok(s) => {
                self.autostart = sys::autostart_enabled();
                self.settings_window = Some((s.id(), SettingsWindow::new()));
                self.surfaces.insert(s.id(), s);
                self.look_behind(el);
                self.settings_glass = true;
            }
            Err(e) => eprintln!("creative-island: could not open the settings: {e}"),
        }
    }

    fn close_settings(&mut self) {
        if let Some((id, _)) = self.settings_window.take() {
            self.surfaces.remove(&id);
            self.mods = Default::default();
        }
        self.settings_window_changed();
        self.text.forget();
        platform::give_memory_back();
    }

    /// Where the Settings are, as much of them as is on their screen, and that screen (pixels).
    fn settings_at(&self) -> Option<(crate::shell::Area, crate::shell::Area)> {
        let w = &self.surfaces.get(&self.settings_window.as_ref()?.0)?.window;
        let (p, s, m) = (w.inner_position().ok()?, w.inner_size(), w.current_monitor()?);
        let screen = crate::shell::Area { x: m.position().x, y: m.position().y, w: m.size().width as i32, h: m.size().height as i32 };
        let (x, y) = (p.x.max(screen.x), p.y.max(screen.y));
        let (right, low) = ((p.x + s.width as i32).min(screen.x + screen.w), (p.y + s.height as i32).min(screen.y + screen.h));
        (right > x && low > y).then_some((crate::shell::Area { x, y, w: right - x, h: low - y }, screen))
    }

    /// The theme, what is behind them or their place is another one.
    fn settings_looks(&mut self) {
        self.settings_glass = true;
        self.refresh_settings_window();
    }

    /// What is behind them now.
    fn settings_behind(&mut self) {
        let th = theme::choose(&self.settings.style, &self.settings.theme, self.system_dark);
        let glass = self.settings_at().and_then(|(at, _)| {
            let (sheet, (x, y)) = self.backdrop.pane(&th, at)?;
            let p = self.surfaces.get(&self.settings_window.as_ref()?.0)?.window.inner_position().ok()?;
            Some((sheet, (x + at.x - p.x, y + at.y - p.y)))
        });
        if let Some((_, w)) = &mut self.settings_window {
            w.glass = glass;
        }
    }

    /// Something it shows is different now.
    fn refresh_settings_window(&mut self) {
        if let Some((id, w)) = &mut self.settings_window {
            w.dirty = true;
            if let Some(s) = self.surfaces.get(id) {
                s.window.request_redraw();
            }
        }
    }

    /// After every event of the window: draw it, and follow what it waits for.
    fn settings_window_changed(&mut self) {
        let wait = self.settings_window.as_ref().is_some_and(|(_, w)| w.recording());
        if wait != self.keys_wait {
            self.keys_wait = wait;
            if wait {
                if let Some(h) = &mut self.hotkeys {
                    h.apply(&crate::hotkeys::none());
                }
            } else {
                self.apply_shortcuts();
            }
            self.watch_keys();
        }
        // only once the section is open: the key store may ask for a password
        let asks = self.settings_window.as_ref().is_some_and(|(_, w)| w.section() == settings_window::Section::Ask);
        if asks && self.ask_key.as_ref().is_none_or(|(p, _)| *p != self.provider().key()) {
            self.keep_key(None);
        }
        let Some((id, w)) = &self.settings_window else { return };
        let Some(s) = self.surfaces.get(id) else { return };
        if w.dirty {
            s.window.request_redraw();
        }
        s.window.set_ime_allowed(w.caret().is_some());
        if let Some(c) = w.caret() {
            s.window.set_ime_cursor_area(LogicalPosition::new(c.x, c.y), LogicalSize::new(c.w, c.h));
        }
    }

    /// Look for the key of the service, or change it.
    fn keep_key(&mut self, new: Option<String>) {
        let p = self.provider();
        self.ask_key = Some((p.key(), None));
        crate::ask::keep_key(p, new, self.tx.clone());
    }

    fn add_on(&mut self, a: crate::addon::Answer) {
        use crate::addon::Answer;
        match a {
            Answer::Kept(Err(e)) => self.announce(PageId::AddOn.title(), &e, "", ""),
            Answer::Kept(Ok(add_on)) => {
                let same = self.settings.add_on == add_on;
                let add_on_keeps = if same { self.settings.add_on_keeps.clone() } else { Default::default() };
                let mut s = Settings { add_on, add_on_keeps, ..self.settings.clone() };
                if !same {
                    (s.add_on_name, s.add_on_front, s.add_on_saves, s.add_on_repo, s.add_on_tasks) = Default::default();
                }
                self.change_settings(s);
                self.island.cx.addon.again();
            }
            Answer::View { turn, page, view } => {
                let time = crate::island::unix_now();
                let came = self.island.cx.addon.take(time, turn, page, view);
                // (each time would perhaps make something new: that is not for the app to do)
                if let Some(page) = self.island.cx.addon.stopped.take() {
                    let mut s = self.settings.clone();
                    s.add_on_saves.retain(|p| *p != page);
                    self.change_settings(s);
                    self.island.cx.addon.said = t("addon.auto_off").into();
                }
                if let Some((said, bad)) = came {
                    // (its page says so itself)
                    if !page {
                        self.announce(&said, "", if bad { "bell" } else { "check" }, "");
                    }
                }
            }
        }
        self.island.touch();
    }

    fn paint_settings(&mut self) {
        if std::mem::take(&mut self.settings_glass) {
            self.settings_behind();
        }
        let shown = shown(&self.settings, &self.island, &self.key_faults, self.autostart, &self.calendars, self.system_dark, &self.ask_key, self.widgets.rows(), &self.updates.state);
        let Some((id, w)) = &mut self.settings_window else { return };
        let Some(s) = self.surfaces.get_mut(id) else { return };
        self.text.said = s.listened().then(Vec::new);
        s.paint(true, &mut self.text, |p, _, size| {
            w.draw(p, size, &shown, Instant::now());
            (0.0, 0.0, size.0, size.1)
        });
        if let Some(new) = w.new_caption() {
            platform::caption(&s.window, new.map(|c| c.0), new.map_or(self.system_dark == Some(true), |c| c.1));
        }
        if let Some(said) = self.text.said.take() {
            let scale = s.scale as f32;
            s.tell(|| w.tree(&said, scale));
        }
        // once it is on screen: opened from the tray or by a command, it might stay behind
        if std::mem::take(&mut w.fresh) {
            s.window.focus_window();
        }
    }

    fn settings_event(&mut self, ev: WindowEvent) {
        // (elsewhere, something else is behind it)
        if matches!(ev, WindowEvent::Moved(_) | WindowEvent::Resized(_)) && theme::Style::of(&self.settings.style).is_clear() {
            self.settings_looks();
        }
        let now = Instant::now();
        let Some((id, w)) = &mut self.settings_window else { return };
        let Some(s) = self.surfaces.get_mut(id) else { return };
        let scale = s.scale;
        let shown = shown(&self.settings, &self.island, &self.key_faults, self.autostart, &self.calendars, self.system_dark, &self.ask_key, self.widgets.rows(), &self.updates.state);
        let points = |p: PhysicalPosition<f64>| ((p.x / scale) as f32, (p.y / scale) as f32);
        let mut ask = None;
        match ev {
            WindowEvent::RedrawRequested => return self.paint_settings(),
            WindowEvent::CloseRequested => return self.close_settings(),
            WindowEvent::Resized(_) => w.dirty = true,
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                s.scale = scale_factor;
                w.dirty = true;
            }
            WindowEvent::ThemeChanged(t) => return self.desktop_is(platform::is_dark().unwrap_or(t == winit::window::Theme::Dark)),
            WindowEvent::DroppedFile(path) => return self.import_calendar(&path),
            WindowEvent::Focused(false) => w.lost_keyboard(),
            WindowEvent::ModifiersChanged(m) => self.mods = m.state(),
            WindowEvent::CursorMoved { position, .. } => w.moved(Some(points(position)), &mut self.text),
            WindowEvent::CursorLeft { .. } => w.moved(None, &mut self.text),
            WindowEvent::MouseInput { state, button: MouseButton::Left, .. } => match (state, w.pointer()) {
                (ElementState::Pressed, Some((x, y))) => w.press(x, y, self.mods.shift_key(), now, &shown, &mut self.text),
                (ElementState::Pressed, None) => {}
                (ElementState::Released, _) => ask = w.release(&shown),
            },
            WindowEvent::Touch(t) => {
                let (x, y) = points(t.location);
                match t.phase {
                    TouchPhase::Started => w.press(x, y, false, now, &shown, &mut self.text),
                    TouchPhase::Moved => w.moved(Some((x, y)), &mut self.text),
                    TouchPhase::Ended => {
                        ask = w.release(&shown);
                        w.moved(None, &mut self.text);
                    }
                    TouchPhase::Cancelled => w.moved(None, &mut self.text),
                }
            }
            WindowEvent::MouseWheel { delta, .. } => w.wheel(match delta {
                MouseScrollDelta::LineDelta(_, y) => -y * 48.0,
                MouseScrollDelta::PixelDelta(p) => -(p.y / scale) as f32,
            }),
            // (Windows tells only that Print Screen was let go)
            WindowEvent::KeyboardInput { event, is_synthetic: false, .. }
                if event.state == ElementState::Pressed || cfg!(windows) && w.recording() && event.physical_key == winit::keyboard::PhysicalKey::Code(winit::keyboard::KeyCode::PrintScreen) =>
            {
                let key = if w.recording() { event.logical_key.clone() } else { latin_with(&event, self.mods) };
                ask = w.key(&key, event.physical_key, event.text.as_deref(), self.mods, &shown, &mut self.clipboard, &mut self.text);
            }
            WindowEvent::Ime(Ime::Preedit(t, _)) => w.input_method(&t, false, &mut self.text),
            WindowEvent::Ime(Ime::Commit(t)) => w.input_method(&t, true, &mut self.text),
            _ => return,
        }
        self.settings_ask(ask);
    }

    fn settings_ask(&mut self, ask: Option<Ask>) {
        match ask {
            Some(Ask::Save(new)) => self.change_settings(*new),
            Some(Ask::Autostart(on)) => self.set_autostart(on),
            Some(Ask::TogglePin) => {
                self.island.toggle_pin();
                self.refresh_settings_window();
            }
            Some(Ask::AddCalendar(text)) => {
                if self.add_calendar(&text) {
                    if let Some((_, w)) = &mut self.settings_window {
                        w.link_added(&mut self.text);
                    }
                }
            }
            Some(Ask::ImportCalendar) => crate::pick::start(crate::pick::What::Calendar, self.tx.clone()),
            Some(Ask::ForgetSearches) => self.forget_searches(),
            Some(Ask::IconFolder) => {
                let folder = dock::icon_folder();
                match std::fs::create_dir_all(&folder) {
                    Ok(()) => sys::open_file(&folder),
                    Err(e) => self.announce(t("drop.not_opened"), &e.to_string(), "info", ""),
                }
                self.change_settings(Settings { dock_icons: "folder".into(), ..self.settings.clone() });
            }
            Some(Ask::ChooseSound) => crate::pick::start(crate::pick::What::Sound, self.tx.clone()),
            Some(Ask::TrySound) => {
                let file = self.settings.prayer_file().filter(|_| self.sound.is_none()).map(str::to_string);
                self.play(file.as_deref());
            }
            Some(Ask::Widget(a)) => self.ask_widgets(a),
            // (as a command: it needs the event loop, for a new window)
            Some(Ask::Open(c)) => _ = self.tx.send_event(AppEvent::Command(c)),
            Some(Ask::ReadCalendars) => self.refresh_calendars(),
            Some(Ask::OpenFile) => {
                if !settings::path().exists() {
                    self.save();
                }
                sys::open_text_file(&settings::path());
            }
            Some(Ask::OpenUrl(url)) => sys::open_url(&url),
            Some(Ask::LookForUpdate) => self.look_for_updates(),
            Some(Ask::Update) => self.install_update(),
            Some(Ask::PasteKey) => match self.clipboard.get().as_deref().and_then(crate::ask::looks_like_key) {
                Some(key) => self.keep_key(Some(key)),
                None => self.announce(t("ask.key_not"), "", "clipboard", ""),
            },
            Some(Ask::PasteAddOn) => match self.clipboard.get().as_deref().and_then(crate::addon::read_link) {
                Some(link) => crate::addon::keep(Some(link), self.tx.clone()),
                None => self.announce(t("addon.not_link"), "", "clipboard", ""),
            },
            Some(Ask::RemoveAddOn) => crate::addon::keep(None, self.tx.clone()),
            Some(Ask::RemoveKey) => self.keep_key(Some(String::new())),
            None => {}
        }
        self.settings_window_changed();
    }

    /// A screen reader looks at one of our windows, asks for something there, or is gone.
    fn access(&mut self, e: accesskit_winit::Event) {
        use accesskit_winit::WindowEvent::{AccessibilityDeactivated, ActionRequested, InitialTreeRequested};
        let notch = Some(e.window_id) == self.notch;
        if self.is_dock(e.window_id) {
            return self.dock_access(e);
        }
        if self.is_widget(e.window_id) {
            return self.widget_access(e);
        }
        let Some(s) = self.surfaces.get_mut(&e.window_id) else { return };
        match e.window_event {
            InitialTreeRequested => {
                s.listen(true);
                // (what is on it comes with the next picture)
                s.tell(|| crate::ui::access::nothing(if notch { "creative-island" } else { t("settings.title") }));
                if notch {
                    self.island.listened = true;
                    self.island.touch();
                } else {
                    self.refresh_settings_window();
                }
            }
            AccessibilityDeactivated => {
                s.listen(false);
                if notch {
                    self.island.listened = false;
                }
            }
            ActionRequested(r) => {
                let Some(wish) = crate::ui::access::Wish::of(&r) else { return };
                if notch {
                    let what = self.island.wish(r.target_node.0, wish, &mut self.text);
                    return self.outcome(what);
                }
                let shown = shown(&self.settings, &self.island, &self.key_faults, self.autostart, &self.calendars, self.system_dark, &self.ask_key, self.widgets.rows(), &self.updates.state);
                let ask = self.settings_window.as_mut().and_then(|(_, w)| w.wish(r.target_node.0, wish, &shown, &mut self.text));
                self.settings_ask(ask);
            }
        }
    }

    fn desktop_is(&mut self, dark: bool) {
        self.system_dark = Some(dark);
        self.widgets.all_dirty();
        self.island.set_theme(theme::choose(&self.settings.style, &self.settings.theme, self.system_dark));
        self.windows_again();
        self.refresh_settings_window();
    }

    /// Take the keyboard when a field needs it and hand it back afterwards.
    fn follow_keyboard(&mut self, now: Instant) {
        let Some((w, shown, s)) = self.notch().map(|n| (n.window.clone(), n.shown, n.scale)) else { return };
        if self.maybe_lost.is_some_and(|t| now >= t) {
            self.maybe_lost = None;
            if self.keyboard && !platform::has_keyboard(&w) {
                self.keyboard = false;
                platform::release_keyboard(&w); // only forgets who had it: we don't have it
                self.island.lost_keyboard();
            }
        }
        let want = shown && self.island.wants_keyboard();
        let writes = want && self.island.types();
        if writes != self.input_method {
            self.input_method = writes;
            w.set_ime_allowed(writes);
        }
        if want != self.keyboard {
            self.keyboard = want;
            if want {
                platform::take_keyboard(&w);
                self.maybe_lost = Some(now + FOCUS_SETTLES);
            } else {
                platform::release_keyboard(&w);
            }
        }
        if let Some((x, y, cw, ch)) = self.island.caret().filter(|_| want) {
            let at = PhysicalPosition::new(x as f64 * s, y as f64 * s);
            w.set_ime_cursor_area(at, PhysicalSize::new(cw as f64 * s, ch as f64 * s));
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

    fn command(&mut self, c: Command, el: &ActiveEventLoop) {
        match c {
            Command::Timer(s) => self.island.start_timer(s),
            Command::CancelTimer => self.island.cancel_timer(),
            Command::PauseTimer => self.island.pause_timer(),
            Command::Pomodoro => self.island.start_pomodoro(),
            Command::PomodoroSkip => self.island.skip_phase(),
            Command::Level { kind, value } => self.island.level(&kind, value, false),
            Command::Announce { title, body, icon, colour } => self.announce(&title, &body, &icon, &colour),
            Command::OpenSettings => self.open_settings(el),
            Command::Ask => self.island.toggle_ask(),
            Command::Capture => self.capture(el),
            Command::Notifications => {
                self.island.toggle_notes();
                self.island.take_keys();
            }
            Command::Standby => self.toggle_standby(el),
            Command::Teleprompter => self.toggle_teleprompter(el),
            Command::Search => self.toggle_search(el),
            Command::Clipboard => self.toggle_clips(el),
            Command::Stage => self.change_settings(Settings { stage: !self.settings.stage, ..self.settings.clone() }),
            Command::TogglePin => {
                self.island.toggle_pin();
                self.refresh_settings_window();
            }
            Command::Quit => self.quit = true,
            Command::LookForCopies => self.look_for_copies(),
        }
    }

    fn menu(&mut self, i: Item, el: &ActiveEventLoop) {
        if let Some(t) = &mut self.tray {
            t.clicked();
        }
        let media = |cmd| Some(Outcome::Media(cmd));
        match i {
            Item::Open => self.island.show(),
            Item::Previous => self.outcome(media(MediaCmd::Previous)),
            Item::Play => self.outcome(media(MediaCmd::PlayPause)),
            Item::Next => self.outcome(media(MediaCmd::Next)),
            Item::Settings => self.command(Command::OpenSettings, el),
            Item::Finance => self.island.open_on(PageId::Finance),
            Item::Pomodoro if self.island.cx.timer.pomodoro().is_some() => self.island.cancel_timer(),
            Item::Pomodoro => self.island.start_pomodoro(),
            Item::Pin => self.command(Command::TogglePin, el),
            Item::Dock => self.change_settings(Settings { dock: !self.settings.dock, ..self.settings.clone() }),
            Item::Widgets => self.change_settings(Settings { widgets: !self.settings.widgets, ..self.settings.clone() }),
            Item::TopBar => self.toggle_topbar(),
            Item::Stage => self.command(Command::Stage, el),
            Item::Standby => self.command(Command::Standby, el),
            Item::Teleprompter => self.command(Command::Teleprompter, el),
            Item::Quit => self.quit = true,
        }
    }

    /// How things stand, for the menu.
    fn sync_tray(&mut self) {
        let Some(t) = &mut self.tray else { return };
        t.sync(tray::Now {
            finance: self.island.cx.pages.contains(&PageId::Finance),
            pomodoro: self.island.cx.timer.pomodoro().is_some(),
            pinned: self.island.pinned(),
            dock: self.settings.dock,
            widgets: self.settings.widgets,
            stage: self.settings.stage,
            topbar: self.settings.topbar,
            teleprompter: self.teleprompter.is_some(),
            ..tray::Now::with(self.media.as_ref())
        });
    }

    fn refresh_calendars(&self) {
        if let Some(c) = &self.cal_tx {
            let _ = c.send(calendar::Ask::Links(self.settings.calendars.clone()));
        }
    }

    /// Once a second: the settings file, full-screen programs, the screen layout, the battery.
    fn slow(&mut self, el: &ActiveEventLoop) {
        (self.island.cx.calm, self.island.cx.frugal) = (!platform::animates(), platform::saves_power());
        if self.slow_count % BATTERY_EVERY == 0 {
            self.island.set_battery(sysinfo::battery());
        }
        self.slow_count = self.slow_count.wrapping_add(1);
        // (that costs nothing on Windows; elsewhere it is another program that has to be asked)
        if cfg!(windows) && crate::clock::look() {
            self.widgets.all_dirty();
            self.dock_modules_again();
            self.island.touch();
            self.windows_again();
            self.refresh_settings_window();
        }
        self.run_updates();
        self.look_behind(el);
        if self.slow_count == WARMS {
            self.prepare_search();
        }
        if self.slow_count == WARMS && self.island.warm_control() {
            self.ask_control(control::Ask::Look);
            if let Some(a) = self.island.cx.control.sound.first(Instant::now()) {
                self.ask_near(control::Near::Sound(a));
            }
        }
        // (later, if it can't be seen now)
        if self.settings.show_battery && self.standby.is_none() && self.island.can_warn() {
            if let Some(c) = self.warnings.update(&self.island.cx.control.charges, self.settings.battery_low) {
                self.island.runs_low(c);
            }
        }
        // (something of the system's is hidden: never without it)
        if self.dock.is_some() || self.notify.is_some() || self.settings.show_keys && platform::hides_popup() {
            let _ = platform::guard::ensure();
        }
        self.keep_widgets(false);
        for w in self.island.cx.keep() {
            eprintln!("creative-island: {w}");
        }
        let m = settings::modified();
        if m != self.settings_mtime {
            self.settings_mtime = m;
            let (s, err) = Settings::load();
            match err {
                Some(e) => self.announce(t("error.settings_file"), &e, "", ""),
                None => {
                    let old = std::mem::replace(&mut self.settings, s);
                    self.apply_settings(Some(&old));
                }
            }
        }
        // files come and go while the shelf is in sight
        if self.island.shows(crate::pages::PageId::Shelf) && self.island.cx.shelf.look(Instant::now()) {
            self.island.touch();
        }
        if self.settings.hide_in_fullscreen && self.standby.is_none() {
            let own = self.notch().map(|n| n.window.clone());
            self.filled = platform::fullscreen_app(own.as_deref());
            // (a film on another screen leaves the notch alone)
            let fs = self.filled && self.notch_on.is_none_or(|on| platform::fullscreen_on(own.as_deref(), on));
            if fs != self.island.fullscreen {
                self.island.fullscreen = fs;
                self.island.touch();
            }
        }
        if self.slow_count % 5 == 0 {
            self.place(el);
        }
        self.surfaces.values_mut().for_each(|s| s.hide_late());
    }

    /// Where the pointer is.
    /// Returns whether the pointer is near the window (then look again soon).
    fn poll_pointer(&mut self, now: Instant) -> bool {
        let Some((pos, scale)) = self.notch().map(|n| (n.pos, n.scale)) else { return false };
        let at = platform::cursor_position(scale);
        if at != self.pointer_rests.map(|(p, _)| p) {
            self.pointer_rests = at.map(|p| (p, now));
        }
        let rests = self.pointer_rests.is_some_and(|(_, t)| now >= t + POINTER_RESTS);
        let local = at
            .map(|(x, y)| (((x - pos.0) / scale) as f32, ((y - pos.1) / scale) as f32));
        let win = self.island.win;
        let inside_window = local.filter(|(x, y)| (0.0..win.0).contains(x) && (0.0..win.1).contains(y));
        self.island.set_pointer(inside_window, now);
        self.island.look_toward(local);
        // (a window is about to be put away with its button)
        let button = at.is_some_and(|(x, y)| platform::genie::pointer_at(x as i32, y as i32));
        !rests && (local.is_some_and(|(x, y)| self.island.near(x, y)) || at.is_some_and(|p| self.at_buttons(p)) || button)
    }

    /// Paint and show the pill; `full`: send the whole window (it was just shown or exposed).
    fn render(&mut self, full: bool) {
        let Some(n) = self.notch.and_then(|id| self.surfaces.get_mut(&id)) else { return };
        let island = &mut self.island;
        island.stands_at((n.pos.0 as i32, n.pos.1 as i32));
        let took = n.paint(full, &mut self.text, |p, full, size| {
            island.win = size;
            island.draw(p, full)
        });
        if n.listened() {
            if let Some(tree) = island.tree(n.scale as f32) {
                n.tell(|| tree);
            }
        }
        if let Some(took) = took {
            self.count_frame(took);
        }
    }

    /// Go before other programs while the pill moves or something on it glides, and only then.
    fn hurry(&mut self, moves: bool, glides: bool) {
        let much = if moves { platform::Haste::Full } else if glides { platform::Haste::Some } else { platform::Haste::None };
        if std::mem::replace(&mut self.haste, much) != much {
            platform::hurry(much);
        }
    }

    fn count_frame(&mut self, took: crate::surface::Took) {
        if let Some(st) = &mut self.stats {
            st.renders += 1;
            let (ms, drawn) = (took.all, took.drawing);
            st.render_ms += ms;
            st.draw_worst_ms = st.draw_worst_ms.max(drawn);
            st.draw_ms += drawn;
            st.draw_late += (drawn > 8.0) as u32;
            st.worst_ms = st.worst_ms.max(ms);
            st.late += (ms > 8.0) as u32;
        }
    }

    fn click(&mut self, x: f32, y: f32, touch: bool) {
        let what = self.island.click(x, y, touch);
        self.outcome(what);
    }

    fn ask_control(&mut self, ask: control::Ask) {
        let tx = self.control_tx.get_or_insert_with(|| control::start(self.tx.clone()));
        let _ = tx.send(ask);
    }

    fn ask_near(&mut self, ask: control::Near) {
        match ask {
            control::Near::Wifi(a) => _ = self.wifi_tx.get_or_insert_with(|| control::wifi::start(self.tx.clone())).send(a),
            control::Near::Bluetooth(a) => _ = self.bluetooth_tx.get_or_insert_with(|| control::bluetooth::start(self.tx.clone())).send(a),
            control::Near::Sound(a) => _ = self.sound_tx.get_or_insert_with(|| control::sound::start(self.tx.clone())).send(a),
        }
    }

    fn outcome(&mut self, what: Option<Outcome>) {
        match what {
            Some(Outcome::Media(c)) => {
                if let Some(m) = &self.media_tx {
                    let _ = m.send(c);
                }
            }
            Some(Outcome::Volume(v)) => {
                if let Some(tx) = &self.volume_tx {
                    let _ = tx.send(v);
                }
            }
            Some(Outcome::TaskManager) => self.task_manager(),
            Some(Outcome::Control(d)) => self.ask_control(control::Ask::Do(d)),
            Some(Outcome::Near(n)) => self.ask_near(n),
            Some(Outcome::Panel(p)) => sys::open_panel(p),
            Some(Outcome::OpenUrl(u)) => sys::open_url(&u),
            Some(Outcome::PomodoroFocus(m)) => {
                let new = Settings { pomodoro_focus: m, ..self.settings.clone() };
                self.change_settings(new);
            }
            Some(Outcome::WaterReminders(on)) => {
                let new = Settings { water_reminders: on, ..self.settings.clone() };
                self.change_settings(new);
            }
            Some(Outcome::Settings(s)) => self.show_section = Some(s),
            Some(Outcome::Pick(what)) => crate::pick::start(what, self.tx.clone()),
            Some(Outcome::Work(on)) => {
                let home_layout = if on { "work" } else { "daily" }.into();
                self.change_settings(Settings { home_layout, ..self.settings.clone() });
            }
            Some(Outcome::Home(work, all)) => {
                let mut new = self.settings.clone();
                *(if work { &mut new.home_work } else { &mut new.home_daily }) = all;
                self.change_settings(new);
            }
            Some(Outcome::Tiles(control_tiles)) => self.change_settings(Settings { control_tiles, ..self.settings.clone() }),
            Some(Outcome::Silence) => self.play(None),
            Some(Outcome::AllowAlways(a)) => {
                let mut s = self.settings.clone();
                s.agent_always.push(a);
                self.change_settings(s);
            }
            Some(Outcome::Notifications(on)) => self.change_settings(Settings { show_notifications: on, ..self.settings.clone() }),
            Some(Outcome::OpenApp(id)) => crate::apps::open_id(&id),
            Some(Outcome::Quiet(mut all)) => {
                all.retain(|_, t| *t == 0.0 || *t > self.island.cx.time);
                self.change_settings(Settings { notifications_quiet: all, ..self.settings.clone() });
            }
            Some(Outcome::NotesGone(ids, open)) => {
                #[cfg(windows)]
                if let Some(n) = &self.notify {
                    n.clear(ids);
                }
                #[cfg(unix)]
                drop(ids); // (they were only here)
                if let Some(id) = open {
                    self.island.close();
                    crate::apps::open_id(&id);
                }
            }
            // (as a command: it needs the event loop, for a new window)
            Some(Outcome::Capture) => _ = self.tx.send_event(AppEvent::Command(Command::Capture)),
            Some(Outcome::After(a)) => self.after(a),
            Some(Outcome::MirrorAgain) => self.camera = None,
            Some(Outcome::Start(app)) => {
                if let Err(e) = crate::apps::open(&app) {
                    self.announce(&app.name, &e, "", "");
                }
            }
            Some(Outcome::Copy(text)) => self.clipboard.set(text),
            Some(Outcome::CopyPicture(p)) => self.clipboard.set_png(&p.png),
            Some(Outcome::OpenPath(p)) => sys::open_file(&p),
            Some(Outcome::DragOut(paths)) => {
                if let Some(w) = self.notch().map(|n| n.window.clone()) {
                    platform::drag_out(&w, paths);
                    // (there it is over by now, and the button's release went to the other program)
                    if cfg!(windows) {
                        self.island.release(false);
                    }
                }
            }
            Some(Outcome::ClipboardHistory(on)) => self.change_settings(Settings { clipboard_history: on, ..self.settings.clone() }),
            Some(Outcome::Transfer) => {
                let tx = self.tx.clone();
                let tell = move || _ = tx.send_event(AppEvent::Transfer);
                self.island.cx.transfer = Some(crate::transfer::Session::start(crate::transfer::downloads(), tell));
                self.island.touch();
            }
            Some(Outcome::Listen) => crate::speech::listen(self.tx.clone()),
            Some(Outcome::AddEvent(p)) => self.add_event(&p),
            Some(Outcome::AddOnKeeps(id, value)) => {
                let mut s = self.settings.clone();
                s.add_on_keeps.insert(id, value);
                self.change_settings(s);
            }
            Some(Outcome::AddOnTasks(add_on_tasks)) => {
                self.change_settings(Settings { add_on_tasks, ..self.settings.clone() });
                self.island.open_on(PageId::AddOn);
            }
            Some(Outcome::AddOnFront(add_on_front)) => self.change_settings(Settings { add_on_front, ..self.settings.clone() }),
            Some(Outcome::Say(e)) => self.announce(&e, "", "", ""),
            Some(Outcome::GoTo(_) | Outcome::Back) | None => {} // (the island did it)
        }
    }

    fn notch_event(&mut self, ev: WindowEvent) {
        match ev {
            WindowEvent::RedrawRequested => {
                if let Some(st) = &mut self.stats {
                    st.exposes += 1;
                }
                self.render(true)
            }
            WindowEvent::CursorMoved { position, .. } => {
                let (x, y) = ((position.x / self.scale()) as f32, (position.y / self.scale()) as f32);
                self.cursor = Some((x, y));
                let what = self.island.pull(x, y, &mut self.text);
                self.outcome(what);
            }
            WindowEvent::CursorLeft { .. } => self.cursor = None,
            WindowEvent::MouseInput { state: ElementState::Released, button: MouseButton::Left, .. } => {
                let (held, what) = self.island.release(true);
                self.outcome(what);
                if held {
                    return; // it held a slider
                }
                if let Some((x, y)) = self.cursor {
                    self.click(x, y, false);
                }
            }
            WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Left, .. } => {
                if let Some((x, y)) = self.cursor {
                    let what = self.island.press(x, y, self.mods.shift_key(), &mut self.text);
                    self.outcome(what);
                }
            }
            WindowEvent::HoveredFile(_) => self.island.files_above(true),
            WindowEvent::HoveredFileCancelled => self.island.files_above(false),
            WindowEvent::DroppedFile(path) => self.island.drop_file(&path),
            WindowEvent::ModifiersChanged(m) => self.mods = m.state(),
            WindowEvent::Focused(false) if self.keyboard => {
                // a shortcut also takes it for a moment: look again shortly
                self.maybe_lost = Some(Instant::now() + FOCUS_SETTLES);
            }
            WindowEvent::KeyboardInput { event, is_synthetic: false, .. } if event.state == ElementState::Pressed && self.keyboard => {
                // (a button is pressed once, however long the key is down)
                if event.repeat && matches!(event.logical_key, Key::Named(NamedKey::Enter | NamedKey::Space)) && !self.island.types() {
                    return;
                }
                let key = latin_with(&event, self.mods);
                let what = self.island.key(&key, event.text.as_deref(), self.mods, &mut self.clipboard, &mut self.text);
                self.outcome(what);
            }
            WindowEvent::Ime(i) if self.keyboard => match i {
                Ime::Preedit(t, _) => self.island.input_method(&t, false, &mut self.text),
                Ime::Commit(t) => self.island.input_method(&t, true, &mut self.text),
                Ime::Enabled | Ime::Disabled => {}
            },
            WindowEvent::MouseWheel { delta, .. } => {
                let (x, y) = match delta {
                    MouseScrollDelta::LineDelta(x, y) => (x, y),
                    MouseScrollDelta::PixelDelta(p) => {
                        let one = self.scale() as f32 * 40.0;
                        (p.x as f32 / one, p.y as f32 / one)
                    }
                };
                // down and right are forward; to the side turns the page, if nothing under the pointer takes that
                if x.abs() > y.abs() { if !self.island.pan(x * 40.0, Instant::now()) { self.island.wheel(-x, Instant::now()) } } else { self.island.roll(-y, Instant::now()) }
            }
            WindowEvent::Touch(t) => {
                let (x, y) = ((t.location.x / self.scale()) as f32, (t.location.y / self.scale()) as f32);
                let what = match t.phase {
                    TouchPhase::Started => self.island.finger_down(t.id, (x, y), &mut self.text),
                    TouchPhase::Moved => self.island.finger_moves(t.id, (x, y), &mut self.text),
                    TouchPhase::Ended => self.island.finger_up(t.id, (x, y)),
                    TouchPhase::Cancelled => {
                        self.island.finger_off(t.id);
                        None
                    }
                };
                self.outcome(what);
            }
            WindowEvent::Resized(_) => {
                if let Some(n) = self.notch() {
                    if n.as_painted() {
                        return;
                    }
                    n.click_areas_again();
                    if n.shown {
                        self.render(true);
                    }
                }
                self.island.touch();
            }
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                let size = self.size();
                if let Some(n) = self.notch_mut() {
                    n.scale = scale_factor * size;
                }
                self.island.touch();
            }
            WindowEvent::ThemeChanged(t) => self.desktop_is(platform::is_dark().unwrap_or(t == winit::window::Theme::Dark)),
            WindowEvent::Moved(p) => {
                if let Some(n) = self.notch_mut() {
                    n.pos = (p.x as f64, p.y as f64);
                }
            }
            _ => {}
        }
    }
}

impl ApplicationHandler<AppEvent> for App {
    fn new_events(&mut self, el: &ActiveEventLoop, cause: StartCause) {
        if cause == StartCause::Init && self.notch.is_none() {
            self.start(el);
        }
    }

    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.notch.is_none() {
            self.start(el);
        }
    }

    fn window_event(&mut self, _el: &ActiveEventLoop, id: WindowId, ev: WindowEvent) {
        self.told = true;
        // (also of a window that is gone already: it was closed with Alt+F4, and Alt is let go later)
        match &ev {
            WindowEvent::ModifiersChanged(m) => self.mods = m.state(),
            WindowEvent::Focused(false) => self.mods = Default::default(),
            _ => {}
        }
        if let Some(s) = self.surfaces.get_mut(&id) {
            s.heard(&ev);
        }
        if Some(id) == self.notch {
            self.notch_event(ev);
        } else if self.settings_window.as_ref().is_some_and(|(w, _)| *w == id) {
            self.settings_event(ev);
        } else if self.select.as_ref().is_some_and(|(w, _)| *w == id) {
            self.select_event(ev);
        } else if self.is_note(id) {
            self.note_event(ev);
        } else if self.is_dock(id) {
            self.dock_event(id, ev);
        } else if self.is_widget(id) {
            self.widget_event(id, ev);
        } else if self.is_clips(id) {
            self.clips_event(ev);
        } else if self.is_search(id) {
            self.search_event(ev);
        } else if self.is_topbar(id) {
            self.topbar_event(id, ev);
        } else if self.is_stage(id) {
            self.stage_event(ev);
        } else if self.standby_is(id) {
            self.standby_event(ev);
        } else if self.is_teleprompter(id) {
            self.teleprompter_event(ev);
        }
    }

    fn user_event(&mut self, el: &ActiveEventLoop, ev: AppEvent) {
        self.told = true;
        match ev {
            AppEvent::Update(n) => self.update_news(n),
            AppEvent::Lyrics(a) => {
                self.island.cx.lyrics.answer(a);
                self.island.touch();
            }
            AppEvent::Ask(r) => {
                if self.island.cx.talk.take(r) {
                    self.island.touch();
                }
            }
            AppEvent::AskKey(provider, kept) => {
                if let Err(e) = &kept {
                    self.announce(t("ask"), e, "", "");
                }
                self.ask_key = Some((provider, Some(kept)));
                self.refresh_settings_window();
            }
            AppEvent::AddOn(a) => self.add_on(a),
            AppEvent::Copied(text) => {
                if self.island.cx.clips.on {
                    self.island.cx.clips.add(text);
                    self.clips_changed();
                }
            }
            AppEvent::CopiedPicture(p) => {
                if self.island.cx.clips.on {
                    self.island.cx.clips.add_picture(p);
                    self.clips_changed();
                }
            }
            AppEvent::KeptPicture(p) => {
                self.island.cx.clips.picture_is(p);
                self.clips_changed();
            }
            AppEvent::Heard(said) => {
                self.island.heard(said.as_deref().unwrap_or_default(), &mut self.text);
                if let Err(e) = said {
                    self.announce(&e, "", "mic", "");
                }
            }
            AppEvent::Transfer => self.island.touch(),
            AppEvent::Media(m) => {
                self.media = m;
                if self.settings.show_media {
                    self.island.set_media(self.media.clone());
                }
            }
            AppEvent::Volume { level, muted, changed } => {
                self.island.volume(level, muted, changed && self.settings.show_volume);
                if changed && self.settings.show_volume {
                    platform::hide_level_popup();
                }
            }
            AppEvent::Brightness(level) => {
                self.island.brightness(level, self.settings.show_brightness);
                if self.settings.show_brightness {
                    platform::hide_level_popup();
                }
            }
            AppEvent::Control(state, error) => {
                self.island.control(state);
                if let Some(e) = error {
                    self.announce(t("control.failed"), &e, "", "");
                }
            }
            AppEvent::Wifi(n) => {
                if let Some(e) = self.island.wifi(n) {
                    self.announce(t("control.failed"), &e, "wifi", "");
                }
            }
            AppEvent::Bluetooth(n) => {
                if let Some(e) = self.island.bluetooth(n) {
                    self.announce(t("control.failed"), &e, "bluetooth", "");
                }
            }
            AppEvent::Mirror => {
                if let Some(v) = self.camera.as_ref().and_then(|(_, c)| c.take()) {
                    self.island.mirror(v);
                }
            }
            AppEvent::Shell(s) => {
                self.stage_shell_is(&s);
                self.topbar_shell_is(&s);
                self.shell_is(s);
            }
            AppEvent::Flies(f) => {
                self.widgets.is_uncovered();
                self.surfaces.values_mut().for_each(|s| s.hide_late());
                self.flies(f);
            }
            AppEvent::Pinned(all) => {
                self.island.cx.pins = all.clone();
                self.pinned_are(all);
            }
            AppEvent::Background(all) => self.background_is(all),
            AppEvent::Apps(all) => self.apps_are(all),
            AppEvent::Jumps(key, all) => self.jumps_are(&key, all),
            AppEvent::Binned(b) => {
                if let Some((file, why)) = b.left.first() {
                    let name = file.file_name().unwrap_or(file.as_os_str()).to_string_lossy();
                    self.announce(t("drop.not_binned"), &format!("{name}{}: {why}", if b.left.len() > 1 { format!(" (+{})", b.left.len() - 1) } else { String::new() }), "info", "");
                }
            }
            AppEvent::RecentFiles(all) => self.search_recent_are(all),
            AppEvent::Names(all) => self.names_are(all),
            AppEvent::OpenWindows(all) => self.open_windows_are(all),
            AppEvent::Files(n, all, inside) => self.files_are(n, all, inside),
            AppEvent::Peek(file, p) => self.search_peek_is(&file, *p),
            AppEvent::Removable(key, found) => self.search_removable_is(&key, found),
            AppEvent::Removed(name, went) => {
                let key = if went.is_ok() { "search.removed" } else { "search.not_removed" };
                self.announce(&crate::i18n::tf(key, &[("name", &name)]), &went.err().unwrap_or_default(), "info", "");
            }
            AppEvent::IconIs(key, icon) => self.icon_is(key, icon),
            AppEvent::Failed(why) => self.announce(t("control.failed"), &why, "info", ""),
            AppEvent::NotOpened(why) => self.announce(t("drop.not_opened"), &why, "info", ""),
            AppEvent::Glazed(at, b, key, g) => self.glazed(at, b, key, g),
            AppEvent::Behind(part, live, b) => {
                // (the widgets lie on the wallpaper, below every window)
                if !live {
                    self.widgets.behind_is(part, &b);
                }
                self.backdrop_is(part, live, &b);
                self.behind_is(part, b);
            }
            AppEvent::Tool(n) => self.tool_news(n),
            AppEvent::Photo(Ok(p)) => self.widgets.photo_chosen(&p),
            AppEvent::Photo(Err(e)) => self.announce(t("pick.failed"), &e, "", ""),
            AppEvent::PhotoRead(path, size, p) => self.widgets.photo_is(&path, size, &p),
            AppEvent::Thumb(id, p) => {
                self.stage_thumb_is(id, &p);
                self.thumb_is(id, p);
            }
            AppEvent::Dressed(style, all) => self.dressed_are(style, all),
            AppEvent::Captured(Ok(p)) => self.captured(p),
            AppEvent::Captured(Err(e)) => self.announce(t("capture.failed"), &e, "crop", ""),
            AppEvent::TextRead(Ok(text)) if text.is_empty() => self.announce(t("capture.no_text"), "", "crop", ""),
            AppEvent::TextRead(Ok(text)) => {
                let buttons = vec![
                    (t("capture.search"), Action::After(After::Search(text.clone()))),
                    (t("capture.translate"), Action::After(After::Translate(text.clone()))),
                    (t("ask.copy"), Action::After(After::Copy(text.clone()))),
                ];
                self.island.result((Icon::Translate, None), t("capture.text_title"), &text, buttons, &mut self.text);
            }
            AppEvent::TextRead(Err(e)) => self.announce(t("capture.no_text"), &e, "crop", ""),
            // (one may still be on its way when they are turned off)
            AppEvent::Notify(_) if !self.settings.show_notifications => {}
            AppEvent::Notes(_) if !self.settings.show_notifications => {}
            AppEvent::Notes(all) => {
                let readable = all.is_some();
                let all = all.into_iter().flatten().map(|k| if self.settings.notification_text { k } else { crate::notify::Kept { note: k.note.without_text(), ..k } }).collect();
                self.island.set_notes(all);
                // (as long as Windows lets us read them its own list is not needed)
                if std::mem::replace(&mut self.notes_readable, readable) != readable {
                    self.watch_keys();
                }
            }
            // (it says that a picture was taken, which the pill has just shown)
            AppEvent::Notify(Ok(n)) if n.open.as_ref().is_some_and(|o| o.starts_with(SNIPPER)) && self.shot_at.is_some_and(|t| t.elapsed() < Duration::from_secs(6)) => {}
            AppEvent::Notify(Ok(n)) => {
                let n = if self.settings.notification_text { n } else { n.without_text() };
                #[cfg(unix)]
                self.keep_note(&n);
                // (it is listed all the same)
                if self.settings.notifications_quiet.get(&n.app).is_none_or(|t| *t != 0.0 && *t <= self.island.cx.time) {
                    self.island.notify(n, &mut self.text);
                }
            }
            AppEvent::Notify(Err(e)) => self.announce(t("control.notifications"), &e, "bell", ""),
            AppEvent::Sound(n) => {
                if let Some(e) = self.island.sound(n) {
                    self.announce(t("control.failed"), &e, "volume", "");
                }
            }
            AppEvent::Agent(h) => {
                let on = *self.settings.agent(h.tool);
                if on && self.island.agent(h, &mut self.text) && self.settings.agent_sound {
                    sys::chime();
                }
            }
            AppEvent::Accessories(all) => self.island.charges(all),
            AppEvent::Sensors(all) => {
                if self.settings.show_sensors {
                    self.island.sensors(all, &mut self.text);
                }
            }
            AppEvent::Battery(r) => {
                self.island.set_battery(sysinfo::battery()); // the ring in the header, too
                let alert = self.battery.update(r, self.settings.battery_low);
                if let Some(a) = alert.filter(|_| self.settings.show_battery) {
                    self.island.battery(a, r);
                }
            }
            AppEvent::Meetings(m) => {
                self.meetings = m;
                if self.settings.show_meetings {
                    self.island.cx.meetings = self.meetings.clone();
                    self.island.touch();
                }
            }
            AppEvent::Month(m, events) => {
                let v = &mut self.island.cx.calendar;
                if self.settings.show_meetings {
                    (v.loaded, v.events) = (Some(m), events);
                    self.island.touch();
                }
            }
            AppEvent::Online(a) => {
                self.island.cx.answer(a);
                self.search_again();
                self.island.touch();
            }
            AppEvent::SoundFile(Ok(file)) => self.change_settings(Settings { prayer_sound: file, ..self.settings.clone() }),
            AppEvent::SoundFile(Err(e)) => self.announce(t("pick.failed"), &e, "", ""),
            AppEvent::SoundOver(result) => {
                self.play(None);
                if let Err(e) = result {
                    self.announce(t("sound.failed"), &e, "", "");
                }
            }
            AppEvent::CalendarFile(Ok(entry)) => self.new_calendar(entry),
            AppEvent::CalendarFile(Err(e)) => self.announce(t("pick.failed"), &e, "calendar", ""),
            AppEvent::CalendarStatus(s) => {
                self.calendars = s;
                self.refresh_settings_window();
            }
            AppEvent::Picture(Ok(p)) => {
                self.island.cx.note.picture = Some(p);
                self.island.touch();
            }
            AppEvent::Picture(Err(e)) => self.announce(t("pick.failed"), &e, "", ""),
            AppEvent::SystemTheme { dark } => self.desktop_is(dark),
            AppEvent::Menu(id) => {
                if let Some(i) = Item::from_key(&id) {
                    self.menu(i, el);
                }
            }
            AppEvent::Hotkey(id) => match self.hotkeys.as_ref().and_then(|h| h.what(id)) {
                Some(Shortcut::TogglePin) => self.command(Command::TogglePin, el),
                Some(Shortcut::OpenNotch) => {
                    self.island.toggle_open();
                    self.island.take_keys();
                }
                Some(Shortcut::Ask) => {
                    self.island.toggle_ask();
                    self.island.take_keys();
                }
                Some(Shortcut::Capture) => self.command(Command::Capture, el),
                Some(Shortcut::Standby) => self.command(Command::Standby, el),
                Some(Shortcut::Teleprompter) => self.command(Command::Teleprompter, el),
                Some(Shortcut::Stage) => self.command(Command::Stage, el),
                Some(Shortcut::Search) => self.command(Command::Search, el),
                Some(Shortcut::Clipboard) => self.command(Command::Clipboard, el),
                Some(Shortcut::Dock) => self.toggle_dock_keys(el),
                Some(Shortcut::Widgets) => self.toggle_widget_keys(),
                None => {}
            },
            AppEvent::Caught(keys) => {
                let shown = shown(&self.settings, &self.island, &self.key_faults, self.autostart, &self.calendars, self.system_dark, &self.ask_key, self.widgets.rows(), &self.updates.state);
                if let Some(Ask::Save(new)) = self.settings_window.as_mut().and_then(|(_, w)| w.caught(&keys, &shown)) {
                    self.change_settings(*new);
                }
                self.settings_window_changed();
            }
            AppEvent::ControlCenter => {
                self.island.toggle_control();
                self.island.take_keys();
            }
            AppEvent::Access(e) => self.access(e),
            AppEvent::Keyboard(k) => self.island.keyboard(k),
            AppEvent::Command(c) => self.command(c, el),
        }
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        if self.quit {
            platform::replace_level_popup(false);
            self.close_topbar();
            self.recorder = None; // (its file is finished first)
            self.memo_sound = None;
            self.island.cx.keep();
            self.keep_widgets(true);
            self.close_teleprompter();
            self.close_stage();
            el.exit();
            return;
        }
        if let Some(s) = self.show_section.take() {
            self.open_settings(el);
            if let Some((_, w)) = &mut self.settings_window {
                w.show(s);
            }
            self.settings_window_changed();
            self.refresh_settings_window();
        }
        let now = Instant::now();
        // Woken for nothing: the X server's answer to a picture, most often. (On Windows messages
        // that winit does not tell of may have changed something.)
        if cfg!(unix) && !std::mem::take(&mut self.told) && now < self.wake {
            return;
        }
        if let Some(st) = &mut self.stats {
            st.wakes += 1;
            let since = *st.since.get_or_insert(now);
            if now >= since + Duration::from_secs(10) {
                eprintln!(
                    "creative-island: 10 s: {} wake-ups, {} pointer checks, {} frames ({} moving, {} asked by the system, {:.1} ms, {:.1} ms the longest, {} over 8 ms; of that drawing {:.1} ms, {:.1} ms the longest, {} over 8 ms), {:.1} ms in the 1 s checks",
                    st.wakes, st.polls, st.renders, st.moving, st.exposes, st.render_ms, st.worst_ms, st.late,
                    st.draw_ms, st.draw_worst_ms, st.draw_late, st.slow_ms
                );
                *st = Stats { since: Some(now), motion: std::mem::take(&mut st.motion), ..Stats::default() };
            }
        }
        self.look_through();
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
        if self.notch().is_some_and(|n| n.shown) && now >= self.next_poll {
            if let Some(n) = self.notch_mut() {
                n.go_back();
            }
            let near = self.poll_pointer(now);
            self.next_poll = now + if near { POLL } else { POLL_FAR };
            if let Some(st) = &mut self.stats {
                st.polls += 1;
            }
        }
        self.meter.listen(self.island.shows_bars());
        self.island.loud = self.meter.level();
        self.island.rhythm = if self.island.keeps_time() { platform::rhythm() } else { None };
        if let what @ Some(_) = self.island.rests(now) {
            self.outcome(what);
        }
        let mut step = self.island.step(now);
        self.hurry(step.moving, self.island.glides());
        platform::pill_tells(self.island.can_tell());
        let (areas, beside) = self.island.click_areas();
        if let Some(n) = self.notch_mut() {
            n.click_areas(&areas, beside);
        }
        let bells = std::mem::take(&mut step.bells);
        let prayer = bells.iter().any(|b| matches!(b.kind, crate::remind::Kind::Prayer(_)));
        let others = bells.iter().any(|b| !matches!(b.kind, crate::remind::Kind::Prayer(_)));
        if let Some(file) = self.settings.prayer_file().filter(|_| prayer).map(str::to_string) {
            self.play(Some(&file));
        }
        let tone = prayer && self.settings.prayer_sound == "tone";
        if tone || (others && self.settings.reminder_sound) || (step.chime && self.settings.timer_sound) {
            sys::chime();
        }
        let news = step.notice.is_some() || !bells.is_empty();
        for b in bells {
            self.island.ring(b, &mut self.text);
        }
        for ask in self.island.asks() {
            let tx = self.online_tx.get_or_insert_with(|| crate::online::start(self.tx.clone()));
            let _ = tx.send(ask);
        }
        let size = self.island.wants_camera(self.scale() as f32);
        if self.camera.as_ref().map(|(s, _)| *s) != size {
            self.camera = None; // (off first: the new one waits for that)
            self.camera = size.map(|s| (s, crate::mirror::Camera::start(s, self.tx.clone())));
        }
        if self.island.wants_control() {
            self.ask_control(control::Ask::Look);
        }
        for ask in self.island.ask_near().into_iter().chain(self.island.ask_sound()) {
            self.ask_near(ask);
        }
        if let Some(ask) = self.island.cx.lyrics_ask.take() {
            let tx = self.lyrics_tx.get_or_insert_with(|| crate::lyrics::start(self.tx.clone()));
            let _ = tx.send(ask);
        }
        for call in self.island.cx.addon.calls() {
            let tx = self.addon_tx.get_or_insert_with(|| crate::addon::start(self.tx.clone()));
            let _ = tx.send(call);
        }
        if let Some(job) = self.island.cx.talk.job.take() {
            crate::ask::start(job, self.tx.clone());
        }
        if let Some(m) = self.island.wants_month(self.widgets.wants_month() || self.dock_wants_month()).filter(|m| self.month != Some(*m)) {
            if let Some(c) = &self.cal_tx {
                self.month = Some(m);
                let _ = c.send(calendar::Ask::Month(m));
            }
        }
        if let Some((title, body, colour)) = step.notice.take() {
            self.announce(&title, &body, "alarm", colour);
        }
        if news {
            // look again before drawing, so the message is the first thing to show
            let (opened, closed) = (step.opened, step.closed);
            step = self.island.step(now);
            step.opened |= opened;
            step.closed |= closed;
        }
        if let Some(st) = &mut self.stats {
            st.moving += (step.moving && step.redraw) as u32;
        }
        if step.opened {
            if let Some(m) = &self.media_tx {
                let _ = m.send(MediaCmd::Refresh);
            }
        }
        if step.closed && self.settings.open_last_page && self.settings.last_page != self.island.page().key() {
            self.settings.last_page = self.island.page().key().into();
            self.save();
        }
        self.sync_tray();
        self.place(el); // only does something when the size has to change
        let shown = self.notch().is_some_and(|n| n.shown);
        if step.visible != shown {
            if step.visible {
                self.render(true);
                self.next_poll = now;
            } else {
                self.cursor = None;
            }
            if let Some(n) = self.notch_mut() {
                n.show(step.visible);
                if !step.visible {
                    n.tell(|| crate::ui::access::nothing("creative-island"));
                }
            }
        } else if shown && (step.redraw || self.notch().is_some_and(|n| n.is_due())) {
            self.render(false);
        }
        if let Some(st) = &mut self.stats {
            if step.moving && step.redraw {
                st.motion.push((Instant::now(), now.elapsed().as_secs_f64() * 1000.0, self.island.pill_rect().2));
            } else if !step.moving {
                let all = std::mem::take(&mut st.motion);
                if all.len() > 3 {
                    eprintln!("creative-island: moved: {}", motion(&all));
                }
            }
        }
        self.follow_keyboard(now);
        let mut wake = step.wake.min(self.next_slow);
        platform::toast::pill_shows(self.island.shows_notes());
        // (with the screen's rhythm the time of its next picture is known, without waiting for it)
        self.moves = step.moving && step.redraw && self.island.rhythm.is_none();
        for t in [self.run_dock(el, now), self.run_widgets(el, now), self.run_tools(el, now), self.run_note(now), self.run_stage(el, now), self.run_topbar(el, now), self.run_search(now), self.run_clips(now), self.run_standby(now), self.run_teleprompter(now)].into_iter().flatten() {
            wake = wake.min(t);
        }
        // (after all of them: who is to have it is known now)
        if let Some(t) = self.follow_keys(now) {
            wake = wake.min(t);
        }
        if let Some(every) = self.settings_window.as_ref().and_then(|(_, w)| w.frame_every()) {
            if now >= self.settings_frame {
                self.refresh_settings_window();
                self.settings_frame = now + every;
            }
            wake = wake.min(self.settings_frame);
        }
        if let Some(t) = self.maybe_lost {
            wake = wake.min(t);
        }
        if step.visible {
            wake = wake.min(self.next_poll);
        }
        // in step with the screen while something moves: the next picture is begun right after it
        // has shown the last one
        let earliest = if self.moves && platform::next_frame() { now } else { now + Duration::from_millis(4) };
        self.wake = wake.max(earliest);
        el.set_control_flow(ControlFlow::WaitUntil(self.wake));
    }
}

/// What the Settings window shows (of the parts, so that the rest stays free to change).
fn shown<'a>(
    settings: &'a Settings, island: &Island, key_faults: &'a [Fault], autostart: bool, calendars: &CalendarStatus, dark: Option<bool>,
    key: &Option<(&'static str, Option<crate::ask::Kept>)>, widgets: Vec<crate::widgets::Row>, update: &crate::update::State,
) -> Shown<'a> {
    Shown {
        settings,
        add_on: (island.cx.addon.view.tabs.iter().map(|t| (t.at.clone(), t.label.clone())).collect(), island.cx.addon.forms()),
        theme: theme::choose(&settings.style, &settings.theme, dark),
        pages: island.all_pages().into_iter().filter(|p| match p {
            PageId::Agents => settings.any_agent(),
            PageId::AddOn => !settings.add_on.is_empty(),
            _ => true,
        }).collect(),
        autostart,
        pinned: island.pinned(),
        widgets,
        sounding: island.cx.prayer.sounding,
        calendars: calendars.text(),
        key_faults,
        file: settings::path().display().to_string(),
        update: update.clone(),
        key: key.as_ref().filter(|(p, _)| *p == crate::ask::provider(&settings.ask_provider).key()).and_then(|(_, k)| k.clone()),
    }
}

/// The key that was pressed; with Ctrl and the like the Latin letter: Ctrl+C is on the C key
/// in every alphabet.
fn latin_with(event: &KeyEvent, mods: ModifiersState) -> Key {
    match (&event.logical_key, event.physical_key) {
        (Key::Character(c), PhysicalKey::Code(p)) if !c.is_ascii() && !mods.is_empty() => latin(p).unwrap_or(event.logical_key.clone()),
        (k, _) => k.clone(),
    }
}

/// The letter on a key of a Latin keyboard.
fn latin(key: KeyCode) -> Option<Key> {
    let name = format!("{key:?}");
    let letter = name.strip_prefix("Key").filter(|l| l.len() == 1)?;
    Some(Key::Character(letter.to_lowercase().into()))
}
