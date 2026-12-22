//! Settings, kept in a small JSON file:
//!   Linux   ~/.config/creative-island/settings.json
//!   Windows %APPDATA%\creative-island\settings.json
//!   macOS   ~/Library/Application Support/creative-island/settings.json
//! The tray menu changes most of them; "Open settings file" opens this file in a text editor
//! (the app picks up changes by itself).

use std::path::PathBuf;
use std::time::SystemTime;

use serde::{Deserialize, Serialize};

use crate::timer;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Show what is playing.
    pub show_media: bool,
    /// Show a level bar when the volume changes.
    pub show_volume: bool,
    /// Show a level bar when the screen's brightness changes.
    pub show_brightness: bool,
    /// Show the battery when the charger goes in or out, and when it runs low.
    pub show_battery: bool,
    /// Warn at this many percent, and again at half of it (0: never).
    pub battery_low: u8,
    /// Show meetings from the calendars below.
    pub show_meetings: bool,
    /// Calendar links (.ics / webcal://), e.g. the "secret address in iCal format" of a
    /// Google calendar or an Outlook "publish calendar" ICS link.
    pub calendars: Vec<String>,
    /// Keep a small empty pill on screen when nothing is going on.
    pub always_show: bool,
    /// Gap in points between the top of the screen and the pill.
    pub top_gap: f32,
    /// Hide the pill while a program is full screen.
    pub hide_in_fullscreen: bool,
    /// Play a sound when the timer ends.
    pub timer_sound: bool,
    /// The timer lengths offered, in minutes.
    pub timer_minutes: Vec<f64>,
    /// The Pomodoro cycle, in minutes, and the focus rounds before the long break.
    pub pomodoro_focus: f64,
    pub pomodoro_break: f64,
    pub pomodoro_long_break: f64,
    pub pomodoro_rounds: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            show_media: true,
            show_volume: true,
            show_brightness: true,
            show_battery: true,
            battery_low: 20,
            show_meetings: true,
            calendars: Vec::new(),
            always_show: false,
            top_gap: if cfg!(target_os = "macos") { 0.0 } else { 3.0 },
            hide_in_fullscreen: true,
            timer_sound: true,
            timer_minutes: vec![1.0, 5.0, 10.0, 25.0],
            pomodoro_focus: 25.0,
            pomodoro_break: 5.0,
            pomodoro_long_break: 15.0,
            pomodoro_rounds: 4,
        }
    }
}

pub fn config_dir() -> PathBuf {
    let home = || std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
    let base = if cfg!(target_os = "windows") {
        std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(home)
    } else if cfg!(target_os = "macos") {
        home().join("Library/Application Support")
    } else {
        std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .unwrap_or_else(|| home().join(".config"))
    };
    base.join("creative-island")
}

pub fn path() -> PathBuf {
    config_dir().join("settings.json")
}

pub fn modified() -> Option<SystemTime> {
    std::fs::metadata(path()).and_then(|m| m.modified()).ok()
}

impl Settings {
    /// The timer lengths that make sense, in minutes.
    pub fn timers(&self) -> Vec<f64> {
        self.timer_minutes.iter().copied().filter(|m| *m > 0.0 && m * 60.0 <= timer::MAX).collect()
    }

    pub fn plan(&self) -> timer::Plan {
        let secs = |m: f64| (m * 60.0).clamp(1.0, timer::MAX);
        timer::Plan {
            focus: secs(self.pomodoro_focus),
            short: secs(self.pomodoro_break),
            long: secs(self.pomodoro_long_break),
            rounds: self.pomodoro_rounds.max(1),
        }
    }

    /// The saved settings (defaults for anything missing). A file that can't be read is
    /// left alone and the defaults are used, with the reason.
    pub fn load() -> (Settings, Option<String>) {
        match std::fs::read_to_string(path()) {
            Ok(text) => match serde_json::from_str(&text) {
                Ok(s) => (s, None),
                Err(e) => (Settings::default(), Some(format!("settings.json: {e}"))),
            },
            Err(_) => (Settings::default(), None),
        }
    }

    pub fn save(&self) -> std::io::Result<()> {
        std::fs::create_dir_all(config_dir())?;
        let text = serde_json::to_string_pretty(self).map_err(std::io::Error::other)?;
        let tmp = path().with_extension("json.tmp");
        std::fs::write(&tmp, text + "\n")?;
        std::fs::rename(tmp, path())
    }
}
