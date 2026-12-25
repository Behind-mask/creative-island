//! The frozen screen with a magnifying glass under the pointer: a click takes the colour in its
//! middle. Places are in pixels; the glass itself is in points.

use tiny_skia::Pixmap;
use winit::keyboard::{Key, NamedKey};

use super::select::{copy, Done};
use super::Area;
use crate::draw::{Align, Painter, BLACK, WHITE};

/// So many pixels are in it, each way, and how large each is.
const CELLS: i32 = 13;
const CELL: f32 = 10.0;
const WIDE: f32 = CELLS as f32 * CELL;
/// The words below it.
const LABEL: (f32, f32) = (94.0, 28.0);
const GAP: f32 = 8.0;

pub struct Loupe {
    image: Pixmap,
    scale: f32,
    pointer: (i32, i32),
    pressed: bool,
    /// Where the glass was when it was drawn (pixels).
    drawn: Option<Area>,
}

impl Loupe {
    pub fn new(image: Pixmap, scale: f32, pointer: (i32, i32)) -> Loupe {
        let mut l = Loupe { image, scale, pointer: (0, 0), pressed: false, drawn: None };
        l.moved(pointer);
        l
    }

    fn all(&self) -> Area {
        Area { x: 0, y: 0, w: self.image.width() as i32, h: self.image.height() as i32 }
    }

    /// The colour of this pixel. None: that is beside the screen.
    fn at(&self, x: i32, y: i32) -> Option<[u8; 3]> {
        self.all().contains((x, y)).then(|| {
            let i = (y * self.all().w + x) as usize * 4;
            let d = &self.image.data()[i..i + 3];
            [d[0], d[1], d[2]]
        })
    }

    /// Returns whether to draw it again.
    pub fn moved(&mut self, to: (i32, i32)) -> bool {
        let a = self.all();
        let to = (to.0.clamp(0, a.w - 1), to.1.clamp(0, a.h - 1));
        std::mem::replace(&mut self.pointer, to) != to
    }

    pub fn press(&mut self) {
        self.pressed = true;
    }

    pub fn release(&mut self) -> Option<Done> {
        std::mem::take(&mut self.pressed).then(|| self.take()).flatten()
    }

    fn take(&self) -> Option<Done> {
        self.at(self.pointer.0, self.pointer.1).map(Done::Colour)
    }

    /// The arrow keys go one pixel further. Returns what it is over with, and whether to draw it again.
    pub fn key(&mut self, k: &Key) -> (Option<Done>, bool) {
        let (x, y) = self.pointer;
        let to = match k {
            Key::Named(NamedKey::Escape) => return (Some(Done::Cancel), false),
            Key::Named(NamedKey::Enter | NamedKey::Space) => return (self.take(), false),
            Key::Named(NamedKey::ArrowLeft) => (x - 1, y),
            Key::Named(NamedKey::ArrowRight) => (x + 1, y),
            Key::Named(NamedKey::ArrowUp) => (x, y - 1),
            Key::Named(NamedKey::ArrowDown) => (x, y + 1),
            _ => return (None, false),
        };
        (None, self.moved(to))
    }

    /// Paint what has changed. Returns where, in points.
    pub fn draw(&mut self, p: &mut Painter, full: bool) -> (f32, f32, f32, f32) {
        let (s, all) = (self.scale, self.all());
        let (x, y) = ((self.pointer.0 as f32 + 0.5) / s, (self.pointer.1 as f32 + 0.5) / s);
        // (the words go above it where there is no room below)
        let below = y + WIDE / 2.0 + GAP + LABEL.1 < all.h as f32 / s;
        let far = WIDE / 2.0 + GAP + LABEL.1 + 4.0;
        let px = |v: f32| (v * s).round() as i32;
        let now = Area { x: px(x - far), y: px(y - far), w: px(2.0 * far), h: px(2.0 * far) }.within(all).unwrap_or(all);
        let part = match self.drawn.filter(|_| !full) {
            Some(o) => Area::between((o.x.min(now.x), o.y.min(now.y)), ((o.x + o.w).max(now.x + now.w), (o.y + o.h).max(now.y + now.h))),
            None => all,
        };
        copy(p.pm.data_mut(), &self.image, part);
        let (left, top) = (x - WIDE / 2.0, y - WIDE / 2.0);
        p.circle(x, y, WIDE / 2.0 + 3.5, BLACK, 0.35);
        p.push_clip(left, top, WIDE, WIDE, WIDE / 2.0);
        for row in 0..CELLS {
            for col in 0..CELLS {
                let c = self.at(self.pointer.0 + col - CELLS / 2, self.pointer.1 + row - CELLS / 2).unwrap_or([0; 3]);
                // (a little larger, so that nothing shows between them)
                p.round_rect(left + CELL * col as f32, top + CELL * row as f32, CELL + 0.6, CELL + 0.6, 0.0, crate::dock::modules::picker::rgb(c), 1.0);
            }
        }
        p.pop_clip();
        p.frame(left, top, WIDE, WIDE, WIDE / 2.0, 3.0, WHITE, 1.0);
        p.frame(x - CELL / 2.0 - 1.0, y - CELL / 2.0 - 1.0, CELL + 2.0, CELL + 2.0, 2.0, 1.0, BLACK, 0.9);
        p.frame(x - CELL / 2.0, y - CELL / 2.0, CELL, CELL, 1.0, 1.4, WHITE, 1.0);
        if let Some(c) = self.at(self.pointer.0, self.pointer.1) {
            let ly = if below { y + WIDE / 2.0 + GAP } else { y - WIDE / 2.0 - GAP - LABEL.1 };
            let lx = (x - LABEL.0 / 2.0).clamp(0.0, (all.w as f32 / s - LABEL.0).max(0.0));
            p.round_rect(lx, ly, LABEL.0, LABEL.1, LABEL.1 / 2.0, BLACK, 0.85);
            p.circle(lx + 15.0, ly + LABEL.1 / 2.0, 7.0, crate::dock::modules::picker::rgb(c), 1.0);
            p.frame(lx + 8.0, ly + LABEL.1 / 2.0 - 7.0, 14.0, 14.0, 7.0, 1.0, WHITE, 0.6);
            p.text(&crate::dock::modules::picker::hex(c), lx + 28.0, ly + 6.0, 10.0, true, WHITE, 1.0, None, Align::Left);
        }
        self.drawn = Some(now);
        (part.x as f32 / s, part.y as f32 / s, part.w as f32 / s, part.h as f32 / s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::draw::TextEngine;

    fn draw(l: &mut Loupe, pm: &mut Pixmap, full: bool) -> (f32, f32, f32, f32) {
        let scale = l.scale;
        l.draw(&mut Painter::new(pm.as_mut(), scale, &mut TextEngine::new()), full)
    }

    /// A pixel nobody could find by eye.
    #[test]
    fn the_colour_under_a_known_pixel() {
        let mut image = super::super::tests::picture(400, 300);
        let i = (123 * 400 + 217) * 4;
        image.data_mut()[i..i + 4].copy_from_slice(&[18, 200, 77, 255]);
        let mut l = Loupe::new(image, 2.0, (217, 123));
        assert_eq!(l.release(), None, "the button went down somewhere else");
        l.press();
        assert_eq!(l.release(), Some(Done::Colour([18, 200, 77])));
        // the arrows find it as well
        l.moved((216, 122));
        for k in [NamedKey::ArrowRight, NamedKey::ArrowDown] {
            assert_eq!(l.key(&Key::Named(k)), (None, true));
        }
        assert_eq!(l.key(&Key::Named(NamedKey::Enter)).0, Some(Done::Colour([18, 200, 77])));
        assert_eq!(l.key(&Key::Named(NamedKey::Escape)).0, Some(Done::Cancel));
        // its middle shows that colour
        let mut pm = Pixmap::new(400, 300).unwrap();
        draw(&mut l, &mut pm, true);
        assert_eq!(&pm.data()[i..i + 3], [18, 200, 77]);
    }

    /// Drawing only what has changed gives the same as drawing all of it, at the edges, too.
    #[test]
    fn nothing_is_left_behind() {
        let image = super::super::tests::picture(700, 500);
        let mut l = Loupe::new(image.clone(), 1.0, (350, 250));
        let (mut one, mut other) = (Pixmap::new(700, 500).unwrap(), Pixmap::new(700, 500).unwrap());
        draw(&mut l, &mut one, true);
        for to in [(355, 251), (0, 0), (699, 499), (-20, 900), (699, 3), (350, 250)] {
            l.moved(to);
            draw(&mut l, &mut one, false);
            draw(&mut Loupe::new(image.clone(), 1.0, to), &mut other, true);
            assert!(one == other, "{to:?}");
        }
    }
}
