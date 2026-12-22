//! The tray icon (Windows, Linux) or menu-bar icon (macOS) and its menu: timers, what the
//! pill shows, calendars, the settings file, start at login and Quit.

use std::cell::RefCell;

use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

use crate::model::{AppEvent, Tx};
use crate::settings::Settings;

pub struct Tray {
    _icon: TrayIcon,
    show_media: CheckMenuItem,
    show_volume: CheckMenuItem,
    show_brightness: CheckMenuItem,
    show_battery: CheckMenuItem,
    show_meetings: CheckMenuItem,
    always_show: CheckMenuItem,
    hide_fullscreen: CheckMenuItem,
    timer_sound: CheckMenuItem,
    autostart: CheckMenuItem,
    cal_status: MenuItem,
    timer: Submenu,
    timers: RefCell<Vec<f64>>, // the lengths now at the top of the timer menu
}

fn check(id: &str, text: &str, on: bool) -> CheckMenuItem {
    CheckMenuItem::with_id(id, text, true, on, None)
}

fn item(id: &str, text: &str) -> MenuItem {
    MenuItem::with_id(id, text, true, None)
}

impl Tray {
    pub fn new(tx: Tx, s: &Settings, autostart: bool) -> Result<Tray, String> {
        let tx = std::sync::Mutex::new(tx);
        MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |e: MenuEvent| {
            if let Ok(tx) = tx.lock() {
                let _ = tx.send_event(AppEvent::Menu(e.id.0));
            }
        })));

        let timer = Submenu::with_items("Timer", true, &[
            &PredefinedMenuItem::separator(),
            &item("timer:pause", "Pause or continue"),
            &item("timer:cancel", "Cancel timer"),
        ]).map_err(|e| e.to_string())?;

        let pomodoro = Submenu::with_items("Pomodoro", true, &[
            &item("pomodoro:start", "Start"),
            &item("pomodoro:skip", "Skip to the next step"),
            &item("timer:cancel", "Stop"),
        ]).map_err(|e| e.to_string())?;

        let cal_status = MenuItem::with_id("cal:status", "No calendar yet", false, None);
        let calendar = Submenu::with_items("Calendar", true, &[
            &item("cal:add", "Add calendar link from clipboard"),
            &item("cal:refresh", "Read calendars now"),
            &item("cal:clear", "Remove all calendars"),
            &PredefinedMenuItem::separator(),
            &cal_status,
        ]).map_err(|e| e.to_string())?;

        let show_media = check("set:show_media", "Show music and videos", s.show_media);
        let show_volume = check("set:show_volume", "Show volume changes", s.show_volume);
        let show_brightness = check("set:show_brightness", "Show brightness changes", s.show_brightness);
        let show_battery = check("set:show_battery", "Show battery alerts", s.show_battery);
        let show_meetings = check("set:show_meetings", "Show meetings", s.show_meetings);
        let always_show = check("set:always_show", "Always show the pill", s.always_show);
        let hide_fullscreen = check("set:hide_in_fullscreen", "Hide over full-screen programs", s.hide_in_fullscreen);
        let timer_sound = check("set:timer_sound", "Chime when a timer ends", s.timer_sound);
        let autostart = check("autostart", "Start at login", autostart);
        let menu = Menu::new();
        menu.append_items(&[
            &timer,
            &pomodoro,
            &PredefinedMenuItem::separator(),
            &show_media,
            &show_volume,
            &show_brightness,
            &show_battery,
            &show_meetings,
            &calendar,
            &PredefinedMenuItem::separator(),
            &always_show,
            &hide_fullscreen,
            &timer_sound,
            &autostart,
            &item("settings", "Open settings file…"),
            &PredefinedMenuItem::separator(),
            &item("quit", "Quit creative-island"),
        ]).map_err(|e| e.to_string())?;
        let tray = Tray {
            _icon: build_icon(menu)?,
            show_media,
            show_volume,
            show_brightness,
            show_battery,
            show_meetings,
            always_show,
            hide_fullscreen,
            timer_sound,
            autostart,
            cal_status,
            timer,
            timers: RefCell::new(Vec::new()),
        };
        tray.list_timers(s.timers());
        Ok(tray)
    }

    /// The lengths at the top of the timer menu.
    fn list_timers(&self, minutes: Vec<f64>) {
        let mut shown = self.timers.borrow_mut();
        if *shown == minutes {
            return;
        }
        for _ in 0..shown.len() {
            self.timer.remove_at(0);
        }
        for (i, m) in minutes.iter().enumerate() {
            let text = if *m == 1.0 { "1 minute".to_string() } else { format!("{m} minutes") };
            let _ = self.timer.insert(&item(&format!("timer:{}", m * 60.0), &text), i);
        }
        *shown = minutes;
    }

    /// Bring the ticks in line with the settings (after the file was edited by hand).
    pub fn sync(&self, s: &Settings, autostart: bool) {
        self.show_media.set_checked(s.show_media);
        self.show_volume.set_checked(s.show_volume);
        self.show_brightness.set_checked(s.show_brightness);
        self.show_battery.set_checked(s.show_battery);
        self.show_meetings.set_checked(s.show_meetings);
        self.always_show.set_checked(s.always_show);
        self.hide_fullscreen.set_checked(s.hide_in_fullscreen);
        self.timer_sound.set_checked(s.timer_sound);
        self.autostart.set_checked(autostart);
        self.list_timers(s.timers());
    }

    pub fn calendar_status(&self, text: &str) {
        let mut t: String = text.chars().take(70).collect();
        if t.len() < text.len() {
            t.push('…');
        }
        self.cal_status.set_text(t);
    }
}

fn build_icon(menu: Menu) -> Result<TrayIcon, String> {
    // macOS draws a template icon in the menu bar's own colour; elsewhere a white pill
    // reads on the usual dark panels and task bars.
    let mac = cfg!(target_os = "macos");
    let size = if mac { 44 } else { 32 };
    let rgb = if mac { (0.0, 0.0, 0.0) } else { (1.0, 1.0, 1.0) };
    let icon = Icon::from_rgba(crate::draw::tray_icon_rgba(size, rgb), size, size).map_err(|e| e.to_string())?;
    let b = TrayIconBuilder::new().with_menu(Box::new(menu)).with_tooltip("creative-island");
    #[cfg(target_os = "macos")]
    let b = b.with_icon_templated(icon);
    #[cfg(not(target_os = "macos"))]
    let b = b.with_icon(icon);
    b.build()
        .map_err(|e| e.to_string())
}
