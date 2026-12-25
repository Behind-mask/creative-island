//! How loud the computer is just now, for the bars in the pill. Windows' own meter tells one number,
//! as the volume mixer shows it: nothing is recorded, and nobody could tell what is played.
//!
//! A thread asks it while the bars are to be seen, and sleeps otherwise. On Linux only a recording
//! would tell; there the bars move as they like.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Condvar, Mutex};

/// The level, or nothing, as bits.
const UNKNOWN: u32 = u32::MAX;

#[derive(Default)]
struct Wanted {
    on: Mutex<bool>,
    changed: Condvar,
}

pub struct Meter {
    level: Arc<AtomicU32>,
    wanted: Arc<Wanted>,
    on: bool,
}

impl Meter {
    pub fn new() -> Meter {
        Meter { level: Arc::new(AtomicU32::new(UNKNOWN)), wanted: Arc::default(), on: false }
    }

    /// The bars are to be seen, or not. The first time a thread begins.
    pub fn listen(&mut self, on: bool) {
        if on == self.on {
            return;
        }
        if on && Arc::strong_count(&self.wanted) == 1 {
            imp::start(self.level.clone(), self.wanted.clone());
        }
        self.on = on;
        if let Ok(mut w) = self.wanted.on.lock() {
            *w = on;
        }
        self.wanted.changed.notify_all();
    }

    /// From 0 to 1; None: it can't be told.
    pub fn level(&self) -> Option<f32> {
        let bits = self.level.load(Ordering::Relaxed);
        (self.on && bits != UNKNOWN).then(|| f32::from_bits(bits))
    }
}

#[cfg(windows)]
mod imp {
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation;
    use windows::Win32::Media::Audio::{eConsole, eRender, IMMDeviceEnumerator, MMDeviceEnumerator};
    use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};

    use super::{Wanted, UNKNOWN};

    /// As often as the eye follows.
    const EVERY: Duration = Duration::from_millis(30);
    /// The sound may come out somewhere else by now.
    const AGAIN: Duration = Duration::from_secs(2);

    pub(super) fn meter() -> Option<IAudioMeterInformation> {
        unsafe {
            let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
            all.GetDefaultAudioEndpoint(eRender, eConsole).ok()?.Activate(CLSCTX_ALL, None).ok()
        }
    }

    pub fn start(level: Arc<AtomicU32>, wanted: Arc<Wanted>) {
        let _ = std::thread::Builder::new().name("meter".into()).spawn(move || {
            crate::control::prepare_thread();
            loop {
                {
                    let Ok(on) = wanted.on.lock() else { return };
                    if wanted.changed.wait_while(on, |on| !*on).is_err() {
                        return;
                    }
                }
                let (now, since) = (meter(), Instant::now());
                while since.elapsed() < AGAIN && wanted.on.lock().is_ok_and(|on| *on) {
                    let peak = now.as_ref().and_then(|m| unsafe { m.GetPeakValue() }.ok()).filter(|p| p.is_finite());
                    level.store(peak.map_or(UNKNOWN, f32::to_bits), Ordering::Relaxed);
                    std::thread::sleep(EVERY);
                }
            }
        });
    }
}

#[cfg(unix)]
mod imp {
    pub fn start(_: std::sync::Arc<std::sync::atomic::AtomicU32>, _: std::sync::Arc<super::Wanted>) {}
}

/// The four bars. They jump up with the sound and fall back slowly, each a little in its own way.
#[derive(Clone, Copy, Debug)]
pub struct Bars {
    high: [f32; 4],
    /// The loudest of late: quiet music moves them as much as loud music.
    most: f32,
}

impl Default for Bars {
    fn default() -> Bars {
        Bars { high: [Bars::LEAST; 4], most: 0.0 }
    }
}

impl Bars {
    /// At rest.
    pub const LEAST: f32 = 0.2;

    /// `level`: None: nobody knows, they bounce by themselves. `phase`: seconds.
    pub fn step(&mut self, level: Option<f32>, phase: f32, dt: f32) {
        let own = |i: usize| (phase * (5.2 + i as f32 * 1.7) + i as f32 * 1.3).sin().abs();
        let Some(level) = level.map(|l| l.clamp(0.0, 1.0)) else {
            self.high = std::array::from_fn(|i| 0.35 + 0.65 * own(i));
            return;
        };
        // (it forgets the loudest in some seconds)
        self.most = (self.most * (-dt / 6.0).exp()).max(level);
        // (nearly nothing stays that)
        let strong = if level < 0.002 { 0.0 } else { (level / self.most.max(0.03)).powf(1.4) };
        for (i, h) in self.high.iter_mut().enumerate() {
            let to = Bars::LEAST + (1.0 - Bars::LEAST) * strong * (0.55 + 0.45 * own(i));
            let quick = if to > *h { 38.0 } else { 9.0 + i as f32 };
            *h += (to - *h) * (1.0 - (-dt * quick).exp());
        }
    }

    /// From 0 to 1.
    pub fn high(&self) -> [f32; 4] {
        self.high
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(b: &mut Bars, level: Option<f32>, seconds: f32) -> f32 {
        let mut t = 0.0;
        let mut sum = 0.0;
        while t < seconds {
            b.step(level, t, 0.016);
            assert!(b.high().iter().all(|h| (0.0..=1.0).contains(h)), "{b:?}");
            sum += b.high().iter().sum::<f32>() / 4.0 * 0.016;
            t += 0.016;
        }
        sum / seconds
    }

    #[test]
    fn follow_the_sound() {
        let mut b = Bars::default();
        assert!(run(&mut b, Some(0.0), 1.0) < Bars::LEAST + 0.01, "silence: they rest");
        b.step(Some(0.8), 0.0, 0.016);
        b.step(Some(0.8), 0.016, 0.016);
        let up = b.high().iter().copied().fold(0.0, f32::max);
        assert!(up > 0.4, "at once: {up}");
        run(&mut b, Some(0.8), 0.5);
        run(&mut b, Some(0.0), 0.1);
        assert!(b.high().iter().copied().fold(0.0, f32::max) > 0.3, "not so quickly down");
        run(&mut b, Some(0.0), 1.0);
        assert!(b.high().iter().all(|h| *h < Bars::LEAST + 0.02));
        // quiet music moves them as much, after a while; what is louder now stands out
        let (mut loud, mut quiet) = (Bars::default(), Bars::default());
        let (a, c) = (run(&mut loud, Some(0.9), 2.0), run(&mut quiet, Some(0.09), 2.0));
        assert!((a - c).abs() < 0.02, "{a} {c}");
        assert!(run(&mut loud, Some(0.3), 0.6) < a - 0.15);
        // nobody knows: as before
        let v = run(&mut b, None, 2.0);
        assert!((0.5..0.95).contains(&v), "{v}");
    }

    #[test]
    fn listens_only_when_it_is_wanted() {
        let mut m = Meter::new();
        assert_eq!(m.level(), None);
        m.listen(false);
        assert_eq!(Arc::strong_count(&m.wanted), 1, "no thread yet");
    }

    /// What the computer plays now, for two seconds; and what asking costs.
    #[cfg(windows)]
    #[test]
    #[ignore]
    fn real_meter() {
        crate::control::prepare_thread();
        let m = imp::meter().expect("no output");
        let t = std::time::Instant::now();
        for _ in 0..1000 {
            unsafe { m.GetPeakValue() }.unwrap();
        }
        println!("{:?} each", t.elapsed() / 1000);
        let mut m = Meter::new();
        m.listen(true);
        let mut all = Vec::new();
        for _ in 0..20 {
            std::thread::sleep(std::time::Duration::from_millis(100));
            all.push(m.level());
        }
        m.listen(false);
        println!("{all:?}");
        assert!(all[5].is_some() && m.level().is_none());
    }
}
