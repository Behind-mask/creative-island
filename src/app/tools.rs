//! What the tools in the Dock ask of the app: windows, files, the clipboard and the microphone.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use winit::event_loop::ActiveEventLoop;

use super::writing::Whose;
use super::App;
use crate::dock::modules::tools::{Ask, News};
use crate::dock::modules::{memo, notes, picker, wallpaper};
use crate::i18n::t;
use crate::model::{AppEvent, Tx};
use crate::shell::Area;
use crate::ui::textfield::Clip;
use crate::widgets::{photos, Size};
use crate::{platform, sys};

/// The card needs so long to go, before the screen is frozen to take a colour from it.
const GOES: Duration = Duration::from_millis(350);

/// Do this beside the app, and tell it what came of it.
fn beside(tx: &Tx, f: impl FnOnce(&dyn Fn(News)) + Send + 'static) {
    let tx = tx.clone();
    let _ = std::thread::Builder::new().name("tools".into()).spawn(move || f(&|n| _ = tx.send_event(AppEvent::Tool(n))));
}

impl App {
    /// Do what they have asked for. Returns when to be called again.
    pub(super) fn run_tools(&mut self, el: &ActiveEventLoop, now: Instant) -> Option<Instant> {
        for a in std::mem::take(&mut self.island.cx.tools.asks) {
            match a {
                Ask::Pick => {
                    self.close_dock_panels();
                    self.pick_at = Some(now + GOES);
                }
                Ask::Copy(s) => {
                    self.announce(t("clip.copied"), &s, "check", "");
                    self.clipboard.set(s);
                }
                Ask::Write(id) => self.write_dock_note(el, id, now),
                Ask::Record => match memo::Recorder::start(self.tx.clone()) {
                    Ok(r) => {
                        self.recorder = Some(r);
                        self.island.cx.tools.memo.since = Some(self.island.cx.time);
                    }
                    Err(e) => self.announce(t("memo.failed"), &e, "info", ""),
                },
                Ask::StopRecording => self.stop_recording(),
                Ask::Play(p, id) => {
                    self.memo_sound = None; // (stops the one before)
                    let tx = self.tx.clone();
                    self.memo_sound = Some(crate::sound::Player::start(&p, move |r| _ = tx.send_event(AppEvent::Tool(News::Played(id, r)))));
                }
                Ask::StopPlaying => self.memo_sound = None,
                Ask::Memos => beside(&self.tx, |tell| tell(News::Memos(memo::list(&memo::folder())))),
                Ask::Open(p) => {
                    if p == memo::folder() {
                        let _ = std::fs::create_dir_all(&p);
                    }
                    sys::open_file(&p);
                }
                Ask::Papers(folder) => {
                    beside(&self.tx, move |tell| {
                        let all = wallpaper::list(folder.as_deref());
                        tell(News::Papers(folder, all));
                    });
                }
                Ask::Thumbs(all) => {
                    beside(&self.tx, move |tell| {
                        for p in all {
                            let small = photos::read(&p, wallpaper::THUMB).map(Arc::new);
                            tell(News::Thumb(p, small));
                        }
                    });
                }
                Ask::SetPaper(p) => beside(&self.tx, move |tell| tell(News::PaperSet(wallpaper::set(&p).map(|_| p)))),
            }
            self.dock_modules_again();
        }
        if self.pick_at.is_some_and(|t| now >= t) {
            self.pick_at = None;
            self.pick_colour(el);
        }
        self.pick_at
    }

    fn stop_recording(&mut self) {
        // (it says what it made while it ends)
        self.recorder = None;
        self.island.cx.tools.memo.since = None;
    }

    pub(super) fn tool_news(&mut self, n: News) {
        let now = Instant::now();
        let tools = &mut self.island.cx.tools;
        match n {
            News::Colour(Ok(Some(c))) => {
                picker::keep(tools, now, c);
                let hex = picker::hex(c);
                self.announce(t("clip.copied"), &hex, "check", &hex);
                self.clipboard.set(hex);
            }
            News::Colour(Ok(None)) => {}
            News::Colour(Err(e)) => self.announce(t("picker.failed"), &e, "info", ""),
            News::Recorded(r) => {
                // (it may have ended by itself)
                self.stop_recording();
                self.island.cx.tools.asks.push(Ask::Memos);
                match r {
                    Ok(p) => self.announce(t("memo.saved"), &p.file_stem().unwrap_or_default().to_string_lossy(), "check", ""),
                    Err(e) => self.announce(t("memo.failed"), &e, "info", ""),
                }
            }
            News::Memos(all) => memo::found(tools, all),
            News::Played(id, r) => {
                // (another one may play by now)
                if tools.memo.playing.as_ref().is_some_and(|p| p.id == id) {
                    tools.memo.playing = None;
                    self.memo_sound = None;
                    if let Err(e) = r {
                        self.announce(t("sound.failed"), &e, "info", "");
                    }
                }
            }
            News::Paper(Ok(p)) => {
                // (its folder is the one that is shown now)
                let folder = p.parent().map(PathBuf::from);
                tools.change(now, |s| s.wallpaper.folder = folder);
                tools.wallpaper = Default::default();
                tools.asks.push(Ask::SetPaper(p));
            }
            News::Papers(folder, all) => {
                // (another one may have been chosen meanwhile)
                if tools.saved().wallpaper.folder == folder {
                    let on = tools.saved().wallpaper.now.clone();
                    tools.wallpaper.found(all, on.as_ref());
                }
            }
            News::Thumb(p, small) => _ = tools.wallpaper.thumbs.insert(p, small),
            News::PaperSet(Ok(p)) => tools.change(now, |s| s.wallpaper.now = Some(p)),
            News::Paper(Err(e)) | News::PaperSet(Err(e)) => self.announce(t("pick.failed"), &e, "info", ""),
        }
        self.dock_modules_again();
    }

    /// In the middle of the screen the pointer is on.
    fn write_dock_note(&mut self, el: &ActiveEventLoop, id: u64, now: Instant) {
        let Some(text) = notes::text(&self.island.cx.tools, id).map(String::from) else { return };
        let Some(mon) = self.pointers_screen(el) else { return };
        let (p, s, scale) = (mon.position(), mon.size(), mon.scale_factor());
        let free = platform::work_area(Area { x: p.x, y: p.y, w: s.width as i32, h: s.height as i32 });
        let (w, h) = Size::Large.points();
        let (w, h) = ((w * scale) as i32, (h * scale) as i32);
        let at = Area { x: free.x + (free.w - w) / 2, y: free.y + (free.h - h) / 2, w, h };
        self.close_dock_panels();
        self.open_note(el, Whose::Dock(id), &text, at, scale, now);
    }
}
