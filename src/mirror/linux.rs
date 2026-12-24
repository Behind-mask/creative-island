//! Linux: `ffmpeg` reads the camera and hands over plain pictures.

use std::io::Read;
use std::process::{Child, Stdio};
use std::sync::{Arc, Mutex};

use tiny_skia::Pixmap;

use super::{Fault, Shared, View};

const DEVICE: &str = "/dev/video0";

/// Its program, to end it at once.
#[derive(Clone, Default)]
pub struct Stop(Arc<Mutex<Option<Child>>>);

impl Stop {
    pub fn now(&self) {
        if let Some(mut c) = self.0.lock().ok().and_then(|mut c| c.take()) {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

fn start((w, h): (u32, u32)) -> Result<Child, Fault> {
    if !std::path::Path::new(DEVICE).exists() {
        return Err(Fault::None);
    }
    let shape = format!("hflip,scale={w}:{h}:force_original_aspect_ratio=increase,crop={w}:{h}");
    crate::sys::quiet("ffmpeg")
        .args(["-nostdin", "-loglevel", "error", "-f", "v4l2", "-framerate", "30", "-video_size", "1280x720", "-i", DEVICE])
        .args(["-vf", &shape, "-f", "rawvideo", "-pix_fmt", "rgba", "-"])
        .stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|_| Fault::NoReader)
}

fn fault(said: &str) -> Fault {
    if said.contains("Permission denied") {
        Fault::NotAllowed
    } else if said.contains("busy") {
        Fault::Busy
    } else {
        Fault::Other(said.lines().last().unwrap_or_default().trim().into())
    }
}

pub(super) fn run(size: (u32, u32), to: &Shared, stop: &Stop) -> Result<(), Fault> {
    let mut child = start(size)?;
    let (out, err) = (child.stdout.take(), child.stderr.take());
    if let Ok(mut c) = stop.0.lock() {
        *c = Some(child);
    }
    if to.over() {
        stop.now(); // (called off before it was there)
    }
    let mut out = out.ok_or(Fault::NoReader)?;
    loop {
        let mut p = Pixmap::new(size.0, size.1).ok_or(Fault::NoReader)?;
        if out.read_exact(p.data_mut()).is_err() {
            break;
        }
        if !to.give(View::Picture(p.into())) {
            break;
        }
    }
    let mut said = String::new();
    if !to.over() {
        let _ = err.map(|mut e| e.read_to_string(&mut said));
    }
    stop.now();
    if to.over() { Ok(()) } else { Err(fault(&said)) }
}

#[cfg(test)]
pub(super) fn try_out(_long: std::time::Duration, size: (u32, u32)) -> Result<String, Fault> {
    let mut child = start(size)?;
    let mut p = Pixmap::new(size.0, size.1).unwrap();
    let read = child.stdout.take().unwrap().read_exact(p.data_mut());
    let _ = child.kill();
    let _ = child.wait();
    read.map(|_| "a picture".into()).map_err(|e| Fault::Other(e.to_string()))
}

#[cfg(test)]
#[test]
fn what_ffmpeg_says() {
    assert_eq!(fault("[video4linux2] ioctl: Device or resource busy\n"), Fault::Busy);
    assert_eq!(fault("/dev/video0: Permission denied"), Fault::NotAllowed);
    assert_eq!(fault("one\nlast line\n"), Fault::Other("last line".into()));
}
