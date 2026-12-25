//! The system's window to choose a file. It runs beside the app, which hears what was chosen.

use std::path::PathBuf;

use crate::i18n::t;
use crate::model::{AppEvent, Tx};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum What {
    Picture,
    /// For a widget: it stays where it is.
    Photo,
    /// For the desktop: it stays where it is, too.
    Wallpaper,
    Calendar,
    Sound,
}

impl What {
    fn title(self) -> &'static str {
        t(match self {
            What::Picture | What::Photo | What::Wallpaper => "pick.picture",
            What::Calendar => "calendar.import",
            What::Sound => "prayer.choose",
        })
    }

    fn endings(self) -> &'static [&'static str] {
        match self {
            What::Picture | What::Photo | What::Wallpaper => &["*.png", "*.jpg", "*.jpeg", "*.webp"],
            What::Calendar => &["*.ics", "*.ical"],
            What::Sound => &["*.mp3", "*.ogg", "*.oga", "*.opus", "*.wav", "*.flac", "*.m4a", "*.aac", "*.wma"],
        }
    }
}

/// Ask for a file; an `AppEvent` has the answer. Nothing comes when it is called off.
pub fn start(what: What, tx: Tx) {
    let _ = std::thread::Builder::new().name("choose a file".into()).spawn(move || {
        let Some(file) = choose(what).transpose() else { return };
        let _ = tx.send_event(match what {
            What::Picture => {
                let read = |p: PathBuf| std::fs::read(p).map_err(|e| e.to_string());
                AppEvent::Picture(file.and_then(read).and_then(|b| crate::note::keep_picture(&b)))
            }
            What::Photo => AppEvent::Photo(file),
            What::Wallpaper => AppEvent::Tool(crate::dock::modules::tools::News::Paper(file)),
            What::Sound => AppEvent::SoundFile(file.map(|p| p.display().to_string())),
            What::Calendar => AppEvent::CalendarFile(file.and_then(|p| crate::calendar::take_file(&p))),
        });
    });
}

#[cfg(unix)]
fn choose(what: What) -> Result<Option<PathBuf>, String> {
    use std::process::Stdio;
    let filter = what.endings().join(" ");
    let home = std::env::var("HOME").unwrap_or_else(|_| "/".into());
    let zenity = vec!["--file-selection".to_string(), format!("--title={}", what.title()), format!("--file-filter={filter}")];
    let kdialog = vec!["--title".into(), what.title().into(), "--getopenfilename".into(), home, filter];
    let kde = std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|d| d.contains("KDE"));
    let mut all = [("zenity", zenity), ("kdialog", kdialog)];
    if kde {
        all.reverse();
    }
    for (program, args) in all {
        // (1: called off)
        if let Ok(out) = crate::sys::quiet(program).args(args).stdout(Stdio::piped()).output() {
            let path = String::from_utf8_lossy(&out.stdout).trim_end_matches('\n').to_string();
            return Ok((out.status.success() && !path.is_empty()).then(|| path.into()));
        }
    }
    Err(t("pick.no_program").into())
}

#[cfg(windows)]
fn choose(what: What) -> Result<Option<PathBuf>, String> {
    use windows::core::{PCWSTR, PWSTR};
    use windows::Win32::UI::Controls::Dialogs::{GetOpenFileNameW, OFN_FILEMUSTEXIST, OFN_HIDEREADONLY, OFN_NOCHANGEDIR, OPENFILENAMEW};
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (title, endings) = (wide(what.title()), what.endings().join(";"));
    let mut filter = wide(&endings);
    filter.extend(wide(&endings));
    filter.push(0);
    let mut name = [0u16; 2048];
    let mut o = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as u32,
        lpstrFilter: PCWSTR(filter.as_ptr()),
        lpstrFile: PWSTR(name.as_mut_ptr()),
        nMaxFile: name.len() as u32,
        lpstrTitle: PCWSTR(title.as_ptr()),
        Flags: OFN_FILEMUSTEXIST | OFN_HIDEREADONLY | OFN_NOCHANGEDIR,
        ..Default::default()
    };
    // SAFETY: the buffers outlive the call, and it knows how long the one for the name is.
    let ok = unsafe { GetOpenFileNameW(&mut o) }.as_bool();
    let end = name.iter().position(|c| *c == 0).unwrap_or(0);
    Ok((ok && end > 0).then(|| String::from_utf16_lossy(&name[..end]).into()))
}
