//! Playing a sound file (an adhan or a melody someone chose, a voice memo), until it ends or is
//! stopped.

pub use system::Player;

#[cfg(unix)]
mod system {
    use std::path::Path;
    use std::process::Child;
    use std::sync::{Arc, Mutex, PoisonError};
    use std::time::Duration;

    use crate::i18n::t;

    /// Programs that play a file. The first two know every kind.
    const PLAYERS: &[(&str, &[&str])] = &[
        ("mpv", &["--no-video", "--really-quiet", "--no-terminal"]),
        ("ffplay", &["-nodisp", "-autoexit", "-loglevel", "quiet"]),
        ("pw-play", &[]),
        ("paplay", &[]),
        ("aplay", &["-q"]),
    ];

    /// aplay takes what it does not know for plain samples: noise. It gets only what it knows.
    fn takes(program: &str, file: &Path) -> bool {
        program != "aplay" || file.extension().is_some_and(|e| e.eq_ignore_ascii_case("wav"))
    }

    #[derive(Default)]
    struct State {
        child: Option<Child>,
        stopped: bool,
    }

    pub struct Player(Arc<Mutex<State>>);

    impl Player {
        /// `over` is called at the end, or with what went wrong; not when it is stopped.
        pub fn start(file: &Path, over: impl Fn(Result<(), String>) + Send + Sync + 'static) -> Player {
            let state = Arc::new(Mutex::new(State::default()));
            let (own, file) = (state.clone(), file.to_path_buf());
            let _ = std::thread::Builder::new().name("sound".into()).spawn(move || {
                if let Some(result) = play(&own, &file) {
                    over(result);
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
        for (program, args) in PLAYERS.iter().filter(|(p, _)| takes(p, file)) {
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
    use std::path::Path;
    use std::sync::Arc;

    use windows::core::HSTRING;
    use windows::Foundation::{TypedEventHandler, Uri};
    use windows::Media::Core::MediaSource;
    use windows::Media::Playback::MediaPlayer;

    use crate::i18n::t;

    pub struct Player(Option<MediaPlayer>);

    impl Player {
        /// `over` is called at the end, or with what went wrong; not when it is stopped.
        pub fn start(file: &Path, over: impl Fn(Result<(), String>) + Send + Sync + 'static) -> Player {
            if !file.is_file() {
                over(Err(t("sound.gone").into()));
                return Player(None);
            }
            let over: Over = Arc::new(over);
            let made = make(&file.to_string_lossy(), over.clone());
            if made.is_err() {
                over(Err(t("sound.cannot").into()));
            }
            Player(made.ok())
        }
    }

    type Over = Arc<dyn Fn(Result<(), String>) + Send + Sync>;

    fn make(file: &str, over: Over) -> windows::core::Result<MediaPlayer> {
        let p = MediaPlayer::new()?;
        p.CommandManager()?.SetIsEnabled(false)?; // it is no music for the player controls
        let end = over.clone();
        p.MediaEnded(&TypedEventHandler::new(move |_, _| {
            end(Ok(()));
            Ok(())
        }))?;
        p.MediaFailed(&TypedEventHandler::new(move |_, _| {
            over(Err(t("sound.cannot").into()));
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

#[cfg(test)]
mod tests {
    use std::sync::mpsc::channel;
    use std::time::{Duration, Instant};

    use super::*;

    /// Needs a sound card: `cargo test -- --ignored a_sound_is_heard_and_stopped`.
    #[test]
    #[ignore]
    fn a_sound_is_heard_and_stopped() {
        let dir = crate::store::TestDir::new("sound");
        // (two seconds of silence, 8000 samples each)
        let (file, bytes) = (dir.0.join("Voice memo 1 (2).wav"), 32_000u32);
        let mut wav = b"RIFF".to_vec();
        wav.extend((36 + bytes).to_le_bytes());
        wav.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0\x40\x1f\0\0\x80\x3e\0\0\x02\0\x10\0data");
        wav.extend(bytes.to_le_bytes());
        wav.resize(wav.len() + bytes as usize, 0);
        std::fs::write(&file, wav).unwrap();
        let play = |f: &std::path::Path| {
            let (tx, rx) = channel();
            (Player::start(f, move |r| _ = tx.send(r)), rx)
        };
        let (begun, (_player, over)) = (Instant::now(), play(&file));
        assert_eq!(over.recv_timeout(Duration::from_secs(15)), Ok(Ok(())));
        assert!(begun.elapsed() > Duration::from_millis(1500), "{:?}", begun.elapsed());
        let (player, over) = play(&file);
        std::thread::sleep(Duration::from_millis(500));
        drop(player);
        assert!(over.recv_timeout(Duration::from_secs(3)).is_err(), "stopped, not over");
        let (_player, over) = play(&dir.0.join("gone.wav"));
        assert!(matches!(over.recv_timeout(Duration::from_secs(3)), Ok(Err(_))));
    }
}
