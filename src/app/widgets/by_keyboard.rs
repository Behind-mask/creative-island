//! The widgets on the desktop without a pointer: by keyboard, once a shortcut has asked for that, and
//! for screen readers. While the keyboard is there, they lie above the windows: else nobody would see
//! where it is.

use std::time::Instant;

use winit::event::KeyEvent;
use winit::window::WindowId;

use super::super::App;
use super::{Host, One};
use crate::i18n::t;
use crate::pages::Action;
use crate::platform;
use crate::shell::Area;
use crate::ui::access::{self, Keys, Said, Scene, Stop, Turn, What, Wish};
use crate::ui::Hit;
use crate::widgets::{layout, Do, Size};

/// The one that has the keyboard, and where that is on it.
#[derive(Clone, Copy, Debug)]
pub(super) struct Held {
    pub id: u32,
    pub keys: Keys,
}

impl One {
    pub(super) fn stops(&self) -> Vec<Stop> {
        access::stops(&self.hits, &[], 0)
    }

    /// What is on it, for screen readers. `size`: its window's (pixels).
    pub(super) fn tree(&self, said: &[Said], scale: f32, size: (f32, f32), keys: Option<Keys>) -> accesskit::TreeUpdate {
        access::tree(&Scene { window: &name(t(self.kind.title), self.hits.is_empty(), said), title: "", news: false, hits: &self.hits, fields: &[], head: 0, said, scale, size, at: keys.and_then(|k| k.at).map(|s| s.id) })
    }
}

/// A widget's name. Where there is nothing to press, the keyboard is on the widget itself: then it
/// says what it shows, too.
fn name(title: &str, bare: bool, said: &[Said]) -> String {
    let mut all = vec![title];
    for s in said.iter().filter(|_| bare) {
        if !all.contains(&s.text.as_str()) {
            all.push(&s.text);
        }
    }
    all.join(", ")
}

/// What a click opens somewhere else: the keyboard goes there.
fn leaves(a: &Action) -> bool {
    matches!(a, Action::GoTo(_) | Action::TaskManager | Action::Pick(_) | Action::Capture | Action::Settings(_) | Action::Widget(Do::Write | Do::Choose | Do::Open(_)))
}

/// The one after this place in the list, or before it, all around; `at` None: the first, or the last.
fn beside(all: &[u32], at: Option<u32>, back: bool) -> Option<u32> {
    let n = all.len();
    let i = at.and_then(|id| all.iter().position(|i| *i == id));
    let to = match (i, back) {
        (Some(i), false) => (i + 1) % n,
        (Some(i), true) => (i + n - 1) % n,
        (None, false) => 0,
        (None, true) => n.checked_sub(1)?,
    };
    all.get(to).copied()
}

/// In reading order: from screen to screen, and there line by line. (Those that begin at nearly the
/// same height are in a line.)
fn in_order(mut all: Vec<(u32, usize, Area)>, line: i32) -> Vec<u32> {
    all.sort_by_key(|(_, s, a)| (*s, a.y, a.x));
    let mut out: Vec<(usize, i32, i32, u32)> = Vec::new();
    for (id, s, a) in all {
        let y = out.last().filter(|l| l.0 == s && (a.y - l.1).abs() < line).map_or(a.y, |l| l.1);
        out.push((s, y, a.x, id));
    }
    out.sort();
    out.into_iter().map(|(.., id)| id).collect()
}

impl Host {
    fn order(&self) -> Vec<u32> {
        let line = self.screens.first().map_or(1, |s| (40.0 * s.scale) as i32);
        in_order(self.all.iter().filter(|o| !o.leaves).map(|o| (o.id, o.screen, o.at)).collect(), line)
    }

    /// The keyboard goes to this one.
    fn enter(&mut self, id: Option<u32>, back: bool) {
        let old = self.keys.take().map(|k| k.id);
        if let Some(o) = id.and_then(|id| self.one(id)) {
            let mut keys = Keys { on: true, at: None };
            keys.enter(&o.hits, &o.stops(), back);
            o.dirty = true;
            self.keys = Some(Held { id: o.id, keys });
        }
        if let Some(o) = old.and_then(|id| self.one(id)) {
            o.dirty = true; // (the line around it goes)
        }
    }

    /// It stays where it is while what is on the widgets changes.
    pub(super) fn settle_keys(&mut self) {
        let Some(mut k) = self.keys else { return };
        match self.all.iter().find(|o| o.id == k.id && !o.leaves) {
            Some(o) if o.moving || o.hits.is_empty() => {}
            Some(o) => {
                let (stops, was) = (o.stops(), k.keys.at);
                if was.is_none() { k.keys.enter(&o.hits, &stops, false) } else { k.keys.settle(&o.hits, &stops) }
                self.keys = Some(k);
                if was != k.keys.at {
                    self.one(k.id).into_iter().for_each(|o| o.dirty = true);
                }
            }
            // (it was taken away)
            None => self.enter(self.order().first().copied(), false),
        }
    }
}

impl App {
    /// A shortcut: the widgets get the keyboard, or give it back.
    pub(in crate::app) fn toggle_widget_keys(&mut self) {
        if self.widgets.keys.is_some() {
            return self.give_widget_keys();
        }
        self.dock_lost_keys(Instant::now());
        let first = self.widgets.order().first().copied();
        self.widgets.enter(first, false);
    }

    /// They need it no longer: back to who had it before.
    pub(in crate::app) fn give_widget_keys(&mut self) {
        self.widgets_lost_keys(Instant::now());
    }

    pub(in crate::app) fn widgets_lost_keys(&mut self, _: Instant) {
        let mut h = std::mem::take(&mut self.widgets);
        h.enter(None, false);
        if h.menu.as_ref().is_some_and(|m| m.menu.keys.on) {
            self.close_menu(&mut h);
        }
        self.widgets = h;
    }

    /// The window that is to have the keyboard: the widget's, or that of its menu.
    pub(in crate::app) fn widget_keys(&self) -> Option<WindowId> {
        let (h, k) = (&self.widgets, self.widgets.keys?);
        if let Some(m) = h.menu.as_ref().filter(|m| m.menu.keys.on) {
            return Some(m.window);
        }
        h.all.iter().find(|o| o.id == k.id).map(|o| o.window)
    }

    /// Above all windows while the keyboard is there, and back below them.
    pub(super) fn lift_widgets(&mut self, h: &mut Host, now: Instant) {
        let on = h.keys.is_some();
        let screen = h.keys.and_then(|k| h.all.iter().find(|o| o.id == k.id)).map(|o| o.screen);
        if cfg!(windows) {
            if let Some(s) = screen.filter(|s| h.lifted != Some(*s)) {
                self.unveil(h, s, None, now);
            } else if let (None, Some(_), Some(v)) = (screen, h.lifted, &mut h.veil) {
                v.until = Some(now);
            }
            h.lifted = screen;
        } else if on != h.lifted.is_some() {
            h.lifted = screen;
            for s in h.all.iter().filter_map(|o| self.surfaces.get(&o.window)) {
                platform::lift(&s.window, on);
            }
        }
    }

    pub(super) fn key_on_widget(&mut self, h: &mut Host, i: usize, event: &KeyEvent, now: Instant) {
        let (Some(key), Some(mut k)) = (self.pressed_key(event), h.keys.filter(|k| k.id == h.all[i].id)) else { return };
        let o = &mut h.all[i];
        let turn = k.keys.turn(&o.hits, &o.stops(), &key, self.mods);
        o.dirty = true;
        h.keys = Some(k);
        match turn {
            None => {}
            Some(Turn::Press(n)) => self.press_by_keys(h, k.id, n, now),
            Some(Turn::Set(n, v)) => {
                if let Some(a) = o.hits[n].to(v) {
                    self.widget_act(h, k.id, a, true, now);
                }
            }
            Some(Turn::Past(back)) => {
                let to = beside(&h.order(), Some(k.id), back);
                h.enter(to, back);
            }
            Some(Turn::Menu) => {
                h.wants_menu = Some((k.id, (o.at.x as f64 + 24.0, o.at.y as f64 + 24.0)));
                h.menu_by_keys = true;
            }
            Some(Turn::Leave) => h.enter(None, false),
            Some(Turn::Arrow(side)) => {
                let to = h.toward(k.id, side);
                if to.is_some() {
                    h.enter(to, false);
                }
            }
            Some(Turn::Move(side)) => self.move_by_keys(h, k.id, side, now),
        }
    }

    /// Press the control with this number.
    fn press_by_keys(&mut self, h: &mut Host, id: u32, n: usize, now: Instant) {
        let Some(a) = h.one(id).and_then(|o| Some((o.hits.get(n)?.clone(), n))).map(|(x, _): (Hit<Action>, _)| x.action(x.rect.x + x.rect.w / 2.0, x.rect.y + x.rect.h / 2.0)) else { return };
        let had = h.keys.is_some();
        if leaves(&a) {
            h.enter(None, false);
        }
        self.widget_act(h, id, a, had, now);
    }

    /// One place on in this direction; others make way.
    fn move_by_keys(&mut self, h: &mut Host, id: u32, (dx, dy): (f32, f32), now: Instant) {
        let Some((screen, home)) = h.one(id).map(|o| (o.screen, o.at)) else { return };
        let base = h.others(id);
        let (ids, all): (Vec<u32>, Vec<Area>) = base.iter().filter(|(_, s, _)| *s == screen).map(|(id, _, a)| (*id, *a)).unzip();
        let s = &h.screens[screen];
        let one = ((Size::Small.points().0 + layout::GAP) * s.scale) as f32;
        let to = s.moved_in(Area { x: home.x + (dx * one) as i32, y: home.y + (dy * one) as i32, ..home });
        let Some((at, way)) = s.land(to, &all, Some(home)).filter(|(at, _)| *at != home) else { return };
        for o in h.all.iter_mut().filter(|o| !o.leaves) {
            let to = if o.id == id { at } else if let Some(i) = ids.iter().position(|i| *i == o.id) { way[i] } else { continue };
            o.moving |= o.at != to;
            o.at = to;
        }
        self.keep_places(h, id, &base, now);
    }

    pub(super) fn key_on_menu(&mut self, h: &mut Host, event: &KeyEvent, now: Instant) {
        let (Some(key), Some(m)) = (self.pressed_key(event), &mut h.menu) else { return };
        if !m.menu.keys.on {
            return;
        }
        match m.menu.key(&key, self.mods) {
            None => {}
            Some(None) => self.leave_menu(h),
            Some(Some(what)) => {
                let id = m.id;
                self.leave_menu(h);
                self.choose_in_menu(h, id, what, now);
            }
        }
    }

    /// Back from the menu to its widget. (That takes the keyboard before the menu's window goes: else
    /// the system would give it to someone else.)
    fn leave_menu(&mut self, h: &mut Host) {
        if let Some(s) = h.keys.and_then(|k| h.all.iter().find(|o| o.id == k.id)).and_then(|o| self.surfaces.get(&o.window)) {
            platform::take_keyboard(&s.window);
        }
        self.close_menu(h);
    }

    pub(in crate::app) fn widget_access(&mut self, e: accesskit_winit::Event) {
        use accesskit_winit::WindowEvent::{AccessibilityDeactivated, ActionRequested, InitialTreeRequested};
        let now = Instant::now();
        let Some(s) = self.surfaces.get_mut(&e.window_id) else { return };
        let mut h = std::mem::take(&mut self.widgets);
        let i = h.all.iter().position(|o| o.window == e.window_id && !o.leaves);
        match e.window_event {
            InitialTreeRequested => {
                s.listen(true);
                let name = i.map_or("", |i| t(h.all[i].kind.title));
                s.tell(|| access::nothing(name));
                // (what is on it comes with the next picture)
                match i {
                    Some(i) => h.all[i].dirty = true,
                    None => h.menu.iter_mut().for_each(|m| m.menu.dirty = true),
                }
            }
            AccessibilityDeactivated => s.listen(false),
            ActionRequested(r) => match (Wish::of(&r), i) {
                (Some(w), Some(i)) => self.wish_on_widget(&mut h, i, r.target_node.0, w, now),
                (Some(w), None) => {
                    let what = h.menu.as_mut().filter(|m| m.window == e.window_id).and_then(|m| Some((m.id, m.menu.wish(r.target_node.0, w)?)));
                    if let Some((id, what)) = what {
                        self.leave_menu(&mut h);
                        self.choose_in_menu(&mut h, id, what, now);
                    }
                }
                _ => {}
            },
        }
        h.asks.append(&mut self.widgets.asks);
        self.widgets = h;
    }

    /// Only someone who wants to go there gets the keyboard; what is pressed is just pressed.
    fn wish_on_widget(&mut self, h: &mut Host, i: usize, stop: u64, wish: Wish, now: Instant) {
        let o = &h.all[i];
        let Some(stop) = o.stops().into_iter().find(|s| s.id == stop) else { return };
        let What::Hit(n) = stop.what else { return };
        let (id, hit) = (o.id, o.hits[n].clone());
        let to = match wish {
            Wish::Press => return self.press_by_keys(h, id, n, now),
            Wish::Go => {
                self.dock_lost_keys(now);
                h.enter(Some(id), false);
                h.keys.iter_mut().for_each(|k| k.keys.at = Some(stop));
                return;
            }
            Wish::Step(by) => hit.stepped(by),
            Wish::To(v) => match hit.is {
                crate::ui::Is::Slider { most, .. } => Some((v as f32 / most).clamp(0.0, 1.0)),
                _ => None,
            },
            Wish::Write(_) => None,
        };
        if let Some(a) = to.and_then(|v| hit.to(v)) {
            self.widget_act(h, id, a, false, now);
        }
    }
}

impl Host {
    /// The nearest widget in this direction, on the same screen.
    fn toward(&self, id: u32, side: (f32, f32)) -> Option<u32> {
        let from = self.all.iter().find(|o| o.id == id)?;
        nearest(from.at, side, self.all.iter().filter(|o| o.id != id && !o.leaves && o.screen == from.screen).map(|o| (o.id, o.at)))
    }
}

fn nearest(from: Area, (dx, dy): (f32, f32), all: impl Iterator<Item = (u32, Area)>) -> Option<u32> {
    let mid = |a: Area| (a.x as f32 + a.w as f32 / 2.0, a.y as f32 + a.h as f32 / 2.0);
    let (x, y) = mid(from);
    let far = |a: Area| {
        let (ax, ay) = mid(a);
        let (along, across) = ((ax - x) * dx + (ay - y) * dy, ((ax - x) * dy + (ay - y) * dx).abs());
        (along > 1.0).then_some(along + 2.0 * across)
    };
    all.filter_map(|(id, a)| Some((far(a)?, id))).min_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, id)| id)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(x: i32, y: i32) -> Area {
        Area { x, y, w: 160, h: 160 }
    }

    #[test]
    fn tab_goes_from_widget_to_widget_and_around() {
        // (3 is a little lower than 1, but in the same line)
        let order = in_order(vec![(1, 0, at(300, 20)), (2, 0, at(20, 200)), (3, 0, at(20, 30)), (4, 1, at(0, 0))], 40);
        assert_eq!(order, [3, 1, 2, 4]);
        assert_eq!((beside(&order, None, false), beside(&order, None, true)), (Some(3), Some(4)));
        assert_eq!((beside(&order, Some(3), false), beside(&order, Some(4), false)), (Some(1), Some(3)));
        assert_eq!(beside(&order, Some(3), true), Some(4));
        assert_eq!((beside(&[], None, false), beside(&[], None, true), beside(&[7], Some(7), false)), (None, None, Some(7)));
    }

    #[test]
    fn a_widget_without_buttons_says_what_it_shows() {
        let said = ["Battery", "64%", "Charging"].map(|s| Said { rect: crate::ui::Rect::new(0.0, 0.0, 1.0, 1.0), text: s.into() });
        assert_eq!(name("Battery", true, &said), "Battery, 64%, Charging");
        assert_eq!(name("Clock", false, &said), "Clock");
    }

    #[test]
    fn arrows_go_to_the_widget_there() {
        let all = [(1, at(200, 0)), (2, at(0, 200)), (3, at(400, 0))];
        let go = |side| nearest(at(0, 0), side, all.into_iter());
        assert_eq!((go((1.0, 0.0)), go((0.0, 1.0)), go((-1.0, 0.0))), (Some(1), Some(2), None));
    }

    #[test]
    fn what_opens_something_takes_the_keyboard_along() {
        assert!(leaves(&Action::Widget(Do::Write)) && leaves(&Action::GoTo(crate::pages::PageId::Music)));
        assert!(!leaves(&Action::Drink) && !leaves(&Action::Widget(Do::Next)));
    }
}
