//! What the tools in the Dock keep and share: colours, exchange rates, notes, recordings, wallpapers
//! and the repeat timer. What only the app can do (windows, files, the clipboard) they ask for with
//! `Tools::asks`; what comes back is `News`. All of it is in dock-tools.json.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use serde::{Deserialize, Serialize};
use tiny_skia::Pixmap;

use super::{currency, memo, notes, picker, repeat, wallpaper};
use crate::store::Store;

/// What a click on a tool does.
#[derive(Clone, Debug, PartialEq)]
pub enum Do {
    Picker(picker::Do),
    Currency(currency::Do),
    Memo(memo::Do),
    Repeat(repeat::Do),
    Notes(notes::Do),
    Wallpaper(wallpaper::Do),
}

/// For the app.
#[derive(Clone, Debug, PartialEq)]
pub enum Ask {
    /// Let someone take a colour from the screen.
    Pick,
    Copy(String),
    /// Open this note, to write.
    Write(u64),
    Record,
    StopRecording,
    /// Let this recording be heard; the number comes back with `News::Played`.
    Play(PathBuf, u64),
    StopPlaying,
    Memos,
    Open(PathBuf),
    /// The pictures in this folder; None: those that came with the system.
    Papers(Option<PathBuf>),
    /// Small pictures of these.
    Thumbs(Vec<PathBuf>),
    SetPaper(PathBuf),
}

/// ... and what came of it.
#[derive(Debug)]
pub enum News {
    Colour(Result<Option<picker::Colour>, String>),
    /// A recording is ready.
    Recorded(Result<PathBuf, String>),
    Memos(Vec<memo::Memo>),
    /// The recording with this number is over, or why it could not be heard.
    Played(u64, Result<(), String>),
    /// A picture was chosen: it and its folder.
    Paper(Result<PathBuf, String>),
    Papers(Option<PathBuf>, Vec<PathBuf>),
    Thumb(PathBuf, Option<Arc<Pixmap>>),
    /// It is the wallpaper now, or why not.
    PaperSet(Result<PathBuf, String>),
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Saved {
    pub colours: Vec<picker::Colour>,
    pub currency: currency::Saved,
    pub repeat: repeat::Saved,
    pub notes: Vec<notes::Note>,
    pub wallpaper: wallpaper::Saved,
}

#[derive(Default)]
pub struct Tools {
    saved: Store<Saved>,
    pub asks: Vec<Ask>,
    pub currency: currency::State,
    pub notes: notes::State,
    pub memo: memo::State,
    pub wallpaper: wallpaper::State,
}

impl Tools {
    pub fn load(&mut self, file: Store<Saved>) {
        self.saved = file;
    }

    pub fn file(&mut self) -> &mut Store<Saved> {
        &mut self.saved
    }

    pub fn saved(&self) -> &Saved {
        self.saved.get()
    }

    pub fn change<R>(&mut self, now: Instant, f: impl FnOnce(&mut Saved) -> R) -> R {
        self.saved.change(now, f)
    }

    pub fn act(&mut self, now: Instant, time: f64, d: &Do) {
        match d {
            Do::Picker(d) => picker::act(self, d),
            Do::Currency(d) => currency::act(self, now, d),
            Do::Memo(d) => memo::act(self, time, d),
            Do::Repeat(d) => repeat::act(self, now, time, d),
            Do::Notes(d) => notes::act(self, now, d),
            Do::Wallpaper(d) => wallpaper::act(self, d),
        }
    }
}
