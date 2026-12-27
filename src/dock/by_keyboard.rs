//! The Dock without a pointer: what is on it in words, for screen readers, and by keyboard, once
//! someone has asked for that with a shortcut.

use accesskit::TreeUpdate;
use winit::keyboard::{Key, ModifiersState};

use super::*;
use crate::i18n::tn;
use crate::ui::access::{self, Keys, Said, Scene, Stop, Turn, What, Wish};
use crate::ui::{HitKind, Is};

/// Something that can be pressed.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Does {
    /// The icon or widget with this key; or one of that widget's own buttons.
    Icon(String),
    Button(String, usize),
    /// A part of what is open above the Dock; or the cross on a window there.
    Part(usize),
    Cross(usize),
}

impl Dock {
    /// Everything that can be pressed, where it is on the window (the screen's points): the icons,
    /// and then what is open above them.
    pub(super) fn controls(&self) -> Vec<Hit<Does>> {
        if self.away.at >= 0.5 {
            return Vec::new();
        }
        let (z, high) = (self.zoom, self.high());
        let on = |r: Rect| scaled(self.edge.out(r, high), z);
        let hit = |rect: Rect, name: &str, does: Does| Hit::new(rect, HitKind::Click(does), name);
        let foot = high - BELOW - DOTS - 5.0 + self.down();
        let mut all = Vec::new();
        for (e, s) in self.entries.iter().zip(self.all().0).filter(|(e, _)| !e.going) {
            let (key, left) = (&e.program.key, s.x - s.size / 2.0);
            let top = if e.is_module() { self.tile_top() } else { foot - s.size };
            let tall = if e.is_module() { HIGH } else { s.size };
            let name = match key.as_str() {
                FOLDER => t("dock.background"),
                BIN => t("dock.bin"),
                _ => &e.program.name,
            };
            let mut h = hit(on(Rect::new(left, top, s.size, tall)), name, Does::Icon(key.clone()));
            let mut about: Vec<String> = Vec::new();
            if e.windows > 0 {
                about.push(tn("dock.windows", e.windows as u64));
            }
            if e.front {
                about.push(t("dock.in_use").into());
            }
            let face = self.faces.get(key);
            if let Some(f) = face {
                h.is = f.is;
                about.extend((!f.about.is_empty()).then(|| f.about.clone()));
            }
            h.about = about.join(", ");
            all.push(h);
            for (i, b) in face.iter().flat_map(|f| &f.hits).enumerate() {
                let r = on(Rect::new(left + b.rect.x, top + b.rect.y, b.rect.w, b.rect.h));
                all.push(Hit { is: b.is, of: e.program.name.clone(), about: b.about.clone(), ..hit(r, &b.label, Does::Button(key.clone(), i)) });
            }
        }
        if let Some(r) = self.panel() {
            self.parts(r, &mut all);
        }
        all
    }

    /// What is open above the Dock, at `r`.
    fn parts(&self, r: Rect, all: &mut Vec<Hit<Does>>) {
        let hit = |rect: Rect, name: &str, does: Does| Hit::new(rect, HitKind::Click(does), name);
        match &self.panel {
            Panel::None => {}
            Panel::Folder | Panel::Group(_) => {
                for (i, one) in self.contents().iter().take(self.inside()).enumerate() {
                    let n = self.state.of(&one.key).count();
                    let about = if n > 0 { tn("dock.windows", n as u64) } else { String::new() };
                    all.push(Hit { about, ..hit(Dock::cell(r, i), &one.name, Does::Part(i)) });
                }
            }
            Panel::Menu(_) => {
                for (i, item) in self.items().into_iter().enumerate() {
                    // (above documents it says what they are)
                    let about = match item {
                        Item::Head(_) => continue,
                        Item::Jump(j) => (0..=j).rev().find(|n| *n == 0 || self.jumps[*n - 1].kind != self.jumps[*n].kind).map_or("", |n| Item::Head(n).label(&self.jumps)),
                        _ => "",
                    };
                    all.push(Hit { about: about.into(), ..hit(Dock::line(r, i), item.label(&self.jumps), Does::Part(i)) });
                }
            }
            Panel::Preview(k) => {
                let program = self.entries.iter().find(|e| e.program.key == *k).map_or("", |e| e.program.name.as_str());
                for (i, c) in self.cards.iter().enumerate() {
                    let (at, title) = (self.card(r, i), if c.title.is_empty() { program } else { c.title.as_str() });
                    let about = if c.minimised { t("dock.minimised") } else { "" };
                    all.push(Hit { about: about.into(), ..hit(at, title, Does::Part(i)) });
                    all.push(Hit { of: title.into(), ..hit(Dock::cross(at), t("dock.close"), Does::Cross(i)) });
                }
            }
            Panel::Add => all.extend(self.add_controls(r).into_iter().map(|(n, rect, of, name, is)| Hit { is, of, ..hit(rect, &name, Does::Part(n)) })),
            Panel::Card(_) => {
                for (i, h) in self.drawn_card.iter().flat_map(|c| &c.hits).enumerate() {
                    let at = Rect::new(r.x - ROUND_CARD + h.rect.x, r.y - ROUND_CARD + h.rect.y, h.rect.w, h.rect.h);
                    all.push(Hit { is: h.is, of: h.of.clone(), about: h.about.clone(), texts: h.texts, ..hit(at, &h.label, Does::Part(i)) });
                }
            }
        }
    }

    /// Where the keyboard goes: while something is open above the Dock, only there.
    fn reach(&self, all: &[Hit<Does>]) -> Vec<Stop> {
        let above = self.panel != Panel::None;
        let in_it = |s: &Stop| matches!(s.what, What::Hit(i) if matches!(all[i].kind, HitKind::Click(Does::Part(_) | Does::Cross(_))));
        access::stops(all, &[], 0).into_iter().filter(|s| in_it(s) == above).collect()
    }

    /// What the keyboard is on.
    fn does(&self, all: &[Hit<Does>]) -> Option<Does> {
        let at = self.keys.at.filter(|_| self.keys.on)?;
        let What::Hit(i) = at.what else { return None };
        match &all.get(i)?.kind {
            HitKind::Click(d) => Some(d.clone()),
            _ => None,
        }
    }

    /// The part of the gallery that the keyboard is on.
    pub(super) fn part_in_use(&self) -> Option<usize> {
        match self.does(&self.controls())? {
            Does::Part(n) => Some(n),
            _ => None,
        }
    }

    // -- the keyboard ---------------------------------------------------------

    /// A shortcut asks for the keyboard, or gives it back. Only that, and a screen reader, ever do.
    pub fn toggle_keys(&mut self, now: Instant) {
        if self.keys.on {
            self.give_keys_back(now);
        } else if !self.full && !self.is_empty() {
            self.take_keys();
        }
    }

    pub fn take_keys(&mut self) {
        (self.keys.on, self.keys.at, self.dirty) = (true, None, true);
    }

    pub fn wants_keyboard(&self) -> bool {
        self.keys.on
    }

    /// Another window has it, or nobody needs it here any more.
    pub fn give_keys_back(&mut self, now: Instant) {
        if std::mem::take(&mut self.keys).on {
            if self.pointer.is_none() {
                self.set_panel(Panel::None);
                self.left = Some(now);
            }
            self.dirty = true;
        }
    }

    /// The keyboard stays where it is while things come and go around it. (Called with each step.)
    pub(super) fn settle_keys(&mut self) {
        if !self.keys.on {
            return;
        }
        if self.full || self.is_empty() {
            self.keys = Keys::default(); // (it is not to be seen)
            return;
        }
        let all = self.controls();
        let stops = self.reach(&all);
        let was = self.keys.at;
        match was {
            // (out of what was open, back to where it was opened from)
            Some(s) if !stops.iter().any(|o| o.id == s.id) && self.panel == Panel::None && self.opened.is_some() => {
                let key = self.opened.take();
                let icon = |s: &&Stop| matches!(s.what, What::Hit(i) if matches!(&all[i].kind, HitKind::Click(Does::Icon(k)) if Some(k) == key.as_ref()));
                self.keys.at = stops.iter().find(icon).or(stops.first()).copied();
            }
            Some(_) => self.keys.settle(&all, &stops),
            None => self.keys.enter(&all, &stops, false),
        }
        self.dirty |= was != self.keys.at;
    }

    /// Something else is open above the Dock now: go there.
    fn follow_panel(&mut self, was: &Panel, from: Option<String>) {
        if self.panel == *was {
            return;
        }
        if self.panel != Panel::None {
            self.keys.at = None;
            if *was == Panel::None {
                self.opened = from;
            }
        }
        self.settle_keys();
    }

    pub fn key(&mut self, key: &Key, m: ModifiersState, now: Instant) -> Option<Act> {
        if !self.keys.on {
            return None;
        }
        self.settle_keys();
        let all = self.controls();
        let stops = self.reach(&all);
        let turn = self.keys.turn(&all, &stops, key, m);
        self.dirty = true;
        let does = self.does(&all);
        let act = match turn {
            None => {
                self.show_part();
                None
            }
            Some(Turn::Press(_)) => self.use_it(does?),
            Some(Turn::Set(i, v)) => self.set_it(&all, i, v),
            Some(Turn::Past(back)) => {
                self.keys.enter(&all, &stops, back);
                self.show_part();
                None
            }
            Some(Turn::Menu) => {
                let Some(Does::Icon(key) | Does::Button(key, _)) = does else { return None };
                self.open_menu(key)
            }
            Some(Turn::Leave) if self.panel != Panel::None => {
                let was = self.panel.clone();
                self.set_panel(Panel::None);
                self.follow_panel(&was, None);
                None
            }
            Some(Turn::Leave) => {
                self.give_keys_back(now);
                None
            }
            Some(Turn::Arrow(side)) => {
                if let Some(Does::Icon(key)) = does.filter(|_| side == self.edge.away()) {
                    self.open_windows(key);
                }
                None
            }
            Some(Turn::Move(side)) => {
                let Some(Does::Icon(key)) = does else { return None };
                self.move_icon(&key, side)
            }
        };
        self.after(act, now)
    }

    /// What takes someone elsewhere takes the keyboard along.
    fn after(&mut self, act: Option<Act>, now: Instant) -> Option<Act> {
        let away = matches!(act, Some(Act::Window(_) | Act::Open(_) | Act::Jump(_) | Act::Settings | Act::Bin | Act::Do(Action::GoTo(_) | Action::TaskManager)));
        if away {
            self.give_keys_back(now);
        }
        act
    }

    fn use_it(&mut self, what: Does) -> Option<Act> {
        let (was, from) = (self.panel.clone(), if let Does::Icon(k) = &what { Some(k.clone()) } else { None });
        let act = match what {
            Does::Icon(key) => self.use_icon(key),
            Does::Button(key, i) => {
                let h = self.faces.get(&key)?.hits.get(i)?;
                Some(Act::Do(h.action(h.rect.x + h.rect.w / 2.0, h.rect.y + h.rect.h / 2.0)))
            }
            Does::Part(i) => self.use_part(i, false, None),
            Does::Cross(i) => self.use_part(i, true, None),
        };
        self.follow_panel(&was, from);
        act
    }

    /// A slider, on a card or a widget.
    fn set_it(&mut self, all: &[Hit<Does>], i: usize, v: f32) -> Option<Act> {
        let HitKind::Click(what) = &all.get(i)?.kind else { return None };
        let h = match what {
            Does::Part(i) if matches!(self.panel, Panel::Card(_)) => self.drawn_card.as_ref()?.hits.get(*i)?,
            Does::Button(key, i) => self.faces.get(key)?.hits.get(*i)?,
            _ => return None,
        };
        h.to(v).map(Act::Do)
    }

    fn open_menu(&mut self, key: String) -> Option<Act> {
        let i = self.entries.iter().position(|e| e.program.key == key)?;
        self.menu_at = spots(&self.cells(), None).0[i].x;
        let was = self.panel.clone();
        let act = self.menu_of(Some(i).filter(|i| !self.entries[*i].is_fixed()));
        self.follow_panel(&was, Some(key));
        act
    }

    /// The arrow away from the screen's edge: a program's windows, as when the pointer rests on it.
    fn open_windows(&mut self, key: String) {
        if !self.entries.iter().any(|e| e.program.key == key && e.is_program() && e.windows > 0) {
            return;
        }
        let was = self.panel.clone();
        self.resize(|d| {
            d.cards.clear();
            d.panel = Panel::Preview(key.clone());
            d.fill(&key);
        });
        self.follow_panel(&was, Some(key));
    }

    /// One place on, or back.
    fn move_icon(&mut self, key: &str, side: (f32, f32)) -> Option<Act> {
        let by = if self.edge.stands() { side.1 } else { side.0 };
        let i = self.entries.iter().position(|e| e.program.key == key && !e.is_fixed())?;
        let to = i.checked_add_signed(by as isize).filter(|to| *to != i && self.entries.get(*to).is_some_and(|e| !e.is_fixed()))?;
        let before = self.pins();
        self.rearrange(|all| all.swap(i, to));
        self.dirty = true;
        (before != self.pins()).then_some(Act::Pins)
    }

    /// The gallery scrolls to where the keyboard is.
    fn show_part(&mut self) {
        if let Some(n) = self.part_in_use().filter(|_| self.panel == Panel::Add) {
            self.scroll_to(n);
        }
    }

    // -- screen readers -------------------------------------------------------

    /// It is to be told again how all is.
    pub fn touch(&mut self) {
        self.dirty = true;
    }

    /// `scale`: pixels in one of the screen's points.
    pub fn tree(&self, scale: f32) -> TreeUpdate {
        let hits = self.controls();
        let mut said: Vec<Said> = Vec::new();
        let mut add = |all: &[Said], x: f32, y: f32| said.extend(all.iter().map(|s| Said { rect: Rect { x: s.rect.x + x * scale, y: s.rect.y + y * scale, ..s.rect }, text: s.text.clone() }));
        if let Some(r) = self.panel() {
            if let (Some(c), Panel::Card(_)) = (&self.drawn_card, &self.panel) {
                add(&c.said, r.x - ROUND_CARD, r.y - ROUND_CARD);
            }
            let none = match self.panel {
                Panel::Folder if self.background.is_some() && self.inside() == 0 => t("dock.no_background"),
                Panel::Add => self.nothing_to_add(),
                _ => "",
            };
            if !none.is_empty() {
                add(&[Said { rect: Rect::new(0.0, 0.0, r.w * scale, r.h * scale), text: none.into() }], r.x, r.y);
            }
        }
        for h in &hits {
            if let HitKind::Click(Does::Icon(k)) = &h.kind {
                if let Some(f) = self.faces.get(k) {
                    add(&f.said, h.rect.x, h.rect.y);
                }
            }
        }
        let (w, h) = self.window_size();
        let px = self.zoom * scale;
        access::tree(&Scene { window: t("dock"), title: "", news: false, hits: &hits, fields: &[], head: 0, said: &said, scale, size: (w * px, h * px), at: self.keys.at.filter(|_| self.keys.on).map(|s| s.id) })
    }

    /// A screen reader wants something of the control with this number.
    pub fn wish(&mut self, id: u64, wish: Wish, now: Instant) -> Option<Act> {
        let all = self.controls();
        let stop = access::stops(&all, &[], 0).into_iter().find(|s| s.id == id)?;
        let What::Hit(i) = stop.what else { return None };
        let HitKind::Click(does) = all[i].kind.clone() else { return None };
        // (what closes by itself without a pointer stays open for someone who goes through it)
        let had = std::mem::replace(&mut self.keys.on, true);
        self.keys.at = Some(stop);
        self.dirty = true;
        let act = match wish {
            Wish::Go => {
                if let (Does::Icon(_) | Does::Button(..), true) = (&does, self.panel != Panel::None) {
                    self.set_panel(Panel::None);
                    self.opened = None;
                }
                self.show_part();
                return None;
            }
            Wish::Press => self.use_it(does),
            Wish::Step(by) => all[i].stepped(by).and_then(|v| self.set_it(&all, i, v)),
            Wish::To(v) => match all[i].is {
                Is::Slider { most, .. } => self.set_it(&all, i, (v as f32 / most).clamp(0.0, 1.0)),
                _ => None,
            },
            Wish::Write(_) => None,
        };
        if !had && self.panel == Panel::None {
            self.keys = Keys::default();
        }
        self.after(act, now)
    }

    // -- how it looks ---------------------------------------------------------

    /// The icon the keyboard is on.
    pub(super) fn icon_in_use(&self) -> Option<usize> {
        match self.does(&self.controls())? {
            Does::Icon(k) => self.entries.iter().position(|e| e.program.key == k),
            _ => None,
        }
    }

    /// The line around what the keyboard is on (in the screen's points). Returns where it is.
    pub(super) fn draw_keys(&self, p: &mut Painter, th: &Theme) -> Option<Rect> {
        let at = self.keys.at.filter(|_| self.keys.on)?;
        // (it moves with the control)
        let r = self.controls().iter().zip(0..).find(|(_, i)| at.what == What::Hit(*i)).map_or(at.rect, |(h, _)| h.rect);
        let clip = self.gallery_view().filter(|_| self.part_in_use().is_some_and(|n| n >= 10));
        if let Some(c) = clip {
            p.push_clip(c.x, c.y, c.w, c.h, 0.0);
        }
        access::frame(p, r, th.text);
        if clip.is_some() {
            p.pop_clip();
        }
        let out = Rect::new(r.x - 4.0, r.y - 4.0, r.w + 8.0, r.h + 8.0);
        (clip.is_none()).then_some(out)
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{three, Run};
    use super::*;
    use crate::ui::access::read;
    use winit::keyboard::NamedKey;

    fn with(r: &mut Run, k: NamedKey, m: ModifiersState) -> Option<Act> {
        let act = r.d.key(&Key::Named(k), m, r.t);
        r.ms(20);
        act
    }

    fn key(r: &mut Run, k: NamedKey) -> Option<Act> {
        with(r, k, ModifiersState::empty())
    }

    /// The name of what the keyboard is on.
    fn at(r: &Run) -> String {
        let all = r.d.controls();
        match r.d.keys.at.map(|s| s.what) {
            Some(What::Hit(i)) => all[i].name(),
            _ => String::new(),
        }
    }

    fn summon(s: State) -> Run {
        let mut r = Run::new(s);
        r.d.toggle_keys(r.t);
        r.ms(300);
        r
    }

    #[test]
    fn only_a_shortcut_gives_it_the_keyboard() {
        let mut r = Run::new(three());
        r.point(1);
        assert!(!r.d.wants_keyboard(), "not because of the pointer");
        r.d.menu();
        r.ms(300);
        r.d.release();
        r.d.show_gallery(r.t);
        r.ms(300);
        assert!(!r.d.wants_keyboard() && key(&mut r, NamedKey::Enter).is_none(), "nor by itself");
        r.d.toggle_keys(r.t);
        assert!(r.d.wants_keyboard());
        r.d.toggle_keys(r.t);
        assert!(!r.d.wants_keyboard(), "the shortcut again gives it back");
        // over a full-screen program, and with nothing on it, it stays away
        r.d.set_full(true);
        r.d.toggle_keys(r.t);
        assert!(!r.d.wants_keyboard());
        let mut none = Run::new(State::default());
        none.d.toggle_keys(none.t);
        assert!(!none.d.wants_keyboard());
        // (and a program that becomes full takes it)
        r.d.set_full(false);
        r.d.toggle_keys(r.t);
        r.d.set_full(true);
        r.ms(50);
        assert!(!r.d.wants_keyboard());
    }

    #[test]
    fn tab_goes_through_the_icons_and_enter_presses() {
        let mut r = summon(three()); // c, b, a
        let first = at(&r);
        let names: Vec<_> = (0..3).map(|_| { let n = at(&r); key(&mut r, NamedKey::Tab); n }).collect();
        assert_eq!(at(&r), first, "and around: {names:?}");
        assert!(names[0] != names[1] && names[1] != names[2] && names[0] != names[2]);
        with(&mut r, NamedKey::Tab, ModifiersState::SHIFT);
        assert_eq!(at(&r), names[2]);
        key(&mut r, NamedKey::ArrowLeft);
        assert_eq!(at(&r), names[1]);
        assert_eq!(key(&mut r, NamedKey::Enter), Some(Act::Window(Do::Show(2))));
        assert!(!r.d.wants_keyboard(), "the window gets it");
        let mut r = summon(three());
        key(&mut r, NamedKey::ArrowRight);
        assert_eq!(key(&mut r, NamedKey::Space), Some(Act::Window(Do::Show(2))));
        // Esc just gives it back
        let mut r = summon(three());
        assert!(key(&mut r, NamedKey::Escape).is_none() && !r.d.wants_keyboard());
    }

    #[test]
    fn a_hidden_dock_comes_and_goes_with_it() {
        const SCREEN: Area = Area { x: 0, y: 0, w: 1000, h: 800 };
        let mut r = Run::new(three());
        r.d.covered_at(SCREEN, SCREEN);
        assert!(!r.ms(600).visible && r.d.controls().is_empty(), "nothing to read on it");
        r.d.toggle_keys(r.t);
        assert!(r.ms(400).visible && r.ms(5000).visible && !at(&r).is_empty());
        key(&mut r, NamedKey::Escape);
        assert!(!r.ms(2000).visible);
    }

    #[test]
    fn menu_and_windows_by_keyboard() {
        let mut r = summon(three());
        let first = at(&r);
        for (k, m) in [(NamedKey::ContextMenu, ModifiersState::empty()), (NamedKey::F10, ModifiersState::SHIFT)] {
            with(&mut r, k, m);
            assert!(matches!(r.d.panel, Panel::Menu(Some(_))));
            r.ms(6000);
            assert!(matches!(r.d.panel, Panel::Menu(Some(_))), "it waits for as long as someone needs");
            let lines = r.d.controls().into_iter().filter(|h| matches!(h.kind, HitKind::Click(Does::Part(_)))).count();
            let seen: std::collections::HashSet<_> = (0..lines).map(|_| { key(&mut r, NamedKey::Tab); r.d.keys.at.unwrap().id }).collect();
            assert!(lines > 1 && seen.len() == lines, "Tab stays in it, and gets to each line");
            key(&mut r, NamedKey::Escape);
            assert!(r.d.panel == Panel::None && r.d.wants_keyboard() && at(&r) == first, "Esc: back to the icon");
        }
        // c has two windows
        key(&mut r, NamedKey::ArrowUp);
        assert!(matches!(r.d.panel, Panel::Preview(_)) && r.d.cards.len() == 2);
        r.ms(3000);
        assert!(matches!(r.d.panel, Panel::Preview(_)));
        for _ in 0..3 {
            key(&mut r, NamedKey::Tab);
        }
        assert_eq!(r.d.does(&r.d.controls()), Some(Does::Cross(1)), "window, its cross, window, its cross");
        let id = r.d.cards[1].id;
        assert_eq!(key(&mut r, NamedKey::Enter), Some(Act::Close(vec![Do::Close(id)])));
        key(&mut r, NamedKey::Escape);
        assert_eq!(at(&r), first);
    }

    #[test]
    fn the_gallery_scrolls_along() {
        let mut r = Run::new(three());
        r.d.show_gallery(r.t);
        r.d.take_keys();
        r.ms(300);
        let n = r.d.controls().iter().filter(|h| matches!(h.kind, HitKind::Click(Does::Part(_)))).count();
        assert!(n > 20);
        let mut seen = std::collections::HashSet::new();
        for _ in 0..n {
            key(&mut r, NamedKey::Tab);
            r.ms(600);
            seen.insert(r.d.keys.at.unwrap().id);
            if r.d.part_in_use().is_some_and(|n| n >= 10) {
                let (v, b) = (r.d.gallery_view().unwrap(), r.d.keys.at.unwrap().rect);
                r.d.set_pointer(Some((v.x + 30.0, v.y + 30.0)), r.t);
                assert!(r.d.over() == r.d.part_in_use().map(Dock::part_of), "its buttons are shown, not those under the pointer");
                assert!(b.y >= v.y - 0.5 && b.y + b.h <= v.y + v.h + 0.5, "{} is in sight: {b:?} in {v:?}", at(&r));
            }
        }
        // (of tabs that belong together, Tab goes to the one that is chosen)
        assert_eq!(seen.len(), n - 1);
        assert!(r.d.wants_keyboard());
    }

    #[test]
    fn says_what_each_thing_is() {
        let r = summon(three());
        let t = r.d.tree(1.0);
        let all = read(&t);
        assert!(all[0].starts_with("Window "));
        let icons: Vec<_> = all.iter().filter(|s| s.starts_with("Button ")).collect();
        assert!(icons.len() >= 3, "{all:?}");
        assert!(icons[0].contains(&tn("dock.windows", 2)), "{icons:?}");
        assert_eq!(icons.iter().filter(|s| s.contains(t_in_use())).count(), 1, "{icons:?}");
        assert_eq!(t.focus.0, r.d.keys.at.unwrap().id);
        assert_eq!(read(&Dock::new().tree(1.0)).len(), 1);
    }

    fn t_in_use() -> &'static str {
        t("dock.in_use")
    }

    #[test]
    fn a_screen_reader_presses() {
        let mut r = Run::new(three());
        let id = |r: &Run, i: usize| access::stops(&r.d.controls(), &[], 0)[i].id;
        assert_eq!(r.d.wish(id(&r, 1), Wish::Press, r.t), Some(Act::Window(Do::Show(2))));
        assert!(!r.d.wants_keyboard(), "pressing alone takes no keyboard");
        assert_eq!(r.d.wish(12345, Wish::Press, r.t), None);
        assert!(!r.d.wants_keyboard());
        assert_eq!(r.d.wish(id(&r, 2), Wish::Go, r.t), None);
        assert!(r.d.wants_keyboard() && r.d.keys.at.unwrap().id == id(&r, 2));
    }

    #[test]
    fn alt_and_an_arrow_move_an_icon() {
        let mut r = summon(three());
        let order = |r: &Run| r.d.entries.iter().map(|e| e.program.key.clone()).collect::<Vec<_>>();
        let (before, name) = (order(&r), at(&r));
        with(&mut r, NamedKey::ArrowRight, ModifiersState::ALT);
        r.ms(500);
        assert_eq!((order(&r)[1].clone(), at(&r)), (before[0].clone(), name));
        with(&mut r, NamedKey::ArrowLeft, ModifiersState::ALT);
        with(&mut r, NamedKey::ArrowLeft, ModifiersState::ALT);
        r.ms(500);
        assert_eq!(order(&r), before, "and not out of it");
    }
}
