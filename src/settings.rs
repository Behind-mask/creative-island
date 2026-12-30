//! Settings, kept in a small JSON file:
//!   Linux   ~/.config/creative-island/settings.json
//!   Windows %APPDATA%\creative-island\settings.json
//! The Settings window changes them. The file can also be edited by hand: the app picks up
//! changes by itself.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use serde::{Deserialize, Serialize};

use crate::timer;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// "system", or one of "en", "id", "ms", "ar", "ru", "es" and "pt".
    pub language: String,
    /// Show what is playing.
    pub show_media: bool,
    /// The Music page: "vinyl" (the cover on a turning record), "cover" or "cassette".
    pub music_look: String,
    /// Show the song's words. Its title and artist go to LRCLIB, while the Music page is open.
    pub lyrics: bool,
    /// ... and also in the closed pill, with `lyrics`: then for every song that plays.
    pub pill_lyrics: bool,
    /// What Home shows: "daily" or "work".
    pub home_layout: String,
    /// The widgets there in their order, with their size: "music medium". Empty: the usual ones.
    pub home_daily: Vec<String>,
    pub home_work: Vec<String>,
    /// The Control Center's tiles in their order, with their size: "wifi 2x1". Empty: the usual ones.
    pub control_tiles: Vec<String>,
    /// Win+A opens it instead of Windows' own (Windows only).
    pub control_win_a: bool,
    /// Search is there: its shortcut and what follows here work. It looks for files; it offers to go on in
    /// the browser or with the assistant; it remembers what is opened often.
    pub search: bool,
    pub search_files: bool,
    /// Also by the words in them.
    pub search_contents: bool,
    pub search_outside: bool,
    pub search_learns: bool,
    /// Short words of one's own: the key of a program or a file, an address, or "text:" and a text.
    pub search_words: BTreeMap<String, String>,
    /// The Windows key alone opens our Search instead of Windows' Start menu; Win+S instead of its own
    /// search; and where its window is: its middle and its top,
    /// from 0 to 1 across the screen.
    pub search_win: bool,
    pub search_win_s: bool,
    pub search_at: [f64; 2],
    /// Show a level bar when the volume changes.
    pub show_volume: bool,
    /// Show a level bar when the screen's brightness changes.
    pub show_brightness: bool,
    /// Show Caps Lock, Num Lock and the keyboard's language when they change (Windows only).
    pub show_keys: bool,
    /// Show the battery when the charger goes in or out, and when it runs low.
    pub show_battery: bool,
    /// Who uses the microphone or the camera, and a sign for it in the pill.
    pub show_sensors: bool,
    /// Pictures of the screen that Windows takes (Win+Shift+S) are shown in the pill, too.
    pub show_screenshots: bool,
    /// Warn at this many percent, and again at half of it (0: never).
    pub battery_low: u8,
    /// Show what other programs tell (the system shows it, too).
    pub show_notifications: bool,
    /// Win+N opens our list of them (Windows).
    pub notifications_win_n: bool,
    /// Programs the pill does not tell of, and until when (Unix seconds; 0: for good).
    pub notifications_quiet: BTreeMap<String, f64>,
    /// ... with what they say, not only who it is from.
    pub notification_text: bool,
    /// Show meetings from the calendars below.
    pub show_meetings: bool,
    /// Calendar links (.ics / webcal://), e.g. the "secret address in iCal format" of a
    /// Google calendar or an Outlook "publish calendar" ICS link.
    pub calendars: Vec<String>,
    /// When nothing is going on: "clock" (a clock, later eyes, then a slim pill) or "hidden".
    pub idle_style: String,
    /// How long each of these lasts.
    pub idle: IdleTimes,
    /// Over a full-screen program: show the time, battery or timer for a moment now and then.
    pub glances: bool,
    /// "glass", "gradient", "matte" or "colour" (`ui::theme::Style`).
    pub style: String,
    /// "dark", "light" or "system" (as the desktop is).
    pub theme: String,
    /// The see-through themes stay so while Windows saves the battery.
    pub glass_in_saver: bool,
    /// Gap in points between the top of the screen and the pill. 0: it hangs from the edge.
    pub top_gap: f32,
    /// How large the pill and its pages are, in percent.
    pub notch_size: f64,
    /// Show the open programs at the bottom of the screen.
    pub dock: bool,
    /// Windows fly into their icon when they are put away, and out of it (Windows only).
    pub dock_genie: bool,
    /// ... as a "card", or as a "genie".
    pub dock_look: String,
    /// It looks like glass, with the wallpaper behind it.
    pub dock_glass: bool,
    /// Icons: "own" (as the programs have them), "even" (all on the same shape) or "folder"
    /// (someone's own pictures, from the folder `icons` beside this file).
    pub dock_icons: String,
    /// ... with the Recycle Bin at its end.
    pub dock_bin: bool,
    /// How large its icons are (points).
    pub dock_size: f64,
    /// Where it is: "bottom", "left" or "right".
    pub dock_edge: String,
    /// When it hides: "smart" (the window in use covers its place), "auto" (always, until the
    /// pointer is at the edge) or "never" (windows leave room for it).
    pub dock_hide: String,
    /// "all" screens, only the "main" one, or "pointer": one that comes to the screen at whose edge the pointer rests.
    pub dock_screens: String,
    /// ... with pictures of a program's windows above its icon.
    pub dock_previews: bool,
    /// The programs that are always in it, in their order. The Dock's menu changes them.
    pub dock_pins: Vec<String>,
    /// Programs whose windows don't fly to their icon (Windows). The Dock's menu changes them, too.
    pub dock_still: Vec<String>,
    /// How everything in it stood when something was last moved: these, programs that are not pinned,
    /// the Recycle Bin and the folder. Empty: nothing was ever moved.
    pub dock_order: Vec<String>,
    /// ... with a folder of those that run without a window (Windows).
    pub dock_background: bool,
    /// Show the widgets on the desktop. (Which there are, and where, is in the data folder.)
    pub widgets: bool,
    /// They look like glass, with the wallpaper behind them.
    pub widgets_glass: bool,
    /// Stage Manager: one program at a time has the main screen.
    pub stage: bool,
    /// The bar at the top of the main screen; and whether it says how busy the computer is.
    pub topbar: bool,
    pub topbar_load: bool,
    /// How the words of a song look in Standby: "kinetic", "poster" or "stacked".
    pub standby_lyrics: String,
    /// Hide the pill while a program is full screen.
    pub hide_in_fullscreen: bool,
    /// Play a sound when the timer ends.
    pub timer_sound: bool,
    /// What opens the pill: "hover" (resting the pointer on it, or a click) or "click".
    pub open_on: String,
    /// Pages in the order to show them ("music", "focus", "calendar"); the rest follow.
    pub page_order: Vec<String>,
    /// Pages not to show.
    pub hidden_pages: Vec<String>,
    /// Where the arrows to the pages before and after are: at the "sides", at the "bottom" beside
    /// the dots, or "hidden" (the wheel, a swipe and the dots still turn the pages).
    pub page_arrows: String,
    /// A dot for each page below it.
    pub page_dots: bool,
    /// Open on the page used last instead of the one that fits what is going on.
    pub open_last_page: bool,
    pub last_page: String,
    /// Shortcuts that work in any program ("" turns one off): "toggle_pin" keeps the notch
    /// open, "open_notch" opens or closes it.
    pub shortcuts: BTreeMap<String, String>,
    /// The Pomodoro cycle, in minutes, and the focus rounds before the long break.
    pub pomodoro_focus: f64,
    pub pomodoro_break: f64,
    pub pomodoro_long_break: f64,
    pub pomodoro_rounds: u32,
    /// Millilitres of water: the day's goal and one glass.
    pub water_goal: f64,
    pub water_glass: f64,
    /// Remind of drinking every so many minutes, until the goal is reached.
    pub water_reminders: bool,
    pub water_every: f64,
    /// Repeating reminders come between these hours (22.5 is half past ten in the evening).
    pub active_from: f64,
    pub active_to: f64,
    /// Play a sound with a reminder.
    pub reminder_sound: bool,
    pub prayer_reminders: bool,
    /// Remind also so many minutes before; 0: not.
    pub prayer_before: f64,
    /// "tone", "none" or a sound file (an adhan, say).
    pub prayer_sound: String,
    /// Who answers questions: "gemini", "openai", "claude" or "openrouter". The keys are in the
    /// system's key store, never here.
    pub ask_provider: String,
    /// Other models than the usual ones, by service: {"claude": "claude-sonnet-5-6"}.
    pub ask_models: BTreeMap<String, String>,
    /// These agents tell what they do (with entries in their own settings: `agents::hooks`).
    pub agent_claude: bool,
    pub agent_codex: bool,
    /// A sound when one is done or asks something.
    pub agent_sound: bool,
    /// Commands they may run without a question.
    pub agent_always: Vec<crate::agents::Always>,
    /// Where the add-on is, if there is one (its key is in the system's key store), and what was chosen in it.
    pub add_on: String,
    pub add_on_keeps: BTreeMap<String, String>,
    /// What it is called (empty: as it says itself), and which of its pages are in front (none: as it says).
    pub add_on_name: String,
    pub add_on_front: Vec<String>,
    /// Those that save by themselves; and where the issue numbers on them are from ("owner/name").
    pub add_on_saves: Vec<String>,
    pub add_on_repo: String,
    /// The one on which new tasks are made.
    pub add_on_tasks: String,
    /// Its running task in the closed notch: "always", "every" (so many minutes, for a moment) or "never".
    pub add_on_task_shown: String,
    pub add_on_task_every: f64,
    /// Remember what was copied, in memory only.
    pub clipboard_history: bool,
    /// Win+V opens it instead of Windows' own (Windows only).
    pub clipboard_win_v: bool,
    /// Of new entries in Finance: "auto" (by language) or a code such as "EUR".
    pub currency: String,
    /// Look for a new version once a day. Nothing is downloaded without a click.
    pub update_check: bool,
    /// What this version doesn't know: another copy, or a newer version before this one, wrote it.
    #[serde(flatten)]
    pub others: BTreeMap<String, serde_json::Value>,
}

/// Seconds.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct IdleTimes {
    /// Without the pointer on the pill, until the clock makes way for the eyes.
    pub eyes_after: f64,
    /// ... until it becomes slim.
    pub slim_after: f64,
    /// The slim pill shows the clock and eyes again.
    pub peek_every: f64,
    pub peek_for: f64,
    /// Over a full-screen program.
    pub glance_every: f64,
    pub glance_for: f64,
}

impl Default for IdleTimes {
    fn default() -> Self {
        IdleTimes { eyes_after: 60.0, slim_after: 300.0, peek_every: 300.0, peek_for: 4.0, glance_every: 600.0, glance_for: 3.0 }
    }
}

impl IdleTimes {
    pub fn times(&self) -> crate::idle::Times {
        let s = |v: f64| Duration::from_secs_f64(v.clamp(1.0, 1e7));
        crate::idle::Times {
            eyes_after: s(self.eyes_after),
            slim_after: s(self.slim_after),
            peek_every: s(self.peek_every),
            peek_for: s(self.peek_for),
            glance_every: s(self.glance_every),
            glance_for: s(self.glance_for),
        }
    }
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            language: "system".into(),
            show_media: true,
            music_look: "vinyl".into(),
            lyrics: false,
            pill_lyrics: false,
            home_layout: "daily".into(),
            home_daily: Vec::new(),
            home_work: Vec::new(),
            control_tiles: Vec::new(),
            control_win_a: true,
            search: true,
            search_files: true,
            search_contents: true,
            search_outside: true,
            search_learns: true,
            search_words: BTreeMap::new(),
            search_win: true,
            search_win_s: false,
            search_at: [0.5, 0.2],
            show_volume: true,
            show_brightness: true,
            show_keys: true,
            show_battery: true,
            show_sensors: true,
            show_screenshots: true,
            battery_low: 20,
            show_notifications: true,
            notifications_win_n: true,
            notifications_quiet: BTreeMap::new(),
            notification_text: true,
            show_meetings: true,
            calendars: Vec::new(),
            idle_style: "clock".into(),
            idle: IdleTimes::default(),
            glances: true,
            style: "matte".into(),
            theme: "dark".into(),
            glass_in_saver: true,
            top_gap: 0.0,
            notch_size: 100.0,
            dock: false,
            dock_genie: false,
            dock_look: "card".into(),
            dock_glass: true,
            dock_icons: "own".into(),
            dock_bin: false,
            dock_size: 46.0,
            dock_edge: "bottom".into(),
            dock_hide: "smart".into(),
            dock_screens: "all".into(),
            dock_previews: true,
            dock_pins: Vec::new(),
            dock_still: Vec::new(),
            dock_order: Vec::new(),
            dock_background: false,
            widgets: false,
            widgets_glass: true,
            stage: false,
            topbar: false,
            topbar_load: true,
            standby_lyrics: "kinetic".into(),
            hide_in_fullscreen: true,
            timer_sound: true,
            open_on: "hover".into(),
            page_order: Vec::new(),
            hidden_pages: Vec::new(),
            page_arrows: "sides".into(),
            page_dots: true,
            open_last_page: false,
            last_page: String::new(),
            shortcuts: crate::hotkeys::defaults(),
            pomodoro_focus: 25.0,
            pomodoro_break: 5.0,
            pomodoro_long_break: 15.0,
            pomodoro_rounds: 4,
            water_goal: 2000.0,
            water_glass: 200.0,
            water_reminders: false,
            water_every: 60.0,
            active_from: 8.0,
            active_to: 22.0,
            reminder_sound: true,
            prayer_reminders: true,
            prayer_before: 0.0,
            prayer_sound: "tone".into(),
            ask_provider: "gemini".into(),
            ask_models: BTreeMap::new(),
            agent_claude: false,
            agent_codex: false,
            agent_sound: true,
            agent_always: Vec::new(),
            add_on: String::new(),
            add_on_keeps: BTreeMap::new(),
            add_on_name: String::new(),
            add_on_front: Vec::new(),
            add_on_saves: Vec::new(),
            add_on_repo: String::new(),
            add_on_tasks: String::new(),
            add_on_task_shown: "every".into(),
            add_on_task_every: 15.0,
            clipboard_history: false,
            clipboard_win_v: true,
            currency: "auto".into(),
            update_check: true,
            others: BTreeMap::new(),
        }
    }
}

/// The link of a calendar in what someone typed or copied.
pub fn calendar_link(text: &str) -> Option<String> {
    let url = text.trim();
    let web = ["https://", "http://", "webcal://"].iter().any(|s| url.len() > s.len() && url.starts_with(s));
    (web && !url.contains(char::is_whitespace)).then(|| url.to_string())
}

pub fn config_dir() -> PathBuf {
    let home = || std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
    let base = if cfg!(target_os = "windows") {
        std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(home)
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
    pub fn agent(&mut self, tool: crate::agents::Tool) -> &mut bool {
        match tool {
            crate::agents::Tool::Claude => &mut self.agent_claude,
            crate::agents::Tool::Codex => &mut self.agent_codex,
        }
    }

    pub fn any_agent(&self) -> bool {
        self.agent_claude || self.agent_codex
    }

    /// The sound file for prayers, when one was chosen.
    pub fn prayer_file(&self) -> Option<&str> {
        Some(self.prayer_sound.as_str()).filter(|s| !matches!(*s, "" | "tone" | "none"))
    }

    pub fn hours(&self) -> crate::remind::Hours {
        let minutes = |h: f64| (h * 60.0).round().rem_euclid(1440.0) as u32;
        crate::remind::Hours { from: minutes(self.active_from), to: minutes(self.active_to) }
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
            Ok(text) => match Settings::parse(&text) {
                Ok(s) => (s, None),
                Err(e) => (Settings::default(), Some(format!("settings.json: {e}"))),
            },
            Err(_) => (Settings::default(), None),
        }
    }

    fn parse(text: &str) -> serde_json::Result<Settings> {
        let mut v: serde_json::Value = serde_json::from_str(text)?;
        if let Some(o) = v.as_object_mut() {
            // older files: whether to "always show the pill"
            if let (Some(on), false) = (o.remove("always_show").and_then(|a| a.as_bool()), o.contains_key("idle_style")) {
                o.insert("idle_style".into(), if on { "clock" } else { "hidden" }.into());
            }
            // ... and the Start menu that was there before Search: its icon in the Dock, and its shortcut
            if let Some(pins) = o.get_mut("dock_pins").and_then(|p| p.as_array_mut()) {
                pins.retain(|p| p != "module:start");
            }
            if let Some(keys) = o.get_mut("shortcuts").and_then(|k| k.as_object_mut()) {
                keys.remove("start");
            }
        }
        serde_json::from_value(v)
    }

    /// Something is on screen when nothing is going on.
    pub fn shows_clock(&self) -> bool {
        self.idle_style != "hidden"
    }

    pub fn save(&self) -> std::io::Result<()> {
        let text = serde_json::to_string_pretty(self).map_err(std::io::Error::other)?;
        // private: calendar links are as good as a password
        crate::store::write_atomic(&path(), (text + "\n").as_bytes(), true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calendar_links() {
        assert_eq!(calendar_link(" webcal://a.b/c.ics\n").as_deref(), Some("webcal://a.b/c.ics"));
        for bad in ["", "https://", "a.b/c.ics", "https://a.b/c d", "file:///etc/hosts"] {
            assert_eq!(calendar_link(bad), None, "{bad}");
        }
    }

    /// The Start menu is gone: from older files goes what belonged to it, and nothing else.
    #[test]
    fn the_old_start_menu_leaves_no_gap() {
        let s = Settings::parse(r#"{"dock_pins": ["module:start", "file:a.exe", "module:clock", "module:start", "a group"], "shortcuts": {"start": "Ctrl+Alt+S", "ask": "F9"}, "start_side": "left"}"#).unwrap();
        assert_eq!(s.dock_pins, ["file:a.exe", "module:clock", "a group"]);
        assert!(!s.shortcuts.contains_key("start") && s.shortcuts["ask"] == "F9");
    }

    /// The theme is kept in the file; what nobody knows is the usual one.
    #[test]
    fn the_theme_is_saved() {
        use crate::ui::theme::Style;
        for (style, is) in [("glass", Style::Glass), ("gradient", Style::Gradient), ("matte", Style::Matte), ("colour", Style::Colour), ("neon", Style::Matte), ("", Style::Matte)] {
            let text = serde_json::to_string(&Settings { style: style.into(), ..Settings::default() }).unwrap();
            let s = Settings::parse(&text).unwrap();
            assert_eq!((s.style.as_str(), Style::of(&s.style)), (style, is));
        }
        assert_eq!(Style::of(&Settings::parse("{}").unwrap().style), Style::Matte);
    }

    /// Two versions share the file: the older one keeps what only the newer one knows.
    #[test]
    fn keeps_what_it_does_not_know() {
        let s = Settings::parse(r#"{"dock": true, "from_the_future": {"a": [1, 2.5]}}"#).unwrap();
        let saved: serde_json::Value = serde_json::to_value(Settings { dock: false, ..s }).unwrap();
        assert_eq!((&saved["dock"], &saved["from_the_future"]), (&false.into(), &serde_json::json!({"a": [1, 2.5]})));
    }

    #[test]
    fn the_example_in_the_docs_loads_and_saves() {
        let page = include_str!("../docs/CONFIGURATION.md");
        let text = page.split("```json").nth(1).unwrap().split("```").next().unwrap();
        let s: Settings = serde_json::from_str(text).unwrap();
        assert_eq!(s.calendars, ["https://calendar.google.com/calendar/ical/…/basic.ics"]);
        assert_eq!(s.top_gap, 0.0);
        let saved = serde_json::to_string_pretty(&s).unwrap();
        assert_eq!(serde_json::from_str::<Settings>(&saved).unwrap(), s);
        // the names in the file are part of the format
        let v: serde_json::Value = serde_json::from_str(text).unwrap();
        for k in v.as_object().unwrap().keys() {
            assert!(saved.contains(&format!("\"{k}\"")), "{k}");
        }
        // files from before `idle_style`
        for (text, style) in [
            (r#"{"always_show": true}"#, "clock"),
            (r#"{"always_show": false}"#, "hidden"),
            (r#"{"always_show": false, "idle_style": "clock"}"#, "clock"),
            ("{}", "clock"),
        ] {
            assert_eq!(Settings::parse(text).unwrap().idle_style, style, "{text}");
        }
        assert!(!serde_json::to_string(&Settings::parse(r#"{"always_show": true}"#).unwrap()).unwrap().contains("always_show"));
        // an older or shorter file gets the defaults
        assert_eq!(serde_json::from_str::<Settings>("{}").unwrap(), Settings::default());
    }
}
