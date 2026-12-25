//! The panel of the + button: programs, modules and widgets to add, each in a tab.

use std::sync::Arc;

use super::{modules, same, Act, Dock, Entry, Panel};
use crate::draw::{Align, Icon, Painter};
use crate::i18n::t;
use crate::shell::{Art, Program};
use crate::ui::{theme::Theme, Rect};
use crate::widgets;

/// How many are side by side, and how many of these rows are to be seen.
const COLUMNS: usize = 5;
const ROWS: usize = 3;
const CELL: (f32, f32) = (86.0, 76.0);
const PAD: f32 = 10.0;
/// The line with the tabs.
const HEAD: f32 = 42.0;
pub const SIZE: (f32, f32) = (COLUMNS as f32 * CELL.0 + 2.0 * PAD, HEAD + ROWS as f32 * CELL.1 + PAD);
/// The parts before the first cell: three tabs, and up and down.
const UP: usize = 3;
const DOWN: usize = 4;
const CELLS: usize = 5;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Tab {
    Apps,
    #[default]
    Modules,
    Widgets,
}

const TABS: [(Tab, &str); 3] = [(Tab::Apps, "dock.apps"), (Tab::Modules, "dock.modules"), (Tab::Widgets, "widgets")];

/// What the panel shows.
#[derive(Default)]
pub struct Add {
    tab: Tab,
    /// The first row that is to be seen, and how far the wheel has turned towards the next one.
    first: usize,
    turned: f32,
    /// The programs on this computer; None: not known yet.
    apps: Option<Vec<Program>>,
}

enum Look {
    Icon(Arc<Art>),
    Sign(Icon),
    /// Nothing but its first letter is known.
    Letter,
}

/// Something that can be added.
struct Offer<'a> {
    key: String,
    name: &'a str,
    look: Look,
    /// It is in the Dock already.
    on: bool,
}

impl Dock {
    /// The programs on this computer: their names first, and once more with their icons.
    pub fn set_apps(&mut self, all: Vec<Program>) {
        if self.panel == Panel::Add {
            self.add.apps = Some(all);
            self.dirty = true;
        }
    }

    pub(super) fn close_add(&mut self) {
        // (they take a few megabytes)
        self.add = Add { tab: self.add.tab, ..Add::default() };
    }

    pub(super) fn open_add(&mut self) -> Option<Act> {
        self.set_panel(Panel::Add);
        (self.add.tab == Tab::Apps).then_some(Act::Apps)
    }

    fn offers(&self) -> Vec<Offer<'_>> {
        let here = |key: &str| self.entries.iter().any(|e| e.pinned && e.has(key));
        match self.add.tab {
            Tab::Apps => self.add.apps.iter().flatten().map(|p| {
                let look = self.icon_of(p).map_or(Look::Letter, |i| Look::Icon(i.clone()));
                Offer { key: p.key.clone(), name: &p.name, look, on: here(&p.key) }
            }).collect(),
            Tab::Modules => modules::ALL.iter().map(|m| {
                let key = m.pin();
                Offer { on: here(&key), key, name: m.name(), look: Look::Sign(m.icon) }
            }).collect(),
            Tab::Widgets => widgets::KINDS.iter().map(|k| Offer { key: k.key.into(), name: t(k.title), look: Look::Sign(k.icon), on: false }).collect(),
        }
    }

    /// The last row that can be the first one to be seen.
    fn last_row(&self) -> usize {
        let n = match self.add.tab {
            Tab::Apps => self.add.apps.as_ref().map_or(0, Vec::len),
            Tab::Modules => modules::ALL.len(),
            Tab::Widgets => widgets::KINDS.len(),
        };
        n.div_ceil(COLUMNS).saturating_sub(ROWS)
    }

    fn add_part(&self, r: Rect, i: usize) -> Rect {
        match i {
            UP | DOWN => Rect::new(r.x + r.w - PAD - 60.0 + 30.0 * (i - UP) as f32, r.y + 8.0, 28.0, 28.0),
            i if i < UP => Rect::new(r.x + PAD + 112.0 * i as f32, r.y + 8.0, 108.0, 28.0),
            i => Rect::new(r.x + PAD + ((i - CELLS) % COLUMNS) as f32 * CELL.0, r.y + HEAD + ((i - CELLS) / COLUMNS) as f32 * CELL.1, CELL.0, CELL.1),
        }
    }

    /// Which part of the panel `r` is at this place.
    pub(super) fn add_part_at(&self, r: Rect, x: f32, y: f32) -> Option<usize> {
        let cells = self.offers().len().saturating_sub(self.add.first * COLUMNS).min(ROWS * COLUMNS);
        let turns = self.last_row() > 0;
        (0..CELLS + cells).filter(|i| turns || !matches!(*i, UP | DOWN)).find(|i| self.add_part(r, *i).contains(x, y))
    }

    /// Something to tell a part from the others, also when the list changes.
    pub(super) fn add_key(&self, part: usize) -> Option<String> {
        let what = match part.checked_sub(CELLS) {
            None => part.to_string(),
            Some(i) => self.offers().into_iter().nth(self.add.first * COLUMNS + i)?.key,
        };
        Some(format!("add: {:?} {what}", self.add.tab))
    }

    fn turn(&mut self, rows: i32) {
        let to = (self.add.first as i32 + rows).clamp(0, self.last_row() as i32) as usize;
        self.dirty |= to != self.add.first;
        self.add.first = to;
    }

    /// The wheel turned by so many notches, down is positive. False: nothing here scrolls.
    pub fn wheel(&mut self, by: f32) -> bool {
        if self.panel != Panel::Add || self.pointer.is_none() {
            return false;
        }
        self.add.turned += by;
        let whole = self.add.turned.trunc();
        self.add.turned -= whole;
        self.turn(whole as i32);
        true
    }

    /// A part was clicked. The panel stays open: one may want to add more.
    pub(super) fn add_click(&mut self, part: usize) -> Option<Act> {
        if let Some((tab, _)) = TABS.get(part) {
            (self.add.tab, self.add.first, self.add.turned, self.dirty) = (*tab, 0, 0.0, true);
            return (*tab == Tab::Apps && self.add.apps.is_none()).then_some(Act::Apps);
        }
        if matches!(part, UP | DOWN) {
            self.turn(if part == UP { -(ROWS as i32) } else { ROWS as i32 });
            return None;
        }
        let at = self.add.first * COLUMNS + part - CELLS;
        let key = self.offers().into_iter().nth(at)?.key;
        match self.add.tab {
            Tab::Widgets => widgets::kind(&key).map(|k| Act::Widget(k.key)),
            Tab::Modules => self.add_or_remove(modules::program(&key)?),
            Tab::Apps => {
                let p = self.add.apps.as_ref()?.iter().find(|p| p.key == key)?.clone();
                self.add_or_remove(p)
            }
        }
    }

    fn add_or_remove(&mut self, p: Program) -> Option<Act> {
        if let Some(group) = self.entries.iter().find(|e| e.is_group() && e.has(&p.key)).map(|e| e.program.key.clone()) {
            // (out of its group first, then away)
            let key = self.entry(&group)?.members.iter().find(|m| same(&m.key, &p.key))?.key.clone();
            self.take_out(&group, &key)?;
        }
        if let Some(e) = self.entries.iter_mut().find(|e| e.has(&p.key)) {
            e.pinned = !e.pinned;
            e.going = !e.pinned && e.windows == 0;
        } else {
            let mut new = Entry::new(p, 0, false);
            new.pinned = true;
            let at = self.entries.iter().rposition(|e| e.pinned).map_or(0, |i| i + 1);
            self.entries.insert(at, new);
        }
        self.dirty = true;
        Some(Act::Pins)
    }

    pub(super) fn draw_add(&self, p: &mut Painter, th: &Theme, r: Rect) -> Rect {
        p.plate(r.x, r.y, r.w, r.h, 18.0, (th.bg_top, th.bg_bottom), 0.97, (th.edge, th.edge_alpha));
        let over = self.pointer.and_then(|(x, y)| self.part_at(x, y));
        let accent = th.accents.control;
        for (i, (tab, name)) in TABS.into_iter().enumerate() {
            let (b, on) = (self.add_part(r, i), tab == self.add.tab);
            if on || over == Some(i) {
                p.round_rect(b.x, b.y, b.w, b.h, 9.0, if on { th.control } else { th.control_hover }, if on { 1.0 } else { 0.6 });
            }
            let (name, wide) = (t(name), b.w - 12.0);
            let size = (10.0 * (wide - 1.0) / p.text_width(name, 10.0, true).max(1.0)).clamp(7.0, 10.0);
            p.text(name, b.x + b.w / 2.0, b.y + 14.0 - size * 0.85, size, true, if on { th.text } else { th.dim }, 1.0, Some(wide), Align::Center);
        }
        let (first, last) = (self.add.first, self.last_row());
        for (part, can, up) in [(UP, first > 0, true), (DOWN, first < last, false)].into_iter().filter(|_| last > 0) {
            let b = self.add_part(r, part);
            if can && over == Some(part) {
                p.round_rect(b.x, b.y, b.w, b.h, 9.0, th.control_hover, 0.6);
            }
            let (x, y, d) = (b.x + 14.0, b.y + 14.0, if up { -3.0 } else { 3.0 });
            p.polyline(&[(x - 5.0, y - d), (x, y + d), (x + 5.0, y - d)], 2.0, th.text, if can { 0.9 } else { 0.25 });
        }
        let all = self.offers();
        if all.is_empty() {
            let text = if self.add.apps.is_some() { t("dock.no_apps") } else { "…" };
            p.text(text, r.x + r.w / 2.0, r.y + r.h / 2.0, 10.0, false, th.dim, 1.0, Some(r.w - 40.0), Align::Center);
        }
        for (i, o) in all.iter().skip(first * COLUMNS).take(ROWS * COLUMNS).enumerate() {
            let c = self.add_part(r, CELLS + i);
            if over == Some(CELLS + i) {
                p.round_rect(c.x + 2.0, c.y + 1.0, c.w - 4.0, c.h - 2.0, 12.0, th.control_hover, 0.7);
            }
            let (x, y) = (c.x + (c.w - 38.0) / 2.0, c.y + 8.0);
            match &o.look {
                Look::Icon(art) => p.sticker(art.at(38.0 * p.scale), x, y, 38.0, 1.0),
                look => {
                    p.round_rect(x, y, 38.0, 38.0, 9.0, th.control, 1.0);
                    if let Look::Sign(icon) = look {
                        p.icon(*icon, x + 9.0, y + 9.0, 20.0, th.text, 1.0);
                    } else {
                        let first: String = o.name.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_default();
                        p.text(&first, x + 19.0, y + 7.0, 14.0, true, th.text, 1.0, None, Align::Center);
                    }
                }
            }
            if o.on {
                p.circle(x + 36.0, y + 2.0, 8.0, accent, 1.0);
                p.icon(Icon::Check, x + 31.0, y - 3.0, 10.0, th.on_accent, 1.0);
            }
            // (our own names are to be read in full)
            let wide = c.w - 6.0;
            let size = (8.5 * (wide - 1.0) / p.text_width(o.name, 8.5, false).max(1.0)).clamp(if self.add.tab == Tab::Apps { 7.5 } else { 6.0 }, 8.5);
            p.text(o.name, c.x + c.w / 2.0, c.y + 52.0, size, false, th.text, 1.0, Some(wide), Align::Center);
        }
        Rect::new(r.x - 5.0, r.y - 5.0, r.w + 10.0, r.h + 10.0)
    }
}
