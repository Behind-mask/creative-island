//! Watching the output volume, per operating system: each change is sent as
//! `AppEvent::Volume` (0..100 and muted). The first reading only sets the baseline.
//!   Linux:   `pactl subscribe` (PulseAudio, or PipeWire's pulse server)
//!   Windows: the default output device's endpoint volume, read 4 times a second

use crate::model::{AppEvent, Tx};

struct Last(Option<(i64, bool)>);

impl Last {
    /// Send a change (not the first reading). False once the window is gone.
    fn report(&mut self, tx: &Tx, level: f64, muted: bool) -> bool {
        let now = ((level * 10.0).round() as i64, muted);
        let changed = self.0.is_some_and(|l| l != now);
        self.0 = Some(now);
        !changed || tx.send_event(AppEvent::Volume { level, muted }).is_ok()
    }
}

pub fn start(tx: Tx) {
    let _ = std::thread::Builder::new().name("volume".into()).spawn(move || imp::run(tx));
}

#[cfg(unix)]
mod imp {
    use std::io::{BufRead, BufReader};
    use std::process::{Command, Stdio};

    use super::{Last, Tx};

    fn read() -> Option<(f64, bool)> {
        let vol = Command::new("pactl").args(["get-sink-volume", "@DEFAULT_SINK@"]).output().ok()?;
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
        let mute = Command::new("pactl").args(["get-sink-mute", "@DEFAULT_SINK@"]).output().ok()?;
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
    use std::time::Duration;

    use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
    use windows::Win32::Media::Audio::{eConsole, eRender, IMMDeviceEnumerator, MMDeviceEnumerator};
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED};

    use super::{Last, Tx};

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
        let mut last = Last(None);
        let mut ep = None;
        let mut n = 0u32;
        loop {
            // look for the default device again now and then (headphones plugged in...)
            if ep.is_none() || n % 20 == 0 {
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
            std::thread::sleep(Duration::from_millis(250));
        }
    }
}
