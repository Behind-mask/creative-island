//! Colours of the opened notch, dark and light, and each page's accent.

use crate::draw::Rgb;

pub const fn rgb(hex: u32) -> Rgb {
    ((hex >> 16 & 255) as f32 / 255.0, (hex >> 8 & 255) as f32 / 255.0, (hex & 255) as f32 / 255.0)
}

/// One colour per page (the bright part of its ring, buttons and numbers).
#[derive(Clone, Copy, Debug)]
pub struct Accents {
    pub music: Rgb,
    pub focus: Rgb,
    pub water: Rgb,
    pub prayer: Rgb,
    pub tasks: Rgb,
    pub calendar: Rgb,
    pub shelf: Rgb,
    pub income: Rgb,
    pub expense: Rgb,
    pub control: Rgb,
}

#[derive(Clone, Copy, Debug)]
pub struct Theme {
    pub bg_top: Rgb,
    pub bg_bottom: Rgb,
    /// The thin line around the notch, and how strong it is.
    pub edge: Rgb,
    pub edge_alpha: f32,
    pub text: Rgb,
    pub dim: Rgb,
    /// Tracks, dividers and dots.
    pub faint: Rgb,
    pub control: Rgb,
    pub control_hover: Rgb,
    /// The filling of a tall slider, and what is written on it.
    pub level: Rgb,
    pub on_level: Rgb,
    /// Text and icons on an accent colour.
    pub on_accent: Rgb,
    pub accents: Accents,
    /// The closed pill, and what is on it.
    pub pill: Rgb,
    pub pill_edge_alpha: f32,
    pub pill_dim: Rgb,
    pub alarm: Rgb,
    pub good: Rgb,
    pub info: Rgb,
}

impl Theme {
    pub const fn dark() -> Theme {
        Theme {
            bg_top: rgb(0x0B0C10),
            bg_bottom: rgb(0x1B1D23),
            edge: rgb(0xFFFFFF),
            edge_alpha: 0.12,
            text: rgb(0xFFFFFF),
            dim: rgb(0xA0A1A8),
            faint: rgb(0x44464E),
            control: rgb(0x33353C),
            control_hover: rgb(0x454851),
            level: rgb(0xF2F3F7),
            on_level: rgb(0x0B0C10),
            on_accent: rgb(0x0B0C10),
            accents: Accents {
                music: rgb(0xF29BC0),
                focus: rgb(0xFF9F0A),
                water: rgb(0x4DB2FF),
                prayer: rgb(0x5AB8FF),
                tasks: rgb(0x34C77B),
                calendar: rgb(0xFF6259),
                shelf: rgb(0x9A83FF),
                income: rgb(0x2EC4A0),
                expense: rgb(0xFF8A4C),
                control: rgb(0x3D9BFF),
            },
            pill: crate::draw::BLACK,
            pill_edge_alpha: 0.0,
            pill_dim: crate::draw::DIM,
            alarm: crate::draw::ORANGE,
            good: crate::draw::GREEN,
            info: crate::draw::BLUE,
        }
    }

    pub const fn light() -> Theme {
        Theme {
            bg_top: rgb(0xFFFFFF),
            bg_bottom: rgb(0xEEF0F4),
            edge: rgb(0x000000),
            edge_alpha: 0.18,
            text: rgb(0x14151A),
            dim: rgb(0x5B5D66),
            faint: rgb(0xC9CCD4),
            control: rgb(0xDDE0E7),
            control_hover: rgb(0xCDD1DA),
            level: rgb(0x0A5FCC),
            on_level: rgb(0xFFFFFF),
            on_accent: rgb(0xFFFFFF),
            accents: Accents {
                music: rgb(0xB8326F),
                focus: rgb(0xA35400),
                water: rgb(0x0A66C2),
                prayer: rgb(0x0A66C2),
                tasks: rgb(0x177A45),
                calendar: rgb(0xC4291F),
                shelf: rgb(0x5B3FD6),
                income: rgb(0x0B7560),
                expense: rgb(0xB04509),
                control: rgb(0x0A5FCC),
            },
            pill: rgb(0xFFFFFF),
            pill_edge_alpha: 0.18,
            pill_dim: rgb(0x5B5D66),
            alarm: rgb(0xA35400),
            good: rgb(0x177A45),
            info: rgb(0x0A5FCC),
        }
    }
}

/// The theme for the setting; `system_dark`: how the desktop is, if it says so.
pub fn choose(setting: &str, system_dark: Option<bool>) -> Theme {
    match setting {
        "light" => Theme::light(),
        "system" if system_dark == Some(false) => Theme::light(),
        _ => Theme::dark(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// WCAG contrast of two colours, 1 to 21.
    fn contrast(a: Rgb, b: Rgb) -> f32 {
        let lum = |c: Rgb| {
            let f = |v: f32| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
            0.2126 * f(c.0) + 0.7152 * f(c.1) + 0.0722 * f(c.2)
        };
        let (x, y) = (lum(a), lum(b));
        (x.max(y) + 0.05) / (x.min(y) + 0.05)
    }

    #[test]
    fn follows_the_setting() {
        let light = |s, sys| choose(s, sys).pill == Theme::light().pill;
        assert!(light("light", None) && light("light", Some(true)) && light("system", Some(false)));
        assert!(!light("dark", Some(false)) && !light("system", Some(true)) && !light("system", None) && !light("", Some(false)));
    }

    #[test]
    fn readable_in_both_themes() {
        for (name, t) in [("dark", Theme::dark()), ("light", Theme::light())] {
            let c = t.accents;
            let accents = [c.music, c.focus, c.water, c.prayer, c.tasks, c.calendar, c.shelf, c.income, c.expense, c.control];
            for bg in [t.bg_top, t.bg_bottom] {
                assert!(contrast(t.text, bg) >= 4.5, "{name} text");
                assert!(contrast(t.dim, bg) >= 4.5, "{name} dim text: {}", contrast(t.dim, bg));
                for (i, a) in accents.iter().enumerate() {
                    assert!(contrast(*a, bg) >= 4.5, "{name} accent {i}: {}", contrast(*a, bg));
                }
            }
            for (i, c) in [t.text, t.pill_dim, t.alarm, t.good, t.info].into_iter().enumerate() {
                assert!(contrast(c, t.pill) >= 4.5, "{name} on the pill {i}: {}", contrast(c, t.pill));
            }
            for bg in [t.control, t.control_hover] {
                assert!(contrast(t.text, bg) >= 4.5, "{name} button text");
            }
            assert!(contrast(t.on_level, t.level) >= 4.5 && contrast(t.level, t.control) >= 3.0, "{name} slider");
            // icons on a pale tone of their own colour, text there, and switches (WCAG 1.4.11: 3 to 1)
            let mix = |a: Rgb, b: Rgb, k: f32| (a.0 * k + b.0 * (1.0 - k), a.1 * k + b.1 * (1.0 - k), a.2 * k + b.2 * (1.0 - k));
            for bg in [t.bg_top, t.bg_bottom] {
                for (i, a) in accents.iter().enumerate() {
                    let c = contrast(*a, mix(*a, bg, crate::ui::widgets::HOVERED_TINT));
                    assert!(c >= 3.0, "{name} icon on tint {i}: {c}");
                    assert!(contrast(t.text, mix(*a, bg, 0.36)) >= 4.5, "{name} text on tint {i}");
                }
            }
            let card = mix(t.control, t.bg_bottom, 0.55);
            assert!(contrast(t.dim, card) >= 4.5, "{name} hint in a row");
            for (part, on) in [(t.dim, card), (t.dim, t.faint), (c.control, card), (t.on_accent, c.control)] {
                assert!(contrast(part, on) >= 3.0, "{name} switch: {}", contrast(part, on));
            }
            for (i, a) in accents.iter().enumerate() {
                assert!(contrast(t.on_accent, *a) >= 4.5, "{name} on accent {i}: {}", contrast(t.on_accent, *a));
            }
        }
    }
}
