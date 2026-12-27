//! The colour picker: takes the colour under the pointer (`capture/loupe.rs` has the magnifying
//! glass), copies it, and keeps the last ones.

use std::time::Instant;

use super::tools::{self, Ask, Tools};
use crate::draw::{Align, Icon, Rgb};
use crate::i18n::t;
use crate::pages::{Action, Cx};
use crate::ui::theme::Theme;
use crate::ui::{Rect, Ui};
use crate::widgets::{look, Size, Widget};

pub type Colour = [u8; 3];

/// So many are kept.
const MOST: usize = 7;
const PAD: f32 = 18.0;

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
        let (th, (x, y, w)) = (*ui.theme, (r.x + PAD, r.y + PAD, r.w - 2.0 * PAD));
        look::card(ui, look::whole(r), th.accents.control, 0.45);
        let all = &cx.tools.saved().colours;
        match all.first() {
            Some(&c) => {
                ui.p.round_rect(x, y, 66.0, 66.0, 14.0, rgb(c), ui.a);
                ui.p.frame(x, y, 66.0, 66.0, 14.0, 1.0, th.text, 0.18 * ui.a);
                let [red, green, blue] = c;
                for (i, s) in [hex(c), format!("rgb({red}, {green}, {blue})"), hsl(c)].into_iter().enumerate() {
                    let line = Rect::new(x + 76.0, y + 22.0 * i as f32, w - 76.0, 22.0);
                    if ui.hovered(line) {
                        ui.p.round_rect(line.x, line.y, line.w, line.h, 7.0, th.control_hover, ui.a);
                        ui.p.icon(Icon::Clipboard, line.x + line.w - 19.0, line.y + 5.0, 12.0, th.dim, ui.a);
                    }
                    ui.label(&s, line.x + 8.0, line.y + 11.0, if i == 0 { 12.0 } else { 10.0 }, i == 0, if i == 0 { th.text } else { th.dim }, Some(line.w - 30.0), Align::Left);
                    ui.click(line, &s.clone(), act_of(Do::Copy(s)));
                }
            }
            None => {
                for (i, line) in ui.p.wrapped(t("picker.none"), w - 44.0, 3, 10.5).iter().enumerate() {
                    ui.label(line, x + 44.0, y + 16.0 + 18.0 * i as f32, 10.5, false, th.dim, Some(w - 44.0), Align::Left);
                }
                ui.p.icon(Icon::Dropper, x + 4.0, y + 12.0, 26.0, th.dim, ui.a);
            }
        }
        let cy = y + 124.0 - 15.0;
        for (i, c) in all.iter().enumerate() {
            let (cx, name) = (x + 10.0 + 23.0 * i as f32, hex(*c));
            let place = Rect::new(cx - 10.0, cy - 10.0, 20.0, 20.0);
            ui.p.circle(cx, cy, if ui.hovered(place) { 10.0 } else { 8.5 }, rgb(*c), ui.a);
            ui.p.frame(cx - 8.5, cy - 8.5, 17.0, 17.0, 8.5, 1.0, th.text, 0.18 * ui.a);
            ui.click(place, &name.clone(), act_of(Do::Copy(name)));
        }
        let wide = if all.is_empty() { w } else { w - 23.0 * MOST as f32 - 6.0 };
        ui.filled_button(Rect::new(x + w - wide, cy - 15.0, wide, 30.0), t("picker.pick"), th.accents.control, Some(act_of(Do::Pick)));
    }

    fn glow(&self, _: &Cx, th: &Theme) -> Option<Rgb> {
        Some(th.accents.control)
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
