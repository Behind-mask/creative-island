//! Which of the Docks and widgets has the keyboard. They never take it by themselves, or because of the
//! pointer: only when a shortcut or a screen reader asks for it; and it goes back to the program
//! that had it before. (The notch, Search and the others look after that themselves.)

use std::time::Instant;

use winit::event::{ElementState, KeyEvent};
use winit::keyboard::{Key, NamedKey};
use winit::window::WindowId;

use super::{latin_with, make_sure_of_keyboard, App, FOCUS_SETTLES};
use crate::pages::{Action, Outcome};
use crate::platform;

/// The window that has it, since when, whether it was seen to have it, and when to look again.
#[derive(Default)]
pub(super) struct Holder {
    has: Option<WindowId>,
    since: Option<Instant>,
    had: bool,
    look: Option<Instant>,
}

impl App {
    /// The key someone pressed on one of these windows; None: nothing for us. (A button is pressed
    /// once, however long the key is down.)
    pub(super) fn pressed_key(&self, event: &KeyEvent) -> Option<Key> {
        let held = event.repeat && matches!(event.logical_key, Key::Named(NamedKey::Enter | NamedKey::Space));
        (event.state == ElementState::Pressed && !held).then(|| latin_with(event, self.mods))
    }

    /// The window that has just lost the keyboard may only seem to: a shortcut takes it for a moment.
    pub(super) fn keys_maybe_lost(&mut self, id: WindowId, now: Instant) {
        if self.holder.has == Some(id) {
            self.holder.look = Some(now + FOCUS_SETTLES);
        }
    }

    /// What a click on a widget does. `keys`: it was done by keyboard, so the notch gets that when it opens.
    pub(super) fn do_from_widget(&mut self, a: Action, keys: bool) {
        let opens = matches!(a, Action::GoTo(_));
        let out: Option<Outcome> = self.island.from_widget(a);
        if opens && keys {
            self.island.take_keys();
        }
        self.outcome(out);
    }

    /// Give the keyboard to the window that is to have it, or back. Returns when to look again.
    pub(super) fn follow_keys(&mut self, now: Instant) -> Option<Instant> {
        if let Some(id) = self.holder.has.filter(|_| self.holder.look.is_some_and(|t| now >= t)) {
            let has = self.surfaces.get(&id).is_some_and(|s| platform::has_keyboard(&s.window));
            self.holder.had |= has;
            self.holder.look = None;
            if !has {
                // (one that has just opened may not have been given it yet)
                let again = self.surfaces.get(&id).filter(|_| !self.holder.had).and_then(|s| make_sure_of_keyboard(s, self.holder.since?, now));
                match again {
                    Some(t) => self.holder.look = Some(t),
                    None => self.keys_lost(id, now),
                }
            }
        }
        let want = self.dock_keys().or(self.widget_keys());
        if want != self.holder.has {
            let old = self.holder.has.take();
            match want.and_then(|id| self.surfaces.get(&id)) {
                Some(s) => {
                    platform::take_keyboard(&s.window);
                    self.holder = Holder { has: want, since: Some(now), had: false, look: Some(now + FOCUS_SETTLES) };
                }
                None => {
                    self.holder = Holder::default();
                    if let Some(s) = old.and_then(|id| self.surfaces.get(&id)) {
                        platform::release_keyboard(&s.window);
                    }
                }
            }
        }
        self.holder.look
    }

    /// Another window has it: forget that ours did.
    fn keys_lost(&mut self, id: WindowId, now: Instant) {
        if let Some(s) = self.surfaces.get(&id) {
            platform::release_keyboard(&s.window); // (only forgets who had it before)
        }
        self.holder = Holder::default();
        self.dock_lost_keys(now);
        self.widgets_lost_keys(now);
    }
}
