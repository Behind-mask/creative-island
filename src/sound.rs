//! Playing a sound file someone chose (an adhan, a melody), until it ends or is stopped.

use crate::model::{AppEvent, Tx};

pub use system::Player;

#[cfg(unix)]
mod system {
    use std::path::Path;
    use std::process::Child;
    use std::sync::{Arc, Mutex, PoisonError};
    use std::time::Duration;

    use super::*;
    use crate::i18n::t;

    /// Programs that play a file. The first two know every kind.
    const PLAYERS: &[(&str, &[&str])] = &[
        ("mpv", &["--no-video", "--really-quiet", "--no-terminal"]),
        ("ffplay", &["-nodisp", "-autoexit", "-loglevel", "quiet"]),
        ("pw-play", &[]),
        ("paplay", &[]),
    ];

    #[derive(Default)]
    struct State {
        child: Option<Child>,
        stopped: bool,
    }

    pub struct Player(Arc<Mutex<State>>);

    impl Player {
        /// An `AppEvent::SoundOver` comes at the end, or with what went wrong.
        pub fn start(file: &str, tx: Tx) -> Player {
            let state = Arc::new(Mutex::new(State::default()));
            let (own, file) = (state.clone(), file.to_string());
            let _ = std::thread::Builder::new().name("sound".into()).spawn(move || {
                if let Some(result) = play(&own, Path::new(&file)) {
                    let _ = tx.send_event(AppEvent::SoundOver(result));
                }
            });
            Player(state)
        }
    }

    impl Drop for Player {
        fn drop(&mut self) {
            let mut s = self.0.lock().unwrap_or_else(PoisonError::into_inner);
            s.stopped = true;
            if let Some(c) = &mut s.child {
                let _ = c.kill();
                let _ = c.wait();
            }
        }
    }

    /// None: it was stopped.
    fn play(state: &Mutex<State>, file: &Path) -> Option<Result<(), String>> {
        if !file.is_file() {
            return Some(Err(t("sound.gone").into()));
        }
        for (program, args) in PLAYERS {
            {
                let mut s = state.lock().unwrap_or_else(PoisonError::into_inner);
                if s.stopped {
                    return None;
                }
                let Ok(child) = crate::sys::quiet(program).args(*args).arg(file).spawn() else { continue };
                s.child = Some(child);
            }
            loop {
                std::thread::sleep(Duration::from_millis(200));
                let mut s = state.lock().unwrap_or_else(PoisonError::into_inner);
                if s.stopped {
                    return None;
                }
                match s.child.as_mut().map(|c| c.try_wait()) {
                    Some(Ok(None)) => {}
                    Some(Ok(Some(status))) if status.success() => return Some(Ok(())),
                    _ => break, // it does not know this kind of file: the next one
                }
            }
        }
        Some(Err(t("sound.cannot").into()))
    }
}

#[cfg(windows)]
mod system {
    use windows::core::HSTRING;
    use windows::Foundation::{TypedEventHandler, Uri};
    use windows::Media::Core::MediaSource;
    use windows::Media::Playback::MediaPlayer;

    use super::*;
    use crate::i18n::t;

    pub struct Player(Option<MediaPlayer>);

    impl Player {
        /// An `AppEvent::SoundOver` comes at the end, or with what went wrong.
        pub fn start(file: &str, tx: Tx) -> Player {
            if !std::path::Path::new(file).is_file() {
                let _ = tx.send_event(AppEvent::SoundOver(Err(t("sound.gone").into())));
                return Player(None);
            }
            let made = make(file, tx.clone());
            if made.is_err() {
                let _ = tx.send_event(AppEvent::SoundOver(Err(t("sound.cannot").into())));
            }
            Player(made.ok())
        }
    }

    fn make(file: &str, tx: Tx) -> windows::core::Result<MediaPlayer> {
        let p = MediaPlayer::new()?;
        p.CommandManager()?.SetIsEnabled(false)?; // it is no music for the player controls
        let end = tx.clone();
        p.MediaEnded(&TypedEventHandler::new(move |_, _| {
            let _ = end.send_event(AppEvent::SoundOver(Ok(())));
            Ok(())
        }))?;
        p.MediaFailed(&TypedEventHandler::new(move |_, _| {
            let _ = tx.send_event(AppEvent::SoundOver(Err(t("sound.cannot").into())));
            Ok(())
        }))?;
        p.SetSource(&MediaSource::CreateFromUri(&Uri::CreateUri(&HSTRING::from(address(file)))?)?)?;
        p.Play()?;
        Ok(p)
    }

    /// "C:\My music\a#b.mp3" as an address.
    fn address(file: &str) -> String {
        let mut out = String::from("file:///");
        for b in file.replace('\\', "/").bytes() {
            match b {
                b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'/' | b':' | b'-' | b'_' | b'.' => out.push(b as char),
                _ => out.push_str(&format!("%{b:02X}")),
            }
        }
        out
    }

    impl Drop for Player {
        fn drop(&mut self) {
            if let Some(p) = &self.0 {
                let _ = p.Pause();
                let _ = p.Close();
            }
        }
    }
}
