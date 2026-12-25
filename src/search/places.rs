//! The pages of Windows' settings that Search knows.

pub struct Page {
    /// After "ms-settings:".
    pub page: &'static str,
    pub title: &'static str,
    /// Other words for it, in English: many know these, whatever language they use.
    pub more: &'static [&'static str],
}

pub const ALL: &[Page] = &[
    Page { page: "display", title: "win.display", more: &["screen", "monitor", "resolution", "scale", "brightness"] },
    Page { page: "nightlight", title: "win.night", more: &["night", "light", "blue"] },
    Page { page: "sound", title: "win.sound", more: &["audio", "speaker", "microphone", "volume", "output"] },
    Page { page: "notifications", title: "win.notify", more: &["alerts", "do", "not", "disturb"] },
    Page { page: "powersleep", title: "win.power", more: &["battery", "sleep", "energy", "saver"] },
    Page { page: "storagesense", title: "win.storage", more: &["disk", "space", "clean", "up", "drive"] },
    Page { page: "multitasking", title: "win.multitask", more: &["snap", "windows", "desktops"] },
    Page { page: "clipboard", title: "win.clipboard", more: &["copy", "paste", "history"] },
    Page { page: "about", title: "win.about", more: &["system", "version", "specifications", "name", "pc"] },
    Page { page: "bluetooth", title: "win.bluetooth", more: &["devices", "pair", "headphones"] },
    Page { page: "printers", title: "win.printers", more: &["print", "scanner"] },
    Page { page: "mousetouchpad", title: "win.mouse", more: &["pointer", "cursor", "scroll"] },
    Page { page: "devices-touchpad", title: "win.touchpad", more: &["gestures", "trackpad"] },
    Page { page: "usb", title: "win.usb", more: &["ports"] },
    Page { page: "network-wifi", title: "win.wifi", more: &["wireless", "internet", "network", "wlan"] },
    Page { page: "network-status", title: "win.network", more: &["internet", "ethernet", "ip"] },
    Page { page: "network-vpn", title: "win.vpn", more: &[] },
    Page { page: "network-mobilehotspot", title: "win.hotspot", more: &["tethering", "share"] },
    Page { page: "network-proxy", title: "win.proxy", more: &[] },
    Page { page: "personalization-background", title: "win.background", more: &["wallpaper", "picture", "desktop"] },
    Page { page: "colors", title: "win.colours", more: &["dark", "mode", "light", "theme", "accent", "color"] },
    Page { page: "themes", title: "win.themes", more: &["personalization"] },
    Page { page: "lockscreen", title: "win.lockscreen", more: &["lock", "picture"] },
    Page { page: "taskbar", title: "win.taskbar", more: &["tray", "icons"] },
    Page { page: "fonts", title: "win.fonts", more: &["typeface"] },
    Page { page: "appsfeatures", title: "win.apps", more: &["uninstall", "remove", "programs", "installed"] },
    Page { page: "defaultapps", title: "win.defaults", more: &["browser", "open", "with"] },
    Page { page: "startupapps", title: "win.startup", more: &["autostart", "boot"] },
    Page { page: "yourinfo", title: "win.account", more: &["user", "profile", "email"] },
    Page { page: "signinoptions", title: "win.signin", more: &["password", "pin", "fingerprint", "face", "hello"] },
    Page { page: "dateandtime", title: "win.date", more: &["time", "zone", "clock"] },
    Page { page: "regionlanguage", title: "win.language", more: &["region", "keyboard", "layout"] },
    Page { page: "typing", title: "win.keyboard", more: &["typing", "autocorrect"] },
    Page { page: "gaming-gamemode", title: "win.game", more: &["xbox"] },
    Page { page: "easeofaccess", title: "win.access", more: &["ease", "of", "access", "magnifier", "narrator"] },
    Page { page: "privacy", title: "win.privacy", more: &["permissions"] },
    Page { page: "privacy-webcam", title: "win.camera", more: &["webcam", "permission"] },
    Page { page: "privacy-microphone", title: "win.microphone", more: &["permission"] },
    Page { page: "windowsupdate", title: "win.update", more: &["updates", "upgrade"] },
    Page { page: "recovery", title: "win.recovery", more: &["reset", "restore"] },
    Page { page: "windowsdefender", title: "win.security", more: &["antivirus", "defender", "virus", "firewall"] },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_once_and_with_a_name() {
        for (i, p) in ALL.iter().enumerate() {
            assert!(!crate::i18n::t(p.title).is_empty() && crate::i18n::t(p.title) != p.title, "{}", p.title);
            assert!(p.page.chars().all(|c| c.is_ascii_lowercase() || c == '-') && !ALL[..i].iter().any(|o| o.page == p.page), "{}", p.page);
        }
    }
}
