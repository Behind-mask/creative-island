//! The tray icon (Windows, Linux) or menu-bar icon (macOS) and its menu: timers, what the
//! pill shows, calendars, start at login, the Settings window and Quit.

use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

use crate::i18n::{t, tn};
use crate::model::{AppEvent, Tx};
use crate::settings::Settings;

pub struct Tray {
    icon: TrayIcon,
    items: Items,
}

struct Items {
    show_media: CheckMenuItem,
    show_volume: CheckMenuItem,
    show_meetings: CheckMenuItem,
    always_show: CheckMenuItem,
    hide_fullscreen: CheckMenuItem,
    timer_sound: CheckMenuItem,
    autostart: CheckMenuItem,
    cal_status: MenuItem,
}

fn check(id: &str, text: &str, on: bool) -> CheckMenuItem {
    CheckMenuItem::with_id(id, text, true, on, None)
}

fn item(id: &str, text: &str) -> MenuItem {
    MenuItem::with_id(id, text, true, None)
}

/// The menu in the language in use.
fn build_menu(s: &Settings, autostart: bool, calendars: &str) -> Result<(Menu, Items), String> {
    let timer = Submenu::with_items(t("timer"), true, &[
        &item("timer:60", &tn("minutes", 1)),
        &item("timer:300", &tn("minutes", 5)),
        &item("timer:600", &tn("minutes", 10)),
        &item("timer:1500", &tn("minutes", 25)),
        &PredefinedMenuItem::separator(),
        &item("timer:cancel", t("tray.cancel_timer")),
    ]).map_err(|e| e.to_string())?;

    let cal_status = MenuItem::with_id("cal:status", short(calendars), false, None);
    let calendar = Submenu::with_items(t("settings.calendar"), true, &[
        &item("cal:add", t("calendar.from_clipboard")),
        &item("cal:refresh", t("calendar.refresh")),
        &item("cal:clear", t("calendar.clear")),
        &PredefinedMenuItem::separator(),
        &cal_status,
    ]).map_err(|e| e.to_string())?;

    let items = Items {
        show_media: check("set:show_media", t("option.show_media"), s.show_media),
        show_volume: check("set:show_volume", t("option.show_volume"), s.show_volume),
        show_meetings: check("set:show_meetings", t("option.show_meetings"), s.show_meetings),
        always_show: check("set:always_show", t("option.clock"), s.shows_clock()),
        hide_fullscreen: check("set:hide_in_fullscreen", t("option.hide_in_fullscreen"), s.hide_in_fullscreen),
        timer_sound: check("set:timer_sound", t("option.timer_sound"), s.timer_sound),
        autostart: check("autostart", t("option.autostart"), autostart),
        cal_status,
    };
    let menu = Menu::new();
    menu.append_items(&[
        &timer,
        &PredefinedMenuItem::separator(),
        &items.show_media,
        &items.show_volume,
        &items.show_meetings,
        &calendar,
        &PredefinedMenuItem::separator(),
        &items.always_show,
        &items.hide_fullscreen,
        &items.timer_sound,
        &items.autostart,
        &item("settings", t("tray.settings")),
        &PredefinedMenuItem::separator(),
        &item("quit", t("tray.quit")),
    ]).map_err(|e| e.to_string())?;
    Ok((menu, items))
}

fn short(text: &str) -> String {
    let mut s: String = text.chars().take(70).collect();
    if s.len() < text.len() {
        s.push('…');
    }
    s
}

impl Tray {
    pub fn new(tx: Tx, s: &Settings, autostart: bool) -> Result<Tray, String> {
        let tx = std::sync::Mutex::new(tx);
        MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |e: MenuEvent| {
            if let Ok(tx) = tx.lock() {
                let _ = tx.send_event(AppEvent::Menu(e.id.0));
            }
        })));
        let (menu, items) = build_menu(s, autostart, t("calendar.no"))?;
        Ok(Tray { icon: build_icon(menu)?, items })
    }

    /// The same menu in another language.
    pub fn rename(&mut self, s: &Settings, autostart: bool, calendars: &str) {
        if let Ok((menu, items)) = build_menu(s, autostart, calendars) {
            self.icon.set_menu(Some(Box::new(menu)));
            self.items = items;
        }
    }

    /// Bring the ticks in line with the settings (after the file was edited by hand).
    pub fn sync(&self, s: &Settings, autostart: bool) {
        self.items.show_media.set_checked(s.show_media);
        self.items.show_volume.set_checked(s.show_volume);
        self.items.show_meetings.set_checked(s.show_meetings);
        self.items.always_show.set_checked(s.shows_clock());
        self.items.hide_fullscreen.set_checked(s.hide_in_fullscreen);
        self.items.timer_sound.set_checked(s.timer_sound);
        self.items.autostart.set_checked(autostart);
    }

    pub fn calendar_status(&self, text: &str) {
        self.items.cal_status.set_text(short(text));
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
