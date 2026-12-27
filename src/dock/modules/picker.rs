//! The colour picker: takes the colour under the pointer (`capture/loupe.rs` has the magnifying
//! glass), copies it, and keeps the last ones.

use std::time::Instant;

use super::tools::{self, Ask, Tools};
use crate::draw::{Align, Icon, Rgb};
use crate::i18n::t;
use crate::pages::{Action, Cx};
use crate::ui::{Rect, Ui};
use crate::widgets::{look, Size, Widget};

pub type Colour = [u8; 3];

/// So many are kept.
const MOST: usize = 7;

#[derive(Clone, Debug, PartialEq)]
pub enum Do {
    Pick,
    /// Copy this.
    Copy(String),
}

pub fn rgb([r, g, b]: Colour) -> Rgb {
    (r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0)
}

pub fn hex([r, g, b]: Colour) -> String {
    format!("#{r:02X}{g:02X}{b:02X}")
}

/// As style sheets write it.
pub fn hsl(c: Colour) -> String {
    let (r, g, b) = rgb(c);
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let (d, l) = (max - min, (max + min) / 2.0);
    let s = if d == 0.0 { 0.0 } else { d / (1.0 - (2.0 * l - 1.0).abs()) };
    let h = if d == 0.0 {
        0.0
    } else if max == r {
        ((g - b) / d).rem_euclid(6.0)
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    format!("hsl({}, {}%, {}%)", (h * 60.0).round() as i32 % 360, (s * 100.0).round(), (l * 100.0).round())
}

pub fn act(tools: &mut Tools, d: &Do) {
    tools.asks.push(match d {
        Do::Pick => Ask::Pick,
        Do::Copy(s) => Ask::Copy(s.clone()),
    });
}

/// It was picked: the newest one comes first, and none is there twice.
pub fn keep(tools: &mut Tools, now: Instant, c: Colour) {
    tools.change(now, |s| {
        s.colours.retain(|o| *o != c);
        s.colours.insert(0, c);
        s.colours.truncate(MOST);
    });
}

fn act_of(d: Do) -> Action {
    Action::Tool(tools::Do::Picker(d))
}

pub struct Card;

impl Widget for Card {
    fn draw(&mut self, ui: &mut Ui<Action>, cx: &Cx, r: Rect, _: Size) {
        let (th, all) = (*ui.theme, &cx.tools.saved().colours);
        let on = look::Part::plain(ui, r, th.accents.control);
        let (x, y, w) = (r.x + r.h + look::PAD, r.y + look::PAD, r.w - r.h - 2.0 * look::PAD);
        match all.first() {
            Some(&c) => {
                // (the colour itself is the block)
                let (b, name) = (Rect::new(r.x + look::PAD, y, r.h - 2.0 * look::PAD, r.h - 2.0 * look::PAD), hex(c));
                if th.blocks.is_some() {
                    ui.p.patch(r.x - 1.0, r.y - 1.0, r.h + 2.0, r.h + 2.0, 23.0, rgb(c), ui.a);
                } else {
                    ui.p.round_rect(b.x, b.y, b.w, b.h, 12.0, rgb(c), ui.a);
                    ui.p.frame(b.x + 0.5, b.y + 0.5, b.w - 1.0, b.h - 1.0, 11.5, 1.0, th.text, 0.16 * ui.a);
                }
                ui.click(b, &name, act_of(Do::Copy(name.clone())));
                let [red, green, blue] = c;
                for (i, s) in [name, format!("rgb({red}, {green}, {blue})"), hsl(c)].into_iter().enumerate() {
                    let line = Rect::new(x - 7.0, y - 3.0 + 21.0 * i as f32, w + 14.0, 21.0);
                    let room = w - 16.0;
                    if ui.hovered(line) {
                        ui.p.round_rect(line.x, line.y, line.w, line.h, 7.0, th.control_hover, ui.a);
                        ui.p.icon(Icon::Clipboard, x + w - 12.0, line.y + 4.5, 12.0, th.dim, ui.a);
                    }
                    let size = ui.fitting(&s, if i == 0 { 11.5 } else { 9.0 }, i == 0, room);
                    ui.label(&s, x, line.y + 10.5, size, i == 0, if i == 0 { th.text } else { th.dim }, Some(room), Align::Left);
                    ui.click(line, &s.clone(), act_of(Do::Copy(s)));
                }
            }
            None => {
                let b = look::Part::new(ui, look::square(r), |b| b.control, th.accents.control);
                ui.p.icon(Icon::Dropper, r.x + r.h / 2.0 - 19.0, r.y + r.h / 2.0 - 19.0, 38.0, b.text, ui.a);
                for (i, line) in ui.p.wrapped(t("picker.none"), w, 5, 9.5).iter().enumerate() {
                    ui.label(line, x, r.y + look::LINE + 16.0 * i as f32, 9.5, false, th.dim, Some(w), Align::Left);
                }
            }
        }
        let step = (w - 15.0) / (MOST - 1) as f32;
        for (i, c) in all.iter().enumerate() {
            let (cx, cy, name) = (x + 7.5 + step * i as f32, y + 77.0, hex(*c));
            let place = Rect::new(cx - 10.0, cy - 10.0, 20.0, 20.0);
            let round = if ui.hovered(place) { 8.5 } else { 7.5 };
            ui.p.circle(cx, cy, round, rgb(*c), ui.a);
            ui.p.frame(cx - round + 0.5, cy - round + 0.5, 2.0 * round - 1.0, 2.0 * round - 1.0, round, 1.0, th.text, 0.16 * ui.a);
            ui.click(place, &name.clone(), act_of(Do::Copy(name)));
        }
        on.button(ui, Rect::new(x, r.y + r.h - look::PAD - 30.0, w, 30.0), t("picker.pick"), act_of(Do::Pick));
    }

    fn looks(&self, cx: &Cx, _: Size) -> String {
        format!("{:?}", cx.tools.saved().colours)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn as_it_is_written() {
        assert_eq!((hex([255, 136, 0]), hsl([255, 136, 0])), ("#FF8800".into(), "hsl(32, 100%, 50%)".into()));
        let all = [([0, 0, 0], "hsl(0, 0%, 0%)"), ([255, 255, 255], "hsl(0, 0%, 100%)"), ([31, 107, 255], "hsl(220, 100%, 56%)"), ([255, 0, 1], "hsl(0, 100%, 50%)"), ([64, 191, 64], "hsl(120, 50%, 50%)")];
        for (c, s) in all {
            assert_eq!(hsl(c), s);
            assert_eq!(crate::clipboard::colour(&hex(c)), Some(rgb(c)), "others can read it");
        }
    }

    #[test]
    fn the_last_ones() {
        let (mut t, now) = (Tools::default(), Instant::now());
        for i in (0..9).chain([5]) {
            keep(&mut t, now, [i, 0, 0]);
        }
        assert_eq!(t.saved().colours.iter().map(|c| c[0]).collect::<Vec<_>>(), [5, 8, 7, 6, 4, 3, 2]);
        act(&mut t, &Do::Copy("#050000".into()));
        act(&mut t, &Do::Pick);
        assert_eq!(t.asks, [Ask::Copy("#050000".into()), Ask::Pick]);
    }
}
