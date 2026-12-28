//! The app's four themes (glass, gradient, matte, colour), each dark and light: colours, how solid a surface
//! is, and each page's accent.

use tiny_skia::Pixmap;

use crate::draw::{Painter, Rgb};
use crate::glass::Sheet;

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

/// How everything looks. Each of them is there dark and light.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Style {
    /// See-through, blurred: it takes on the colours of what is behind it. Nearly no colour of its own.
    Glass,
    /// Smoky grey over what is behind it, very blurred: only its colours are left, flowing into each other. What
    /// lies on it is a pale veil without an edge, and what is on is white.
    Gradient,
    /// Solid, one surface, one small touch of colour.
    #[default]
    Matte,
    /// Solid, and what something is about stands on a block of its page's colour (`Theme::blocks`).
    Colour,
}

/// What marked words lie on, half see-through. (On light glass over the dark a strong blue is too dark for them.)
pub fn mark(t: &Theme) -> Rgb {
    match t.style {
        Style::Glass if !t.is_dark() => rgb(0x5B9DFF),
        Style::Glass | Style::Gradient => t.info,
        _ => t.accents.control,
    }
}

impl Style {
    #[cfg(test)]
    pub const ALL: [Style; 4] = [Style::Glass, Style::Gradient, Style::Matte, Style::Colour];

    /// As it is in the settings; anything else is the usual one.
    pub fn of(setting: &str) -> Style {
        match setting {
            "glass" => Style::Glass,
            "gradient" => Style::Gradient,
            "colour" => Style::Colour,
            _ => Style::Matte,
        }
    }

    /// What is behind it is seen through it.
    pub const fn is_clear(self) -> bool {
        matches!(self, Style::Glass | Style::Gradient)
    }
}

/// A surface in full colour, and what is written on it.
#[derive(Clone, Copy, Debug)]
pub struct Block {
    pub fill: Rgb,
    pub text: Rgb,
    /// Less important: a unit, a hint.
    pub dim: Rgb,
}

/// One for each page, under the names of `Accents`.
#[derive(Clone, Copy, Debug)]
pub struct Blocks {
    pub music: Block,
    pub focus: Block,
    pub water: Block,
    pub prayer: Block,
    pub tasks: Block,
    pub calendar: Block,
    pub shelf: Block,
    pub income: Block,
    pub expense: Block,
    pub control: Block,
}

const fn white_on(hex: u32) -> Block {
    Block { fill: rgb(hex), text: rgb(0xFFFFFF), dim: rgb(0xF2F4F8) }
}

const fn black_on(hex: u32) -> Block {
    Block { fill: rgb(hex), text: rgb(0x17130A), dim: rgb(0x3A2E14) }
}

const BLOCKS: Blocks = Blocks {
    music: white_on(0xBE2F74),
    focus: black_on(0xFFA31A),
    water: white_on(0x1A68C6),
    prayer: white_on(0x0F6E8C),
    tasks: white_on(0x157F47),
    calendar: white_on(0xD0342C),
    shelf: white_on(0x6A48DB),
    income: white_on(0x0B7560),
    expense: white_on(0xBC4A0C),
    control: white_on(0x2563D9),
};

#[derive(Clone, Copy, Debug)]
pub struct Theme {
    pub style: Style,
    /// The dark one of the two.
    pub night: bool,
    /// Of a glass surface: the share of its own colour over the blurred picture behind it. 1: solid.
    pub share: f32,
    /// Only in the colour theme.
    pub blocks: Option<Blocks>,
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
    /// The usual one, dark.
    pub const fn dark() -> Theme {
        Theme {
            style: Style::Matte,
            night: true,
            share: 1.0,
            blocks: None,
            bg_top: rgb(0x111214),
            bg_bottom: rgb(0x111214),
            edge: rgb(0xFFFFFF),
            edge_alpha: 0.07,
            text: rgb(0xFFFFFF),
            dim: rgb(0xA0A1A8),
            faint: rgb(0x3C3E45),
            control: rgb(0x26282C),
            control_hover: rgb(0x34363C),
            level: rgb(0xF2F3F7),
            on_level: rgb(0x111214),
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

    /// The usual one, light.
    pub const fn light() -> Theme {
        Theme {
            style: Style::Matte,
            night: false,
            share: 1.0,
            blocks: None,
            bg_top: rgb(0xFFFFFF),
            bg_bottom: rgb(0xFFFFFF),
            edge: rgb(0x000000),
            edge_alpha: 0.10,
            text: rgb(0x14151A),
            dim: rgb(0x5B5D66),
            faint: rgb(0xC9CCD4),
            control: rgb(0xE7E9EE),
            control_hover: rgb(0xD8DBE2),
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

    pub const fn of(style: Style, dark: bool) -> Theme {
        let usual = if dark { Theme::dark() } else { Theme::light() };
        match (style, dark) {
            (Style::Matte, _) => usual,
            (Style::Glass, true) => Theme {
                style,
                share: 0.74,
                bg_top: rgb(0x0A0B0E),
                bg_bottom: rgb(0x171A20),
                edge_alpha: 0.16,
                dim: rgb(0xE8EAF0),
                faint: rgb(0x757783),
                control: rgb(0x2E3138),
                control_hover: rgb(0x3E424B),
                // (nearly white, each with a breath of its colour; only what warns is strong)
                accents: Accents {
                    music: rgb(0xFBE3EE),
                    focus: rgb(0xFFE7C2),
                    water: rgb(0xD9ECFF),
                    prayer: rgb(0xDCEFFF),
                    tasks: rgb(0xD5F5E3),
                    calendar: rgb(0xFFC8C3),
                    shelf: rgb(0xE6DFFF),
                    income: rgb(0xD2F5EC),
                    expense: rgb(0xFFDCC9),
                    control: rgb(0xDCE9FF),
                },
                ..usual
            },
            (Style::Glass, false) => Theme {
                style,
                share: 0.74,
                bg_top: rgb(0xFFFFFF),
                bg_bottom: rgb(0xF1F3F7),
                edge_alpha: 0.12,
                // (the darker what is written, the less white the glass needs)
                text: rgb(0x0B0C0F),
                dim: rgb(0x282B33),
                level: rgb(0x1E2026),
                accents: Accents {
                    music: rgb(0x4A1D34),
                    focus: rgb(0x41290D),
                    water: rgb(0x163152),
                    prayer: rgb(0x15334B),
                    tasks: rgb(0x123624),
                    calendar: rgb(0x640F09),
                    shelf: rgb(0x2E2554),
                    income: rgb(0x0F362E),
                    expense: rgb(0x4A240F),
                    control: rgb(0x1B2843),
                },
                ..usual
            },
            // (white on grey by day, too: only a lighter one)
            (Style::Gradient, _) => Theme {
                style,
                night: dark,
                share: 0.96,
                bg_top: if dark { rgb(0x2A2B2E) } else { rgb(0x56575A) },
                bg_bottom: if dark { rgb(0x232427) } else { rgb(0x4C4D50) },
                edge_alpha: 0.10,
                dim: rgb(0xF0F1F4),
                faint: if dark { rgb(0x5E6065) } else { rgb(0x7E7F83) },
                control: if dark { rgb(0x3A3C40) } else { rgb(0x65666A) },
                control_hover: if dark { rgb(0x4A4C51) } else { rgb(0x707175) },
                level: rgb(0xFFFFFF),
                accents: Accents {
                    music: rgb(0xFFE6F0),
                    focus: rgb(0xFFE9C8),
                    water: rgb(0xDDEEFF),
                    prayer: rgb(0xDFF1FF),
                    tasks: rgb(0xD8F7E5),
                    calendar: rgb(0xFFE6E3),
                    shelf: rgb(0xEDE8FF),
                    income: rgb(0xD6F7EE),
                    expense: rgb(0xFFE4D5),
                    control: rgb(0xE4EEFF),
                },
                ..Theme::dark()
            },
            (Style::Colour, true) => Theme { style, blocks: Some(BLOCKS), bg_top: rgb(0x17181B), bg_bottom: rgb(0x17181B), control: rgb(0x292B30), control_hover: rgb(0x373A41), faint: rgb(0x40434A), ..usual },
            (Style::Colour, false) => Theme { style, blocks: Some(BLOCKS), bg_top: rgb(0xF6F6F4), bg_bottom: rgb(0xF6F6F4), control: rgb(0xE4E5E3), control_hover: rgb(0xD6D8D6), faint: rgb(0xC6C8C8), dim: rgb(0x55575E), ..usual },
        }
    }

    /// Whether what is written on it is bright.
    pub fn is_dark(&self) -> bool {
        self.bg_top.1 < 0.5
    }

    /// What is kept in one theme's colours is made anew when this is another.
    pub fn key(&self) -> (Style, bool) {
        (self.style, self.night)
    }
}

/// Each theme dark and light, with a name for pictures and messages: "glass-dark". UI_LOOK=matte: only those
/// whose name begins so, for pictures.
#[cfg(test)]
pub fn all() -> Vec<(&'static str, Theme)> {
    [("glass-dark", Style::Glass, true), ("glass-light", Style::Glass, false), ("gradient-dark", Style::Gradient, true), ("gradient-light", Style::Gradient, false), ("matte-dark", Style::Matte, true), ("matte-light", Style::Matte, false), ("colour-dark", Style::Colour, true), ("colour-light", Style::Colour, false)]
        .map(|(name, style, dark)| (name, Theme::of(style, dark))).into_iter().filter(|(name, _)| std::env::var("UI_LOOK").map_or(true, |l| name.starts_with(&l))).collect()
}

/// The plate of a panel, card or menu, where nothing has been drawn yet: every surface that floats
/// is made by this. `behind`: the blurred picture behind it (`glass::pane`), and the pixel of the
/// window where its corner is; only glass lets it through.
pub fn plate(p: &mut Painter, th: &Theme, (x, y, w, h): (f32, f32, f32, f32), round: f32, behind: Option<(&Pixmap, (i32, i32))>) {
    match behind.filter(|_| th.style.is_clear()) {
        Some(b) => p.plate_with(x, y, w, h, round, b, (th.edge, 0.0)),
        // (glass with nothing blurred behind it must still be readable)
        None => p.plate(x, y, w, h, round, (th.bg_top, th.bg_bottom), if th.style.is_clear() { 0.95 } else { 1.0 }, (th.edge, if th.style.is_clear() { 0.0 } else { th.edge_alpha })),
    }
    if th.style.is_clear() {
        rim(p, th, (x, y, w, h), round);
    }
}

/// The same of liquid glass, whose edge bends what is behind it and catches the light.
pub fn liquid(p: &mut Painter, th: &Theme, (x, y, w, h): (f32, f32, f32, f32), round: f32, behind: Option<(&Sheet, (i32, i32))>) {
    match behind.filter(|_| th.style.is_clear()) {
        Some(b) => {
            p.plate_liquid(x, y, w, h, round, b);
            p.behind = Some(crate::draw::Back { sheet: b.0.clone().into(), at: b.1, own: (0.0, 0.0, 0.0), much: 1.0 });
            match th.style {
                Style::Gradient => rim(p, th, (x, y, w, h), round),
                // (its edge is lit already)
                _ if b.0.light => {}
                _ => p.rim(x, y, w, h, round, (1.0, 1.0, 1.0), if th.is_dark() { 0.44 } else { 0.95 }),
            }
        }
        None => {
            p.behind = None;
            plate(p, th, (x, y, w, h), round, None);
        }
    }
}

/// The hairline of light round glass.
pub fn rim(p: &mut Painter, th: &Theme, (x, y, w, h): (f32, f32, f32, f32), round: f32) {
    // (the gradient theme is hardly to have an edge: it is told from what is behind by its grey)
    let much = if th.style == Style::Gradient { 0.12 } else if th.is_dark() { 0.30 } else { 0.90 };
    p.rim(x, y, w, h, round, (1.0, 1.0, 1.0), much);
}

/// The theme for the setting; `system_dark`: how the desktop is, if it says so.
pub fn choose(style: &str, setting: &str, system_dark: Option<bool>) -> Theme {
    let light = setting == "light" || setting == "system" && system_dark == Some(false);
    Theme::of(Style::of(style), !light)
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
        let light = |s, sys| Style::ALL.iter().all(|k| !choose(["glass", "gradient", "matte", "colour"][*k as usize], s, sys).night);
        assert!(light("light", None) && light("light", Some(true)) && light("system", Some(false)));
        assert_eq!((choose("glass", "dark", None).key(), choose("", "", None).key()), ((Style::Glass, true), (Style::Matte, true)));
        assert!(!light("dark", Some(false)) && !light("system", Some(true)) && !light("system", None) && !light("", Some(false)));
    }

    #[test]
    fn readable_in_both_themes() {
        for (style, dark) in Style::ALL.into_iter().flat_map(|s| [(s, true), (s, false)]) {
            let (t, name) = (Theme::of(style, dark), format!("{style:?}, dark {dark}:"));
            let c = t.accents;
            if let Some(b) = t.blocks {
                for (i, b) in [b.music, b.focus, b.water, b.prayer, b.tasks, b.calendar, b.shelf, b.income, b.expense, b.control].into_iter().enumerate() {
                    assert!(contrast(b.text, b.fill) >= 4.5 && contrast(b.dim, b.fill) >= 4.5, "{name} block {i}: {} {}", contrast(b.text, b.fill), contrast(b.dim, b.fill));
                }
            }
            // on glass over the worst wallpaper: white behind the dark one, black behind the light one
            let (over, share) = crate::glass::tint(&t);
            let paper = if t.is_dark() { 1.0 } else { 0.0 };
            let behind = (over.0 * share + paper * (1.0 - share), over.1 * share + paper * (1.0 - share), over.2 * share + paper * (1.0 - share));
            assert!(contrast(t.text, behind) >= 4.5 && contrast(t.dim, behind) >= 4.5, "{name} on glass: {} {}", contrast(t.text, behind), contrast(t.dim, behind));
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
                    let c = contrast(*a, mix(*a, bg, crate::ui::widgets::paler(&t, crate::ui::widgets::HOVERED_TINT)));
                    assert!(c >= 3.0, "{name} icon on tint {i}: {c}");
                    assert!(contrast(t.text, mix(*a, bg, crate::ui::widgets::paler(&t, 0.36))) >= 4.5, "{name} text on tint {i}");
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
