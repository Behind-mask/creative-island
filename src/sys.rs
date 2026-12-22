//! Small things each system does its own way: opening a link or a file, a chime, fetching a
//! web address, starting at login.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// A command that opens no console window on Windows.
fn quiet(program: &str) -> Command {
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
    } else if cfg!(target_os = "macos") {
        quiet("open").arg(url).spawn()
    } else {
        quiet("xdg-open").arg(url).spawn()
    };
    if let Err(e) = r {
        eprintln!("creative-island: could not open {url}: {e}");
    }
}

/// Open a text file in a text editor.
pub fn open_text_file(path: &Path) {
    let r = if cfg!(target_os = "windows") {
        quiet("notepad").arg(path).spawn()
    } else if cfg!(target_os = "macos") {
        quiet("open").arg("-t").arg(path).spawn()
    } else {
        quiet("xdg-open").arg(path).spawn()
    };
    if let Err(e) = r {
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
    #[cfg(target_os = "macos")]
    {
        let _ = quiet("afplay").arg("/System/Library/Sounds/Glass.aiff").spawn();
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let oga = "/usr/share/sounds/freedesktop/stereo/complete.oga";
        if quiet("paplay").arg(oga).spawn().is_err() {
            let _ = quiet("canberra-gtk-play").args(["-i", "complete"]).spawn();
        }
    }
}

/// Fetch a web address with the system's `curl` (on Windows 10 and later, macOS and Linux).
/// At most 10 MB, 20 seconds.
pub fn fetch(url: &str) -> Result<Vec<u8>, String> {
    let url = match url.strip_prefix("webcal://") {
        Some(rest) => format!("https://{rest}"),
        None => url.to_string(),
    };
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return Err("not a web address".into());
    }
    let mut c = quiet("curl");
    c.args(["-fsSL", "--max-time", "20", "--max-filesize", "10000000", "--"]).arg(&url);
    c.stdout(Stdio::piped()).stderr(Stdio::piped());
    let out = c.output().map_err(|e| format!("curl: {e}"))?;
    if !out.status.success() {
        let msg = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(if msg.is_empty() { format!("curl failed ({})", out.status) } else { msg });
    }
    Ok(out.stdout)
}

// -- start at login ---------------------------------------------------------

fn exe() -> Option<PathBuf> {
    std::env::current_exe().ok()
}

#[cfg(all(unix, not(target_os = "macos")))]
fn autostart_file() -> PathBuf {
    crate::settings::config_dir().parent().map(Path::to_path_buf).unwrap_or_default()
        .join("autostart/creative-island.desktop")
}

#[cfg(target_os = "macos")]
fn autostart_file() -> PathBuf {
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    home.join("Library/LaunchAgents/io.github.creative-island.plist")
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
        #[cfg(target_os = "macos")]
        let text = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
             <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
             <plist version=\"1.0\"><dict>\n\
             <key>Label</key><string>io.github.creative-island</string>\n\
             <key>ProgramArguments</key><array><string>{}</string></array>\n\
             <key>RunAtLoad</key><true/>\n\
             </dict></plist>\n",
            xml_escape(&exe.display().to_string())
        );
        #[cfg(not(target_os = "macos"))]
        let text = format!(
            "[Desktop Entry]\nType=Application\nName=creative-island\n\
             Comment=A pill at the top of the screen for music, timers and meetings\n\
             Exec=\"{}\"\nX-GNOME-Autostart-enabled=true\n",
            exe.display().to_string().replace('\\', "\\\\").replace('"', "\\\"")
        );
        std::fs::write(&f, text).map_err(|e| e.to_string())
    }
}

#[cfg(target_os = "macos")]
fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}
