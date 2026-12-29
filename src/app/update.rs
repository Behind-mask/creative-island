//! New versions and other copies of the app: when to look, what to say, and what a click does.

use super::*;
use crate::i18n::tf;
use crate::update::{self, News, Release, State};
use crate::{copies, island::unix_now};

/// The first look after a start, in seconds: not while everything else begins.
const FIRST: u32 = 20;
/// The app runs for so long: the new version is a good one.
const RUNS: u32 = 3;
/// ... and what the update left can go.
const TIDY: u32 = 90;

impl App {
    /// Once a second.
    pub(super) fn run_updates(&mut self) {
        if self.slow_count == RUNS {
            if self.updates.say_it_runs() {
                self.announce(&tf("update.done", &[("version", copies::VERSION)]), "", "check", "");
            } else if let Some(v) = self.updates.failed() {
                self.announce(&tf("update.back_title", &[("version", &v)]), &tf("update.back", &[("version", copies::VERSION)]), "info", "");
            } else {
                self.look_for_copies();
            }
        }
        if self.slow_count == TIDY {
            self.updates.tidy();
        }
        if self.settings.update_check && self.slow_count >= FIRST && self.updates.is_time(unix_now()) {
            self.look_for_updates();
        }
    }

    pub(super) fn look_for_updates(&mut self) {
        if !self.updates.busy() {
            self.updates.state = State::Looking;
            update::look(self.tx.clone());
            self.refresh_settings_window();
        }
    }

    pub(super) fn update_news(&mut self, n: News) {
        match n {
            News::Looked(r) => {
                if let Some(r) = self.updates.looked(unix_now(), r) {
                    let page = if r.file.is_some() { "update.news" } else { "update.get" };
                    let mut buttons = vec![(t(page), Action::After(After::Page(r.page)))];
                    if r.file.is_some() {
                        // (the last one is the one that stands out)
                        buttons.push((t("update.install"), Action::After(After::Update)));
                    }
                    let title = tf("update.found", &[("version", &r.version)]);
                    self.island.result((Icon::Again, None), &title, "", buttons, &mut self.text);
                }
            }
            News::Installed(r, done) => {
                let done = done.and_then(|old| {
                    let exe = self.updates.exe.clone().unwrap_or_default();
                    self.updates.leaves(&old);
                    update::finish(&r, &exe, &old)
                });
                match done {
                    Ok(()) => self.quit = true,
                    Err(e) => {
                        self.announce(t("update.failed"), &e, "info", "");
                        self.updates.state = State::Failed(e);
                    }
                }
            }
        }
        self.refresh_settings_window();
    }

    /// Someone wants the version that was found.
    pub(super) fn install_update(&mut self) {
        let State::Found(r) = &self.updates.state else { return };
        let (r, Some(exe)) = (r.clone(), self.updates.exe.clone()) else { return };
        self.updates.state = State::Loading(r.version.clone());
        self.announce(&tf("update.loading", &[("version", &r.version)]), "", "info", "");
        update::install(Release::clone(&r), exe, self.tx.clone());
        self.refresh_settings_window();
    }

    /// Is there another copy that nobody was told of?
    pub(super) fn look_for_copies(&mut self) {
        // (an update of our own is no other copy)
        let Some(me) = self.updates.exe.clone().filter(|_| !self.updates.busy() && !self.quit) else { return };
        let Some(c) = copies::other(&crate::store::data_dir(), &me, copies::VERSION) else { return };
        if c.path == me {
            let buttons = vec![(t("update.restart"), Action::After(After::UseCopy(c.path)))];
            self.island.result((Icon::Again, None), &tf("copies.replaced", &[("version", &c.version)]), "", buttons, &mut self.text);
            return;
        }
        let folder = c.path.parent().unwrap_or(&c.path).display().to_string();
        let text = tf("copies.text", &[("mine", copies::VERSION), ("other", &c.version), ("folder", &folder)]);
        let buttons = vec![
            (t("capture.folder"), Action::After(After::Folder(c.path.clone()))),
            (t("copies.use"), Action::After(After::UseCopy(c.path))),
        ];
        self.island.result((Icon::Info, None), t("copies"), &text, buttons, &mut self.text);
    }

    /// End, and start the other copy; also at login, if this one was.
    pub(super) fn use_copy(&mut self, other: &std::path::Path) {
        let Some(me) = self.updates.exe.clone() else { return };
        if let Err(e) = update::start_after(&me, other) {
            return self.announce(t("control.failed"), &e, "info", "");
        }
        if me != other && sys::autostart_enabled() {
            if let Err(e) = sys::autostart_with(other) {
                eprintln!("creative-island: {e}");
            }
        }
        self.quit = true;
    }
}
