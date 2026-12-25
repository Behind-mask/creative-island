//! What a right click on a widget offers. It has a window of its own, above all others: in the
//! widget's it would be below them.

use std::time::{Duration, Instant};

use super::Size;
use crate::draw::{Align, Icon, Painter, TextEngine};
use crate::i18n::t;
use crate::ui::theme::Theme;
use crate::ui::{hit_at, Hit, Rect, Ui};

/// Around its plate, for the shadow.
const AROUND: f32 = 6.0;
const PAD: f32 = 6.0;
const LINE: f32 = 30.0;
/// So long after the pointer has left it, it goes.
const STAYS: Duration = Duration::from_millis(900);
/// ... and when nobody ever comes: a finger leaves no pointer behind.
const WAITS: Duration = Duration::from_secs(6);

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Item {
    Size(Size),
    /// Another picture.
    Choose,
    /// Open the Settings, where there are others.
    Add,
    Remove,
}

impl Item {
    fn label(self) -> &'static str {
        t(match self {
            Item::Size(s) => s.label(),
            Item::Choose => "pick.picture",
            Item::Add => "widgets.add",
            Item::Remove => "calendar.remove",
        })
    }
}

pub struct Menu {
    items: Vec<Item>,
    now: Size,
    width: f32,
    pointer: Option<(f32, f32)>,
    pressed: Option<Item>,
    hits: Vec<Hit<Item>>,
    ends: Instant,
    pub dirty: bool,
}

impl Menu {
    pub fn new(sizes: &[Size], now: Size, chooses: bool, at: Instant, text: &mut TextEngine) -> Menu {
        // (one size: nothing to choose)
        let sizes = if sizes.len() > 1 { sizes } else { &[] };
        let items: Vec<Item> = sizes.iter().map(|s| Item::Size(*s)).chain(chooses.then_some(Item::Choose)).chain([Item::Add, Item::Remove]).collect();
        let widest = items.iter().map(|i| text.width(i.label(), 10.0, false)).fold(90.0, f32::max);
        Menu { items, now, width: (widest + 52.0).ceil(), pointer: None, pressed: None, hits: Vec::new(), ends: at + WAITS, dirty: true }
    }

    /// Its window (points).
    pub fn size(&self) -> (f32, f32) {
        (self.width + 2.0 * (PAD + AROUND), self.items.len() as f32 * LINE + 2.0 * (PAD + AROUND))
    }

    /// Where it takes clicks.
    pub fn plate(&self) -> Rect {
        let (w, h) = self.size();
        Rect::new(AROUND, AROUND, w - 2.0 * AROUND, h - 2.0 * AROUND)
    }

    fn item_at(&self, at: Option<(f32, f32)>) -> Option<Item> {
        let (x, y) = at?;
        self.plate().contains(x, y).then(|| hit_at(&self.hits, x, y).map(|h| h.action(x, y))).flatten()
    }

    pub fn moved(&mut self, at: Option<(f32, f32)>, now: Instant) {
        // (it opens with its edge at the pointer: resting there is not having been on it)
        let at = at.filter(|(x, y)| self.plate().contains(*x, *y));
        self.dirty |= self.item_at(at) != self.item_at(self.pointer);
        if at.is_none() && self.pointer.is_some() {
            self.ends = now + STAYS;
        }
        self.pointer = at;
    }

    pub fn press(&mut self) {
        self.pressed = self.item_at(self.pointer);
    }

    /// What was chosen: it was pressed and let go on the same line.
    pub fn release(&mut self) -> Option<Item> {
        let was = self.pressed.take()?;
        self.item_at(self.pointer).filter(|i| *i == was)
    }

    /// When it goes by itself; None while the pointer is on it.
    pub fn ends(&self) -> Option<Instant> {
        self.pointer.is_none().then_some(self.ends)
    }

    pub fn draw(&mut self, p: &mut Painter, th: &Theme) -> (f32, f32, f32, f32) {
        self.dirty = false;
        let ((w, h), m) = (self.size(), self.plate());
        p.clear((0.0, 0.0, w, h));
        p.plate(m.x, m.y, m.w, m.h, 14.0, (th.bg_top, th.bg_bottom), 0.97, (th.edge, th.edge_alpha));
        let mut ui = Ui::new(p, th, 1.0, self.pointer);
        for (i, item) in self.items.iter().enumerate() {
            let r = Rect::new(m.x + PAD, m.y + PAD + LINE * i as f32, m.w - 2.0 * PAD, LINE);
            if ui.hovered(r) {
                ui.p.round_rect(r.x, r.y, r.w, r.h, 9.0, th.control_hover, 0.8);
            }
            if *item == Item::Add && i > 0 {
                ui.p.round_rect(r.x + 10.0, r.y - 0.5, r.w - 20.0, 1.0, 0.5, th.text, 0.12);
            }
            if *item == Item::Size(self.now) {
                ui.p.icon(Icon::Check, r.x + 8.0, r.y + LINE / 2.0 - 6.5, 13.0, th.accents.control, 1.0);
            }
            ui.label(item.label(), r.x + 30.0, r.y + LINE / 2.0, 10.0, false, th.text, Some(r.w - 38.0), Align::Left);
            ui.click(r, item.label(), *item);
        }
        self.hits = ui.hits;
        (0.0, 0.0, w, h)
    }
}

#[cfg(test)]
mod tests {
    use tiny_skia::Pixmap;

    use super::*;

    #[test]
    fn what_a_click_chooses() {
        let (t0, mut e) = (Instant::now(), TextEngine::new());
        let mut m = Menu::new(&[Size::Small, Size::Large], Size::Small, false, t0, &mut e);
        let (w, h) = m.size();
        let mut pm = Pixmap::new(w as u32, h as u32).unwrap();
        m.draw(&mut Painter::new(pm.as_mut(), 1.0, &mut e), &Theme::dark());
        let at = |i: usize| Some((40.0, AROUND + PAD + LINE * (i as f32 + 0.5)));
        m.moved(Some((AROUND - 1.0, AROUND - 1.0)), t0);
        m.moved(None, t0);
        assert_eq!(m.ends(), Some(t0 + WAITS), "only on its edge so far");
        for (i, item) in [Item::Size(Size::Small), Item::Size(Size::Large), Item::Add, Item::Remove].into_iter().enumerate() {
            m.moved(at(i), t0);
            m.press();
            assert_eq!(m.release(), Some(item));
        }
        m.press();
        m.moved(at(0), t0);
        assert_eq!(m.release(), None, "let go on another line");
        assert_eq!(m.ends(), None);
        m.moved(None, t0);
        assert_eq!(m.ends(), Some(t0 + STAYS));
        assert_eq!(Menu::new(&[Size::Small], Size::Small, false, t0, &mut e).items, [Item::Add, Item::Remove]);
    }
}
