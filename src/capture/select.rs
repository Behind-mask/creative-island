//! The frozen screen, on which one chooses what to take: drag an area, click a window, or the
//! button for all of it. Places are in pixels; only the button and the words are in points.

use tiny_skia::Pixmap;
use winit::keyboard::{Key, NamedKey};

use super::{Area, Shot};
use crate::draw::{Align, Painter, Rgb, BLACK, WHITE};
use crate::i18n::t;
use crate::glass;
use crate::ui::theme::{self, Style, Theme};
use crate::ui::{hit_at, Hit, Rect, Ui};

/// The pointer has to go this far for an area, else it is a click.
const DRAG: i32 = 6;
const BAR_H: f32 = 48.0;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Act {
    All,
    Cancel,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Done {
    Take(Area),
    Colour([u8; 3]),
    Cancel,
}

pub struct Select {
    shot: Shot,
    dim: Pixmap,
    scale: f32,
    pointer: (i32, i32),
    /// The button is down since here.
    from: Option<(i32, i32)>,
    dragging: bool,
    hits: Vec<Hit<Act>>,
    /// What is bright on the screen now, and whether the buttons are there.
    drawn: Option<(Option<Area>, bool)>,
    /// It was moved to a button.
    over: Option<usize>,
    /// What is behind the bar, blurred, when that is of glass: where, and for which theme.
    frost: Option<(Area, (Style, bool), Pixmap)>,
}

/// A part of a picture behind glass of this theme.
pub fn frosted(from: &Pixmap, part: Area, th: &Theme) -> Option<Pixmap> {
    if th.style == Style::Gradient {
        return Some(glass::flat(&behind(from, part, 1)?, th)?.soft.as_ref().clone());
    }
    let (over, share) = glass::tint(th);
    glass::pane(&behind(from, part, 4)?, over, share)
}

/// A part of a picture as it is behind glass, blurred by `soft`.
pub fn behind(from: &Pixmap, part: Area, soft: usize) -> Option<glass::Behind> {
    const S: i32 = glass::SMALLER as i32;
    let (w, h) = (from.width() as i32, from.height() as i32);
    if part.w <= 0 || part.h <= 0 {
        return None;
    }
    let mut small = Pixmap::new((part.w as u32).div_ceil(glass::SMALLER), (part.h as u32).div_ceil(glass::SMALLER))?;
    let wide = small.width() as i32;
    for (i, c) in (0..).zip(small.data_mut().chunks_exact_mut(4)) {
        let mut sum = [0u32; 3];
        for n in 0..S * S {
            let (x, y) = ((part.x + i % wide * S + n % S).clamp(0, w - 1), (part.y + i / wide * S + n / S).clamp(0, h - 1));
            let at = (y * w + x) as usize * 4;
            sum.iter_mut().zip(&from.data()[at..at + 3]).for_each(|(s, v)| *s += *v as u32);
        }
        c.copy_from_slice(&[(sum[0] / (S * S) as u32) as u8, (sum[1] / (S * S) as u32) as u8, (sum[2] / (S * S) as u32) as u8, 255]);
    }
    let sharp = small.clone();
    glass::blur(&mut small, soft);
    let part = crate::shell::Area { x: part.x, y: part.y, w: part.w, h: part.h };
    Some(glass::Behind { sharp: std::sync::Arc::new(sharp), ..glass::Behind::new(part, std::sync::Arc::new(small)) })
}

/// The line round what would be taken, on a picture that is dark there; and what its size stands on.
fn marks(th: &Theme) -> (Rgb, (Rgb, f32)) {
    match th.blocks {
        Some(b) => (b.control.fill, (b.control.fill, 1.0)),
        None => (Theme::of(th.style, true).accents.control, (BLACK, if th.style.is_clear() { 0.62 } else { 0.92 })),
    }
}

impl Select {
    pub fn new(shot: Shot, scale: f32, pointer: (i32, i32)) -> Select {
        let mut dim = shot.image.clone();
        for c in dim.data_mut().chunks_exact_mut(4) {
            for v in &mut c[..3] {
                *v = (*v as u32 * 115 / 256) as u8;
            }
        }
        Select { shot, dim, scale, pointer, from: None, dragging: false, hits: Vec::new(), drawn: None, over: None, frost: None }
    }

    /// The whole picture, when it is no longer needed here.
    pub fn into_image(self) -> Pixmap {
        self.shot.image
    }

    fn button(&self) -> Option<Act> {
        let (x, y) = (self.pointer.0 as f32 / self.scale, self.pointer.1 as f32 / self.scale);
        hit_at(&self.hits, x, y).map(|h| h.action(x, y))
    }

    /// What would be taken now.
    fn area(&self) -> Option<Area> {
        if let (Some(from), true) = (self.from, self.dragging) {
            return Area::between(from, self.pointer).within(self.shot.all());
        }
        if self.button().is_some() {
            return None;
        }
        self.shot.windows.iter().copied().find(|w| w.contains(self.pointer))
    }

    /// Returns whether to draw it again.
    pub fn moved(&mut self, to: (i32, i32)) -> bool {
        self.pointer = to;
        if let Some(from) = self.from {
            self.dragging |= (to.0 - from.0).abs().max((to.1 - from.1).abs()) >= DRAG;
        }
        let over = self.hits.iter().position(|h| h.rect.contains(to.0 as f32 / self.scale, to.1 as f32 / self.scale));
        std::mem::replace(&mut self.over, over) != over || self.drawn != Some((self.area(), !self.dragging))
    }

    pub fn press(&mut self) {
        if self.button().is_none() {
            self.from = Some(self.pointer);
        }
    }

    pub fn release(&mut self) -> Option<Done> {
        let dragged = self.dragging;
        let area = self.area();
        let pressed = self.from.take().is_some();
        self.dragging = false;
        if dragged {
            // (a line is no picture: try again)
            return area.filter(|a| a.w > 1 && a.h > 1).map(Done::Take);
        }
        match self.button() {
            Some(Act::Cancel) => Some(Done::Cancel),
            Some(Act::All) => Some(Done::Take(self.shot.all())),
            // beside every window: the desktop, so all of it
            None => pressed.then(|| Done::Take(area.unwrap_or(self.shot.all()))),
        }
    }

    pub fn key(&self, k: &Key) -> Option<Done> {
        match k {
            Key::Named(NamedKey::Escape) => Some(Done::Cancel),
            Key::Named(NamedKey::Enter) => Some(Done::Take(self.shot.all())),
            _ => None,
        }
    }

    /// Paint what has changed. Returns where, in points.
    pub fn draw(&mut self, p: &mut Painter, theme: &Theme, full: bool) -> (f32, f32, f32, f32) {
        let (now, bar) = (self.area(), !self.dragging);
        let all = self.shot.all();
        // with its edge, and the words about its size
        let (mx, my) = ((110.0 * self.scale) as i32, (40.0 * self.scale) as i32);
        let near = |a: Area| Area { x: a.x - mx, y: a.y - my, w: a.w + 2 * mx, h: a.h + 2 * my }.within(all);
        let part = match self.drawn {
            Some((old, was)) if !full && was == bar && !bar => {
                let both = |a: Area, b: Area| Area::between((a.x.min(b.x), a.y.min(b.y)), ((a.x + a.w).max(b.x + b.w), (a.y + a.h).max(b.y + b.h)));
                [old, now].into_iter().flatten().filter_map(near).reduce(both).unwrap_or_default()
            }
            _ => all,
        };
        copy(p.pm.data_mut(), &self.dim, part);
        if let Some(a) = now {
            copy(p.pm.data_mut(), &self.shot.image, a);
            let (s, line) = (self.scale, 2.0 / self.scale);
            let (x, y, w, h) = (a.x as f32 / s, a.y as f32 / s, a.w as f32 / s, a.h as f32 / s);
            let (line_rgb, (back, solid)) = marks(theme);
            for (x, y, w, h) in [(x, y, w, line), (x, y + h - line, w, line), (x, y, line, h), (x + w - line, y, line, h)] {
                p.round_rect(x, y, w, h, 0.0, line_rgb, 1.0);
            }
            if self.dragging {
                let words = format!("{} × {}", a.w, a.h);
                let wide = p.text_width(&words, 9.5, true) + 18.0;
                // above it, or inside where there is no room
                let ty = if y > 34.0 { y - 30.0 } else { y + 8.0 };
                let tx = x.min(all.w as f32 / s - wide - 4.0).max(0.0);
                p.round_rect(tx, ty, wide, 24.0, 12.0, back, solid);
                p.text(&words, tx + wide / 2.0, ty + 4.0, 9.5, true, WHITE, 1.0, None, Align::Center);
            }
        }
        self.hits.clear();
        if bar {
            self.draw_bar(p, theme);
        }
        self.drawn = Some((now, bar));
        let s = self.scale;
        (part.x as f32 / s, part.y as f32 / s, part.w as f32 / s, part.h as f32 / s)
    }

    /// What to do, and the buttons.
    fn draw_bar(&mut self, p: &mut Painter, theme: &Theme) {
        let (hint, all, no) = (t("capture.hint"), t("capture.all"), t("tasks.cancel"));
        let button = |p: &mut Painter, s: &str| (p.text_width(s, 9.5, true) + 30.0).max(76.0);
        let (aw, nw, hw) = (button(p, all), button(p, no), p.text_width(hint, 10.0, false));
        let w = 22.0 + hw + 20.0 + nw + 8.0 + aw + 9.0;
        let (sw, sh) = (self.shot.image.width() as f32 / self.scale, self.shot.image.height() as f32 / self.scale);
        let r = Rect::new((sw - w) / 2.0, sh - BAR_H - 72.0, w, BAR_H);
        for (i, a) in [(5.0, 0.05), (2.5, 0.08)] {
            p.round_rect(r.x - i, r.y - i / 2.0, r.w + 2.0 * i, r.h + 1.5 * i, r.h / 2.0 + i, BLACK, a);
        }
        if theme.style.is_clear() {
            let px = |v: f32| (v * self.scale).round() as i32;
            let part = Area { x: px(r.x), y: px(r.y), w: px(r.w), h: px(r.h) };
            if self.frost.as_ref().is_none_or(|f| f.0 != part || f.1 != theme.key()) {
                self.frost = frosted(&self.shot.image, part, theme).map(|f| (part, theme.key(), f));
            }
        } else {
            self.frost = None;
        }
        match &self.frost {
            Some((_, _, f)) => p.picture(f, r.x, r.y, r.w, r.h, r.h / 2.0, 1.0),
            None => p.round_rect(r.x, r.y, r.w, r.h, r.h / 2.0, theme.bg_bottom, 1.0),
        }
        if theme.style.is_clear() {
            theme::rim(p, theme, (r.x, r.y, r.w, r.h), r.h / 2.0);
        } else {
            p.frame(r.x + 0.4, r.y + 0.4, r.w - 0.8, r.h - 0.8, r.h / 2.0 - 0.4, 0.8, theme.edge, theme.edge_alpha);
        }
        let at = (self.pointer.0 as f32 / self.scale, self.pointer.1 as f32 / self.scale);
        let mut ui = Ui::new(p, theme, 1.0, Some(at));
        let cy = r.y + r.h / 2.0;
        ui.label(hint, r.x + 22.0, cy, 10.0, false, theme.text, None, Align::Left);
        ui.filled_button(Rect::new(r.x + r.w - 9.0 - aw, cy - 16.0, aw, 32.0), all, theme.accents.control, Some(Act::All));
        ui.tint_button(Rect::new(r.x + r.w - 17.0 - aw - nw, cy - 16.0, nw, 32.0), no, theme.text, Act::Cancel);
        self.hits = std::mem::take(&mut ui.hits);
    }
}

/// This part of `from` to the same place of a picture as large.
pub(super) fn copy(to: &mut [u8], from: &Pixmap, part: Area) {
    let all = from.width() as usize * 4;
    if to.len() != from.data().len() {
        return; // (the window has another size for a moment)
    }
    for y in part.y as usize..(part.y + part.h) as usize {
        let line = y * all + part.x as usize * 4..y * all + (part.x + part.w) as usize * 4;
        to[line.clone()].copy_from_slice(&from.data()[line]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::draw::TextEngine;

    fn select() -> Select {
        let mut image = Pixmap::new(1600, 1000).unwrap();
        image.fill(tiny_skia::Color::from_rgba8(200, 180, 160, 255));
        let windows = vec![Area { x: 100, y: 100, w: 300, h: 200 }, Area { x: 200, y: 150, w: 700, h: 500 }];
        Select::new(Shot { image, windows }, 2.0, (0, 0))
    }

    fn draw(s: &mut Select, pm: &mut Pixmap, full: bool) -> (f32, f32, f32, f32) {
        draw_in(s, pm, &Theme::dark(), full)
    }

    fn draw_in(s: &mut Select, pm: &mut Pixmap, th: &Theme, full: bool) -> (f32, f32, f32, f32) {
        s.draw(&mut Painter::new(pm.as_mut(), 2.0, &mut TextEngine::new()), th, full)
    }

    /// Its size can be read in every look, whatever is on the screen.
    #[test]
    fn the_size_can_be_read() {
        for (name, th) in theme::all() {
            let (line, (back, a)) = marks(&th);
            // (a white screen, as dark as it is there; the area itself may be white, too: then it is above it)
            let paper = 115.0 / 256.0 * (1.0 - a);
            let on = (back.0 * a + paper, back.1 * a + paper, back.2 * a + paper);
            assert!(crate::search::view::contrast(WHITE, on) >= 4.5, "{name}");
            assert!(crate::search::view::contrast(line, (0.1, 0.1, 0.1)) >= 3.0, "{name}");
        }
    }

    #[test]
    fn a_click_takes_the_topmost_window() {
        let mut s = select();
        for (at, area) in [((250, 200), s.shot.windows[0]), ((600, 200), s.shot.windows[1]), ((5, 5), s.shot.all())] {
            s.moved(at);
            s.press();
            s.moved((at.0 + 2, at.1));
            assert_eq!(s.release(), Some(Done::Take(area)));
        }
    }

    #[test]
    fn dragging_takes_an_area_on_the_screen() {
        let mut s = select();
        s.moved((900, 700));
        s.press();
        s.moved((50, -40));
        assert_eq!(s.release(), Some(Done::Take(Area { x: 50, y: 0, w: 850, h: 700 })));
        s.moved((100, 100));
        s.press();
        s.moved((300, 100));
        assert_eq!(s.release(), None, "a line is nothing");
        assert_eq!(s.release(), None, "it was not pressed here");
    }

    #[test]
    fn buttons_and_keys() {
        let mut s = select();
        let mut pm = Pixmap::new(1600, 1000).unwrap();
        draw(&mut s, &mut pm, true);
        for (act, done) in [(Act::All, Done::Take(s.shot.all())), (Act::Cancel, Done::Cancel)] {
            let r = s.hits.iter().find(|h| h.action(0.0, 0.0) == act).unwrap().rect;
            s.moved((((r.x + r.w / 2.0) * 2.0) as i32, ((r.y + r.h / 2.0) * 2.0) as i32));
            assert_eq!(s.area(), None, "no window behind it");
            s.press();
            assert_eq!(s.release(), Some(done));
        }
        assert_eq!(s.key(&Key::Named(NamedKey::Escape)), Some(Done::Cancel));
        assert_eq!(s.key(&Key::Named(NamedKey::Enter)), Some(Done::Take(s.shot.all())));
        assert_eq!(s.key(&Key::Character("a".into())), None);
    }

    /// While an area is drawn only its surroundings are painted, and nothing is left behind.
    #[test]
    fn painting_a_part_is_enough() {
        let mut s = select();
        let mut pm = Pixmap::new(1600, 1000).unwrap();
        draw(&mut s, &mut pm, true);
        s.moved((700, 400));
        s.press();
        for to in [(1100, 800), (900, 500), (720, 410), (300, 200), (690, 390)] {
            assert!(s.moved(to));
            let first = s.drawn.is_some_and(|(_, bar)| bar);
            let (_, _, w, h) = draw(&mut s, &mut pm, false);
            assert!(first || w * h < 800.0 * 500.0 * 0.7, "{w} x {h}");
            let mut whole = Pixmap::new(1600, 1000).unwrap();
            draw(&mut s, &mut whole, true);
            assert!(whole.data() == pm.data(), "{to:?}");
        }
        assert!(!s.moved((690, 390)), "nothing new");
    }

    /// UI_GALLERY=/some/folder cargo test select_gallery -- --ignored
    #[test]
    #[ignore]
    fn select_gallery() {
        let Some(dir) = std::env::var_os("UI_GALLERY").map(std::path::PathBuf::from) else { return };
        for (look, th) in theme::all() {
            for name in ["window", "area"] {
                let mut s = select();
                s.shot.image = crate::settings_window::paper(&mut TextEngine::new(), 1600, 1000, true);
                s = Select::new(s.shot, 2.0, (0, 0));
                let mut pm = Pixmap::new(1600, 1000).unwrap();
                s.moved((600, 300));
                if name == "area" {
                    s.press();
                    s.moved((1200, 640));
                }
                draw_in(&mut s, &mut pm, &th, true);
                pm.save_png(dir.join(format!("select-{name}-{look}.png"))).unwrap();
            }
        }
    }
}
