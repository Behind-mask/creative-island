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

/// A Teams meeting's web link in the form the Teams app is registered for (msteams:). None for
/// any other link.
#[cfg(any(target_os = "linux", test))]
fn teams_app_link(url: &str) -> Option<String> {
    let rest = url.strip_prefix("https://")?;
    let (host, path) = rest.split_once('/')?;
    let teams = ["teams.microsoft.com", "teams.live.com", "teams.cloud.microsoft"].contains(&host);
    let meeting = path.starts_with("l/meetup-join/") || path.starts_with("meet/");
    (teams && meeting).then(|| format!("msteams://{rest}"))
}

/// Is a program installed for msteams: links?
#[cfg(target_os = "linux")]
fn has_teams_app() -> bool {
    Command::new("xdg-mime")
        .args(["query", "default", "x-scheme-handler/msteams"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .is_ok_and(|o| !o.stdout.trim_ascii().is_empty())
}

/// Open a web link (a meeting's Join link) in the default browser or app. On Linux a Teams
/// meeting opens in the Teams app if there is one.
pub fn open_url(url: &str) {
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return;
    }
    #[cfg(target_os = "linux")]
    if let Some(link) = teams_app_link(url) {
        let web = url.to_string();
        // on its own thread: asking for the program takes a moment
        std::thread::spawn(move || open_with_system(if has_teams_app() { &link } else { &web }));
        return;
    }
    open_with_system(url);
}

fn open_with_system(url: &str) {
    let r = if cfg!(target_os = "windows") {
        quiet("rundll32").args(["url.dll,FileProtocolHandler", url]).spawn()
    } else {
        quiet("xdg-open").arg(url).spawn()
    };
    if let Err(e) = r {
        eprintln!("creative-island: could not open {url}: {e}");
    }
}

/// One of the pages that Windows' settings have: after "ms-settings:".
pub fn open_settings_page(page: &str) {
    if page.chars().all(|c| c.is_ascii_lowercase() || c == '-') {
        open_with_system(&format!("ms-settings:{page}"));
    }
}

/// Start this program with more rights: Windows asks first.
#[cfg(windows)]
pub fn open_as_admin(file: &str) {
    let file = windows::core::HSTRING::from(file);
    // (it waits for the answer)
    let _ = std::thread::Builder::new().name("open".into()).spawn(move || {
        crate::control::prepare_thread();
        // SAFETY: both texts outlive the call.
        unsafe { windows::Win32::UI::Shell::ShellExecuteW(None, windows::core::w!("runas"), &file, None, None, windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL) };
    });
}

#[cfg(unix)]
pub fn open_as_admin(_: &str) {}

/// A page of the system's own settings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Panel {
    /// Which programs may know where the computer is.
    Location,
    Wifi,
    Bluetooth,
    Sound,
    /// Which programs may use the camera.
    Camera,
    NearShare,
    Energy,
    Vpn,
    Accessibility,
    Colour,
    CameraEffects,
    /// The phone that belongs to this computer.
    Phone,
}

/// Open it (on Windows; elsewhere each desktop has its own).
pub fn open_panel(p: Panel) {
    let page = match p {
        Panel::Location => "ms-settings:privacy-location",
        Panel::Wifi => "ms-settings:network-wifi",
        Panel::Bluetooth => "ms-settings:bluetooth",
        Panel::Sound => "ms-settings:sound",
        Panel::Camera => "ms-settings:privacy-webcam",
        Panel::NearShare => "ms-settings:crossdevice",
        Panel::Energy => "ms-settings:batterysaver",
        Panel::Vpn => "ms-settings:network-vpn",
        Panel::Accessibility => "ms-settings:easeofaccess",
        Panel::Colour => "ms-settings:display",
        Panel::CameraEffects => "ms-settings:camera",
        Panel::Phone => "ms-settings:mobile-devices",
    };
    if cfg!(windows) {
        if let Err(e) = quiet("explorer").arg(page).spawn() {
            eprintln!("creative-island: could not open {page}: {e}");
        }
    }
}

/// Open its folder, with the file chosen where the system can do that.
pub fn show_in_folder(path: &Path) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // (explorer wants the quotes just there)
        if let Err(e) = quiet("explorer").raw_arg(format!("/select,\"{}\"", path.display())).spawn() {
            eprintln!("creative-island: could not open the folder of {}: {e}", path.display());
        }
    }
    #[cfg(unix)]
    open_file(path.parent().unwrap_or(path));
}

/// Open a picture in the program that edits it; where there is none, in the one that shows it.
pub fn edit_picture(path: &Path) {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows::core::{w, PCWSTR};
        use windows::Win32::UI::Shell::ShellExecuteW;
        use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
        // SAFETY: the name ends in a zero and outlives the call. (32 and less: it did not work)
        if unsafe { ShellExecuteW(None, w!("edit"), PCWSTR(wide.as_ptr()), None, None, SW_SHOWNORMAL) }.0 as usize > 32 {
            return;
        }
    }
    open_file(path);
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

/// The system's own list of what runs. False: there is none here.
pub fn task_manager() -> bool {
    if cfg!(windows) {
        let root = std::env::var_os("SystemRoot").map_or(PathBuf::from(r"C:\Windows"), PathBuf::from);
        open_file(&root.join(r"System32\Taskmgr.exe"));
        return true;
    }
    // (the one of each desktop; then others)
    const ALL: [&str; 10] = [
        "xfce4-taskmanager", "gnome-system-monitor", "plasma-systemmonitor", "ksysguard", "mate-system-monitor", "lxtask", "qps", "gnome-usage", "missioncenter", "stacer",
    ];
    ALL.iter().any(|p| match quiet(p).spawn() {
        Ok(mut c) => {
            let _ = std::thread::Builder::new().name("task manager".into()).spawn(move || c.wait());
            true
        }
        Err(_) => false,
    })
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
    autostart(on, &exe)
}

/// Another copy is to start instead of this one.
pub fn autostart_with(exe: &Path) -> Result<(), String> {
    autostart(true, exe)
}

fn autostart(on: bool, exe: &Path) -> Result<(), String> {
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

#[cfg(test)]
mod tests {
    use super::teams_app_link;

    #[test]
    fn only_teams_meetings_go_to_the_teams_app() {
        assert_eq!(
            teams_app_link("https://teams.microsoft.com/l/meetup-join/19%3ameeting_a/0?context=%7B%7D").as_deref(),
            Some("msteams://teams.microsoft.com/l/meetup-join/19%3ameeting_a/0?context=%7B%7D")
        );
        assert_eq!(teams_app_link("https://teams.live.com/meet/123?p=x").as_deref(), Some("msteams://teams.live.com/meet/123?p=x"));
        for other in ["https://teams.microsoft.com/", "https://zoom.us/j/1", "https://meet.google.com/abc",
                      "https://teams.microsoft.com.evil.example/meet/1", "http://teams.live.com/meet/1"] {
            assert_eq!(teams_app_link(other), None, "{other}");
        }
    }
}
