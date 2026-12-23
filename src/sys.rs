//! Small things each system does its own way: opening a link or a file, a chime, fetching a
//! web address, starting at login.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// A command that opens no console window on Windows.
pub fn quiet(program: &str) -> Command {
    let mut c = Command::new(program);
    c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    c
}

/// Open a web link (a meeting's Join link) in the default browser or app.
pub fn open_url(url: &str) {
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return;
    }
    let r = if cfg!(target_os = "windows") {
        quiet("rundll32").args(["url.dll,FileProtocolHandler", url]).spawn()
    } else {
        quiet("xdg-open").arg(url).spawn()
    };
    if let Err(e) = r {
        eprintln!("creative-island: could not open {url}: {e}");
    }
}

/// A page of the system's own settings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Panel {
    /// Which programs may know where the computer is.
    Location,
    Wifi,
    Bluetooth,
}

/// Open it (on Windows; elsewhere each desktop has its own).
pub fn open_panel(p: Panel) {
    let page = match p {
        Panel::Location => "ms-settings:privacy-location",
        Panel::Wifi => "ms-settings:network-wifi",
        Panel::Bluetooth => "ms-settings:bluetooth",
    };
    if cfg!(windows) {
        if let Err(e) = quiet("explorer").arg(page).spawn() {
            eprintln!("creative-island: could not open {page}: {e}");
        }
    }
}

/// Open a text file in a text editor.
pub fn open_text_file(path: &Path) {
    let r = if cfg!(target_os = "windows") {
        quiet("notepad").arg(path).spawn()
    } else {
        quiet("xdg-open").arg(path).spawn()
    };
    if let Err(e) = r {
        eprintln!("creative-island: could not open {}: {e}", path.display());
    }
}

/// Open a file or folder with the program for it.
pub fn open_file(path: &Path) {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows::core::{w, PCWSTR};
        use windows::Win32::UI::Shell::ShellExecuteW;
        use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
        // SAFETY: the name ends in a zero and outlives the call.
        unsafe { ShellExecuteW(None, w!("open"), PCWSTR(wide.as_ptr()), None, None, SW_SHOWNORMAL) };
    }
    #[cfg(unix)]
    if let Err(e) = quiet("xdg-open").arg(path).spawn() {
        eprintln!("creative-island: could not open {}: {e}", path.display());
    }
}

/// The timer is done.
pub fn chime() {
    #[cfg(windows)]
    {
        use windows::core::w;
        use windows::Win32::Media::Audio::{PlaySoundW, SND_ALIAS, SND_ASYNC, SND_NODEFAULT};
        unsafe {
            let _ = PlaySoundW(w!("SystemNotification"), None, SND_ALIAS | SND_ASYNC | SND_NODEFAULT);
        }
    }
    #[cfg(unix)]
    {
        let oga = "/usr/share/sounds/freedesktop/stereo/complete.oga";
        if quiet("paplay").arg(oga).spawn().is_err() {
            let _ = quiet("canberra-gtk-play").args(["-i", "complete"]).spawn();
        }
    }
}

/// Fetch a web address the user or a player gave. At most 10 MB, 20 seconds.
pub fn fetch(url: &str) -> Result<Vec<u8>, String> {
    let url = match url.strip_prefix("webcal://") {
        Some(rest) => format!("https://{rest}"),
        None => url.to_string(),
    };
    let r = crate::net::Request::get(&url).allow_http().send()?;
    if r.ok() { Ok(r.body) } else { Err(crate::i18n::tf("net.status", &[("status", &r.status.to_string())])) }
}

// -- start at login ---------------------------------------------------------

fn exe() -> Option<PathBuf> {
    std::env::current_exe().ok()
}

#[cfg(unix)]
fn autostart_file() -> PathBuf {
    crate::settings::config_dir().parent().map(Path::to_path_buf).unwrap_or_default()
        .join("autostart/creative-island.desktop")
}

#[cfg(windows)]
const RUN_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";

pub fn autostart_enabled() -> bool {
    #[cfg(windows)]
    {
        quiet("reg").args(["query", RUN_KEY, "/v", "creative-island"]).status().is_ok_and(|s| s.success())
    }
    #[cfg(not(windows))]
    {
        autostart_file().exists()
    }
}

pub fn set_autostart(on: bool) -> Result<(), String> {
    let exe = exe().ok_or("can't tell where the program is")?;
    #[cfg(windows)]
    {
        let st = if on {
            let cmd = format!("\"{}\"", exe.display());
            quiet("reg").args(["add", RUN_KEY, "/v", "creative-island", "/t", "REG_SZ", "/d"]).arg(cmd).arg("/f").status()
        } else {
            quiet("reg").args(["delete", RUN_KEY, "/v", "creative-island", "/f"]).status()
        };
        return match st {
            Ok(s) if s.success() => Ok(()),
            Ok(s) => Err(format!("reg.exe: {s}")),
            Err(e) => Err(e.to_string()),
        };
    }
    #[cfg(not(windows))]
    {
        let f = autostart_file();
        if !on {
            return match std::fs::remove_file(&f) {
                Ok(()) => Ok(()),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
                Err(e) => Err(e.to_string()),
            };
        }
        if let Some(d) = f.parent() {
            std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
        }
        let text = format!(
            "[Desktop Entry]\nType=Application\nName=creative-island\n\
             Comment=A pill at the top of the screen for music, timers and meetings\n\
             Exec=\"{}\"\nX-GNOME-Autostart-enabled=true\n",
            exe.display().to_string().replace('\\', "\\\\").replace('"', "\\\"")
        );
        std::fs::write(&f, text).map_err(|e| e.to_string())
    }
}
