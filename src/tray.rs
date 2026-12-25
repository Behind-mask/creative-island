//! The tray icon and its short menu. Everything one sets is in the Settings window.

use tray_icon::menu::{CheckMenuItem, IsMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

use crate::i18n::t;
use crate::model::{AppEvent, MediaInfo, Tx};

/// What a click in the menu does.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Item {
    Open,
    Previous,
    Play,
    Next,
    Settings,
    Finance,
    Pomodoro,
    Pin,
    Dock,
    TopBar,
    Widgets,
    Stage,
    Standby,
    Teleprompter,
    Quit,
}

impl Item {
    /// From the top; a line goes before those with `true`.
    const ALL: [(Item, bool); 15] = [
        (Item::Open, false), (Item::Previous, true), (Item::Play, false), (Item::Next, false), (Item::Settings, true), (Item::Finance, false),
        (Item::Pomodoro, false), (Item::Pin, false), (Item::Dock, false), (Item::TopBar, false), (Item::Widgets, false), (Item::Stage, false),
        (Item::Standby, false), (Item::Teleprompter, false), (Item::Quit, true),
    ];

    fn key(self) -> &'static str {
        match self {
            Item::Open => "open",
            Item::Previous => "previous",
            Item::Play => "play",
            Item::Next => "next",
            Item::Settings => "settings",
            Item::Finance => "finance",
            Item::Pomodoro => "pomodoro",
            Item::Pin => "pin",
            Item::Dock => "dock",
            Item::TopBar => "topbar",
            Item::Widgets => "widgets",
            Item::Stage => "stage",
            Item::Standby => "standby",
            Item::Teleprompter => "teleprompter",
            Item::Quit => "quit",
        }
    }

    /// From what `AppEvent::Menu` carries.
    pub fn from_key(key: &str) -> Option<Item> {
        Item::ALL.into_iter().map(|(i, _)| i).find(|i| i.key() == key)
    }

    fn label(self, now: &Now) -> &'static str {
        t(match self {
            Item::Open => "notify.open",
            Item::Previous => "music.previous",
            Item::Play if now.playing => "music.pause",
            Item::Play => "music.play",
            Item::Next => "music.next",
            Item::Settings => "tray.settings",
            Item::Finance => "page.finance",
            Item::Pomodoro => "pomodoro",
            Item::Pin => "pin",
            Item::Dock => "dock",
            Item::TopBar => "top",
            Item::Widgets => "widgets",
            Item::Stage => "stage",
            Item::Standby => "standby",
            Item::Teleprompter => "teleprompter",
            Item::Quit => "tray.quit",
        })
    }

    /// Whether there is anything it could do.
    fn works(self, now: &Now) -> bool {
        match self {
            Item::Previous => now.previous,
            Item::Play => now.media,
            Item::Next => now.next,
            Item::Finance => now.finance,
            _ => true,
        }
    }

    /// With a tick, and whether it is there.
    fn ticked(self, now: &Now) -> Option<bool> {
        match self {
            Item::Pomodoro => Some(now.pomodoro),
            Item::Pin => Some(now.pinned),
            Item::Dock => Some(now.dock),
            Item::TopBar => Some(now.topbar),
            Item::Widgets => Some(now.widgets),
            Item::Stage => Some(now.stage),
            Item::Teleprompter => Some(now.teleprompter),
            _ => None,
        }
    }
}

/// How things stand, as far as the menu shows it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Now {
    pub media: bool,
    pub playing: bool,
    pub previous: bool,
    pub next: bool,
    pub finance: bool,
    pub pomodoro: bool,
    pub pinned: bool,
    pub dock: bool,
    pub topbar: bool,
    pub widgets: bool,
    pub stage: bool,
    /// It is open.
    pub teleprompter: bool,
}

impl Now {
    pub fn with(media: Option<&MediaInfo>) -> Now {
        media.map_or(Now::default(), |m| Now { media: true, playing: m.playing, previous: m.can_prev, next: m.can_next, ..Now::default() })
    }
}

enum Entry {
    Plain(MenuItem),
    Tick(CheckMenuItem),
}

impl Entry {
    fn new(i: Item, now: &Now) -> Entry {
        match i.ticked(now) {
            Some(on) => Entry::Tick(CheckMenuItem::with_id(i.key(), i.label(now), i.works(now), on, None)),
            None => Entry::Plain(MenuItem::with_id(i.key(), i.label(now), i.works(now), None)),
        }
    }

    fn item(&self) -> &dyn IsMenuItem {
        match self {
            Entry::Plain(m) => m,
            Entry::Tick(m) => m,
        }
    }
}

pub struct Tray {
    icon: TrayIcon,
    items: Vec<(Item, Entry)>,
    /// None: something may have changed by itself (a click moves a tick).
    shows: Option<Now>,
}

/// The menu in the language in use.
fn build_menu(now: &Now) -> Result<(Menu, Vec<(Item, Entry)>), String> {
    let menu = Menu::new();
    let mut items = Vec::new();
    for (i, line) in Item::ALL {
        if line {
            menu.append(&PredefinedMenuItem::separator()).map_err(|e| e.to_string())?;
        }
        let e = Entry::new(i, now);
        menu.append(e.item()).map_err(|e| e.to_string())?;
        items.push((i, e));
    }
    Ok((menu, items))
}

impl Tray {
    pub fn new(tx: Tx) -> Result<Tray, String> {
        let tx = std::sync::Mutex::new(tx);
        MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |e: MenuEvent| {
            if let Ok(tx) = tx.lock() {
                let _ = tx.send_event(AppEvent::Menu(e.id.0));
            }
        })));
        let (menu, items) = build_menu(&Now::default())?;
        Ok(Tray { icon: build_icon(menu)?, items, shows: None })
    }

    /// The same menu in another language.
    pub fn rename(&mut self) {
        if let Ok((menu, items)) = build_menu(&self.shows.unwrap_or_default()) {
            self.icon.set_menu(Some(Box::new(menu)));
            (self.items, self.shows) = (items, None);
        }
    }

    /// Something was clicked: look at the ticks again.
    pub fn clicked(&mut self) {
        self.shows = None;
    }

    /// Bring it in line with how things stand. Costs nothing when nothing has changed.
    pub fn sync(&mut self, now: Now) {
        if self.shows.replace(now) == Some(now) {
            return;
        }
        for (i, e) in &self.items {
            match e {
                Entry::Plain(m) => {
                    m.set_text(i.label(&now));
                    m.set_enabled(i.works(&now));
                }
                Entry::Tick(m) => m.set_checked(i.ticked(&now) == Some(true)),
            }
        }
    }
}

fn build_icon(menu: Menu) -> Result<TrayIcon, String> {
    // a white pill reads on the usual dark panels and task bars
    const SIZE: u32 = 32;
    let icon = Icon::from_rgba(crate::draw::tray_icon_rgba(SIZE, (1.0, 1.0, 1.0)), SIZE, SIZE).map_err(|e| e.to_string())?;
    TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_tooltip("creative-island")
        .with_icon(icon)
        .build()
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_item_is_found_again() {
        for (i, _) in Item::ALL {
            assert_eq!(Item::from_key(i.key()), Some(i));
        }
        assert_eq!(Item::from_key("timer"), None);
    }

    #[test]
    fn shows_only_what_works() {
        let none = Now::default();
        let off = |n: &Now| Item::ALL.into_iter().map(|(i, _)| i).filter(|i| !i.works(n)).collect::<Vec<_>>();
        assert_eq!(off(&none), [Item::Previous, Item::Play, Item::Next, Item::Finance]);
        let now = Now { media: true, playing: true, next: true, finance: true, pinned: true, ..none };
        assert_eq!(off(&now), [Item::Previous]);
        assert_eq!((Item::Play.label(&none), Item::Play.label(&now)), ("Play", "Pause"));
        assert_eq!((Item::Pin.ticked(&now), Item::Pomodoro.ticked(&now), Item::Open.ticked(&now)), (Some(true), Some(false), None));
    }
}
