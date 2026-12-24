//! Watching the output volume, per operating system: each change is sent as
//! `AppEvent::Volume` (0..100 and muted), and so is the first reading. Also sets it.
//!   Linux:   `pactl subscribe` (PulseAudio, or PipeWire's pulse server)
//!   Windows: the default output device's endpoint volume, read 4 times a second
//!            (and at once when Windows shows its own volume popup)

use std::sync::mpsc::{channel, Sender};

use crate::model::{AppEvent, Tx};

/// A new volume (0..100), or mute on or off, or both.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Set {
    pub level: Option<f64>,
    pub muted: Option<bool>,
}

impl Set {
    /// This one, then `later`, in one go.
    fn then(self, later: Set) -> Set {
        Set { level: later.level.or(self.level), muted: later.muted.or(self.muted) }
    }
}

struct Last(Option<(i64, bool)>);

impl Last {
    /// Send it if it is news. False once the window is gone.
    fn report(&mut self, tx: &Tx, level: f64, muted: bool) -> bool {
        let now = ((level * 10.0).round() as i64, muted);
        let before = self.0.replace(now);
        before == Some(now) || tx.send_event(AppEvent::Volume { level, muted, changed: before.is_some() }).is_ok()
    }
}

/// Something hints at a change: read the volume at once instead of at the next turn.
#[cfg(windows)]
pub fn look_now() {
    imp::look_now();
}

/// Another output is in use now: read that one's volume.
#[cfg(windows)]
pub fn new_output() {
    imp::NEW.store(true, std::sync::atomic::Ordering::Relaxed);
    imp::look_now();
}

/// Watch it, and set what comes in on the returned channel.
pub fn start(tx: Tx) -> Sender<Set> {
    let _ = std::thread::Builder::new().name("volume".into()).spawn(move || imp::run(tx));
    let (stx, srx) = channel::<Set>();
    let _ = std::thread::Builder::new().name("volume-set".into()).spawn(move || {
        while let Ok(first) = srx.recv() {
            // a slider sends more than the system takes: only the latest counts
            imp::set(srx.try_iter().fold(first, Set::then));
        }
    });
    stx
}

#[cfg(unix)]
mod imp {
    use std::io::{BufRead, BufReader};
    use std::process::{Command, Stdio};

    use super::{Last, Set, Tx};

    pub fn set(s: Set) {
        let pactl = |what: &str, value: &str| {
            let _ = crate::sys::quiet("pactl").args([what, "@DEFAULT_SINK@", value]).status();
        };
        if let Some(l) = s.level {
            pactl("set-sink-volume", &format!("{}%", l.clamp(0.0, 100.0).round()));
        }
        if let Some(m) = s.muted {
            pactl("set-sink-mute", if m { "1" } else { "0" });
        }
    }

    fn read() -> Option<(f64, bool)> {
        let vol = Command::new("pactl").env("LC_ALL", "C").args(["get-sink-volume", "@DEFAULT_SINK@"]).output().ok()?;
        let text = String::from_utf8_lossy(&vol.stdout);
        // "Volume: front-left: 26214 /  40% / -23.88 dB,   front-right: ..."
        let pcts: Vec<f64> = text
            .split('/')
            .filter_map(|p| p.trim().strip_suffix('%').and_then(|n| n.trim().parse().ok()))
            .collect();
        if pcts.is_empty() {
            return None;
        }
        let level = pcts.iter().sum::<f64>() / pcts.len() as f64;
        let mute = Command::new("pactl").env("LC_ALL", "C").args(["get-sink-mute", "@DEFAULT_SINK@"]).output().ok()?;
        let muted = String::from_utf8_lossy(&mute.stdout).contains("yes");
        Some((level, muted))
    }

    pub fn run(tx: Tx) {
        let mut last = Last(None);
        if let Some((l, m)) = read() {
            last.report(&tx, l, m);
        }
        loop {
            let Ok(mut child) = Command::new("pactl").arg("subscribe")
                .stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn()
            else {
                return; // no pactl: no volume levels
            };
            let Some(out) = child.stdout.take() else { return };
            for line in BufReader::new(out).lines().map_while(Result::ok) {
                // "Event 'change' on sink #52", or the default sink changed ("on server")
                if line.contains("on sink #") || line.contains("on server") {
                    if let Some((l, m)) = read() {
                        if !last.report(&tx, l, m) {
                            let _ = child.kill();
                            return;
                        }
                    }
                }
            }
            let _ = child.wait();
            std::thread::sleep(std::time::Duration::from_secs(5)); // the sound server restarted
        }
    }
}

#[cfg(windows)]
mod imp {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::OnceLock;
    use std::thread::Thread;
    use std::time::{Duration, Instant};

    use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
    use windows::Win32::Media::Audio::{eConsole, eRender, IMMDeviceEnumerator, MMDeviceEnumerator};
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED};

    use super::{Last, Set, Tx};

    pub fn set(s: Set) {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED); // (once is enough; again does no harm)
            let Some(e) = endpoint() else { return };
            if let Some(l) = s.level {
                let _ = e.SetMasterVolumeLevelScalar((l / 100.0).clamp(0.0, 1.0) as f32, std::ptr::null());
            }
            if let Some(m) = s.muted {
                let _ = e.SetMute(m, std::ptr::null());
            }
        }
    }

    const EVERY: Duration = Duration::from_millis(250);
    const SOON: Duration = Duration::from_millis(20);

    pub static NEW: AtomicBool = AtomicBool::new(false);

    /// The thread that reads the volume.
    static READER: OnceLock<Thread> = OnceLock::new();

    pub fn look_now() {
        if let Some(t) = READER.get() {
            t.unpark();
        }
    }

    fn endpoint() -> Option<IAudioEndpointVolume> {
        unsafe {
            let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
            let dev = en.GetDefaultAudioEndpoint(eRender, eConsole).ok()?;
            dev.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None).ok()
        }
    }

    pub fn run(tx: Tx) {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let _ = READER.set(std::thread::current());
        let mut last = Last(None);
        let mut soon = 0; // looks left at short intervals
        let mut ep = None;
        let mut n = 0u32;
        loop {
            // look for the default device again now and then (headphones plugged in...)
            if NEW.swap(false, Ordering::Relaxed) || ep.is_none() || n % 20 == 0 {
                ep = endpoint();
            }
            n = n.wrapping_add(1);
            if let Some(e) = &ep {
                let read = unsafe { (e.GetMasterVolumeLevelScalar(), e.GetMute()) };
                match read {
                    (Ok(v), Ok(m)) => {
                        if !last.report(&tx, v as f64 * 100.0, m.as_bool()) {
                            return;
                        }
                    }
                    _ => ep = None,
                }
            }
            if soon > 0 {
                soon -= 1;
                std::thread::sleep(SOON);
            } else {
                let t = Instant::now();
                std::thread::park_timeout(EVERY);
                if t.elapsed() < EVERY {
                    soon = 10; // woken by `look_now`: the new level may be a moment away
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_latest_of_each_counts() {
        let level = |l: f64| Set { level: Some(l), ..Set::default() };
        let mute = |m: bool| Set { muted: Some(m), ..Set::default() };
        let all = [level(10.0), mute(true), level(20.0), mute(false), level(30.0)];
        assert_eq!(all.into_iter().fold(Set::default(), Set::then), Set { level: Some(30.0), muted: Some(false) });
    }
}
