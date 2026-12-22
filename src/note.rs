//! The note that comes back every so many minutes, in reminder.json, and its picture.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use serde::{Deserialize, Serialize};
use tiny_skia::Pixmap;

use crate::i18n::t;
use crate::remind::Hours;
use crate::store::{data_dir, write_atomic, Store};

/// The picture as it is kept, in pixels (twice the size on the page).
pub const PICTURE: (u32, u32) = (464, 324);
pub const STEPS: [u32; 12] = [1, 5, 10, 15, 20, 30, 45, 60, 90, 120, 180, 240];

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Saved {
    pub note: String,
    pub minutes: u32,
    pub on: bool,
    /// When it comes next (Unix time).
    next: f64,
}

impl Default for Saved {
    fn default() -> Saved {
        Saved { note: String::new(), minutes: 30, on: false, next: 0.0 }
    }
}

#[derive(Default)]
pub struct Note {
    file: Store<Saved>,
    pub picture: Option<Arc<Pixmap>>,
}

fn picture_path() -> PathBuf {
    data_dir().join("reminder.png")
}

/// Keep a picture for the note: its middle, in the size of the page.
pub fn keep_picture(bytes: &[u8]) -> Result<Arc<Pixmap>, String> {
    let pm = crate::model::decode_picture(bytes, PICTURE.0, PICTURE.1).ok_or_else(|| t("pick.not_a_picture").to_string())?;
    let png = pm.encode_png().map_err(|e| e.to_string())?;
    write_atomic(&picture_path(), &png, true).map_err(|e| e.to_string())?;
    Ok(Arc::new(pm))
}

impl Note {
    pub fn load(&mut self, file: Store<Saved>) {
        self.file = file;
        self.picture = std::fs::read(picture_path()).ok().and_then(|b| Pixmap::decode_png(&b).ok()).map(Arc::new);
    }

    pub fn file(&mut self) -> &mut Store<Saved> {
        &mut self.file
    }

    /// What was written, or a word of our own.
    pub fn text(&self) -> String {
        let s = self.file.get().note.trim();
        if s.is_empty() { t("reminder.usual").into() } else { s.into() }
    }

    pub fn written(&self) -> &str {
        &self.file.get().note
    }

    pub fn minutes(&self) -> u32 {
        self.file.get().minutes.max(1)
    }

    pub fn on(&self) -> bool {
        self.file.get().on
    }

    pub fn next(&self) -> Option<f64> {
        let s = self.file.get();
        s.on.then_some(s.next)
    }

    /// Change it. It counts anew when it is turned on or gets another interval.
    pub fn set(&mut self, now: Instant, time: f64, f: impl FnOnce(&mut Saved)) {
        self.file.change(now, |s| {
            let was = (s.on, s.minutes);
            f(s);
            if (s.on, s.minutes) != was {
                s.next = time + s.minutes.max(1) as f64 * 60.0;
            }
        });
    }

    pub fn rung(&mut self, now: Instant, time: f64, hours: &Hours) {
        let every = self.minutes() as f64 * 60.0;
        self.file.change(now, |s| s.next = hours.first(time + every));
    }
}
