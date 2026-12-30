//! Drawing helpers: rounded shapes, simple vector icons and text, on a tiny-skia pixmap.
//! Everything is given in window points; `Painter` scales to the screen's pixels.

use std::borrow::Cow;
use std::collections::HashMap;

use cosmic_text::{FeatureTag, FontFeatures,
    Attrs, Buffer, Color, Editor, Ellipsize, EllipsizeHeightLimit, Family, FontSystem, Metrics, Shaping,
    SwashCache, Weight, Wrap,
};
use crate::glass::Sheet;
use tiny_skia::{
    BlendMode, FillRule, FilterQuality, GradientStop, LineCap, LineJoin, LinearGradient, Mask, Paint, Path,
    PathBuilder, Pattern, Pixmap, PixmapMut, Point, Rect, SpreadMode, Stroke, Transform,
};

pub type Rgb = (f32, f32, f32);

pub const WHITE: Rgb = (1.0, 1.0, 1.0);
pub const DIM: Rgb = (0.63, 0.63, 0.65);
pub const ORANGE: Rgb = (1.0, 0.62, 0.04);
pub const GREEN: Rgb = (0.19, 0.82, 0.35);
pub const BLUE: Rgb = (0.04, 0.52, 1.0);
pub const BLACK: Rgb = (0.0, 0.0, 0.0);

/// "#rrggbb" as 0..1 values (blue when it can't be read).
pub fn hex_rgb(s: &str) -> Rgb {
    let s = s.trim_start_matches('#');
    let part = |i: usize| s.get(i..i + 2).and_then(|p| u8::from_str_radix(p, 16).ok());
    match (part(0), part(2), part(4)) {
        (Some(r), Some(g), Some(b)) => (r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0),
        _ => BLUE,
    }
}

pub fn mmss(seconds: f64) -> String {
    let s = seconds.max(0.0) as i64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Align {
    Left,
    Right,
    Center,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Icon {
    Play,
    Pause,
    Next,
    Previous,
    /// Two arrows each, as on a player.
    Forward,
    Backward,
    Note,
    Alarm,
    Calendar,
    Speaker(u8), // 0 muted, 1..3 waves
    Sun,
    Info,
    Battery(bool), // charging
    Bluetooth,
    Wifi(bool), // connected
    /// How strong it is: 1 to 3 waves.
    Waves(u8),
    Headphones,
    Keyboard,
    Mouse,
    Gamepad,
    Computer,
    Watch,
    Screen,
    Eye(bool), // open
    Again,
    Drop,
    Folder,
    Clipboard,
    Check,
    Plus,
    Close,
    ChevronLeft,
    ChevronRight,
    Pin,
    Gear,
    Search,
    Camera,
    Mic,
    Lock,
    Power,
    Crop,
    Airplane,
    Moon,
    Phone,
    Heart,
    Bell,
    Sliders,
    Expand,
    Translate,
    Location,
    Cloud,
    Rain,
    Snow,
    Storm,
    Fog,
    Pen,
    Star(bool), // filled
    Stop,
    Dropper,
    /// One for the other: two arrows.
    Exchange,
    Picture,
    /// A sound that was recorded.
    Tape,
    House,
    Wallet,
    /// What lies ready: a tray.
    Tray,
    /// Done, in a ring.
    Done,
    /// A crescent and a star.
    Crescent,
    Stopwatch,
    /// Where one types commands.
    Prompt,
    /// Something that is said.
    Bubble,
    ChevronUp,
    ChevronDown,
    // the outlines of some that are filled, for the row of pages
    NoteLine,
    DropLine,
    BellLine,
    /// Nothing is told.
    BellOff,
    /// Sent off: a folded plane.
    Send,
    CloudLine,
}

impl Icon {
    /// The speaker for a volume from 0 to 100.
    pub fn speaker(level: f64, muted: bool) -> Icon {
        Icon::Speaker(if muted || level <= 0.0 {
            0
        } else if level > 66.0 {
            3
        } else if level > 33.0 {
            2
        } else {
            1
        })
    }

    /// An icon for a name another program passes in: plain words ("battery", "wifi-off") or
    /// freedesktop icon names ("battery-full-charging-symbolic").
    pub fn from_name(name: &str) -> Icon {
        let n = name.to_lowercase();
        if n.contains("battery") {
            Icon::Battery(n.contains("charging"))
        } else if n.contains("bluetooth") {
            Icon::Bluetooth
        } else if n.contains("wifi") || n.contains("wireless") || n.contains("network") {
            Icon::Wifi(!(n.contains("off") || n.contains("disconnected")))
        } else if n.contains("bright") || n.contains("sun") {
            Icon::Sun
        } else if n.contains("calendar") {
            Icon::Calendar
        } else if n.contains("alarm") || n.contains("timer") {
            Icon::Alarm
        } else if n.contains("music") || n.contains("audio-x") || n.contains("note") {
            Icon::Note
        } else {
            // whole names only: "pin" or "mic" also hide inside other words
            match n.trim_end_matches("-symbolic") {
                "drop" | "water" => Icon::Drop,
                "folder" => Icon::Folder,
                "clipboard" | "edit-paste" => Icon::Clipboard,
                "check" | "done" | "object-select" => Icon::Check,
                "plus" | "add" | "list-add" => Icon::Plus,
                "close" | "window-close" => Icon::Close,
                "left" | "go-previous" => Icon::ChevronLeft,
                "right" | "go-next" => Icon::ChevronRight,
                "pin" | "view-pin" => Icon::Pin,
                "gear" | "settings" | "preferences-system" => Icon::Gear,
                "search" | "edit-find" => Icon::Search,
                "mic" | "microphone" | "audio-input-microphone" => Icon::Mic,
                "lock" | "system-lock-screen" => Icon::Lock,
                "power" | "system-shutdown" => Icon::Power,
                "crop" | "capture" | "screenshot" => Icon::Crop,
                "airplane" | "airplane-mode" => Icon::Airplane,
                "moon" | "quiet" | "weather-clear-night" => Icon::Moon,
                "phone" => Icon::Phone,
                "heart" => Icon::Heart,
                "bell" | "reminder" => Icon::Bell,
                "sliders" => Icon::Sliders,
                "expand" | "view-fullscreen" => Icon::Expand,
                "translate" => Icon::Translate,
                "location" | "mark-location" => Icon::Location,
                "cloud" | "weather-overcast" | "weather-few-clouds" => Icon::Cloud,
                "rain" | "weather-showers" => Icon::Rain,
                "snow" | "weather-snow" => Icon::Snow,
                "storm" | "weather-storm" => Icon::Storm,
                "fog" | "weather-fog" => Icon::Fog,
                _ => Icon::Info,
            }
        }
    }
}

/// Fonts and the glyph cache, kept for the life of the app.
pub struct TextEngine {
    fonts: FontSystem,
    cache: SwashCache,
    family: Option<String>,
    /// Lines laid out lately: most of them stay the same from frame to frame.
    lines: HashMap<LineKey, Buffer>,
    /// What is not bold is thin from now on (`Painter::thin`).
    thin: bool,
    /// All letters are equally wide from now on (`Painter::mono`), in this font. None: the system's own.
    mono: bool,
    mono_family: Option<String>,
    /// Whether the font has thin letters of its own. None: nobody has looked yet.
    has_thin: Option<bool>,
    /// What is written from now on, for screen readers. None: nobody listens.
    pub said: Option<Vec<crate::ui::access::Said>>,
    /// Pieces of glass painted lately: most of them stay the same from frame to frame.
    glass: GlassKept,
    /// Texts that did not fit and got a "…".
    #[cfg(test)]
    pub cut: Vec<String>,
}

/// Pieces of glass as they were painted, by all that made them so: also by what was there before.
#[derive(Default)]
struct GlassKept {
    all: HashMap<u64, KeptGlass>,
    used: u64,
}

struct KeptGlass {
    pixels: Vec<u8>,
    /// What was seen in it. (Held, so that nothing else can be at its place.)
    _of: Option<std::sync::Arc<Pixmap>>,
    used: u64,
}

impl GlassKept {
    /// So many pieces, and none that has not been seen for so long.
    const MOST: usize = 80;
    const OLD: u64 = 160;

    fn find(&mut self, key: u64) -> Option<&[u8]> {
        self.used += 1;
        let k = self.all.get_mut(&key)?;
        k.used = self.used;
        Some(&k.pixels)
    }

    fn keep(&mut self, key: u64, pixels: Vec<u8>, of: Option<std::sync::Arc<Pixmap>>) {
        let now = self.used;
        self.all.retain(|_, k| now - k.used < GlassKept::OLD);
        if self.all.len() >= GlassKept::MOST {
            if let Some(k) = self.all.iter().min_by_key(|(_, k)| k.used).map(|(k, _)| *k) {
                self.all.remove(&k);
            }
        }
        self.all.insert(key, KeptGlass { pixels, _of: of, used: now });
    }
}

/// One number for many: quick, and different for what differs.
fn mixed(h: u64, v: u64) -> u64 {
    (h ^ v).wrapping_mul(0x9e37_79b9_7f4a_7c15).rotate_left(29)
}

/// Text, size in pixels, weight, width: numbers by their bits.
type LineKey = (String, u32, u16, Option<u32>);
const LINES_KEPT: usize = 256;

impl TextEngine {
    pub fn new() -> TextEngine {
        let fonts = FontSystem::new();
        // A clean UI face when there is one; else the system's sans-serif.
        let wanted = [
            "Inter", "SF Pro Text", "SF Pro", "Helvetica Neue", "Segoe UI Variable Text",
            "Segoe UI", "Roboto", "Noto Sans", "Ubuntu", "Cantarell", "DejaVu Sans",
        ];
        let mono = ["JetBrains Mono", "Cascadia Mono", "Cascadia Code", "SF Mono", "Consolas", "Noto Sans Mono", "Ubuntu Mono", "DejaVu Sans Mono", "Liberation Mono"];
        let first = |wanted: &[&str]| {
            wanted.iter().find_map(|w| fonts.db().faces().find_map(|f| f.families.iter().find(|(n, _)| n == w).map(|(n, _)| n.clone())))
        };
        let (family, mono_family) = (first(&wanted), first(&mono));
        TextEngine { fonts, cache: SwashCache::new(), family, lines: HashMap::new(), glass: GlassKept::default(), thin: false, mono: false, mono_family, has_thin: None, said: None, #[cfg(test)] cut: Vec::new() }
    }

    /// Let go of the letters, lines and pieces of glass kept from earlier frames.
    pub fn forget(&mut self) {
        self.cache = SwashCache::new();
        self.lines = HashMap::new();
        self.glass = GlassKept::default();
    }

    /// What a text field needs: the fonts, and how its text looks.
    pub fn for_editing(&mut self) -> (&mut FontSystem, Attrs<'_>) {
        let fam = match &self.family {
            Some(f) => Family::Name(f.as_str()),
            None => Family::SansSerif,
        };
        (&mut self.fonts, Attrs::new().family(fam))
    }

    fn weight(&mut self, bold: bool) -> Weight {
        match bold {
            true => Weight::SEMIBOLD,
            false if self.thin && self.has_thin() => Weight::LIGHT,
            false => Weight::NORMAL,
        }
    }

    /// Without thin letters in the font, those of any other one would be taken.
    fn has_thin(&mut self) -> bool {
        if self.has_thin.is_none() {
            let family = self.family.clone().unwrap_or_default();
            let mut buf = Buffer::new(&mut self.fonts, Metrics::new(16.0, 20.0));
            buf.set_text("0123456789:.,-+%°", &Attrs::new().family(Family::Name(&family)).weight(Weight::LIGHT), Shaping::Advanced, None);
            buf.shape_until_scroll(&mut self.fonts, false);
            let own = |id| self.fonts.db().face(id).is_some_and(|f| f.families.iter().any(|(n, _)| *n == family));
            self.has_thin = Some(buf.layout_runs().flat_map(|r| r.glyphs).all(|g| own(g.font_id)));
        }
        self.has_thin == Some(true)
    }

    /// A line of text, laid out. Give it back with `keep`.
    fn buffer(&mut self, s: &str, px: f32, bold: bool, max_w: Option<f32>) -> (LineKey, Buffer) {
        let key = (s.to_string(), px.to_bits(), self.weight(bold).0 | if self.mono { 1 << 15 } else { 0 }, max_w.map(f32::to_bits));
        let buf = self.lines.remove(&key).unwrap_or_else(|| self.layout(s, px, bold, max_w, false));
        (key, buf)
    }

    fn keep(&mut self, (key, buf): (LineKey, Buffer)) {
        if self.lines.len() >= LINES_KEPT {
            self.lines.clear();
        }
        self.lines.insert(key, buf);
    }

    /// Text on one line, cut with "…" at `max_w`; or wrapped there, on as many as it takes.
    fn layout(&mut self, s: &str, px: f32, bold: bool, max_w: Option<f32>, wrap: bool) -> Buffer {
        #[cfg(test)]
        if let (Some(w), false) = (max_w, wrap) {
            let all = self.layout(s, px, bold, None, false);
            if Self::width_of(&all) > w + 0.5 {
                self.cut.push(s.into());
            }
        }
        let weight = self.weight(bold);
        let mut buf = Buffer::new(&mut self.fonts, Metrics::new(px, (px * 1.25).ceil()));
        buf.set_wrap(if wrap { Wrap::WordOrGlyph } else { Wrap::None });
        if max_w.is_some() && !wrap {
            buf.set_ellipsize(Ellipsize::End(EllipsizeHeightLimit::Lines(1)));
        }
        buf.set_size(max_w, None);
        let fam = match (self.mono, &self.family, &self.mono_family) {
            (true, _, Some(f)) | (false, Some(f), _) => Family::Name(f.as_str()),
            (true, ..) => Family::Monospace,
            _ => Family::SansSerif,
        };
        let mut attrs = Attrs::new().family(fam).weight(weight);
        if self.mono {
            // (no signs that become one, as "!=" in some fonts: a command is to look like what it is)
            let mut f = FontFeatures::new();
            f.disable(FeatureTag::STANDARD_LIGATURES).disable(FeatureTag::CONTEXTUAL_LIGATURES).disable(FeatureTag::CONTEXTUAL_ALTERNATES);
            attrs = attrs.font_features(f);
        }
        let s = &*marked(s);
        // at the left also when it reads from right to left: the caller says where it goes
        buf.set_text(s, &attrs, Shaping::Advanced, Some(cosmic_text::Align::Left));
        buf.shape_until_scroll(&mut self.fonts, false);
        buf
    }

    fn width_of(buf: &Buffer) -> f32 {
        buf.layout_runs().map(|r| r.line_w).fold(0.0, f32::max)
    }

    /// `s` in lines no wider than `max_w` pixels, at most `max` of them. The last one holds
    /// all the rest when there is more (to be cut with "…").
    pub fn split(&mut self, s: &str, px: f32, bold: bool, max_w: f32, max: usize) -> Vec<String> {
        let paragraphs: Vec<Cow<str>> = s.lines().map(marked).collect(); // (the places below are in these)
        let mut out = Vec::new();
        for (i, para) in paragraphs.iter().enumerate() {
            let buf = self.layout(para, px, bold, Some(max_w), true);
            // where each line starts (the lowest place: right-to-left text runs backwards)
            let mut starts: Vec<usize> = buf.layout_runs()
                .map(|r| r.glyphs.iter().map(|g| g.start).min().unwrap_or(0)).collect();
            if starts.is_empty() {
                starts.push(0);
            }
            for (j, &from) in starts.iter().enumerate() {
                let more = j + 1 < starts.len() || i + 1 < paragraphs.len();
                if out.len() + 1 == max && more {
                    let mut rest = para[from..].trim().to_string();
                    for p in paragraphs[i + 1..].iter().map(|p| p.trim()).filter(|p| !p.is_empty()) {
                        if !rest.is_empty() {
                            rest.push(' ');
                        }
                        rest.push_str(p);
                    }
                    out.push(rest);
                    return out;
                }
                let to = starts.get(j + 1).copied().unwrap_or(para.len());
                out.push(para.get(from..to).unwrap_or("").trim().to_string());
            }
        }
        out
    }

    /// As `split`, in letters that are all equally wide.
    pub fn split_mono(&mut self, s: &str, px: f32, max_w: f32, max: usize) -> Vec<String> {
        let was = std::mem::replace(&mut self.mono, true);
        let lines = self.split(s, px, false, max_w, max);
        self.mono = was;
        lines
    }

    pub fn width_mono(&mut self, s: &str, size: f32) -> f32 {
        let was = std::mem::replace(&mut self.mono, true);
        let w = self.width(s, size, false);
        self.mono = was;
        w
    }

    /// Width in points of one line of text at `size` (typographic points, as before).
    pub fn width(&mut self, s: &str, size: f32, bold: bool) -> f32 {
        let line = self.buffer(s, pt(size), bold, None);
        let w = Self::width_of(&line.1);
        self.keep(line);
        w
    }
}

/// cosmic-text 0.19 loses what stands before the first letter of a line from right to left
/// ("5 دقائق"): with a mark that has no width such a line begins with a letter of its own.
pub fn marked(s: &str) -> Cow<'_, str> {
    const MARK: char = '\u{200f}';
    let rtl = |c: char| matches!(c, '\u{590}'..='\u{8ff}' | '\u{fb1d}'..='\u{fdff}' | '\u{fe70}'..='\u{feff}');
    let other_first = s.chars().next().is_some_and(|c| !c.is_alphabetic() && c != MARK);
    if other_first && s.chars().find(|c| c.is_alphabetic()).is_some_and(rtl) {
        Cow::Owned(format!("{MARK}{s}"))
    } else {
        Cow::Borrowed(s)
    }
}

/// Font points to pixels at 96 dpi (what the GTK island used).
pub fn pt(size: f32) -> f32 {
    size * 96.0 / 72.0
}

pub struct Painter<'a> {
    pub pm: PixmapMut<'a>,
    pub scale: f32,
    pub text: &'a mut TextEngine,
    clips: Vec<Mask>, // the innermost clip is last, already cut to those around it
    /// How what is drawn now is turned and moved (points), if it is.
    pose: Option<Transform>,
    /// The pixel of the window at the picture's top-left: for painting a part of it.
    origin: (i32, i32),
    /// What is behind the glass that is painted on, for the edges of what lies on it. None: they are flat.
    pub behind: Option<Back>,
    /// Several small areas, when only they were painted (points: x, y, width, height). Else empty.
    pub changed: Vec<(f32, f32, f32, f32)>,
}

pub fn rounded(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<Path> {
    let r = r.min(w / 2.0).min(h / 2.0).max(0.0);
    let k = 0.552_284_8 * r;
    let mut pb = PathBuilder::new();
    pb.move_to(x + r, y);
    pb.line_to(x + w - r, y);
    pb.cubic_to(x + w - r + k, y, x + w, y + r - k, x + w, y + r);
    pb.line_to(x + w, y + h - r);
    pb.cubic_to(x + w, y + h - r + k, x + w - r + k, y + h, x + w - r, y + h);
    pb.line_to(x + r, y + h);
    pb.cubic_to(x + r - k, y + h, x, y + h - r + k, x, y + h - r);
    pb.line_to(x, y + r);
    pb.cubic_to(x, y + r - k, x + r - k, y, x + r, y);
    pb.close();
    pb.finish()
}

/// Between two pixels, all four channels at once: `w` of 256 parts of `b`.
fn mix(a: u32, b: u32, w: u32) -> u32 {
    const HALF: u32 = 0x00FF_00FF;
    let low = ((a & HALF) * (256 - w) + (b & HALF) * w) >> 8 & HALF;
    let high = ((a >> 8 & HALF) * (256 - w) + (b >> 8 & HALF) * w) & !HALF;
    low | high
}

/// A colour with room around its four parts, so that `between` can do all of them at once.
fn wide(c: u32) -> u64 {
    const HALF: u32 = 0x00FF_00FF;
    (c & HALF) as u64 | ((c >> 8 & HALF) as u64) << 32
}

/// The same as `mix`, for wide ones.
fn between(a: u64, b: u64, w: u64) -> u64 {
    (a * (256 - w) + b * w) >> 8 & 0x00FF_00FF_00FF_00FF
}

fn paint(rgb: Rgb, a: f32) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color_rgba8(
        (rgb.0 * 255.0).round() as u8,
        (rgb.1 * 255.0).round() as u8,
        (rgb.2 * 255.0).round() as u8,
        (a.clamp(0.0, 1.0) * 255.0).round() as u8,
    );
    p.anti_alias = true;
    p
}

/// How to turn and move something: around `at`, by so many degrees clockwise, so much larger, and
/// then so far.
#[derive(Clone, Copy, Debug)]
pub struct Pose {
    pub at: (f32, f32),
    pub turn: f32,
    pub size: f32,
    pub by: (f32, f32),
}

impl<'a> Painter<'a> {
    pub fn new(pm: PixmapMut<'a>, scale: f32, text: &'a mut TextEngine) -> Painter<'a> {
        Painter { pm, scale, text, clips: Vec::new(), pose: None, origin: (0, 0), behind: None, changed: Vec::new() }
    }

    /// Paint a part of the window: `pm` is what begins at the pixel `origin`.
    pub fn part(pm: PixmapMut<'a>, origin: (i32, i32), scale: f32, text: &'a mut TextEngine) -> Painter<'a> {
        Painter { pm, scale, text, clips: Vec::new(), pose: None, origin, behind: None, changed: Vec::new() }
    }

    fn ts(&self) -> Transform {
        let t = Transform::from_row(self.scale, 0.0, 0.0, self.scale, -self.origin.0 as f32, -self.origin.1 as f32);
        self.pose.map_or(t, |p| t.pre_concat(p))
    }

    /// Turn and move the shapes and lines drawn in `f` (not text or pictures).
    pub fn posed(&mut self, how: Pose, f: impl FnOnce(&mut Self)) {
        let was = self.pose;
        let ((x, y), (bx, by)) = (how.at, how.by);
        let new = Transform::from_translate(x + bx, y + by).pre_concat(Transform::from_rotate(how.turn)).pre_scale(how.size, how.size).pre_translate(-x, -y);
        self.pose = Some(was.map_or(new, |w| w.pre_concat(new)));
        f(self);
        self.pose = was;
    }

    /// All of the picture as it is now, to `put_back` later.
    pub fn copy(&self) -> Vec<u8> {
        self.pm.as_ref().data().to_vec()
    }

    /// False: that was of another size.
    pub fn put_back(&mut self, copy: &[u8]) -> bool {
        let data = self.pm.data_mut();
        let same = data.len() == copy.len();
        if same {
            data.copy_from_slice(copy);
        }
        same
    }

    /// All of it is this picture, whose corner is at a pixel of the window. False: it doesn't reach
    /// everywhere.
    pub fn fill_with(&mut self, of: &Pixmap, at: (i32, i32)) -> bool {
        let (w, h) = (self.pm.width() as i32, self.pm.height() as i32);
        let (x, y) = (-at.0 - self.origin.0, -at.1 - self.origin.1);
        let wide = of.width() as i32;
        if x < 0 || y < 0 || x + w > wide || y + h > of.height() as i32 {
            return false;
        }
        for (line, from) in self.pm.data_mut().chunks_exact_mut(w as usize * 4).zip(of.data().chunks_exact(wide as usize * 4).skip(y as usize)) {
            line.copy_from_slice(&from[x as usize * 4..][..w as usize * 4]);
        }
        true
    }

    /// Make an area (points) fully transparent again.
    pub fn clear(&mut self, (x, y, w, h): (f32, f32, f32, f32)) {
        let (pw, ph) = (self.pm.width() as usize, self.pm.height() as usize);
        let x0 = ((x * self.scale).floor().max(0.0) as usize).min(pw);
        let x1 = (((x + w) * self.scale).ceil().max(0.0) as usize).min(pw);
        let y0 = ((y * self.scale).floor().max(0.0) as usize).min(ph);
        let y1 = (((y + h) * self.scale).ceil().max(0.0) as usize).min(ph);
        let data = self.pm.data_mut();
        for row in y0..y1 {
            data[(row * pw + x0) * 4..(row * pw + x1) * 4].fill(0);
        }
    }

    /// Whether any of it is on the picture; most is not when only a part is painted.
    fn reaches(&self, path: &Path, beyond: f32) -> bool {
        if self.pose.is_some() {
            return true;
        }
        let (b, s, o) = (path.bounds(), self.scale, self.origin);
        let on = |from: f32, to: f32, start: i32, size: u32| {
            (to + beyond) * s >= start as f32 - 1.0 && (from - beyond) * s <= (start + size as i32) as f32 + 1.0
        };
        on(b.left(), b.right(), o.0, self.pm.width()) && on(b.top(), b.bottom(), o.1, self.pm.height())
    }

    pub fn fill(&mut self, path: Option<Path>, rgb: Rgb, a: f32) {
        if let Some(p) = path.filter(|p| self.reaches(p, 0.0)) {
            let t = self.ts();
            self.pm.fill_path(&p, &paint(rgb, a), FillRule::Winding, t, self.clips.last());
        }
    }

    pub fn round_rect(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, rgb: Rgb, a: f32) {
        self.fill(rounded(x, y, w, h, r), rgb, a);
    }

    pub fn circle(&mut self, cx: f32, cy: f32, r: f32, rgb: Rgb, a: f32) {
        self.fill(PathBuilder::from_circle(cx, cy, r), rgb, a);
    }

    fn stroke(&mut self, path: Option<Path>, width: f32, rgb: Rgb, a: f32) {
        if let Some(p) = path.filter(|p| self.reaches(p, width)) {
            let st = Stroke { width, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Stroke::default() };
            let t = self.ts();
            self.pm.stroke_path(&p, &paint(rgb, a), &st, t, self.clips.last());
        }
    }

    /// A square picture (a cover) with rounded corners.
    pub fn image(&mut self, img: &Pixmap, x: f32, y: f32, size: f32, radius: f32, a: f32) {
        self.picture(img, x, y, size, size, radius, a);
    }

    /// A picture with round corners.
    #[allow(clippy::too_many_arguments)]
    pub fn picture(&mut self, img: &Pixmap, x: f32, y: f32, w: f32, h: f32, radius: f32, a: f32) {
        let Some(path) = rounded(x, y, w, h, radius) else { return };
        let sx = w / img.width() as f32;
        let sy = h / img.height() as f32;
        let shader = Pattern::new(
            img.as_ref(),
            SpreadMode::Pad,
            FilterQuality::Bilinear,
            a.clamp(0.0, 1.0),
            Transform::from_row(sx, 0.0, 0.0, sy, x, y),
        );
        let p = Paint { shader, anti_alias: true, ..Paint::default() };
        let t = self.ts();
        self.pm.fill_path(&path, &p, FillRule::Winding, t, self.clips.last());
    }

    /// A picture that has just this size on the screen already, without anything see-through: a
    /// film, say. Copied as it is, which takes a fraction of the time.
    #[allow(clippy::too_many_arguments)]
    pub fn still(&mut self, img: &Pixmap, x: f32, y: f32, w: f32, h: f32, radius: f32, a: f32) {
        let s = self.scale;
        let fits = ((w * s).round() as i32 - img.width() as i32).abs() <= 1 && ((h * s).round() as i32 - img.height() as i32).abs() <= 1;
        if a < 0.999 || !self.clips.is_empty() || !fits {
            return self.picture(img, x, y, w, h, radius, a);
        }
        let (x0, y0) = ((x * s).round() as i32 - self.origin.0, (y * s).round() as i32 - self.origin.1);
        let (iw, ih, r) = (img.width() as i32, img.height() as i32, radius * s);
        let (pw, ph) = (self.pm.width() as i32, self.pm.height() as i32);
        let to = self.pm.data_mut();
        for row in (-y0).max(0)..ih.min(ph - y0) {
            let line = |c0: i32, c1: i32| {
                let (c0, c1) = (c0.max(-x0).max(0), c1.min(pw - x0).min(iw));
                (c0 < c1).then(|| (((row * iw + c0) * 4) as usize..((row * iw + c1) * 4) as usize, (((y0 + row) * pw + x0 + c0) * 4) as usize))
            };
            let mid = row as f32 + 0.5;
            let dy = (r - mid).max(mid - (ih as f32 - r)).max(0.0);
            // so far a round corner reaches into this line
            let edge = if dy > 0.0 { r.ceil() as i32 } else { 0 };
            if let Some((from, at)) = line(edge, iw - edge) {
                to[at..at + from.len()].copy_from_slice(&img.data()[from]);
            }
            for col in (0..edge).chain(iw - edge..iw) {
                let mid = col as f32 + 0.5;
                let dx = (r - mid).max(mid - (iw as f32 - r)).max(0.0);
                let part = ((r - dx.hypot(dy) + 0.5).clamp(0.0, 1.0) * 256.0) as u32;
                if let Some((from, at)) = line(col, col + 1).filter(|_| part > 0) {
                    for (t, f) in to[at..at + 4].iter_mut().zip(&img.data()[from]) {
                        *t = ((*f as u32 * part + *t as u32 * (256 - part)) >> 8) as u8;
                    }
                }
            }
        }
    }

    /// A square picture whose corners are clear, `size` across, turned clockwise around its
    /// middle. In whole numbers and pixel by pixel: a turning record is most of a frame.
    pub fn turned(&mut self, img: &Pixmap, cx: f32, cy: f32, size: f32, degrees: f32, a: f32) {
        const ONE: f32 = 65536.0;
        let (iw, ih) = (img.width() as i32, img.height() as i32);
        let a = (a.clamp(0.0, 1.0) * 256.0) as u32;
        let (cx, cy, half) = (cx * self.scale, cy * self.scale, size * self.scale / 2.0);
        if a == 0 || half <= 0.0 {
            return;
        }
        // one pixel to the right in the window, in the picture; and one down
        let k = iw as f32 / (2.0 * half);
        let (sin, cos) = degrees.to_radians().sin_cos();
        let (ux, uy) = ((cos * k * ONE) as i32, (-sin * k * ONE) as i32);
        let (vx, vy) = (-uy, ux);
        // whole pixels of the window, wherever the part being painted begins
        let (mx, my) = (cx.floor() as i32, cy.floor() as i32);
        let (fx, fy) = (mx as f32 + 0.5 - cx, my as f32 + 0.5 - cy);
        let mid = |n: i32| (n as f32 / 2.0 - 0.5) * ONE;
        let sx0 = (mid(iw) + fx * ux as f32 + fy * vx as f32) as i32;
        let sy0 = (mid(ih) + fx * uy as f32 + fy * vy as f32) as i32;
        let (pw, ph) = (self.pm.width() as i32, self.pm.height() as i32);
        let clip = self.clips.last().map(|m| m.data());
        let from = |i: usize| u32::from_ne_bytes(img.data()[i * 4..i * 4 + 4].try_into().expect("four bytes"));
        let to = self.pm.data_mut();
        let r = half.ceil() as i32;
        for y in (my - r).max(self.origin.1)..(my + r + 1).min(self.origin.1 + ph) {
            let dy = y - my;
            let wide = (half * half - (dy * dy) as f32).max(0.0).sqrt().ceil() as i32;
            for x in (mx - wide).max(self.origin.0)..(mx + wide + 1).min(self.origin.0 + pw) {
                let dx = x - mx;
                let (sx, sy) = (sx0 + dx * ux + dy * vx, sy0 + dx * uy + dy * vy);
                let (px, py) = (sx >> 16, sy >> 16);
                if px < 0 || py < 0 || px + 1 >= iw || py + 1 >= ih {
                    continue;
                }
                let i = (py * iw + px) as usize;
                let (wx, wy) = ((sx as u64 >> 8) & 255, (sy as u64 >> 8) & 255);
                let four = [from(i), from(i + 1), from(i + iw as usize), from(i + iw as usize + 1)];
                if four == [0; 4] {
                    continue; // (most of the light on a record is none)
                }
                let four = four.map(self::wide);
                let c = between(between(four[0], four[1], wx), between(four[2], four[3], wx), wy);
                let mut c = c as u32 | ((c >> 32) as u32) << 8;
                let at = ((y - self.origin.1) * pw + x - self.origin.0) as usize;
                let a = clip.map_or(a, |m| a * m[at] as u32 / 255);
                if a < 256 {
                    c = mix(0, c, a);
                }
                let alpha = c.to_ne_bytes()[3] as u32;
                if alpha == 0 {
                    continue;
                }
                let to = &mut to[at * 4..at * 4 + 4];
                if alpha < 255 {
                    // (never more than 255 in all, so nothing runs over)
                    c += mix(0, u32::from_ne_bytes((&*to).try_into().expect("four bytes")), 255 - alpha);
                }
                to.copy_from_slice(&c.to_ne_bytes());
            }
        }
    }

    /// Lay a picture as large as this one over it, `down` pixels lower and with the opacity `a`: the
    /// part from `x` on, `w` wide and as far down as `bottom` (points). It gets weaker towards its
    /// sides and towards the bottom, over so many points: `soft`.
    pub fn lay(&mut self, img: &Pixmap, (x, w, bottom): (f32, f32, f32), down: i32, a: f32, soft: (f32, f32)) {
        let (pw, ph) = (self.pm.width() as usize, self.pm.height() as usize);
        let a = (a.clamp(0.0, 1.0) * 256.0) as u32;
        if a == 0 || (img.width() as usize, img.height() as usize) != (pw, ph) {
            return;
        }
        let side = |v: f32| ((v * self.scale).max(0.0) as usize).min(pw);
        let (from, to) = (side(x), side(x + w).max(side(x)));
        let last = ((bottom * self.scale).ceil().max(0.0) as usize).min(ph);
        // (in 256ths: how much is left so many pixels from an edge)
        let part = |d: usize, soft: f32| if soft * self.scale < 1.0 { 256 } else { ((d as f32 + 0.5) / (soft * self.scale) * 256.0).min(256.0) as u32 };
        let sides: Vec<u32> = (from..to).map(|x| part((x - from).min(to - 1 - x), soft.0)).collect();
        let low: Vec<u32> = (0..last).map(|y| part(last - 1 - y, soft.1)).collect();
        let whole = a;
        let data = self.pm.data_mut();
        crate::glass::lines_of(&mut data[..last * pw * 4], pw * 4, last * (to - from) * 4, |row, line| {
            let Some(there) = row.checked_add_signed(-down as isize).filter(|r| *r < ph) else { return };
            let under = &mut line[from * 4..to * 4];
            let over = &img.data()[(there * pw + from) * 4..(there * pw + to) * 4];
            for ((d, s), side) in under.chunks_exact_mut(4).zip(over.chunks_exact(4)).zip(&sides) {
                let a = ((whole * low[row]) >> 8) * side >> 8;
                let c = u32::from_ne_bytes([s[0], s[1], s[2], s[3]]);
                if c == 0 {
                    continue;
                }
                let c = mix(0, c, a);
                let below = u32::from_ne_bytes([d[0], d[1], d[2], d[3]]);
                // (never more than 255 in all, so nothing runs over)
                d.copy_from_slice(&(c + mix(0, below, 255 - c.to_ne_bytes()[3] as u32)).to_ne_bytes());
            }
        });
    }

    /// The Dock's plate: a rounded rectangle from `top` to `bottom`, with a thin edge and a soft
    /// shadow, where nothing has been drawn yet. Whole rows are filled at once, so it takes a
    /// fraction of the time of the shapes it is made of. It does not look at clips.
    #[allow(clippy::too_many_arguments)]
    pub fn plate(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, fill: (Rgb, Rgb), a: f32, edge: (Rgb, f32)) {
        self.plate_of(x, y, w, h, r, fill, a, edge, None);
    }

    /// The same, filled with a picture without anything see-through: its corner is at this pixel
    /// of the window. Beyond its edges it goes on in the colours it has there.
    #[allow(clippy::too_many_arguments)]
    pub fn plate_with(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, picture: (&Pixmap, (i32, i32)), edge: (Rgb, f32)) {
        self.plate_of(x, y, w, h, r, ((0.0, 0.0, 0.0), (0.0, 0.0, 0.0)), 1.0, edge, Some(picture));
    }

    /// A plate of liquid glass, as `plate_with`: its edge bends what is behind it.
    pub fn plate_liquid(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, (sheet, at): (&Sheet, (i32, i32))) {
        self.plate_with(x, y, w, h, r, (&sheet.soft, at), (WHITE, 0.0));
        if sheet.sharp.is_none() || w <= 0.0 || h <= 0.0 {
            return;
        }
        let s = self.scale;
        let g = Through { sheet, at: (at.0 - self.origin.0, at.1 - self.origin.1), much: (1.0, 1.0), next: None };
        let (x0, y0, r) = (x * s - self.origin.0 as f32, y * s - self.origin.1 as f32, r.min(w / 2.0).min(h / 2.0) * s);
        let look = NotchLook { glass: Some(g), top: BLACK, bottom: BLACK, edge: WHITE, edge_a: 0.0, shadow: 0.0, a: 1.0 };
        let n = Notch { x0, x1: x0 + w * s, y0, y1: y0 + h * s, top_r: r, r, s, look };
        let (pw, ph) = (self.pm.width() as usize, self.pm.height() as usize);
        let px = |v: f32, most: usize| (v.max(0.0) as usize).min(most);
        let (left, right) = (px(n.x0.floor(), pw), px(n.x1.ceil(), pw));
        let (first, last) = (px(n.y0.floor(), ph), px(n.y1.ceil(), ph));
        let deep = n.lens();
        let lit = |line: &mut [u8], px: usize, py: f32| {
            let d = n.distance(px as f32 + 0.5, py, 0.0, false);
            if sheet.light && d > -deep {
                let c = &mut line[px * 4..px * 4 + 3];
                let mut v = [c[0] as f32, c[1] as f32, c[2] as f32];
                lit_edge(&mut v, d, n.faces(px as f32 + 0.5, py), s, deep);
                c.iter_mut().zip(v).for_each(|(c, v)| *c = (v + 0.5) as u8);
            }
        };
        crate::glass::lines(&mut self.pm.data_mut()[first * pw * 4..last.max(first) * pw * 4], pw * 4, |i, line| {
            let (row, mut room) = (first + i, Vec::new());
            let py = row as f32 + 0.5;
            let side = n.straight(py);
            let (a, b) = (px((n.x0 + side).ceil(), right).max(left), px((n.x1 - side).floor(), right));
            let (a, b) = if a < b { (a, b) } else { (right, right) };
            for px in (left..a).chain(b..right) {
                // (the soft border stays as it is)
                if n.distance(px as f32 + 0.5, py, 0.0, false) <= -0.5 {
                    line[px * 4..px * 4 + 3].copy_from_slice(&n.seen(&g, px as f32 + 0.5, py));
                    lit(line, px, py);
                }
            }
            let mid = (a + b) as f32 / 2.0;
            if a < b && n.distance(mid, py, 0.0, false) <= -0.5 && n.bend(mid, py).is_some() {
                line[a * 4..b * 4].copy_from_slice(n.row(&g, row as i32, a, b, &mut room));
                if sheet.light {
                    (a..b).for_each(|px| lit(line, px, py));
                }
            }
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn plate_of(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, (top, bottom): (Rgb, Rgb), a: f32, (edge, edge_a): (Rgb, f32), picture: Option<(&Pixmap, (i32, i32))>) {
        const SHADOW: f32 = 4.0;
        let s = self.scale;
        let (x0, y0) = (x * s - self.origin.0 as f32, y * s - self.origin.1 as f32);
        let (w, h, r, soft, line) = (w * s, h * s, (r * s).min(w * s / 2.0).min(h * s / 2.0), SHADOW * s, 0.75 * s);
        let (pw, ph) = (self.pm.width() as i32, self.pm.height() as i32);
        let number = |c: [f32; 4]| u32::from_ne_bytes(c.map(|v| (v * 255.0 + 0.5) as u8));
        let over = |c: Rgb, a: f32, on: [f32; 4]| [c.0 * a + on[0] * (1.0 - a), c.1 * a + on[1] * (1.0 - a), c.2 * a + on[2] * (1.0 - a), a + on[3] * (1.0 - a)];
        // one pixel, `d` pixels outside the edge (inside: less than 0)
        let pixel = |d: f32, fill: Rgb| {
            let inside = (0.5 - d).clamp(0.0, 1.0);
            let shade = if d > 0.0 { 0.13 * (1.0 - d / soft).max(0.0).powi(2) } else { 0.13 };
            let deep = (0.5 - d - line).clamp(0.0, 1.0);
            let below = [0.0, 0.0, 0.0, shade * (1.0 - inside)];
            // (the edge shines through where it is thin)
            number(over(fill, a * inside, over(edge, edge_a * inside * (1.0 - deep), below)))
        };
        let (left, right) = (((x0 - soft).floor() as i32).max(0), ((x0 + w + soft).ceil() as i32).min(pw));
        if left >= right {
            return; // (all of it is beside the picture: the window has not got its size yet)
        }
        // (between these a row has one colour)
        let (from, to) = (((x0 + r + 1.0).ceil() as i32).clamp(left, right), ((x0 + w - r - 1.0).floor() as i32).clamp(left, right));
        let to = to.max(from);
        let data = self.pm.data_mut();
        for py in ((y0 - soft).floor() as i32).max(0)..((y0 + h + soft).ceil() as i32).min(ph) {
            let cy = py as f32 + 0.5 - y0;
            let k = (cy / h).clamp(0.0, 1.0);
            let fill = (top.0 + (bottom.0 - top.0) * k, top.1 + (bottom.1 - top.1) * k, top.2 + (bottom.2 - top.2) * k);
            let qy = (cy - h / 2.0).abs() - h / 2.0 + r;
            let far = |px: i32| {
                let qx = (px as f32 + 0.5 - x0 - w / 2.0).abs() - w / 2.0 + r;
                (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - r
            };
            let row = &mut data[(py * pw) as usize * 4..((py + 1) * pw) as usize * 4];
            let mut put = |px: i32, c: u32| row[px as usize * 4..px as usize * 4 + 4].copy_from_slice(&c.to_ne_bytes());
            if let Some((pic, at)) = picture {
                let (wide, x) = (pic.width() as i32, at.0 - self.origin.0);
                let y = (py - at.1 + self.origin.1).clamp(0, pic.height() as i32 - 1) * wide;
                let from_pic = &pic.data()[y as usize * 4..(y + wide) as usize * 4];
                // (in the middle of the plate it is only copied)
                let start = x.clamp(from, to);
                let plain = start..if qy - r < -0.5 - line { (x + wide).clamp(start, to) } else { start };
                for px in (left..plain.start).chain(plain.end..right) {
                    let c = &from_pic[(px - x).clamp(0, wide - 1) as usize * 4..][..3];
                    put(px, pixel(far(px), (c[0] as f32 / 255.0, c[1] as f32 / 255.0, c[2] as f32 / 255.0)));
                }
                if !plain.is_empty() {
                    let at = (plain.start - x) as usize * 4;
                    row[plain.start as usize * 4..plain.end as usize * 4].copy_from_slice(&from_pic[at..at + plain.len() * 4]);
                }
                continue;
            }
            for px in (left..from).chain(to..right) {
                put(px, pixel(far(px), fill));
            }
            if to > from {
                let c = pixel(qy - r, fill).to_ne_bytes();
                row[from as usize * 4..to as usize * 4].chunks_exact_mut(4).for_each(|p| p.copy_from_slice(&c));
            }
        }
    }

    /// A picture with see-through parts (an icon), upright, `size` wide. It is made of whole
    /// numbers, which takes a fraction of the time of `picture`.
    pub fn sticker(&mut self, img: &Pixmap, x: f32, y: f32, size: f32, a: f32) {
        const ONE: f32 = 65536.0;
        let (iw, ih) = (img.width() as i32, img.height() as i32);
        let side = size * self.scale;
        let a = (a.clamp(0.0, 1.0) * 256.0) as u32;
        if a == 0 || side < 1.0 {
            return;
        }
        // (its longer side fills the place, the other one is in the middle)
        let k = iw.max(ih) as f32 / side;
        let left = x * self.scale - self.origin.0 as f32 + (side - iw as f32 / k) / 2.0;
        let top = y * self.scale - self.origin.1 as f32 + (side - ih as f32 / k) / 2.0;
        let (pw, ph) = (self.pm.width() as i32, self.pm.height() as i32);
        let reach = |from: f32, n: i32, most: i32| {
            ((from - 1.0).floor() as i32).max(0)..((from + n as f32 / k + 1.0).ceil() as i32).min(most)
        };
        let at = |i: i32, from: f32| (((i as f32 + 0.5 - from) * k - 0.5) * ONE).floor() as i32;
        let data = img.data();
        // (nothing beside it: that makes its edges soft)
        let from = |x: i32, y: i32| {
            if x < 0 || y < 0 || x >= iw || y >= ih {
                return 0;
            }
            let i = (y * iw + x) as usize * 4;
            u32::from_ne_bytes(data[i..i + 4].try_into().expect("four bytes"))
        };
        let clip = self.clips.last().map(|m| m.data());
        let to = self.pm.data_mut();
        for py in reach(top, ih, ph) {
            let sy = at(py, top);
            let (iy, wy) = (sy >> 16, (sy >> 8 & 255) as u32);
            for px in reach(left, iw, pw) {
                let sx = at(px, left);
                let (ix, wx) = (sx >> 16, (sx >> 8 & 255) as u32);
                let mut c = mix(mix(from(ix, iy), from(ix + 1, iy), wx), mix(from(ix, iy + 1), from(ix + 1, iy + 1), wx), wy);
                let i = (py * pw + px) as usize;
                let a = clip.map_or(a, |m| a * m[i] as u32 / 255);
                if a < 256 {
                    c = mix(0, c, a);
                }
                let alpha = c.to_ne_bytes()[3] as u32;
                if alpha == 0 {
                    continue;
                }
                let to = &mut to[i * 4..i * 4 + 4];
                if alpha < 255 {
                    c += mix(0, u32::from_ne_bytes((&*to).try_into().expect("four bytes")), 255 - alpha);
                }
                to.copy_from_slice(&c.to_ne_bytes());
            }
        }
    }

    /// One line of text with its top at y; `size` in points. Returns its width.
    #[allow(clippy::too_many_arguments)]
    pub fn text(&mut self, s: &str, x: f32, y: f32, size: f32, bold: bool, rgb: Rgb, a: f32,
                max_w: Option<f32>, align: Align) -> f32 {
        if s.is_empty() || a <= 0.0 {
            return 0.0;
        }
        let sc = self.scale;
        let mut line = self.text.buffer(s, pt(size) * sc, bold, max_w.map(|w| w * sc));
        let w = TextEngine::width_of(&line.1);
        let x0 = match align {
            Align::Left => x * sc,
            Align::Right => x * sc - w,
            Align::Center => x * sc - w / 2.0,
        };
        // (letters may reach a little beyond their line)
        let top = (y * sc).round() as i32 - self.origin.1;
        let high = (pt(size) * sc * 1.25).ceil() as i32;
        if top + 2 * high > 0 && top - high < self.pm.height() as i32 {
            self.write(&mut line.1, x0.round() as i32, (y * sc).round() as i32, rgb, a);
        }
        self.text.keep(line);
        self.say(s, x0, y * sc, w, pt(size) * sc * 1.25);
        w / sc
    }

    /// Black or white, as it is seen on what has been drawn at this place; `or`: where there is nothing.
    pub fn against(&self, x: f32, y: f32, or: Rgb) -> Rgb {
        let px = |v: f32, o: i32| u32::try_from((v * self.scale) as i32 - o).ok();
        let at = px(x, self.origin.0).zip(px(y, self.origin.1)).and_then(|(x, y)| self.pm.as_ref().pixel(x, y));
        let Some(c) = at.filter(|c| c.alpha() > 127).map(|c| c.demultiply()) else { return or };
        let light = |v: u8| (v as f32 / 255.0).powf(2.2);
        // (from there on black is seen better)
        if 0.2126 * light(c.red()) + 0.7152 * light(c.green()) + 0.0722 * light(c.blue()) > 0.18 { BLACK } else { WHITE }
    }

    /// Something is to be seen here that is not written as text: in words, for screen readers.
    pub fn tell(&mut self, text: &str, (x, y, w, h): (f32, f32, f32, f32)) {
        let sc = self.scale;
        self.say(text, x * sc, y * sc, w * sc, h * sc);
    }

    fn say(&mut self, text: &str, x: f32, y: f32, w: f32, h: f32) {
        if let Some(all) = &mut self.text.said {
            all.push(crate::ui::access::Said { rect: crate::ui::Rect::new(x, y, w, h), text: text.into() });
        }
    }

    /// Put laid-out text on the picture with its top-left at (ox, oy), in pixels.
    fn write(&mut self, buf: &mut Buffer, ox: i32, oy: i32, rgb: Rgb, a: f32) {
        let (ox, oy) = (ox - self.origin.0, oy - self.origin.1);
        let color = Color::rgba(
            (rgb.0 * 255.0) as u8, (rgb.1 * 255.0) as u8, (rgb.2 * 255.0) as u8, 255,
        );
        let (pw, ph) = (self.pm.width() as i32, self.pm.height() as i32);
        let clip = self.clips.last().map(|m| m.data());
        let data = self.pm.data_mut();
        let TextEngine { fonts, cache, .. } = &mut *self.text;
        buf.draw(fonts, cache, color, |gx, gy, gw, gh, c| {
            let sa = c.a() as f32 / 255.0 * a;
            if sa <= 0.0 {
                return;
            }
            let (r, g, b) = (c.r() as f32 * sa, c.g() as f32 * sa, c.b() as f32 * sa);
            for yy in gy..gy + gh as i32 {
                let py = yy + oy;
                if py < 0 || py >= ph {
                    continue;
                }
                for xx in gx..gx + gw as i32 {
                    let px = xx + ox;
                    if px < 0 || px >= pw {
                        continue;
                    }
                    let at = (py * pw + px) as usize;
                    let i = at * 4;
                    let cover = clip.map_or(1.0, |m| m[at] as f32 / 255.0);
                    if cover <= 0.0 {
                        continue;
                    }
                    let inv = 1.0 - sa * cover;
                    data[i] = (r * cover + data[i] as f32 * inv).round().min(255.0) as u8;
                    data[i + 1] = (g * cover + data[i + 1] as f32 * inv).round().min(255.0) as u8;
                    data[i + 2] = (b * cover + data[i + 2] as f32 * inv).round().min(255.0) as u8;
                    data[i + 3] = (sa * cover * 255.0 + data[i + 3] as f32 * inv).round().min(255.0) as u8;
                }
            }
        });
    }

    /// The text of a field inside (x, y, w, h), moved `scroll` pixels to the left. The caret
    /// is left to the field.
    pub fn editor(&mut self, ed: &mut Editor, (x, y, w, h): (f32, f32, f32, f32), scroll: f32, rgb: Rgb, selected: Rgb, a: f32) {
        let s = self.scale;
        let (x, y) = (x - self.origin.0 as f32 / s, y - self.origin.1 as f32 / s);
        let (pw, ph) = (self.pm.width() as i32, self.pm.height() as i32);
        let (x0, y0) = (((x * s).round() as i32).max(0), ((y * s).round() as i32).max(0));
        let (x1, y1) = ((((x + w) * s).round() as i32).min(pw), (((y + h) * s).round() as i32).min(ph));
        let (ox, oy) = ((x * s - scroll).round() as i32, (y * s).round() as i32);
        let color = |c: Rgb, a: u8| Color::rgba((c.0 * 255.0) as u8, (c.1 * 255.0) as u8, (c.2 * 255.0) as u8, a);
        let data = self.pm.data_mut();
        let TextEngine { fonts, cache, .. } = &mut *self.text;
        ed.draw(fonts, cache, color(rgb, 255), color(rgb, 0), color(selected, 130), color(rgb, 255), |gx, gy, gw, gh, c| {
            let sa = c.a() as f32 / 255.0 * a;
            if sa <= 0.0 {
                return;
            }
            let add = [c.r() as f32 * sa, c.g() as f32 * sa, c.b() as f32 * sa, 255.0 * sa];
            for py in (gy + oy).max(y0)..(gy + oy + gh as i32).min(y1) {
                for px in (gx + ox).max(x0)..(gx + ox + gw as i32).min(x1) {
                    let i = (py * pw + px) as usize * 4;
                    for (d, v) in data[i..i + 4].iter_mut().zip(add) {
                        *d = (v + *d as f32 * (1.0 - sa) + 0.5).min(255.0) as u8;
                    }
                }
            }
        });
    }

    /// Large numbers: what is written and measured in `f` and is not bold is thin, where the font
    /// has such letters.
    pub fn thin<R>(&mut self, f: impl FnOnce(&mut Self) -> R) -> R {
        let was = std::mem::replace(&mut self.text.thin, true);
        let r = f(self);
        self.text.thin = was;
        r
    }

    /// Commands and code: what is written and measured in `f` has letters that are all equally wide.
    pub fn mono<R>(&mut self, f: impl FnOnce(&mut Self) -> R) -> R {
        let was = self.set_mono(true);
        let r = f(self);
        self.set_mono(was);
        r
    }

    /// Returns how it was.
    pub fn set_mono(&mut self, on: bool) -> bool {
        std::mem::replace(&mut self.text.mono, on)
    }

    pub fn text_width(&mut self, s: &str, size: f32, bold: bool) -> f32 {
        self.text.width(s, size, bold)
    }

    /// A simple one-colour icon in a `size`-point square at (x, y).
    pub fn icon(&mut self, icon: Icon, x: f32, y: f32, size: f32, rgb: Rgb, a: f32) {
        let k = size / 16.0;
        let p = |px: f32, py: f32| (x + px * k, y + py * k);
        let poly = |pts: &[(f32, f32)]| {
            let mut pb = PathBuilder::new();
            for (i, &(px, py)) in pts.iter().enumerate() {
                let (qx, qy) = p(px, py);
                if i == 0 { pb.move_to(qx, qy) } else { pb.line_to(qx, qy) }
            }
            pb.close();
            pb.finish()
        };
        let lines = |ls: &[&[(f32, f32)]]| {
            let mut pb = PathBuilder::new();
            for l in ls {
                for (i, &(px, py)) in l.iter().enumerate() {
                    let (qx, qy) = p(px, py);
                    if i == 0 { pb.move_to(qx, qy) } else { pb.line_to(qx, qy) }
                }
            }
            pb.finish()
        };
        let curve = |from: (f32, f32), parts: &[[(f32, f32); 3]]| {
            let mut pb = PathBuilder::new();
            let (qx, qy) = p(from.0, from.1);
            pb.move_to(qx, qy);
            for [c1, c2, to] in parts {
                let (c1, c2, to) = (p(c1.0, c1.1), p(c2.0, c2.1), p(to.0, to.1));
                pb.cubic_to(c1.0, c1.1, c2.0, c2.1, to.0, to.1);
            }
            pb.close();
            pb.finish()
        };
        let cloud = |dy: f32| {
            let mut pb = PathBuilder::new();
            for (px, py, r) in [(4.6, 9.0, 3.0), (8.4, 6.6, 3.9), (11.8, 9.2, 2.8)] {
                let (cx, cy) = p(px, py + dy);
                pb.push_circle(cx, cy, r * k);
            }
            let (qx, qy) = p(4.6, 8.0 + dy);
            if let Some(r) = Rect::from_xywh(qx, qy, 7.2 * k, 4.0 * k) {
                pb.push_rect(r);
            }
            pb.finish()
        };
        match icon {
            Icon::Play => self.fill(poly(&[(3.5, 1.5), (14.0, 8.0), (3.5, 14.5)]), rgb, a),
            Icon::Pause => {
                self.fill(rounded(x + 3.0 * k, y + 2.0 * k, 3.6 * k, 12.0 * k, 1.0 * k), rgb, a);
                self.fill(rounded(x + 9.4 * k, y + 2.0 * k, 3.6 * k, 12.0 * k, 1.0 * k), rgb, a);
            }
            Icon::Next => {
                self.fill(poly(&[(1.5, 2.5), (10.5, 8.0), (1.5, 13.5)]), rgb, a);
                self.fill(rounded(x + 11.5 * k, y + 2.5 * k, 2.6 * k, 11.0 * k, 0.8 * k), rgb, a);
            }
            Icon::Previous => {
                self.fill(poly(&[(14.5, 2.5), (5.5, 8.0), (14.5, 13.5)]), rgb, a);
                self.fill(rounded(x + 1.9 * k, y + 2.5 * k, 2.6 * k, 11.0 * k, 0.8 * k), rgb, a);
            }
            Icon::Forward => {
                self.fill(poly(&[(0.2, 2.9), (8.4, 8.0), (0.2, 13.1)]), rgb, a);
                self.fill(poly(&[(7.8, 2.9), (16.0, 8.0), (7.8, 13.1)]), rgb, a);
            }
            Icon::Backward => {
                self.fill(poly(&[(15.8, 2.9), (7.6, 8.0), (15.8, 13.1)]), rgb, a);
                self.fill(poly(&[(8.2, 2.9), (0.0, 8.0), (8.2, 13.1)]), rgb, a);
            }
            Icon::Note => {
                let (cx, cy) = p(5.5, 12.0);
                self.fill(PathBuilder::from_circle(cx, cy, 2.6 * k), rgb, a);
                let (cx, cy) = p(12.5, 10.5);
                self.fill(PathBuilder::from_circle(cx, cy, 2.6 * k), rgb, a);
                self.fill(poly(&[(7.0, 12.0), (7.0, 3.0), (15.0, 1.5), (15.0, 10.5), (13.6, 10.5),
                    (13.6, 4.6), (8.4, 5.6), (8.4, 12.0)]), rgb, a);
            }
            Icon::Alarm => {
                let (cx, cy) = p(8.0, 9.0);
                self.stroke(PathBuilder::from_circle(cx, cy, 5.6 * k), 1.6 * k, rgb, a);
                let mut pb = PathBuilder::new();
                let (ax, ay) = p(8.0, 5.8);
                pb.move_to(ax, ay);
                pb.line_to(cx, cy);
                let (bx, by) = p(10.4, 10.4);
                pb.line_to(bx, by);
                self.stroke(pb.finish(), 1.5 * k, rgb, a);
                let mut pb = PathBuilder::new();
                let (a1, b1) = p(1.6, 4.2);
                let (a2, b2) = p(4.4, 1.6);
                pb.move_to(a1, b1);
                pb.line_to(a2, b2);
                let (a3, b3) = p(11.6, 1.6);
                let (a4, b4) = p(14.4, 4.2);
                pb.move_to(a3, b3);
                pb.line_to(a4, b4);
                self.stroke(pb.finish(), 1.6 * k, rgb, a);
            }
            Icon::Calendar => {
                self.stroke(rounded(x + 2.0 * k, y + 3.0 * k, 12.0 * k, 11.5 * k, 2.0 * k), 1.5 * k, rgb, a);
                self.fill(rounded(x + 2.0 * k, y + 3.0 * k, 12.0 * k, 3.6 * k, 1.5 * k), rgb, a);
                self.fill(rounded(x + 4.6 * k, y + 1.2 * k, 1.6 * k, 3.4 * k, 0.8 * k), rgb, a);
                self.fill(rounded(x + 9.8 * k, y + 1.2 * k, 1.6 * k, 3.4 * k, 0.8 * k), rgb, a);
            }
            Icon::Speaker(waves) => {
                self.fill(poly(&[(1.5, 5.8), (4.6, 5.8), (8.6, 2.2), (8.6, 13.8), (4.6, 10.2), (1.5, 10.2)]), rgb, a);
                if waves == 0 {
                    let mut pb = PathBuilder::new();
                    let (a1, b1) = p(10.8, 5.6);
                    let (a2, b2) = p(15.0, 10.4);
                    pb.move_to(a1, b1);
                    pb.line_to(a2, b2);
                    let (a3, b3) = p(15.0, 5.6);
                    let (a4, b4) = p(10.8, 10.4);
                    pb.move_to(a3, b3);
                    pb.line_to(a4, b4);
                    self.stroke(pb.finish(), 1.5 * k, rgb, a);
                }
                for i in 0..waves.min(3) {
                    let r = (3.0 + i as f32 * 2.4) * k;
                    let (cx, cy) = p(8.6, 8.0);
                    let mut pb = PathBuilder::new();
                    // a right-facing arc from -50° to 50°
                    let steps = 8;
                    for s in 0..=steps {
                        let ang = (-50.0 + 100.0 * s as f32 / steps as f32).to_radians();
                        let (qx, qy) = (cx + r * ang.cos(), cy + r * ang.sin());
                        if s == 0 { pb.move_to(qx, qy) } else { pb.line_to(qx, qy) }
                    }
                    self.stroke(pb.finish(), 1.4 * k, rgb, a);
                }
            }
            Icon::Sun => {
                let (cx, cy) = p(8.0, 8.0);
                self.fill(PathBuilder::from_circle(cx, cy, 3.2 * k), rgb, a);
                let mut pb = PathBuilder::new();
                for i in 0..8 {
                    let ang = (i as f32 * 45.0).to_radians();
                    pb.move_to(cx + 5.0 * k * ang.cos(), cy + 5.0 * k * ang.sin());
                    pb.line_to(cx + 7.0 * k * ang.cos(), cy + 7.0 * k * ang.sin());
                }
                self.stroke(pb.finish(), 1.4 * k, rgb, a);
            }
            Icon::Info => {
                let (cx, cy) = p(8.0, 8.0);
                self.stroke(PathBuilder::from_circle(cx, cy, 6.4 * k), 1.5 * k, rgb, a);
                self.fill(PathBuilder::from_circle(cx, y + 4.8 * k, 1.0 * k), rgb, a);
                self.fill(Some(PathBuilder::from_rect(
                    Rect::from_xywh(x + 7.2 * k, y + 7.0 * k, 1.6 * k, 5.0 * k).unwrap(),
                )), rgb, a);
            }
            Icon::Battery(charging) => {
                self.stroke(rounded(x + 1.2 * k, y + 4.2 * k, 12.0 * k, 7.6 * k, 1.8 * k), 1.3 * k, rgb, a);
                self.fill(rounded(x + 13.8 * k, y + 6.4 * k, 1.6 * k, 3.2 * k, 0.6 * k), rgb, a);
                if charging {
                    self.fill(poly(&[(8.4, 4.9), (4.6, 8.6), (7.2, 8.6), (6.2, 11.1), (10.0, 7.4), (7.4, 7.4)]), rgb, a);
                } else {
                    self.fill(rounded(x + 3.0 * k, y + 6.0 * k, 8.4 * k, 4.0 * k, 0.8 * k), rgb, a);
                }
            }
            Icon::Bluetooth => {
                let mut pb = PathBuilder::new();
                for (i, &(px, py)) in [(4.4, 4.8), (11.4, 10.8), (8.0, 14.0), (8.0, 2.0), (11.4, 5.2), (4.4, 11.2)]
                    .iter().enumerate()
                {
                    let (qx, qy) = p(px, py);
                    if i == 0 { pb.move_to(qx, qy) } else { pb.line_to(qx, qy) }
                }
                self.stroke(pb.finish(), 1.5 * k, rgb, a);
            }
            Icon::Wifi(on) => {
                let (cx, cy) = p(8.0, 13.0);
                self.fill(PathBuilder::from_circle(cx, cy, 1.4 * k), rgb, a);
                for r in [4.4, 7.8, 11.2] {
                    let mut pb = PathBuilder::new();
                    let steps = 10;
                    for s in 0..=steps {
                        let ang = (-135.0 + 90.0 * s as f32 / steps as f32).to_radians();
                        let (qx, qy) = (cx + r * k * ang.cos(), cy + r * k * ang.sin());
                        if s == 0 { pb.move_to(qx, qy) } else { pb.line_to(qx, qy) }
                    }
                    self.stroke(pb.finish(), 1.5 * k, rgb, if on { a } else { a * 0.45 });
                }
                if !on {
                    let mut pb = PathBuilder::new();
                    let (a1, b1) = p(2.5, 2.5);
                    let (a2, b2) = p(13.5, 13.5);
                    pb.move_to(a1, b1);
                    pb.line_to(a2, b2);
                    self.stroke(pb.finish(), 1.6 * k, rgb, a);
                }
            }
            Icon::Waves(n) => {
                let (cx, cy) = p(8.0, 13.0);
                self.fill(PathBuilder::from_circle(cx, cy, 1.4 * k), rgb, a);
                for (i, r) in [4.4, 7.8, 11.2].into_iter().enumerate() {
                    self.stroke(lines(&[&arc_points(8.0, 13.0, r, -135.0, -45.0)]), 1.5 * k, rgb, if i < n as usize { a } else { a * 0.28 });
                }
            }
            Icon::Headphones => {
                let mut bow = vec![(2.6, 10.0)];
                bow.extend(arc_points(8.0, 7.6, 5.4, 180.0, 360.0));
                bow.push((13.4, 10.0));
                self.stroke(lines(&[&bow]), 1.5 * k, rgb, a);
                self.fill(rounded(x + 1.8 * k, y + 8.8 * k, 3.4 * k, 5.6 * k, 1.4 * k), rgb, a);
                self.fill(rounded(x + 10.8 * k, y + 8.8 * k, 3.4 * k, 5.6 * k, 1.4 * k), rgb, a);
            }
            Icon::Keyboard => {
                self.stroke(rounded(x + 1.2 * k, y + 3.8 * k, 13.6 * k, 8.6 * k, 1.8 * k), 1.4 * k, rgb, a);
                self.stroke(lines(&[
                    &[(4.0, 6.7), (4.1, 6.7)], &[(6.7, 6.7), (6.8, 6.7)], &[(9.3, 6.7), (9.4, 6.7)], &[(12.0, 6.7), (12.1, 6.7)],
                    &[(5.2, 9.6), (10.8, 9.6)],
                ]), 1.4 * k, rgb, a);
            }
            Icon::Mouse => {
                self.stroke(rounded(x + 4.0 * k, y + 1.6 * k, 8.0 * k, 12.8 * k, 4.0 * k), 1.5 * k, rgb, a);
                self.stroke(lines(&[&[(8.0, 4.6), (8.0, 6.6)]]), 1.5 * k, rgb, a);
            }
            Icon::Gamepad => {
                self.stroke(rounded(x + 1.2 * k, y + 4.0 * k, 13.6 * k, 8.4 * k, 4.2 * k), 1.5 * k, rgb, a);
                self.stroke(lines(&[&[(5.2, 6.8), (5.2, 9.6)], &[(3.8, 8.2), (6.6, 8.2)]]), 1.3 * k, rgb, a);
                for (px, py) in [(10.0, 9.2), (11.8, 7.2)] {
                    let (cx, cy) = p(px, py);
                    self.fill(PathBuilder::from_circle(cx, cy, 0.9 * k), rgb, a);
                }
            }
            Icon::Computer => {
                self.stroke(rounded(x + 2.6 * k, y + 3.0 * k, 10.8 * k, 7.6 * k, 1.4 * k), 1.5 * k, rgb, a);
                self.stroke(lines(&[&[(1.4, 13.0), (14.6, 13.0)]]), 1.5 * k, rgb, a);
            }
            Icon::Watch => {
                self.stroke(rounded(x + 3.6 * k, y + 4.0 * k, 8.8 * k, 8.0 * k, 2.2 * k), 1.5 * k, rgb, a);
                self.stroke(lines(&[&[(5.8, 1.6), (10.2, 1.6)], &[(5.8, 14.4), (10.2, 14.4)]]), 1.7 * k, rgb, a);
            }
            Icon::Screen => {
                self.stroke(rounded(x + 1.4 * k, y + 2.6 * k, 13.2 * k, 8.6 * k, 1.4 * k), 1.5 * k, rgb, a);
                self.stroke(lines(&[&[(5.4, 14.0), (10.6, 14.0)]]), 1.5 * k, rgb, a);
            }
            Icon::Eye(open) => {
                self.stroke(curve((1.2, 8.0), &[
                    [(3.6, 3.0), (12.4, 3.0), (14.8, 8.0)], [(12.4, 13.0), (3.6, 13.0), (1.2, 8.0)],
                ]), 1.4 * k, rgb, a);
                let (cx, cy) = p(8.0, 8.0);
                self.fill(PathBuilder::from_circle(cx, cy, 2.2 * k), rgb, a);
                if !open {
                    self.stroke(lines(&[&[(2.6, 13.4), (13.4, 2.6)]]), 1.5 * k, rgb, a);
                }
            }
            Icon::Again => {
                self.stroke(lines(&[&arc_points(8.0, 8.0, 5.4, -20.0, 280.0)]), 1.5 * k, rgb, a);
                self.fill(poly(&[(9.2, 0.4), (9.2, 5.2), (12.6, 2.8)]), rgb, a);
            }
            Icon::Drop => self.fill(curve((8.0, 1.5), &[
                [(11.0, 5.5), (13.0, 7.8), (13.0, 10.0)], [(13.0, 12.8), (10.8, 15.0), (8.0, 15.0)],
                [(5.2, 15.0), (3.0, 12.8), (3.0, 10.0)], [(3.0, 7.8), (5.0, 5.5), (8.0, 1.5)],
            ]), rgb, a),
            Icon::Folder => self.fill(poly(&[(1.5, 3.0), (6.2, 3.0), (7.8, 4.8), (14.5, 4.8), (14.5, 13.2), (1.5, 13.2)]), rgb, a),
            Icon::Clipboard => {
                self.stroke(rounded(x + 3.0 * k, y + 2.8 * k, 10.0 * k, 11.7 * k, 1.8 * k), 1.5 * k, rgb, a);
                self.fill(rounded(x + 5.4 * k, y + 1.2 * k, 5.2 * k, 3.4 * k, 1.0 * k), rgb, a);
            }
            Icon::House => {
                self.stroke(lines(&[&[(1.8, 7.8), (8.0, 2.2), (14.2, 7.8)], &[(3.7, 6.6), (3.7, 13.6), (12.3, 13.6), (12.3, 6.6)], &[(8.0, 13.4), (8.0, 10.2)]]), 1.4 * k, rgb, a);
            }
            Icon::NoteLine => {
                for (px, py) in [(4.6, 12.2), (11.8, 10.9)] {
                    let (cx, cy) = p(px, py);
                    self.stroke(PathBuilder::from_circle(cx, cy, 1.9 * k), 1.4 * k, rgb, a);
                }
                self.stroke(lines(&[&[(6.5, 12.2), (6.5, 3.6), (13.7, 2.3), (13.7, 10.9)], &[(6.5, 6.4), (13.7, 5.1)]]), 1.4 * k, rgb, a);
            }
            Icon::DropLine => self.stroke(curve((8.0, 1.9), &[
                [(10.8, 5.4), (12.6, 7.7), (12.6, 9.9)], [(12.6, 12.5), (10.6, 14.4), (8.0, 14.4)],
                [(5.4, 14.4), (3.4, 12.5), (3.4, 9.9)], [(3.4, 7.7), (5.2, 5.4), (8.0, 1.9)],
            ]), 1.4 * k, rgb, a),
            Icon::Send => self.stroke(lines(&[&[(13.8, 2.2), (2.2, 7.0), (6.8, 9.2), (9.0, 13.8), (13.8, 2.2), (6.8, 9.2)]]), 1.4 * k, rgb, a),
            Icon::BellOff => {
                self.icon(Icon::BellLine, x, y, size, rgb, a);
                self.stroke(lines(&[&[(2.6, 2.6), (13.4, 13.4)]]), 1.4 * k, rgb, a);
            }
            Icon::BellLine => {
                self.stroke(curve((8.0, 1.9), &[
                    [(5.2, 1.9), (4.2, 4.0), (4.2, 6.5)], [(4.2, 9.3), (2.7, 10.1), (2.7, 11.6)],
                    [(6.0, 11.6), (10.0, 11.6), (13.3, 11.6)], [(13.3, 10.1), (11.8, 9.3), (11.8, 6.5)],
                    [(11.8, 4.0), (10.8, 1.9), (8.0, 1.9)],
                ]), 1.4 * k, rgb, a);
                self.stroke(lines(&[&[(6.6, 13.9), (9.4, 13.9)]]), 1.4 * k, rgb, a);
            }
            Icon::CloudLine => self.stroke(curve((4.7, 12.6), &[
                [(0.9, 12.6), (0.6, 7.6), (4.1, 7.2)], [(4.5, 2.6), (10.7, 2.3), (11.5, 6.6)], [(15.4, 6.6), (15.5, 12.6), (11.6, 12.6)], [(9.0, 12.6), (7.0, 12.6), (4.7, 12.6)],
            ]), 1.4 * k, rgb, a),
            Icon::Wallet => {
                self.stroke(rounded(x + 1.8 * k, y + 3.6 * k, 12.4 * k, 9.6 * k, 2.2 * k), 1.4 * k, rgb, a);
                self.stroke(lines(&[&[(14.0, 6.9), (10.6, 6.9), (10.6, 9.9), (14.0, 9.9)]]), 1.3 * k, rgb, a);
            }
            Icon::Bubble => {
                self.stroke(lines(&[&[(4.0, 2.8), (12.0, 2.8), (13.4, 3.4), (14.0, 4.8), (14.0, 9.0), (13.4, 10.4), (12.0, 11.0), (8.0, 11.0), (5.2, 13.6), (5.2, 11.0), (4.0, 11.0), (2.6, 10.4), (2.0, 9.0), (2.0, 4.8), (2.6, 3.4), (4.0, 2.8), (4.4, 2.8)]]), 1.4 * k, rgb, a);
                self.stroke(lines(&[&[(5.2, 5.7), (10.8, 5.7)], &[(5.2, 8.2), (9.0, 8.2)]]), 1.2 * k, rgb, a);
            }
            Icon::Prompt => {
                self.stroke(rounded(x + 1.6 * k, y + 2.8 * k, 12.8 * k, 10.4 * k, 2.4 * k), 1.4 * k, rgb, a);
                self.stroke(lines(&[&[(4.6, 6.0), (6.8, 8.0), (4.6, 10.0)], &[(8.4, 10.2), (11.2, 10.2)]]), 1.4 * k, rgb, a);
            }
            Icon::ChevronUp => self.stroke(lines(&[&[(4.0, 10.0), (8.0, 6.0), (12.0, 10.0)]]), 1.8 * k, rgb, a),
            Icon::ChevronDown => self.stroke(lines(&[&[(4.0, 6.0), (8.0, 10.0), (12.0, 6.0)]]), 1.8 * k, rgb, a),
            Icon::Tray => {
                self.stroke(lines(&[&[(1.8, 9.2), (4.2, 3.4), (11.8, 3.4), (14.2, 9.2), (14.2, 13.0), (1.8, 13.0), (1.8, 9.2), (5.4, 9.2), (6.4, 10.9), (9.6, 10.9), (10.6, 9.2), (14.2, 9.2)]]), 1.4 * k, rgb, a);
            }
            Icon::Done => {
                let (cx, cy) = p(8.0, 8.0);
                self.stroke(PathBuilder::from_circle(cx, cy, 6.2 * k), 1.4 * k, rgb, a);
                self.stroke(lines(&[&[(5.3, 8.2), (7.3, 10.2), (10.8, 6.1)]]), 1.4 * k, rgb, a);
            }
            Icon::Crescent => {
                self.stroke(curve((9.4, 2.2), &[
                    [(5.6, 1.4), (1.9, 4.4), (1.9, 8.2)], [(1.9, 11.7), (4.6, 14.2), (7.9, 14.2)], [(10.2, 14.2), (12.2, 13.0), (13.2, 11.1)],
                    [(9.0, 11.9), (5.7, 6.6), (9.4, 2.2)],
                ]), 1.4 * k, rgb, a);
                let (cx, cy) = p(12.4, 5.6);
                self.fill(PathBuilder::from_circle(cx, cy, 1.2 * k), rgb, a);
            }
            Icon::Stopwatch => {
                let (cx, cy) = p(8.0, 9.0);
                self.stroke(PathBuilder::from_circle(cx, cy, 5.3 * k), 1.4 * k, rgb, a);
                self.stroke(lines(&[&[(8.0, 9.0), (8.0, 6.2)], &[(6.3, 1.6), (9.7, 1.6)]]), 1.4 * k, rgb, a);
            }
            Icon::Check => self.stroke(lines(&[&[(3.0, 8.5), (6.5, 12.0), (13.0, 4.5)]]), 1.9 * k, rgb, a),
            Icon::Plus => self.stroke(lines(&[&[(8.0, 3.0), (8.0, 13.0)], &[(3.0, 8.0), (13.0, 8.0)]]), 1.8 * k, rgb, a),
            Icon::Close => self.stroke(lines(&[&[(4.0, 4.0), (12.0, 12.0)], &[(12.0, 4.0), (4.0, 12.0)]]), 1.8 * k, rgb, a),
            Icon::ChevronLeft => self.stroke(lines(&[&[(10.0, 3.5), (5.5, 8.0), (10.0, 12.5)]]), 1.8 * k, rgb, a),
            Icon::ChevronRight => self.stroke(lines(&[&[(6.0, 3.5), (10.5, 8.0), (6.0, 12.5)]]), 1.8 * k, rgb, a),
            Icon::Pin => {
                self.fill(poly(&[(4.8, 1.5), (11.2, 1.5), (10.2, 3.2), (10.2, 6.6), (12.6, 9.6), (3.4, 9.6),
                    (5.8, 6.6), (5.8, 3.2)]), rgb, a);
                self.stroke(lines(&[&[(8.0, 10.2), (8.0, 14.6)]]), 1.4 * k, rgb, a);
            }
            Icon::Gear => {
                let (cx, cy) = p(8.0, 8.0);
                self.stroke(PathBuilder::from_circle(cx, cy, 3.9 * k), 2.2 * k, rgb, a);
                let teeth: Vec<Vec<(f32, f32)>> = (0..8).map(|i| {
                    let (s, c) = (i as f32 * 45.0).to_radians().sin_cos();
                    vec![(8.0 + 5.4 * c, 8.0 + 5.4 * s), (8.0 + 6.4 * c, 8.0 + 6.4 * s)]
                }).collect();
                let teeth: Vec<&[(f32, f32)]> = teeth.iter().map(Vec::as_slice).collect();
                self.stroke(lines(&teeth), 2.0 * k, rgb, a);
            }
            Icon::Search => {
                let (cx, cy) = p(6.8, 6.8);
                self.stroke(PathBuilder::from_circle(cx, cy, 4.6 * k), 1.6 * k, rgb, a);
                self.stroke(lines(&[&[(10.3, 10.3), (14.0, 14.0)]]), 1.8 * k, rgb, a);
            }
            Icon::Camera => {
                self.fill(rounded(x + 1.2 * k, y + 3.6 * k, 9.4 * k, 8.8 * k, 2.2 * k), rgb, a);
                self.fill(poly(&[(11.4, 7.0), (14.8, 4.8), (14.8, 11.2), (11.4, 9.0)]), rgb, a);
            }
            Icon::Mic => {
                self.fill(rounded(x + 5.7 * k, y + 1.2 * k, 4.6 * k, 8.4 * k, 2.3 * k), rgb, a);
                let cup = arc_points(8.0, 7.2, 4.7, 0.0, 180.0);
                self.stroke(lines(&[&cup, &[(8.0, 12.0), (8.0, 14.6)], &[(5.6, 14.6), (10.4, 14.6)]]), 1.4 * k, rgb, a);
            }
            Icon::Lock => {
                self.fill(rounded(x + 3.0 * k, y + 7.0 * k, 10.0 * k, 7.6 * k, 1.8 * k), rgb, a);
                let mut bow = vec![(5.0, 6.9)];
                bow.extend(arc_points(8.0, 4.8, 3.0, 180.0, 360.0));
                bow.push((11.0, 6.9));
                self.stroke(lines(&[&bow]), 1.6 * k, rgb, a);
            }
            Icon::Power => {
                let ring = arc_points(8.0, 8.8, 5.4, -50.0, 230.0);
                self.stroke(lines(&[&ring, &[(8.0, 1.8), (8.0, 7.6)]]), 1.6 * k, rgb, a);
            }
            Icon::Crop => self.stroke(lines(&[
                &[(4.5, 1.2), (4.5, 11.5), (14.8, 11.5)], &[(1.2, 4.5), (11.5, 4.5), (11.5, 14.8)],
            ]), 1.5 * k, rgb, a),
            Icon::Airplane => self.fill(poly(&[
                (8.0, 1.0), (9.2, 2.6), (9.2, 6.2), (15.0, 10.0), (15.0, 11.5), (9.2, 9.6), (9.2, 12.6), (11.0, 14.0),
                (11.0, 15.0), (8.0, 14.2), (5.0, 15.0), (5.0, 14.0), (6.8, 12.6), (6.8, 9.6), (1.0, 11.5), (1.0, 10.0),
                (6.8, 6.2), (6.8, 2.6),
            ]), rgb, a),
            Icon::Moon => {
                // a disc with a smaller one, up and to the right, cut out of it
                let mut edge = arc_points(8.0, 8.0, 6.2, 13.9, 266.5);
                edge.extend(arc_points(11.0, 5.5, 5.0, 227.5, 52.9));
                self.fill(poly(&edge), rgb, a);
            }
            Icon::Phone => {
                self.stroke(rounded(x + 4.0 * k, y + 1.4 * k, 8.0 * k, 13.2 * k, 1.8 * k), 1.5 * k, rgb, a);
                self.stroke(lines(&[&[(7.2, 12.2), (8.8, 12.2)]]), 1.2 * k, rgb, a);
            }
            Icon::Pen => {
                self.fill(poly(&[(10.6, 2.4), (13.6, 5.4), (5.4, 13.6), (1.8, 14.2), (2.4, 10.6)]), rgb, a);
                self.stroke(lines(&[&[(12.4, 1.9), (14.1, 3.6)]]), 1.8 * k, rgb, a);
            }
            Icon::Star(full) => {
                let pts: Vec<(f32, f32)> = (0..10).map(|i| {
                    let (s, c) = (i as f32 * 36.0 - 90.0).to_radians().sin_cos();
                    let r = if i % 2 == 0 { 7.0 } else { 3.1 };
                    (8.0 + r * c, 8.5 + r * s)
                }).collect();
                if full { self.fill(poly(&pts), rgb, a) } else { self.stroke(poly(&pts), 1.3 * k, rgb, a) }
            }
            Icon::Stop => self.round_rect(x + 2.6 * k, y + 2.6 * k, 10.8 * k, 10.8 * k, 2.2 * k, rgb, a),
            Icon::Dropper => {
                self.fill(poly(&[(9.6, 4.6), (11.6, 2.4), (13.6, 2.4), (13.6, 4.4), (11.4, 6.4)]), rgb, a);
                self.stroke(lines(&[&[(8.0, 4.4), (11.6, 8.0)]]), 1.9 * k, rgb, a);
                self.stroke(lines(&[&[(8.9, 6.2), (3.4, 11.7), (3.0, 13.0), (4.3, 12.6), (9.8, 7.1)]]), 1.3 * k, rgb, a);
            }
            Icon::Exchange => {
                self.stroke(lines(&[&[(2.0, 5.4), (13.4, 5.4)], &[(10.2, 2.2), (13.6, 5.4)], &[(14.0, 10.6), (2.6, 10.6)], &[(5.8, 13.8), (2.4, 10.6)]]), 1.6 * k, rgb, a);
            }
            Icon::Picture => {
                self.stroke(rounded(x + 1.6 * k, y + 2.8 * k, 12.8 * k, 10.4 * k, 2.2 * k), 1.5 * k, rgb, a);
                self.circle(x + 5.4 * k, y + 6.4 * k, 1.3 * k, rgb, a);
                self.fill(poly(&[(3.0, 12.0), (6.6, 8.6), (8.4, 10.2), (10.8, 7.2), (13.4, 10.4), (13.4, 12.0)]), rgb, a);
            }
            Icon::Tape => {
                for (i, h) in [3.0, 7.0, 12.0, 8.0, 4.0].into_iter().enumerate() {
                    self.round_rect(x + (1.6 + 2.8 * i as f32) * k, y + (8.0 - h / 2.0) * k, 1.6 * k, h * k, 0.8 * k, rgb, a);
                }
            }
            Icon::Heart => self.fill(curve((8.0, 14.2), &[
                [(2.0, 9.6), (1.2, 7.0), (1.2, 5.2)], [(1.2, 3.0), (2.8, 1.8), (4.5, 1.8)],
                [(6.0, 1.8), (7.3, 2.6), (8.0, 4.0)], [(8.7, 2.6), (10.0, 1.8), (11.5, 1.8)],
                [(13.2, 1.8), (14.8, 3.0), (14.8, 5.2)], [(14.8, 7.0), (14.0, 9.6), (8.0, 14.2)],
            ]), rgb, a),
            Icon::Bell => {
                self.fill(curve((8.0, 1.4), &[
                    [(5.0, 1.4), (4.0, 4.0), (4.0, 6.5)], [(4.0, 9.5), (2.4, 10.4), (2.4, 11.8)],
                    [(6.0, 11.8), (10.0, 11.8), (13.6, 11.8)], [(13.6, 10.4), (12.0, 9.5), (12.0, 6.5)],
                    [(12.0, 4.0), (11.0, 1.4), (8.0, 1.4)],
                ]), rgb, a);
                self.stroke(lines(&[&arc_points(8.0, 12.9, 1.5, 20.0, 160.0)]), 1.3 * k, rgb, a);
            }
            Icon::Sliders => {
                self.stroke(lines(&[
                    &[(1.8, 4.0), (7.6, 4.0)], &[(12.4, 4.0), (14.2, 4.0)], &[(1.8, 12.0), (3.6, 12.0)],
                    &[(8.4, 12.0), (14.2, 12.0)],
                ]), 1.5 * k, rgb, a);
                for (px, py) in [(10.0, 4.0), (6.0, 12.0)] {
                    let (cx, cy) = p(px, py);
                    self.stroke(PathBuilder::from_circle(cx, cy, 1.9 * k), 1.5 * k, rgb, a);
                }
            }
            Icon::Expand => self.stroke(lines(&[
                &[(9.6, 2.4), (13.6, 2.4), (13.6, 6.4)], &[(13.6, 2.4), (9.4, 6.6)],
                &[(6.4, 13.6), (2.4, 13.6), (2.4, 9.6)], &[(2.4, 13.6), (6.6, 9.4)],
            ]), 1.5 * k, rgb, a),
            Icon::Translate => self.stroke(lines(&[
                &[(1.4, 3.6), (8.6, 3.6)], &[(5.0, 1.6), (5.0, 3.6)], &[(7.0, 3.6), (5.4, 6.8), (1.8, 9.6)],
                &[(3.0, 3.6), (4.6, 6.8), (6.8, 8.6)], &[(8.0, 14.4), (11.2, 6.8), (14.4, 14.4)], &[(9.2, 11.9), (13.2, 11.9)],
            ]), 1.3 * k, rgb, a),
            Icon::Location => {
                self.stroke(curve((8.0, 14.6), &[
                    [(4.2, 10.6), (3.2, 8.6), (3.2, 6.3)], [(3.2, 3.6), (5.3, 1.5), (8.0, 1.5)],
                    [(10.7, 1.5), (12.8, 3.6), (12.8, 6.3)], [(12.8, 8.6), (11.8, 10.6), (8.0, 14.6)],
                ]), 1.5 * k, rgb, a);
                let (cx, cy) = p(8.0, 6.3);
                self.fill(PathBuilder::from_circle(cx, cy, 1.8 * k), rgb, a);
            }
            Icon::Cloud => self.fill(cloud(0.8), rgb, a),
            Icon::Rain => {
                self.fill(cloud(-1.8), rgb, a);
                self.stroke(lines(&[
                    &[(5.2, 11.8), (4.4, 14.2)], &[(8.4, 11.8), (7.6, 14.2)], &[(11.6, 11.8), (10.8, 14.2)],
                ]), 1.3 * k, rgb, a);
            }
            Icon::Snow => {
                self.fill(cloud(-1.8), rgb, a);
                for (px, py) in [(4.8, 12.2), (8.2, 14.0), (11.6, 12.2)] {
                    let (cx, cy) = p(px, py);
                    self.fill(PathBuilder::from_circle(cx, cy, 0.95 * k), rgb, a);
                }
            }
            Icon::Storm => {
                self.fill(cloud(-1.8), rgb, a);
                self.stroke(lines(&[&[(8.8, 11.2), (6.8, 13.2), (9.2, 13.2), (7.2, 15.2)]]), 1.2 * k, rgb, a);
            }
            Icon::Fog => self.stroke(lines(&[
                &[(3.6, 3.8), (12.4, 3.8)], &[(1.6, 6.8), (11.0, 6.8)], &[(4.8, 9.8), (14.4, 9.8)], &[(3.0, 12.8), (11.6, 12.8)],
            ]), 1.5 * k, rgb, a),
        }
    }
}

/// Points along a circle, angles in degrees (0 is right, growing clockwise on screen).
fn arc_points(cx: f32, cy: f32, r: f32, from: f32, to: f32) -> Vec<(f32, f32)> {
    let n = ((to - from).abs() / 4.0).ceil().max(1.0) as usize;
    (0..=n).map(|i| {
        let (s, c) = (from + (to - from) * i as f32 / n as f32).to_radians().sin_cos();
        (cx + r * c, cy + r * s)
    }).collect()
}

fn polyline_path(pts: &[(f32, f32)]) -> Option<Path> {
    let mut pb = PathBuilder::new();
    for (i, &(x, y)) in pts.iter().enumerate() {
        if i == 0 { pb.move_to(x, y) } else { pb.line_to(x, y) }
    }
    pb.finish()
}

/// What is seen through glass: pictures without anything see-through, and the pixel of the window
/// where their corner is.
#[derive(Clone, Copy)]
pub struct Through<'a> {
    pub sheet: &'a Sheet,
    pub at: (i32, i32),
    /// How much of it is seen, at the top and at the bottom; the rest is the notch's own colour.
    pub much: (f32, f32),
    /// Another one that takes its place, just as large, and how far that has come (0 to 1).
    pub next: Option<(&'a Sheet, f32)>,
}

impl Through<'_> {
    /// Beyond its edges it goes on in the colours it has there.
    fn row<'b>(&self, of: &'b Pixmap, y: i32) -> &'b [u8] {
        let (w, h) = (of.width() as usize, of.height() as i32);
        let y = (y - self.at.1).clamp(0, h - 1) as usize;
        &of.data()[y * w * 4..(y + 1) * w * 4]
    }

    /// What is seen through its middle, and what its edge bends.
    fn rows<'b>(&self, of: &'b Sheet, y: i32) -> (&'b [u8], Option<&'b [u8]>) {
        (self.row(&of.soft, y), of.sharp.as_ref().map(|s| self.row(s, y)))
    }

    fn column(&self, x: i32) -> usize {
        (x - self.at.0).clamp(0, self.sheet.soft.width() as i32 - 1) as usize * 4
    }
}

/// What is behind a piece of glass, for what lies on it.
#[derive(Clone)]
pub struct Back {
    pub sheet: std::sync::Arc<Sheet>,
    /// The pixel of the window where the picture's corner is.
    pub at: (i32, i32),
    /// The glass's own colour, and how much of what is behind it is seen.
    pub own: Rgb,
    pub much: f32,
}

/// How the light lies on the edge of glass that faces this way (outwards, one long): it comes from the upper
/// left, and goes out again at the lower right.
fn glint(nx: f32, ny: f32) -> f32 {
    let k = -(nx * 0.55 + ny * 0.835);
    0.22 + if k > 0.0 { 0.78 * k * k } else { 0.60 * k * k }
}

/// How the opened notch looks: colours from top to bottom, the thin light edge on the sides
/// and bottom, and how much there is of the shadow and of all of it.
#[derive(Clone, Copy)]
pub struct NotchLook<'a> {
    /// Only glass has it. Its edge catches the light, most of all in the corners.
    pub glass: Option<Through<'a>>,
    pub top: Rgb,
    pub bottom: Rgb,
    pub edge: Rgb,
    pub edge_a: f32,
    pub shadow: f32,
    pub a: f32,
}

/// What to draw of the notch.
#[derive(Clone, Copy, PartialEq)]
pub enum NotchPart {
    /// All of it, over what is there.
    All,
    /// The area well inside the edge: `Rim` follows, after the page.
    Inside,
    /// The edge and the shadow, removing everything else outside: for a page that is larger
    /// than the notch while that grows.
    Rim,
}

/// The soft shadow: how much larger each layer is (points; 1.6 times that below), how dark.
const SHADOW: [(f32, f32); 2] = [(6.0, 0.05), (3.0, 0.08)];
/// The shadow reaches this far (points) beyond the sides and the bottom.
pub const SHADOW_REACH: (f32, f32) = (7.0, 11.0);

/// The light in glass reaches this far in from its edge (points), and is so strong there.
const GLOW: (f32, f32) = (6.0, 0.09);

/// Liquid glass is thick, and round at its edge: so far in from there (points) it bends what is
/// behind it, by up to so much.
const LENS: (f32, f32) = (14.0, 22.0);
/// The same of a tile, a button or a sign that lies on glass.
const TILE_LENS: (f32, f32) = (9.0, 16.0);
/// Inside its edge a piece of glass is a little darker (so far in, so much): that makes it look thick.
const THICK: (f32, f32) = (3.5, 0.26);
/// The light under the pointer reaches this far (points).
const SPOT: f32 = 80.0;
/// The light inside a tile of glass reaches this far in from its edge (points), and is so strong there,
/// of what the edge itself has.
const TILE_GLOW: (f32, f32) = (6.0, 0.24);
/// Red, green and blue are not bent alike.
const PRISM: [f32; 3] = [0.92, 1.0, 1.08];

/// How thick glass is: `LENS`, `TILE_LENS` and `PRISM` of its look. That of the light one is thicker: there it is
/// the edge that tells it from what is behind.
struct Thick {
    lens: (f32, f32),
    tile: (f32, f32),
    prism: [f32; 3],
}
const DARK_GLASS: Thick = Thick { lens: LENS, tile: TILE_LENS, prism: PRISM };
const LIGHT_GLASS: Thick = Thick { lens: (24.0, 46.0), tile: (7.0, 9.0), prism: [0.93, 1.0, 1.07] };

fn thick(s: &Sheet) -> &'static Thick {
    if s.light { &LIGHT_GLASS } else { &DARK_GLASS }
}

/// The edge of light glass, `d` pixels outside of it (inside: less than 0), that faces (nx, ny): one thin line of
/// light, brightest where the light comes from and where it leaves, with hardly a shade at its outside, so that it is
/// seen on white, too; and a breath of light inside. (A wider edge looks like a pressed button.) `c`: 0 to 255.
fn lit_edge(c: &mut [f32], d: f32, (nx, ny): (f32, f32), s: f32, deep: f32) {
    let k = -(nx * 0.62 + ny * 0.78);
    let (from, out) = (k.max(0.0), (-k).max(0.0));
    let shade = (1.0 - d.abs() / (0.9 * s)).clamp(0.0, 1.0) * (0.05 + 0.09 * out);
    let edge = (1.0 + d / deep).clamp(0.0, 1.0);
    let glow = edge * edge * edge * (0.08 * from + 0.05 * out);
    let line = (1.0 - (d + 0.8 * s).abs() / (0.65 * s)).clamp(0.0, 1.0) * (0.30 + 0.65 * from.powf(1.4) + 0.40 * out.powf(1.8)).min(1.0);
    for c in c {
        let v = *c * (1.0 - shade) + 255.0 * glow;
        *c = (v + (255.0 - v) * line).min(255.0);
    }
}

/// How the edge bends what is seen at a pixel: how much of that there is, and for each colour from
/// how many pixels further on it comes.
struct Bend {
    much: f32,
    from: [(i32, i32); 3],
}

/// The glass's own colour in a row (0 to 1), as much as there is of it, and how much is seen through it.
struct Own {
    rgb: [f32; 3],
    see: f32,
}

impl Own {
    fn mixed(&self, seen: [u8; 3]) -> [f32; 3] {
        std::array::from_fn(|i| self.rgb[i] + seen[i] as f32 / 255.0 * self.see)
    }
}

/// One column at a side of the notch, where that is straight: from row to row only the colour in it differs.
struct Column {
    /// What it is with a black colour, and how much of the colour comes to that.
    dark: [f32; 4],
    of: [f32; 3],
    /// Where in a line what is seen there is, and where each colour of what is bent; and how much of that.
    at: usize,
    from: [usize; 3],
    bent: f32,
}

impl Column {
    /// What is seen through it, in a row of this glass (rounded as `Notch::seen` does it: it is to be the same).
    fn seen(&self, soft: &[u8], sharp: Option<&[u8]>) -> [u8; 3] {
        let c = &soft[self.at..self.at + 3];
        let Some(sharp) = sharp.filter(|_| self.bent > 0.0) else { return [c[0], c[1], c[2]] };
        std::array::from_fn(|i| (c[i] as f32 + (sharp[self.from[i]] as f32 - c[i] as f32) * self.bent + 0.5) as u8)
    }
}

/// The columns at both sides: from pixel `left` to `until`, and from `again` on.
struct Sides {
    all: Vec<Column>,
    left: usize,
    until: usize,
    again: usize,
    /// In these rows (middle of a pixel) they can be used.
    rows: std::ops::Range<f32>,
}

impl Sides {
    fn of(n: &Notch, g: &Through, left: usize, right: usize) -> Option<Sides> {
        let edge = n.lens().max(GLOW.0 * n.s) + 2.0;
        // (as far from the upper and lower edge as these reach in)
        let upper = if n.top_r > 0.0 { n.top_r.max(edge) + 1.0 } else { 1.0 };
        let rows = n.y0 + upper..n.y1 - n.r.max(edge) - 1.0;
        let (until, again) = (((n.x0 + edge).ceil().max(0.0) as usize).clamp(left, right), ((n.x1 - edge).floor().max(0.0) as usize).clamp(left, right));
        // (it is worth it for more than a few)
        if rows.end - rows.start < 8.0 || until >= again {
            return None;
        }
        let py = (rows.start + rows.end) / 2.0;
        let all = (left..until).chain(again..right).map(|px| {
            let (x, mid) = (px as i32, px as f32 + 0.5);
            let dark = n.lit(mid, py, [0.0; 3]);
            // (half: more than white is white, and would tell too little)
            let grey = n.lit(mid, py, [0.5; 3]);
            let bend = n.bend(mid, py).filter(|_| g.sheet.sharp.is_some());
            Column {
                dark, of: std::array::from_fn(|i| 2.0 * (grey[i] - dark[i])), at: g.column(x),
                from: std::array::from_fn(|i| g.column(x + bend.as_ref().map_or(0, |b| b.from[i].0)) + i),
                bent: bend.map_or(0.0, |b| b.much),
            }
        }).collect();
        Some(Sides { all, left, until, again, rows })
    }

    fn column(&self, px: usize) -> Option<&Column> {
        if px < self.until { self.all.get(px.checked_sub(self.left)?) } else { self.all.get(px.checked_sub(self.again)? + self.until - self.left) }
    }
}

/// The notch in pixels.
struct Notch<'a> {
    x0: f32,
    x1: f32,
    y0: f32,
    y1: f32,
    top_r: f32,
    r: f32,
    s: f32, // pixels in a point
    look: NotchLook<'a>,
}

impl Notch<'_> {
    /// How far (px, py) is outside the shape grown by `i` (1.6 times that below); negative
    /// inside. `open`: there is no upper edge.
    fn distance(&self, px: f32, py: f32, i: f32, open: bool) -> f32 {
        let upper = !open && py < (self.y0 + self.y1) / 2.0;
        let r = if upper { self.top_r } else { self.r } + i;
        let qx = (self.x0 - i + r - px).max(px - (self.x1 + i - r));
        let qy = if upper { self.y0 + r - py } else { py - (self.y1 + 1.6 * i - r) };
        if qx > 0.0 && qy > 0.0 { (qx * qx + qy * qy).sqrt() - r } else { qx.max(qy) - r }
    }

    /// The colour (premultiplied, 0 to 1) at the middle of a pixel.
    fn at(&self, px: f32, py: f32) -> [f32; 4] {
        let seen = self.look.glass.as_ref().map_or([0; 3], |g| self.seen(g, px, py));
        self.over(px, py, seen)
    }

    /// What is seen through it at the middle of a pixel.
    fn seen(&self, g: &Through, px: f32, py: f32) -> [u8; 3] {
        if let Some((sheet, k)) = g.next {
            let (a, b) = (self.seen(&Through { next: None, ..*g }, px, py), self.seen(&Through { next: None, sheet, ..*g }, px, py));
            return std::array::from_fn(|i| (a[i] as f32 + (b[i] as f32 - a[i] as f32) * k + 0.5) as u8);
        }
        let (x, y) = (px.floor() as i32, py.floor() as i32);
        let c = &g.row(&g.sheet.soft, y)[g.column(x)..];
        let soft = [c[0], c[1], c[2]];
        let (Some(b), Some(sharp)) = (self.bend(px, py), &g.sheet.sharp) else { return soft };
        std::array::from_fn(|i| {
            let bent = g.row(sharp, y + b.from[i].1)[g.column(x + b.from[i].0) + i];
            (soft[i] as f32 + (bent as f32 - soft[i] as f32) * b.much + 0.5) as u8
        })
    }

    fn glass(&self) -> &'static Thick {
        self.look.glass.as_ref().map_or(&DARK_GLASS, |g| thick(g.sheet))
    }

    /// How deep its round edge goes, in pixels.
    fn lens(&self) -> f32 {
        let r = if self.top_r > 0.0 { self.r.min(self.top_r) } else { self.r };
        (self.glass().lens.0 * self.s).min(r)
    }

    /// None: it is flat there, or outside.
    fn bend(&self, px: f32, py: f32) -> Option<Bend> {
        let deep = self.lens();
        // (hanging from the screen's edge it has none there)
        let open = self.top_r <= 0.0;
        let k = 1.0 + self.distance(px, py, 0.0, open) / deep.max(1.0);
        if k <= 0.0 {
            return None;
        }
        let k = k.min(1.0);
        let upper = !open && py < (self.y0 + self.y1) / 2.0;
        let r = if upper { self.top_r } else { self.r };
        let left = px < (self.x0 + self.x1) / 2.0;
        let qx = if left { self.x0 + r - px } else { px - (self.x1 - r) };
        let qy = if upper { self.y0 + r - py } else { py - (self.y1 - r) };
        // which way is out
        let (nx, ny) = if qx > 0.0 && qy > 0.0 {
            let far = (qx * qx + qy * qy).sqrt();
            (qx / far, qy / far)
        } else if qx > qy { (1.0, 0.0) } else { (0.0, 1.0) };
        let (nx, ny) = (if left { -nx } else { nx }, if upper { -ny } else { ny });
        // (as light goes through a round edge: hardly bent where it begins, most of all at the rim)
        let g = self.glass();
        let by = g.lens.1 * self.s * (deep / (g.lens.0 * self.s)) * k * k;
        let much = (k * 2.5).min(1.0);
        Some(Bend { much: much * much * (3.0 - 2.0 * much), from: g.prism.map(|p| ((-nx * by * p).round() as i32, (-ny * by * p).round() as i32)) })
    }

    /// So far from both sides what is seen through it changes only with the row.
    fn straight(&self, py: f32) -> f32 {
        let corner = py > self.y1 - self.r || (self.top_r > 0.0 && py < self.y0 + self.top_r);
        if corner { self.r.max(self.top_r).max(self.lens()) + 1.0 } else { self.lens() + 1.0 }
    }

    /// What is seen through it from pixel `a` to `b` of a row, all of them `straight`.
    fn row<'b>(&self, g: &Through<'b>, y: i32, a: usize, b: usize, room: &'b mut Vec<u8>) -> &'b [u8] {
        if let Some((sheet, k)) = g.next {
            let (mut one, mut two) = (Vec::new(), Vec::new());
            let one = self.row(&Through { next: None, ..*g }, y, a, b, &mut one);
            let two = self.row(&Through { next: None, sheet, ..*g }, y, a, b, &mut two);
            let k = (k.clamp(0.0, 1.0) * 256.0) as u16;
            room.resize(one.len(), 0);
            // (in 16 bits many are done at once: 255 times 256 just fits)
            for ((to, a), b) in room.iter_mut().zip(one).zip(two) {
                *to = ((*a as u16 * (256 - k) + *b as u16 * k + 128) >> 8) as u8;
            }
            return room;
        }
        let (first, wide) = (a as i32 - g.at.0, g.sheet.soft.width() as i32);
        let inside = first >= 0 && first + (b - a) as i32 <= wide;
        let soft = g.row(&g.sheet.soft, y);
        let bend = self.bend((a + b) as f32 / 2.0, y as f32 + 0.5);
        let (Some(bend), Some(sharp)) = (bend, &g.sheet.sharp) else {
            if inside {
                return &soft[first as usize * 4..][..(b - a) * 4];
            }
            room.clear();
            (a..b).for_each(|px| room.extend_from_slice(&soft[g.column(px as i32)..][..4]));
            return room;
        };
        room.clear();
        let from: [&[u8]; 3] = std::array::from_fn(|i| g.row(sharp, y + bend.from[i].1));
        let k = (bend.much * 256.0) as i32;
        for px in a..b {
            let at = g.column(px as i32);
            let one = |i: usize| (soft[at + i] as i32 + (((from[i][at + i] as i32 - soft[at + i] as i32) * k + 128) >> 8)) as u8;
            room.extend_from_slice(&[one(0), one(1), one(2), 255]);
        }
        room
    }

    /// The same, if this is seen through it there.
    fn over(&self, px: f32, py: f32, seen: [u8; 3]) -> [f32; 4] {
        self.lit(px, py, self.own(py).mixed(seen))
    }

    /// What there is of its own colour in a row, and how much is seen through it.
    fn own(&self, py: f32) -> Own {
        let l = &self.look;
        let t = ((py - self.y0) / (self.y1 - self.y0).max(1.0)).clamp(0.0, 1.0);
        let mix = |a: f32, b: f32| (a + (b - a) * t).clamp(0.0, 1.0);
        let see = l.glass.as_ref().map_or(0.0, |g| mix(g.much.0, g.much.1));
        Own { rgb: [mix(l.top.0, l.bottom.0), mix(l.top.1, l.bottom.1), mix(l.top.2, l.bottom.2)].map(|v| v * (1.0 - see)), see }
    }

    /// With the shadow and the light on its edge, if it has this colour there.
    fn lit(&self, px: f32, py: f32, colour: [f32; 3]) -> [f32; 4] {
        let l = &self.look;
        let cover = |d: f32| (0.5 - d).clamp(0.0, 1.0);
        let mut c = [0.0f32; 4];
        let mut over = |rgb: Rgb, a: f32| {
            for (c, v) in c.iter_mut().zip([rgb.0, rgb.1, rgb.2, 1.0]) {
                *c = v * a + *c * (1.0 - a);
            }
        };
        let d = self.distance(px, py, 0.0, false);
        if d > SHADOW_REACH.1 * self.s {
            return c;
        }
        let body = cover(d) * l.a;
        if body < 1.0 && l.shadow > 0.0 && l.glass.as_ref().is_some_and(|g| g.sheet.light) {
            // (light glass lies on bright things: a shadow in steps would be seen as lines there)
            let far = (1.0 - self.distance(px, py, 0.0, true).max(0.0) / (SHADOW_REACH.0 * self.s)).clamp(0.0, 1.0);
            over(BLACK, 0.17 * far * far * l.shadow * l.a);
        } else if body < 1.0 && l.shadow > 0.0 {
            for (i, a) in SHADOW {
                over(BLACK, cover(self.distance(px, py, i * self.s, true)) * a * l.shadow * l.a);
            }
        }
        over((colour[0], colour[1], colour[2]), body);
        if let Some(g) = &l.glass {
            // (hanging from the screen's edge it has none there)
            let d = self.distance(px, py, 0.0, self.top_r <= 0.0);
            if g.sheet.light && body > 0.0 {
                let mut v = [c[0], c[1], c[2]].map(|v| v / c[3].max(0.001) * 255.0);
                // (no further in: there the page begins)
                lit_edge(&mut v, d, self.faces(px, py), self.s, GLOW.0 * self.s);
                (0..3).for_each(|i| c[i] += (v[i] / 255.0 * c[3] - c[i]) * body.min(1.0));
                return c;
            }
            let soft = (1.0 + d / (GLOW.0 * self.s)).clamp(0.0, 1.0);
            over(l.edge, soft * soft * GLOW.1 * body);
            let half = self.s * 0.45;
            over(l.edge, cover((d + half).abs() - half) * (l.edge_a * self.light(px, py)).min(1.0) * body);
            return c;
        }
        if py > self.y0 + self.top_r {
            // one point wide, just inside
            let half = self.s / 2.0;
            over(l.edge, cover((self.distance(px, py, 0.0, true) + half).abs() - half) * l.edge_a * l.a);
        }
        c
    }

    /// Which way the edge near there looks (one long).
    fn faces(&self, px: f32, py: f32) -> (f32, f32) {
        let upper = self.top_r > 0.0 && py < (self.y0 + self.y1) / 2.0;
        let r = if upper { self.top_r } else { self.r };
        let left = px < (self.x0 + self.x1) / 2.0;
        let qx = if left { self.x0 + r - px } else { px - (self.x1 - r) };
        let qy = if upper { self.y0 + r - py } else { py - (self.y1 - r) };
        let (nx, ny) = if qx > 0.0 && qy > 0.0 {
            let far = (qx * qx + qy * qy).sqrt();
            (qx / far, qy / far)
        } else if qx > qy { (1.0, 0.0) } else { (0.0, 1.0) };
        (if left { -nx } else { nx }, if upper { -ny } else { ny })
    }

    /// How the light lies on its edge.
    fn light(&self, px: f32, py: f32) -> f32 {
        let upper = self.top_r > 0.0 && py < (self.y0 + self.y1) / 2.0;
        let r = if upper { self.top_r } else { self.r };
        let left = px < (self.x0 + self.x1) / 2.0;
        let qx = if left { self.x0 + r - px } else { px - (self.x1 - r) };
        let qy = if upper { self.y0 + r - py } else { py - (self.y1 - r) };
        let (nx, ny) = if qx > 0.0 && qy > 0.0 {
            let far = (qx * qx + qy * qy).sqrt();
            (qx / far, qy / far)
        } else if qx > qy { (1.0, 0.0) } else { (0.0, 1.0) };
        1.6 * glint(if left { -nx } else { nx }, if upper { -ny } else { ny })
    }

    /// In the row at `py`: how far from both sides the colour stops changing, and whether
    /// that is well inside the notch, where a page draws.
    fn calm(&self, py: f32) -> (f32, bool) {
        let rim = 1.0 + if self.look.glass.is_some() { GLOW.0 * self.s } else { self.s }; // the edge line and the soft border
        let widest = (self.r.max(self.top_r) + 1.0, false);
        if py < self.y0 + if self.look.glass.is_some() && self.top_r > 0.0 { rim } else { 1.0 } || py > self.y1 - rim {
            return widest;
        }
        let side = |r: f32, into: f32| {
            // `into`: how far into the corner this row is
            let inner = r - rim;
            if into <= 0.0 {
                Some(rim)
            } else if into >= inner {
                None
            } else {
                Some(r - (inner * inner - into * into).sqrt())
            }
        };
        match (side(self.top_r, self.y0 + self.top_r - py), side(self.r, py - (self.y1 - self.r))) {
            (Some(a), Some(b)) => (a.max(b) + 1.0, true),
            _ => widest,
        }
    }
}

/// Shapes for the pages of the opened notch.
impl Painter<'_> {
    /// Part of a ring. Degrees from 12 o'clock, clockwise; 360 or more is a full ring.
    #[allow(clippy::too_many_arguments)]
    pub fn arc(&mut self, cx: f32, cy: f32, r: f32, start: f32, sweep: f32, width: f32, rgb: Rgb, a: f32) {
        if sweep.abs() >= 360.0 {
            self.stroke(PathBuilder::from_circle(cx, cy, r), width, rgb, a);
        } else if sweep != 0.0 {
            self.polyline(&arc_points(cx, cy, r, start - 90.0, start - 90.0 + sweep), width, rgb, a);
        }
    }

    /// A line through the points, with round ends and corners.
    pub fn polyline(&mut self, pts: &[(f32, f32)], width: f32, rgb: Rgb, a: f32) {
        self.stroke(polyline_path(pts), width, rgb, a);
    }

    /// The line that goes from `from` to `to` at the height `y` tells for each place (points), with round
    /// ends. It looks like a `polyline`, but only the pixels along it are worked out, one column after
    /// the other: a quarter of the time, for what moves all the time.
    pub fn wavy(&mut self, from: f32, to: f32, width: f32, rgb: Rgb, a: f32, y: impl Fn(f32) -> f32) {
        if !self.clips.is_empty() || self.pose.is_some() {
            let n = ((to - from) / 1.5).ceil().max(1.0);
            let pts: Vec<(f32, f32)> = (0..=n as usize).map(|i| from + (to - from) * i as f32 / n).map(|x| (x, y(x))).collect();
            return self.polyline(&pts, width, rgb, a);
        }
        let (s, (ox, oy)) = (self.scale, self.origin);
        let half = width * s / 2.0;
        let (x0, x1) = (from * s - ox as f32, to * s - ox as f32);
        let (pw, ph) = (self.pm.width() as usize, self.pm.height() as usize);
        let inside = |v: f32, most: usize| (v.max(0.0) as usize).min(most);
        let first = inside((x0 - half - 1.0).floor(), pw);
        let columns = first..inside((x1 + half + 1.0).ceil(), pw).max(first);
        // the line's height at the middle of each column, and of some more at both ends
        const MORE: usize = 3;
        let place = |x: f32| x.clamp(x0, x1.max(x0));
        let line: Vec<f32> = (0..columns.len() + 2 * MORE)
            .map(|i| place((columns.start + i) as f32 + 0.5 - MORE as f32))
            .map(|x| y((x + ox as f32) / s) * s - oy as f32)
            .collect();
        let color = [rgb.0, rgb.1, rgb.2, 1.0].map(|v| v * 255.0);
        let data = self.pm.data_mut();
        for (i, px) in columns.enumerate() {
            let (x, i) = (px as f32 + 0.5, i + MORE);
            let steep = (line[i + 1] - line[i - 1]) / 2.0;
            let long = 1.0 + steep * steep;
            let far = (half + 1.0) * long.sqrt();
            for py in inside((line[i] - far).floor(), ph)..inside((line[i] + far).ceil(), ph) {
                // the nearest place on the line is a little to the side where it is steep, and at its ends
                let y = py as f32 + 0.5;
                let near = place(x + (y - line[i]) * steep / long);
                let at = (near - x + i as f32).clamp(0.0, (line.len() - 2) as f32);
                let (left, part) = (at as usize, at.fract());
                let there = line[left] + (line[left + 1] - line[left]) * part;
                let cover = (half + 0.5 - (near - x).hypot(there - y)).clamp(0.0, 1.0) * a;
                if cover > 0.0 {
                    let to = &mut data[(py * pw + px) * 4..][..4];
                    for (d, c) in to.iter_mut().zip(color) {
                        *d = (c * cover + *d as f32 * (1.0 - cover) + 0.5) as u8;
                    }
                }
            }
        }
    }

    /// Whether anything in this rectangle (points) would be on the part being painted.
    pub fn shows(&self, x: f32, y: f32, w: f32, h: f32) -> bool {
        let on = |from: f32, long: f32, start: i32, size: u32| (from + long) * self.scale > start as f32 && from * self.scale < (start + size as i32) as f32;
        on(x, w, self.origin.0, self.pm.width()) && on(y, h, self.origin.1, self.pm.height())
    }

    /// A filled shape with these corners.
    pub fn polygon(&mut self, pts: &[(f32, f32)], rgb: Rgb, a: f32) {
        self.fill(polyline_path(pts), rgb, a);
    }

    /// The edge of a rounded rectangle.
    #[allow(clippy::too_many_arguments)]
    pub fn frame(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, width: f32, rgb: Rgb, a: f32) {
        self.stroke(rounded(x, y, w, h, r), width, rgb, a);
    }

    /// The same for a line of about a pixel round something large: only the pixels along the edge are
    /// looked at, so it takes a fraction of the time.
    #[allow(clippy::too_many_arguments)]
    pub fn hairline(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, width: f32, rgb: Rgb, a: f32) {
        if !self.clips.is_empty() {
            return self.frame(x, y, w, h, r, width, rgb, a);
        }
        let s = self.scale;
        let (x0, y0) = (x * s - self.origin.0 as f32, y * s - self.origin.1 as f32);
        let (w, h, half) = (w * s, h * s, width * s / 2.0);
        let r = (r * s).min(w / 2.0).min(h / 2.0).max(0.0);
        let (pw, ph) = (self.pm.width() as i32, self.pm.height() as i32);
        let reach = half + 1.0;
        let (left, right) = (((x0 - reach).floor() as i32).clamp(0, pw), ((x0 + w + reach).ceil() as i32).clamp(0, pw));
        let data = self.pm.data_mut();
        for py in ((y0 - reach).floor() as i32).max(0)..((y0 + h + reach).ceil() as i32).min(ph) {
            let qy = (py as f32 + 0.5 - y0 - h / 2.0).abs() - h / 2.0 + r;
            // (in the rows between the corners only their ends; above and below them all of it)
            let deep = if qy <= 0.0 { reach } else { r + reach };
            let middle = qy - r > -reach;
            let (from, to) = if middle { (right, right) } else { (((x0 + deep).ceil() as i32).clamp(left, right), ((x0 + w - deep).floor() as i32).clamp(left, right)) };
            let row = &mut data[(py * pw) as usize * 4..((py + 1) * pw) as usize * 4];
            for px in (left..from).chain(to.max(from)..right) {
                let qx = (px as f32 + 0.5 - x0 - w / 2.0).abs() - w / 2.0 + r;
                let d = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - r;
                let k = (half + 0.5 - d.abs()).clamp(0.0, 1.0).min(2.0 * half) * a;
                if k <= 0.0 {
                    continue;
                }
                for (p, c) in row[px as usize * 4..px as usize * 4 + 4].iter_mut().zip([rgb.0, rgb.1, rgb.2, 1.0]) {
                    *p = (*p as f32 * (1.0 - k) + c * k * 255.0 + 0.5) as u8;
                }
            }
        }
    }

    /// Water in a round glass, filled up to `level` (0 to 1); `phase` (0 to 1) moves the wave.
    #[allow(clippy::too_many_arguments)]
    pub fn wave(&mut self, cx: f32, cy: f32, r: f32, level: f32, phase: f32, rgb: Rgb, a: f32) {
        const N: i32 = 40;
        let at = |i: i32| {
            let dx = r * (2.0 * i as f32 / N as f32 - 1.0);
            (dx, (r * r - dx * dx).max(0.0).sqrt())
        };
        let mut pb = PathBuilder::new();
        for i in 0..=N {
            let (dx, half) = at(i);
            let y = r * (1.0 - 2.0 * level) + 0.055 * r * ((dx / r * 0.8 + phase) * std::f32::consts::TAU).sin();
            let y = y.clamp(-half, half);
            if i == 0 { pb.move_to(cx + dx, cy + y) } else { pb.line_to(cx + dx, cy + y) }
        }
        for i in (0..=N).rev() {
            let (dx, half) = at(i);
            pb.line_to(cx + dx, cy + half);
        }
        pb.close();
        self.fill(pb.finish(), rgb, a);
    }

    fn fill_gradient(&mut self, path: Option<Path>, y: f32, h: f32, top: Rgb, bottom: Rgb, a: f32) {
        let Some(path) = path else { return };
        let stop = |at: f32, c: Rgb| {
            let u = |v: f32| v.clamp(0.0, 1.0);
            GradientStop::new(at, tiny_skia::Color::from_rgba(u(c.0), u(c.1), u(c.2), u(a)).expect("in range"))
        };
        let shader = LinearGradient::new(
            Point::from_xy(0.0, y), Point::from_xy(0.0, y + h),
            vec![stop(0.0, top), stop(1.0, bottom)], SpreadMode::Pad, Transform::identity(),
        );
        match shader {
            Some(shader) => {
                let p = Paint { shader, anti_alias: true, ..Paint::default() };
                let t = self.ts();
                self.pm.fill_path(&path, &p, FillRule::Winding, t, self.clips.last());
            }
            None => self.fill(Some(path), top, a), // no height: nothing to blend over
        }
    }

    /// A hairline of light along the inside of a plate's edge, a little brighter towards the upper
    /// left, as on the edge of a glass.
    #[allow(clippy::too_many_arguments)]
    pub fn rim(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, rgb: Rgb, a: f32) {
        let half = 0.4;
        let Some(path) = rounded(x + half, y + half, w - 2.0 * half, h - 2.0 * half, r - half) else { return };
        let stop = |at: f32, k: f32| GradientStop::new(at, tiny_skia::Color::from_rgba(rgb.0, rgb.1, rgb.2, (a * k).clamp(0.0, 1.0)).expect("in range"));
        let shader = LinearGradient::new(Point::from_xy(x, y), Point::from_xy(x + w * 0.4, y + h), vec![stop(0.0, 1.0), stop(0.5, 0.45), stop(1.0, 0.6)], SpreadMode::Pad, Transform::identity());
        if let Some(shader) = shader {
            let t = self.ts();
            self.pm.stroke_path(&path, &Paint { shader, anti_alias: true, ..Paint::default() }, &Stroke { width: 2.0 * half, ..Stroke::default() }, t, self.clips.last());
        }
    }

    /// A piece of glass on glass: its edge bends what is behind and catches the light, and there is a veil in it,
    /// stronger towards the top. `line`: how strong the light on its edge is. `spot`: a light in it, where and
    /// how strong. `a`: how much there is of all of it.
    #[allow(clippy::too_many_arguments)]
    pub fn sheen(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, veil: (f32, f32), edge: Rgb, line: f32, spot: Option<(f32, f32, f32)>, a: f32) {
        if self.pose.is_some() {
            // (turned: without its edge)
            self.round_rect(x, y, w, h, r, WHITE, (veil.0 + veil.1) / 2.0);
            return self.frame(x + 0.4, y + 0.4, w - 0.8, h - 0.8, (r - 0.4).max(0.0), 0.8, edge, line * 0.5);
        }
        let s = self.scale;
        let (x0, y0) = (x * s - self.origin.0 as f32, y * s - self.origin.1 as f32);
        let (w, h, half) = (w * s, h * s, 0.4 * s);
        if w <= 0.0 || h <= 0.0 || a <= 0.0 {
            return;
        }
        let r = (r * s).min(w / 2.0).min(h / 2.0).max(0.0);
        let (pw, ph) = (self.pm.width() as i32, self.pm.height() as i32);
        let (left, right) = ((x0.floor() as i32).clamp(0, pw), ((x0 + w).ceil() as i32).clamp(0, pw));
        // (a small one bends less)
        let of = self.behind.as_ref().map_or(&DARK_GLASS, |b| thick(&b.sheet));
        let light_look = self.behind.as_ref().is_some_and(|b| b.sheet.light) && line > 0.0;
        let deep = (of.tile.0 * s).min(w.min(h) * 0.3).max(1.0);
        let far = of.tile.1 * deep / of.tile.0;
        let (glow, thick) = (TILE_GLOW.0 * s, THICK.0 * s);
        let reach = deep.max(glow).max(thick) + 1.0;
        let back = self.behind.as_ref().and_then(|b| Some((b, b.sheet.sharp.as_ref()?)));
        let mask = self.clips.last().map(|m| m.data());
        let spot = spot.filter(|p| p.2 > 0.0).map(|(px, py, k)| (px * s - self.origin.0 as f32, py * s - self.origin.1 as f32, k));
        let rim = [edge.0, edge.1, edge.2, 1.0].map(|v| v * 255.0);
        let cover = |d: f32| (0.5 - d).clamp(0.0, 1.0);
        let origin = self.origin;
        let (first, last) = ((y0.floor() as i32).clamp(0, ph), ((y0 + h).ceil() as i32).clamp(0, ph));
        if last <= first {
            return;
        }
        // (each pixel of its edge is much work)
        let much = ((last - first) * (right - left).max(0)) as usize * 4 * 6;
        let (from, to) = (left as usize * 4, right.max(left) as usize * 4);
        // (a light under the pointer moves, and what is cut or fades is not worth it)
        let key = (spot.is_none() && mask.is_none() && a >= 1.0 && to > from).then(|| {
            // (by what is seen in it: most of what is behind stays as it is when something there changes)
            let mut k = back.map_or(1, |(b, s)| {
                let (wide, high) = (s.width() as i32, s.height() as i32);
                let (ox, oy) = (self.origin.0 - b.at.0, self.origin.1 - b.at.1);
                let (a, z) = ((left + ox).clamp(0, wide - 1) as usize * 4, (right + ox).clamp(1, wide) as usize * 4);
                (first..last).fold(mixed(b.much.to_bits() as u64, 3), |k, y| {
                    let y = (y + oy).clamp(0, high - 1) as usize * wide as usize * 4;
                    let (eight, rest) = s.data()[y + a.min(z - 4)..y + z].as_chunks::<8>();
                    let k = eight.iter().fold(mixed(k, 5), |k, c| mixed(k, u64::from_ne_bytes(*c)));
                    rest.iter().fold(k, |k, c| mixed(k, *c as u64))
                })
            });
            let own = back.map_or(BLACK, |(b, _)| b.own);
            for v in [x0, y0, w, h, r, veil.0, veil.1, edge.0, edge.1, edge.2, line, s, own.0, own.1, own.2] {
                k = mixed(k, v.to_bits() as u64);
            }
            // (the window's edge may cut a piece off)
            k = mixed(k, to as u64 | (from as u64) << 32);
            k = mixed(k, light_look as u64 | (first as u64) << 1);
            for row in self.pm.data_mut().chunks_exact(pw as usize * 4).take(last as usize).skip(first as usize) {
                k = row[from..to].as_chunks::<8>().0.iter().fold(mixed(k, 7), |k, c| mixed(k, u64::from_ne_bytes(*c)));
                k = row[from..to].as_chunks::<8>().1.iter().fold(k, |k, c| mixed(k, *c as u64));
            }
            k
        });
        let sharp = back.map(|(_, s)| s.clone());
        if let Some(kept) = key.and_then(|k| self.text.glass.find(k)) {
            for (row, kept) in self.pm.data_mut().chunks_exact_mut(pw as usize * 4).take(last as usize).skip(first as usize).zip(kept.chunks_exact(to - from)) {
                row[from..to].copy_from_slice(kept);
            }
            return;
        }
        crate::glass::lines_of(&mut self.pm.data_mut()[(first * pw) as usize * 4..(last * pw) as usize * 4], pw as usize * 4, much, |i, row| {
            let py = first + i as i32;
            let cy = py as f32 + 0.5 - y0;
            let v = (veil.0 + (veil.1 - veil.0) * (cy / h).clamp(0.0, 1.0)).clamp(0.0, 1.0);
            let dy = cy - h / 2.0;
            let qy = dy.abs() - h / 2.0 + r;
            // (so far from both sides the row has one colour over it, if nothing is bent there)
            let edge_here = qy > r - reach;
            let side = if edge_here { r.max(reach) } else { reach };
            let from = ((x0 + side).ceil() as i32 + 1).clamp(left, right);
            let to = ((x0 + w - side).floor() as i32 - 1).clamp(left, right).max(from);
            let one = |px: i32, d: &mut [u8]| {
                let cx = px as f32 + 0.5 - x0 - w / 2.0;
                let qx = cx.abs() - w / 2.0 + r;
                let out = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt();
                let dist = out + qx.max(qy).min(0.0) - r;
                let mut all = cover(dist) * a;
                if let Some(m) = mask {
                    all *= m[(py * pw + px) as usize] as f32 / 255.0;
                }
                if all <= 0.0 {
                    return;
                }
                let mut c = [d[0] as f32, d[1] as f32, d[2] as f32, d[3] as f32];
                // (what is painted on may still be see-through: each of these lies over what is there)
                let over = |c: &mut [f32; 4], v: f32, k: f32| c.iter_mut().zip([v, v, v, 255.0]).for_each(|(c, v)| *c += (v - *c) * k);
                if dist > -reach {
                    let (nx, ny) = if qx > 0.0 && qy > 0.0 { (qx / out, qy / out) } else if qx > qy { (1.0, 0.0) } else { (0.0, 1.0) };
                    let (nx, ny) = (nx * cx.signum(), ny * dy.signum());
                    let k = (1.0 + dist / deep).clamp(0.0, 1.0);
                    if let Some((b, sharp)) = back.filter(|_| k > 0.0) {
                        let by = far * k * k;
                        let part = (k * 2.5).min(1.0);
                        let part = part * part * (3.0 - 2.0 * part);
                        let (ox, oy) = (origin.0 - b.at.0, origin.1 - b.at.1);
                        let own = [b.own.0, b.own.1, b.own.2];
                        for i in 0..3 {
                            let sx = (px + ox - (nx * by * of.prism[i]).round() as i32).clamp(0, sharp.width() as i32 - 1);
                            let sy = (py + oy - (ny * by * of.prism[i]).round() as i32).clamp(0, sharp.height() as i32 - 1);
                            let bent = sharp.data()[((sy * sharp.width() as i32 + sx) * 4) as usize + i] as f32;
                            c[i] += (own[i] * 255.0 * (1.0 - b.much) + bent * b.much - c[i]) * part;
                        }
                        c[3] += (255.0 - c[3]) * part;
                    }
                    if light_look {
                        over(&mut c, 255.0, v);
                        let [r, g, b, _] = &mut c;
                        let mut three = [*r, *g, *b];
                        let before = three;
                        lit_edge(&mut three, dist, (nx, ny), s, deep);
                        (0..3).for_each(|i| c[i] += (three[i] - before[i]) * line.min(1.0));
                    } else {
                        // (more of it where it is bright: there an edge is hard to see)
                        let light = (0.3 * c[0] + 0.6 * c[1] + 0.1 * c[2]) / 255.0;
                        let soft = (1.0 + dist / thick).clamp(0.0, 1.0);
                        if line > 0.0 {
                            over(&mut c, 0.0, soft * THICK.1 * (0.35 + 0.65 * light));
                        }
                        let shine = line * glint(nx, ny);
                        let inner = (1.0 + dist / glow).clamp(0.0, 1.0);
                        let on = (shine * cover((dist + half).abs() - half)).max(shine * TILE_GLOW.1 * inner * inner).min(1.0);
                        over(&mut c, 255.0, v);
                        (0..4).for_each(|i| c[i] += (rim[i] - c[i]) * on);
                    }
                } else {
                    over(&mut c, 255.0, v);
                }
                if let Some((sx, sy, k)) = spot {
                    let l = 1.0 - ((px as f32 + 0.5 - sx).powi(2) + (py as f32 + 0.5 - sy).powi(2)).sqrt() / (SPOT * s);
                    if l > 0.0 {
                        over(&mut c, 255.0, k * l * l);
                    }
                }
                d.iter_mut().zip(c).for_each(|(d, c)| *d = (*d as f32 + (c - *d as f32) * all + 0.5) as u8);
            };
            for px in (left..from).chain(to..right) {
                one(px, &mut row[px as usize * 4..px as usize * 4 + 4]);
            }
            if edge_here || mask.is_some() || spot.is_some() {
                (from..to).for_each(|px| one(px, &mut row[px as usize * 4..px as usize * 4 + 4]));
            } else {
                let k = (v * a.min(1.0) * 65536.0) as u32;
                for d in &mut row[from as usize * 4..to as usize * 4] {
                    *d = ((*d as u32 * (65536 - k) + 255 * k + 32768) >> 16) as u8;
                }
            }
        });
        if let Some(k) = key {
            let mut all = Vec::with_capacity((to - from) * (last - first) as usize);
            self.pm.data_mut().chunks_exact(pw as usize * 4).take(last as usize).skip(first as usize).for_each(|row| all.extend_from_slice(&row[from..to]));
            self.text.glass.keep(k, all, sharp);
        }
    }

    /// A line between two parts of a page, that fades away at both ends.
    pub fn divider(&mut self, x: f32, y: f32, h: f32, rgb: Rgb, a: f32) {
        let stop = |at: f32, a: f32| GradientStop::new(at, tiny_skia::Color::from_rgba(rgb.0, rgb.1, rgb.2, a.clamp(0.0, 1.0)).expect("in range"));
        let shader = LinearGradient::new(Point::from_xy(x, y), Point::from_xy(x, y + h), vec![stop(0.0, 0.0), stop(0.25, a), stop(0.75, a), stop(1.0, 0.0)], SpreadMode::Pad, Transform::identity());
        if let (Some(path), Some(shader)) = (rounded(x, y, 1.0, h, 0.0), shader) {
            let t = self.ts();
            self.pm.fill_path(&path, &Paint { shader, anti_alias: true, ..Paint::default() }, FillRule::Winding, t, self.clips.last());
        }
    }

    /// The picture as it was, over what is there now: only inside (x, y, w, h), `by` further right, and
    /// `a` of it. For what goes while something else comes.
    pub fn fade(&mut self, old: &Pixmap, (x, y, w, h): (f32, f32, f32, f32), by: f32, a: f32) {
        let (pw, ph) = (self.pm.width() as i32, self.pm.height() as i32);
        if (old.width() as i32, old.height() as i32) != (pw, ph) {
            return;
        }
        let px = |v: f32, most: i32| ((v * self.scale).round() as i32).clamp(0, most);
        let (x0, x1, y0, y1) = (px(x, pw), px(x + w, pw), px(y, ph), px(y + h, ph));
        let (by, a) = ((by * self.scale).round() as i32, (a.clamp(0.0, 1.0) * 256.0) as u32);
        let data = self.pm.data_mut();
        let (from, to) = (x0.max(x0 + by), x1.min(x1 + by));
        if a == 0 || from >= to {
            return;
        }
        if y0 >= y1 {
            return;
        }
        let much = ((y1 - y0) * (to - from)) as usize * 4;
        crate::glass::lines_of(&mut data[(y0 * pw) as usize * 4..(y1 * pw) as usize * 4], pw as usize * 4, much, |i, line| {
            let row = y0 + i as i32;
            let at = |x: i32| ((row * pw + x) * 4) as usize;
            for (d, s) in line[from as usize * 4..to as usize * 4].iter_mut().zip(&old.data()[at(from - by)..at(to - by)]) {
                *d = ((*d as u32 * (256 - a) + *s as u32 * a) >> 8) as u8;
            }
        });
    }

    /// A part of a plate that is there already, in another colour. It keeps the plate's own soft edge:
    /// nothing of the plate is seen round it.
    #[allow(clippy::too_many_arguments)]
    pub fn patch(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, rgb: Rgb, a: f32) {
        if let Some(path) = rounded(x, y, w, h, r) {
            let t = self.ts();
            self.pm.fill_path(&path, &Paint { blend_mode: BlendMode::SourceAtop, ..paint(rgb, a) }, FillRule::Winding, t, self.clips.last());
        }
    }

    /// A rounded rectangle going from `top` to `bottom`.
    #[allow(clippy::too_many_arguments)]
    pub fn gradient_rect(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, top: Rgb, bottom: Rgb, a: f32) {
        self.fill_gradient(rounded(x, y, w, h, r), y, h, top, bottom, a);
    }

    /// The opened notch: flush with the top edge, round at the bottom, with a shadow and a
    /// thin light edge on the sides and bottom. `top_r` rounds the upper corners too, on its
    /// way from the pill. Rows of one colour are filled at once: this is most of a frame.
    /// It does not look at clips.
    #[allow(clippy::too_many_arguments)]
    pub fn notch_shape(&mut self, x: f32, y: f32, w: f32, h: f32, top_r: f32, r: f32, look: NotchLook<'_>, part: NotchPart) {
        let s = self.scale;
        let r = r.min(w / 2.0).min(h).max(0.0);
        let top_r = top_r.min(w / 2.0).min(h - r).max(0.0);
        let (x, y) = (x - self.origin.0 as f32 / s, y - self.origin.1 as f32 / s);
        // (what is seen through it stays where it is, whatever part is painted)
        let look = NotchLook { glass: look.glass.map(|g| Through { at: (g.at.0 - self.origin.0, g.at.1 - self.origin.1), ..g }), ..look };
        let n = Notch { x0: x * s, x1: (x + w) * s, y0: y * s, y1: (y + h) * s, top_r: top_r * s, r: r * s, s, look };
        let (pw, ph) = (self.pm.width() as usize, self.pm.height() as usize);
        let col = |v: f32| (v.max(0.0) as usize).min(pw);
        let (left, right) = (col((n.x0 - SHADOW_REACH.0 * s).floor()), col((n.x1 + SHADOW_REACH.0 * s).ceil()));
        let cut = part == NotchPart::Rim;
        let last = ((n.y1 + SHADOW_REACH.1 * s).ceil().max(0.0) as usize).min(ph);
        let first = if cut { 0 } else { (n.y0.floor().max(0.0) as usize).min(last) };
        let data = self.pm.data_mut();
        if cut {
            data[(last * pw * 4).min(pw * ph * 4)..].fill(0);
        }
        let put = |d: &mut [u8], c: [f32; 4]| {
            // `cut`: in place of what is there; else over it
            let under = if cut { 0.0 } else { 1.0 - c[3] };
            for (d, c) in d.iter_mut().zip(c) {
                *d = (c * 255.0 + *d as f32 * under + 0.5) as u8;
            }
        };
        let sides_of = look.glass.as_ref().and_then(|g| Sides::of(&n, g, left, right));
        // (glass is much work: several threads do it)
        let much = if look.glass.is_some() { (last - first) * (right - left) * 4 } else { 0 };
        crate::glass::lines_of(&mut data[first * pw * 4..last * pw * 4], pw * 4, much, |i, line| {
            let row = first + i;
            let mut room = Vec::new();
            let py = row as f32 + 0.5;
            let (side, page) = n.calm(py);
            let (a, b) = (col((n.x0 + side).ceil()).max(left), col((n.x1 - side).floor()).min(right));
            let (a, b) = if a < b { (a, b) } else { (right, right) };
            if cut {
                line[..left * 4].fill(0);
                line[right * 4..].fill(0);
            }
            let rows = look.glass.as_ref().zip(sides_of.as_ref().filter(|s| s.rows.contains(&py))).map(|(g, s)| {
                (s, n.own(py), g.rows(g.sheet, row as i32), g.next.map(|(next, k)| (g.rows(next, row as i32), k)))
            });
            // one pixel at a side
            let one = |px: usize| {
                let Some((s, own, now, next)) = &rows else { return n.at(px as f32 + 0.5, py) };
                let Some(c) = s.column(px) else { return n.at(px as f32 + 0.5, py) };
                let mut seen = c.seen(now.0, now.1);
                if let Some((next, k)) = next {
                    let to = c.seen(next.0, next.1);
                    seen = std::array::from_fn(|i| (seen[i] as f32 + (to[i] as f32 - seen[i] as f32) * k + 0.5) as u8);
                }
                let colour = own.mixed(seen);
                let v: [f32; 3] = std::array::from_fn(|i| (c.dark[i] + colour[i] * c.of[i]).min(1.0));
                [v[0], v[1], v[2], c.dark[3]]
            };
            let sides = if part == NotchPart::Inside { (left..left).chain(right..right) } else { (left..a).chain(b..right) };
            for px in sides {
                put(&mut line[px * 4..px * 4 + 4], one(px));
            }
            if let Some(g) = look.glass.as_ref().filter(|_| a < b && (part == NotchPart::All || page == (part == NotchPart::Inside))) {
                // (beside the straight part each pixel is bent its own way)
                let side = n.straight(py);
                let (la, lb) = (col((n.x0 + side).ceil()).clamp(a, b), col((n.x1 - side).floor()).clamp(a, b));
                let (la, lb) = if la < lb { (la, lb) } else { (b, b) };
                for px in (a..la).chain(lb..b) {
                    put(&mut line[px * 4..px * 4 + 4], one(px));
                }
                let (a, b) = (la, lb);
                if a >= b {
                    return;
                }
                let from = n.row(g, row as i32, a, b, &mut room);
                if !page || look.a < 1.0 {
                    // (it is as far from the edge everywhere: only what is seen through it differs)
                    let mid = (a + b) as f32 / 2.0;
                    let (dark, light) = (n.over(mid, py, [0; 3]), n.over(mid, py, [255; 3]));
                    let under = if cut { 0 } else { ((1.0 - dark[3]) * 65536.0) as u32 };
                    let own: [u32; 4] = std::array::from_fn(|i| (dark[i] * 255.0 * 65536.0) as u32 + 32768);
                    let see: [u32; 3] = std::array::from_fn(|i| ((light[i] - dark[i]).max(0.0) * 65536.0) as u32);
                    for (d, c) in line[a * 4..b * 4].chunks_exact_mut(4).zip(from.chunks_exact(4)) {
                        for i in 0..3 {
                            d[i] = ((own[i] + c[i] as u32 * see[i] + d[i] as u32 * under) >> 16).min(255) as u8;
                        }
                        d[3] = ((own[3] + d[3] as u32 * under) >> 16).min(255) as u8;
                    }
                    return;
                }
                let t = ((py - n.y0) / (n.y1 - n.y0).max(1.0)).clamp(0.0, 1.0);
                let mix = |a: f32, b: f32| (a + (b - a) * t).clamp(0.0, 1.0);
                let see = (mix(g.much.0, g.much.1) * 256.0) as u32;
                let own = [(look.top.0, look.bottom.0), (look.top.1, look.bottom.1), (look.top.2, look.bottom.2)]
                    .map(|(a, b)| (mix(a, b) * 255.0 * (256 - see) as f32) as u32 + 128);
                let own = [own[0], own[1], own[2], 255 * 256];
                let lay = |d: &mut [u8], c: &[u8]| {
                    for i in 0..4 {
                        // (the picture is not see-through anywhere)
                        d[i] = ((own[i] + c[i] as u32 * see) >> 8).min(255) as u8;
                    }
                };
                line[a * 4..b * 4].chunks_exact_mut(4).zip(from.chunks_exact(4)).for_each(|(d, c)| lay(d, c));
                return;
            }
            if a < b && (part == NotchPart::All || page == (part == NotchPart::Inside)) {
                let c = n.at((a + b) as f32 / 2.0, py);
                let one = c.map(|v| (v * 255.0 + 0.5) as u8);
                let span = &mut line[a * 4..b * 4];
                if cut || one[3] == 255 {
                    // doubling what is filled: whole blocks are copied at once
                    span[..4].copy_from_slice(&one);
                    let mut done = 4;
                    while done < span.len() {
                        let more = done.min(span.len() - done);
                        span.copy_within(..more, done);
                        done += more;
                    }
                } else {
                    for d in span.chunks_exact_mut(4) {
                        put(d, c);
                    }
                }
            }
        });
    }

    /// Text wrapped to `w` on at most `max_lines` lines, "…" when there is more. Returns the
    /// height it used.
    #[allow(clippy::too_many_arguments)]
    pub fn text_block(&mut self, s: &str, x: f32, y: f32, w: f32, max_lines: usize, size: f32, bold: bool, rgb: Rgb, a: f32) -> f32 {
        if s.is_empty() || max_lines == 0 || w <= 0.0 {
            return 0.0;
        }
        let sc = self.scale;
        let px = pt(size) * sc;
        let step = (px * 1.25).ceil();
        let lines = self.text.split(s, px, bold, w * sc, max_lines);
        for (i, line) in lines.iter().enumerate() {
            if a > 0.0 && !line.is_empty() {
                let mut line = self.text.buffer(line, px, bold, Some(w * sc));
                self.write(&mut line.1, (x * sc).round() as i32, (y * sc + step * i as f32).round() as i32, rgb, a);
                self.text.keep(line);
            }
        }
        if a > 0.0 {
            self.say(s, x * sc, y * sc, w * sc, step * lines.len() as f32);
        }
        step * lines.len() as f32 / sc
    }

    /// The lines `text_block` would write.
    pub fn wrapped(&mut self, s: &str, w: f32, max_lines: usize, size: f32) -> Vec<String> {
        let sc = self.scale;
        if s.is_empty() { Vec::new() } else { self.text.split(s, pt(size) * sc, false, w * sc, max_lines) }
    }

    /// The same in bold.
    pub fn wrapped_bold(&mut self, s: &str, w: f32, max_lines: usize, size: f32) -> Vec<String> {
        let sc = self.scale;
        if s.is_empty() { Vec::new() } else { self.text.split(s, pt(size) * sc, true, w * sc, max_lines) }
    }

    /// Paint something in (x, y, w, h), but keep only what is below `from`. Much cheaper than a
    /// clip, which is as large as the window.
    #[allow(clippy::too_many_arguments)]
    pub fn below(&mut self, x: f32, y: f32, w: f32, h: f32, from: f32, f: impl FnOnce(&mut Painter)) {
        self.within((x, y, w, h), (f32::MAX, from), f);
    }

    /// The same, but it ends at `right` there.
    pub fn before(&mut self, x: f32, y: f32, w: f32, h: f32, right: f32, f: impl FnOnce(&mut Painter)) {
        self.within((x, y, w, h), (right, y), f);
    }

    fn within(&mut self, (x, y, w, h): (f32, f32, f32, f32), (right, from): (f32, f32), f: impl FnOnce(&mut Painter)) {
        let s = self.scale;
        let (x0, y0) = ((x * s).floor() as i32, (y * s).floor() as i32);
        let (pw, ph) = (((x + w) * s).ceil() as i32 - x0, ((y + h) * s).ceil() as i32 - y0);
        let Some(mut pm) = Pixmap::new(pw.max(0) as u32, ph.max(0) as u32) else { return };
        let behind = self.behind.clone();
        f(&mut Painter { behind, ..Painter::part(pm.as_mut(), (x0, y0), s, self.text) });
        let (full, high) = (self.pm.width() as i32, self.pm.height() as i32);
        let end = ((right * s).round() as i32).saturating_sub(x0);
        let to = self.pm.data_mut();
        for row in ((from * s).round() as i32 - y0).max(0)..ph {
            let ty = y0 + row - self.origin.1;
            if !(0..high).contains(&ty) {
                continue;
            }
            for col in (self.origin.0 - x0).max(0)..pw.min(full + self.origin.0 - x0).min(end) {
                let from = ((row * pw + col) * 4) as usize;
                let at = ((ty * full + x0 + col - self.origin.0) * 4) as usize;
                let c = &pm.data()[from..from + 4];
                let rest = 255 - c[3] as u32;
                for (t, c) in to[at..at + 4].iter_mut().zip(c) {
                    *t = (*c as u32 + (*t as u32 * rest + 127) / 255).min(255) as u8;
                }
            }
        }
    }

    /// The lines a text takes at this size and width.
    pub fn lines(&mut self, s: &str, w: f32, size: f32) -> Vec<String> {
        self.wrapped(s, w, usize::MAX, size)
    }

    /// Until `pop_clip`, paint only inside this rounded rectangle (and any clip around it).
    /// Each one is a mask the size of the window: for a few places, not for every row.
    pub fn push_clip(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32) {
        let t = self.ts();
        let path = rounded(x, y, w, h, r);
        let mask = match self.clips.last() {
            Some(outer) => {
                let mut m = outer.clone();
                match &path {
                    Some(p) => m.intersect_path(p, FillRule::Winding, true, t),
                    None => m.clear(),
                }
                m
            }
            None => {
                let Some(mut m) = Mask::new(self.pm.width(), self.pm.height()) else { return };
                if let Some(p) = &path {
                    m.fill_path(p, FillRule::Winding, true, t);
                }
                m
            }
        };
        self.clips.push(mask);
    }

    pub fn pop_clip(&mut self) {
        self.clips.pop();
    }
}

/// The tray icon: a small pill with two dots, drawn at `size` pixels.
pub fn tray_icon_rgba(size: u32, rgb: Rgb) -> Vec<u8> {
    let mut pm = Pixmap::new(size, size).expect("icon size");
    let s = size as f32;
    let body = rounded(s * 0.06, s * 0.28, s * 0.88, s * 0.44, s * 0.22);
    if let Some(p) = body {
        pm.fill_path(&p, &paint(rgb, 1.0), FillRule::Winding, Transform::identity(), None);
    }
    let mut hole = paint(rgb, 1.0);
    hole.blend_mode = tiny_skia::BlendMode::Clear;
    for cx in [0.3, 0.7] {
        if let Some(c) = PathBuilder::from_circle(s * cx, s * 0.5, s * 0.09) {
            pm.fill_path(&c, &hole, FillRule::Winding, Transform::identity(), None);
        }
    }
    // tray APIs want straight (not premultiplied) RGBA
    pm.pixels().iter().flat_map(|p| {
        let c = p.demultiply();
        [c.red(), c.green(), c.blue(), c.alpha()]
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_is_seen_on_what_is_behind_it() {
        let (mut text, mut pm) = (TextEngine::new(), Pixmap::new(20, 20).unwrap());
        let mut p = Painter::new(pm.as_mut(), 1.0, &mut text);
        let or = (0.5, 0.5, 0.5);
        assert_eq!((p.against(5.0, 5.0, or), p.against(-3.0, 5.0, or)), (or, or), "nothing is there");
        for (back, line) in [(WHITE, BLACK), (BLACK, WHITE), ((0.10, 0.41, 0.78), WHITE), ((1.0, 0.64, 0.10), BLACK)] {
            p.round_rect(0.0, 0.0, 20.0, 20.0, 0.0, back, 1.0);
            assert_eq!(p.against(5.0, 5.0, or), line, "{back:?}");
        }
    }

    /// A window that has just opened may still be tiny, and the Dock's plate is beside it then.
    #[test]
    fn a_plate_beside_the_picture() {
        let (mut text, mut pm) = (TextEngine::new(), Pixmap::new(20, 20).unwrap());
        let white = (1.0, 1.0, 1.0);
        for x in [40.0, -100.0] {
            Painter::new(pm.as_mut(), 1.0, &mut text).plate(x, 0.0, 50.0, 20.0, 5.0, (white, white), 1.0, (white, 0.1));
        }
        assert!(pm.data().iter().all(|v| *v == 0));
    }

    /// The plate of glass has the shape of the other one, and the picture where it belongs.
    /// Thin numbers are of the same font as all others, or they are not thin.
    /// The quick thin line looks as the usual one, on small and large things, at any scale.
    #[test]
    fn a_hairline_is_a_frame() {
        let mut text = TextEngine::new();
        for scale in [1.0f32, 1.5, 2.0] {
            for (x, y, w, h, r) in [(5.4, 6.4, 60.0, 40.0, 14.0), (10.0, 10.0, 30.0, 30.0, 15.0), (3.2, 20.7, 90.0, 24.0, 12.0)] {
                let mut shot = |quick: bool| {
                    let mut pm = Pixmap::new(200, 140).unwrap();
                    pm.fill(tiny_skia::Color::from_rgba8(20, 22, 26, 255));
                    let mut p = Painter::new(pm.as_mut(), scale, &mut text);
                    if quick { p.hairline(x, y, w, h, r, 0.8, (1.0, 1.0, 1.0), 0.5) } else { p.frame(x, y, w, h, r, 0.8, (1.0, 1.0, 1.0), 0.5) }
                    pm
                };
                let (a, b) = (shot(true), shot(false));
                let far = a.data().iter().zip(b.data()).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
                let sum = |p: &Pixmap| p.pixels().iter().map(|p| p.red() as f32 - 20.0).sum::<f32>();
                assert!(far <= 60 && (sum(&a) / sum(&b) - 1.0).abs() < 0.12, "{scale} {w}: {far}, {} {}", sum(&a), sum(&b));
            }
        }
    }

    #[test]
    fn thin_numbers() {
        let mut text = TextEngine::new();
        let mut pm = Pixmap::new(200, 60).unwrap();
        let ink = |text: &mut TextEngine, pm: &mut Pixmap, thin: bool| {
            pm.fill(tiny_skia::Color::BLACK);
            let mut p = Painter::new(pm.as_mut(), 1.0, text);
            let write = |p: &mut Painter| p.text("12:34", 5.0, 0.0, 34.0, false, WHITE, 1.0, None, Align::Left);
            let w = if thin { p.thin(write) } else { write(&mut p) };
            (w, pm.pixels().iter().map(|p| p.red() as u64).sum::<u64>())
        };
        let usual = ink(&mut text, &mut pm, false);
        let thin = ink(&mut text, &mut pm, true);
        assert!(thin.1 > usual.1 / 3 && if text.has_thin() { thin.1 < usual.1 } else { thin == usual }, "{thin:?} {usual:?}");
        assert_eq!(ink(&mut text, &mut pm, false), usual, "only in there");
    }

    /// A block on a plate has the plate's edge: just as solid, and all in its own colour.
    #[test]
    fn a_patch_keeps_the_edge() {
        let paint = |patch: bool| {
            let (mut pm, mut text) = (Pixmap::new(60, 60).unwrap(), TextEngine::new());
            let mut p = Painter::new(pm.as_mut(), 1.0, &mut text);
            p.plate(5.0, 5.0, 50.0, 50.0, 20.0, (BLACK, BLACK), 1.0, (WHITE, 0.0));
            if patch {
                p.patch(4.0, 4.0, 52.0, 52.0, 21.0, WHITE, 1.0);
            }
            pm
        };
        let (plain, pm) = (paint(false), paint(true));
        for (a, b) in plain.pixels().iter().zip(pm.pixels()) {
            assert!(a.alpha().abs_diff(b.alpha()) <= 1 && (a.alpha() < 80 || b.red() >= b.alpha() - 2), "{a:?} {b:?}");
        }
    }

    #[test]
    fn a_plate_with_a_picture() {
        let mut text = TextEngine::new();
        let mut pic = Pixmap::new(60, 20).unwrap();
        pic.data_mut().chunks_exact_mut(4).enumerate().for_each(|(i, c)| c.copy_from_slice(&[(i % 60) as u8 * 4, (i / 60) as u8 * 12, 7, 255]));
        let edge = ((1.0, 1.0, 1.0), 0.1);
        let mut draw = |with: Option<(i32, i32)>| {
            let mut pm = Pixmap::new(100, 60).unwrap();
            let mut p = Painter::new(pm.as_mut(), 1.0, &mut text);
            match with {
                Some(at) => p.plate_with(10.0, 10.0, 80.0, 40.0, 12.0, (&pic, at), edge),
                None => p.plate(10.0, 10.0, 80.0, 40.0, 12.0, ((0.0, 0.0, 0.0), (0.0, 0.0, 0.0)), 1.0, edge),
            }
            pm
        };
        let plain = draw(None);
        for at in [(20, 20), (-30, 0), (70, 45), (200, 200), (-200, -200)] {
            let pm = draw(Some(at));
            for y in 0..60 {
                for x in 0..100 {
                    let (a, b) = (pm.pixel(x, y).unwrap(), plain.pixel(x, y).unwrap());
                    assert!(a.alpha().abs_diff(b.alpha()) <= 1, "{at:?} {x} {y}");
                    if (14..86).contains(&x) && (24..36).contains(&y) {
                        let own = ((x as i32 - at.0).clamp(0, 59) as u8 * 4, (y as i32 - at.1).clamp(0, 19) as u8 * 12, 7);
                        assert_eq!((a.red(), a.green(), a.blue()), own, "{at:?} {x} {y}");
                    }
                }
            }
        }
    }

    const W: u32 = 120;
    const H: u32 = 80;
    const RED: Rgb = (1.0, 0.0, 0.0);

    /// Paint on a 120 x 80 point picture at each scale, then look at it.
    fn at_scales(paint: impl Fn(&mut Painter), check: impl Fn(&dyn Fn(f32, f32) -> [u8; 4], f32)) {
        let mut text = TextEngine::new();
        for scale in [1.0, 1.5, 2.0] {
            let mut pm = Pixmap::new((W as f32 * scale) as u32, (H as f32 * scale) as u32).unwrap();
            paint(&mut Painter::new(pm.as_mut(), scale, &mut text));
            let look = |x: f32, y: f32| {
                let c = pm.pixel((x * scale) as u32, (y * scale) as u32).unwrap();
                [c.red(), c.green(), c.blue(), c.alpha()]
            };
            check(&look, scale);
        }
    }

    #[test]
    fn right_to_left_lines_keep_all_letters() {
        let mut e = TextEngine::new();
        // every byte belongs to a letter in the picture
        let mut all_there = |s: &str, w: Option<f32>, wrap: bool| {
            let (b, len) = (e.layout(s, 14.0, false, w, wrap), marked(s).len());
            let mut there = vec![false; len];
            b.layout_runs().flat_map(|r| r.glyphs).for_each(|g| there[g.start..g.end].fill(true));
            there.into_iter().all(|t| t)
        };
        for s in ["5 دقائق", "0 نقطة", "الإصدار 0.1.0", "مثل النظام · English", "12 ساعة و5 دقائق", "(3) اجتماعات", "5 minutes"] {
            for (w, wrap) in [(None, false), (Some(400.0), false), (Some(400.0), true)] {
                assert!(all_there(s, w, wrap), "{s} {w:?} {wrap}");
            }
        }
        // the mark takes no room, and a number is not lost where lines begin
        let long = "55 دقائق طويلة جدا و 66 ساعة و 77 يوما و 88 سنة";
        for w in [60.0, 90.0, 130.0] {
            let lines = e.split(long, 14.0, false, w, 9);
            assert!(lines.len() > 1);
            let words = |s: &str| s.replace('\u{200f}', "").split_whitespace().map(String::from).collect::<Vec<_>>();
            assert_eq!(words(&lines.join(" ")), words(long), "{w}");
        }
    }

    #[test]
    fn arc_goes_clockwise_from_the_top() {
        at_scales(|p| p.arc(40.0, 40.0, 20.0, 0.0, 90.0, 6.0, RED, 1.0), |at, _| {
            assert_eq!(at(54.1, 25.9)[3], 255, "upper right is on the arc");
            for (x, y) in [(40.0, 40.0), (25.9, 25.9), (54.1, 54.1), (25.9, 54.1)] {
                assert_eq!(at(x, y)[3], 0, "({x}, {y}) is off the arc");
            }
        });
        at_scales(|p| p.arc(40.0, 40.0, 20.0, 0.0, 400.0, 6.0, RED, 1.0), |at, _| {
            for (x, y) in [(40.0, 20.0), (60.0, 40.0), (40.0, 60.0), (20.0, 40.0)] {
                assert_eq!(at(x, y)[3], 255);
            }
        });
    }

    #[test]
    fn gradient_reaches_both_ends() {
        at_scales(|p| p.gradient_rect(10.0, 10.0, 60.0, 60.0, 8.0, RED, BLUE, 1.0), |at, _| {
            let (top, bottom) = (at(40.0, 11.0), at(40.0, 68.5));
            assert!(top[0] > 240 && top[2] < 15, "{top:?}");
            assert!(bottom[0] < 20 && bottom[2] > 235, "{bottom:?}");
            assert_eq!(at(10.0, 10.0)[3], 0, "round corner");
        });
    }

    #[test]
    fn notch_is_square_above_and_round_below() {
        at_scales(|p| p.notch_shape(10.0, 0.0, 100.0, 60.0, 0.0, 20.0, NotchLook { glass: None, top: BLACK, bottom: BLACK, edge: WHITE, edge_a: 0.5, shadow: 0.0, a: 1.0 }, NotchPart::All), |at, _| {
            assert_eq!(at(10.6, 0.6)[3], 255, "top left filled");
            assert_eq!(at(109.4, 0.6)[3], 255, "top right filled");
            assert_eq!(at(11.0, 59.0)[3], 0, "bottom left round");
            assert_eq!(at(109.0, 59.0)[3], 0, "bottom right round");
            assert_eq!(at(60.0, 0.4)[0], 0, "no edge along the screen's top");
            assert!(at(60.0, 59.4)[0] > 90, "edge along the bottom");
            assert!(at(10.4, 30.0)[0] > 90, "edge along the side");
        });
    }

    /// A tile painted before is not painted anew, but only where it would be the same.
    #[test]
    fn a_kept_tile_is_the_same_tile() {
        let picture = |v: u8| std::sync::Arc::new({
            let mut p = Pixmap::new(200, 120).unwrap();
            p.data_mut().chunks_exact_mut(4).enumerate().for_each(|(i, c)| c.copy_from_slice(&[v, (i % 200) as u8, (i / 200 * 2) as u8, 255]));
            p
        });
        for light in [false, true] {
            let sheets = [20, 200].map(|v| std::sync::Arc::new(Sheet { soft: picture(v), sharp: Some(picture(v / 2)), light }));
            // which sheet, where it is, the ground, and how much edge
            let one = |text: &mut TextEngine, (sheet, x, ground, line): (usize, i32, u8, f32)| {
                let mut pm = Pixmap::new(160, 100).unwrap();
                pm.fill(tiny_skia::Color::from_rgba8(ground, 60, 90, 255));
                let mut p = Painter::new(pm.as_mut(), 1.0, text);
                p.behind = Some(Back { sheet: sheets[sheet].clone(), at: (x, 0), own: BLACK, much: 1.0 });
                p.sheen(10.0, 10.0, 120.0, 70.0, 18.0, (0.20, 0.08), WHITE, line, None, 1.0);
                pm.take()
            };
            let all = [(0, 0, 40, 0.4), (1, 0, 40, 0.4), (0, -3, 40, 0.4), (0, 0, 41, 0.4), (0, 0, 40, 0.8)];
            let mut text = TextEngine::new();
            let first = all.map(|a| one(&mut text, a));
            assert_eq!(text.glass.all.len(), all.len());
            for (a, was) in all.into_iter().zip(&first) {
                assert!(one(&mut text, a) == *was, "kept: {a:?}");
                assert!(one(&mut TextEngine::new(), a) == *was, "made anew: {a:?}");
            }
            assert_eq!(text.glass.all.len(), all.len(), "nothing was made twice");
            assert!((1..all.len()).all(|i| first[i] != first[0]));
            // and there is an end to it
            (0..200).for_each(|g| drop(one(&mut text, (0, 0, g, 0.4))));
            assert!(text.glass.all.len() <= GlassKept::MOST);
            text.forget();
            assert!(text.glass.all.is_empty());
        }
    }

    /// The quick ways of painting glass look like the slow ones.
    #[test]
    fn quick_glass_is_the_same_glass() {
        let mut text = TextEngine::new();
        for scale in [1.0, 1.25, 2.0] {
            // a tile: the slow way is the one inside a clip
            let mut tile = |clip: bool| {
                let mut pm = Pixmap::new((130.0 * scale) as u32, (90.0 * scale) as u32).unwrap();
                pm.fill(tiny_skia::Color::from_rgba8(40, 60, 90, 255));
                let mut p = Painter::new(pm.as_mut(), scale, &mut text);
                if clip {
                    p.push_clip(0.0, 0.0, 130.0, 90.0, 0.0);
                }
                p.sheen(10.3, 9.6, 104.0, 61.0, 18.0, (0.20, 0.08), WHITE, 0.4, None, 1.0);
                pm
            };
            let (quick, slow) = (tile(false), tile(true));
            let far = quick.data().iter().zip(slow.data()).map(|(a, b)| a.abs_diff(*b)).collect::<Vec<_>>();
            // (only at the round corners the two smooth differently)
            assert!(*far.iter().max().unwrap() <= 24, "{scale}: {:?}", far.iter().max());
            assert!(far.iter().filter(|d| **d > 3).count() * 100 < far.len(), "{scale}: {}", far.iter().filter(|d| **d > 3).count());

            // the notch: each pixel by itself
            let mut wall = Pixmap::new(400, 300).unwrap();
            wall.data_mut().chunks_exact_mut(4).enumerate().for_each(|(i, c)| c.copy_from_slice(&[(i % 251) as u8, (i % 173) as u8, (i % 97) as u8, 255]));
            let mut sharp = wall.clone();
            sharp.data_mut().chunks_exact_mut(4).enumerate().for_each(|(i, c)| c[0] = (i / 400 * 3 % 256) as u8);
            let sharp = std::sync::Arc::new(sharp);
            let wall = std::sync::Arc::new(wall);
            for light in [false, true] {
                let sheet = Sheet { soft: wall.clone(), sharp: Some(sharp.clone()), light };
                let other = Sheet { soft: sharp.clone(), sharp: Some(wall.clone()), light };
                // (hanging from the screen's edge, and on its way there from the pill)
                for (top_r, high) in [(0.0, 70.0), (6.0, 80.0), (20.0, 84.0), (20.0, 44.0)] {
                    for (a, next) in [(1.0, None), (0.6, None), (1.0, Some((&other, 0.3))), (0.6, Some((&other, 0.8)))] {
                        let look = NotchLook { glass: Some(Through { sheet: &sheet, at: (-3, -2), much: (0.4, 0.9), next }), top: BLACK, bottom: RED, edge: WHITE, edge_a: 0.4, shadow: 1.0, a };
                        let mut pm = Pixmap::new((130.0 * scale) as u32, (100.0 * scale) as u32).unwrap();
                        Painter::new(pm.as_mut(), scale, &mut text).notch_shape(10.0, 0.0, 110.0, high, top_r, 20.0, look, NotchPart::All);
                        let n = Notch { x0: 10.0 * scale, x1: 120.0 * scale, y0: 0.0, y1: high * scale, top_r: top_r * scale, r: 20.0 * scale, s: scale, look };
                        for (i, c) in pm.data().chunks_exact(4).enumerate() {
                            let (x, y) = (i as u32 % pm.width(), i as u32 / pm.width());
                            let right = n.at(x as f32 + 0.5, y as f32 + 0.5).map(|v| (v * 255.0 + 0.5) as u8);
                            // (light: along the lower edge what is brighter than white is cut off sooner)
                            assert!(c.iter().zip(right).all(|(a, b)| a.abs_diff(b) <= if light { 10 } else { 2 }), "{scale} light {light} {top_r} {high} {a} ({x}, {y}): {c:?} {right:?}");
                        }
                    }
                }
            }
        }
    }

    /// A tile on glass bends what is behind it at its edge, and leaves its middle alone; painted in parts, or on
    /// something see-through, it is the same tile.
    #[test]
    fn a_tile_bends_what_is_behind() {
        let mut text = TextEngine::new();
        let mut wall = Pixmap::new(200, 120).unwrap();
        // (dark at the left, bright at the right of x = 30)
        wall.data_mut().chunks_exact_mut(4).enumerate().for_each(|(i, c)| c.copy_from_slice(&if i % 200 < 30 { [20, 20, 20, 255] } else { [120, 120, 120, 255] }));
        let back = Back { sheet: std::sync::Arc::new(Sheet { soft: wall.clone().into(), sharp: Some(wall.clone().into()), light: false }), at: (0, 0), own: BLACK, much: 1.0 };
        let mut tile = |under: Option<&Pixmap>, from: i32| {
            let mut pm = Pixmap::new(200 - from as u32, 120).unwrap();
            if let Some(u) = under {
                pm.draw_pixmap(-from, 0, u.as_ref(), &tiny_skia::PixmapPaint::default(), Transform::identity(), None);
            }
            let mut p = Painter::part(pm.as_mut(), (from, 0), 1.0, &mut text);
            p.behind = Some(back.clone());
            p.sheen(20.0, 20.0, 120.0, 80.0, 18.0, (0.0, 0.0), WHITE, 0.0, None, 1.0);
            pm
        };
        let whole = tile(Some(&wall), 0);
        let at = |x: u32| whole.pixel(x, 60).unwrap().red();
        assert!(at(21) > 60, "the bright part is bent into the edge: {}", at(21));
        assert_eq!((at(10), at(29 + 40), at(150)), (20, 120, 120), "nothing beside it and in its middle");
        let part = tile(Some(&wall), 25);
        assert!((25..200).all(|x| part.pixel(x - 25, 60) == whole.pixel(x, 60)), "the same in parts");
        let none = tile(None, 0);
        assert!(none.pixel(80, 60).unwrap().alpha() == 0 && none.pixel(21, 60).unwrap().alpha() > 200, "clear in the middle");
    }

    #[test]
    fn nothing_outside_a_clip() {
        at_scales(|p| {
            p.push_clip(20.0, 20.0, 40.0, 30.0, 0.0);
            p.round_rect(0.0, 0.0, 120.0, 80.0, 0.0, RED, 1.0);
            p.text("MMMMMMMMMMMMMMMM", 0.0, 25.0, 14.0, true, WHITE, 1.0, None, Align::Left);
            p.push_clip(40.0, 0.0, 80.0, 80.0, 0.0);
            p.round_rect(0.0, 0.0, 120.0, 80.0, 0.0, BLUE, 1.0);
            p.pop_clip();
            p.pop_clip();
            p.round_rect(100.0, 70.0, 10.0, 5.0, 0.0, RED, 1.0);
        }, |at, _| {
            for (x, y) in [(10.0, 30.0), (62.0, 30.0), (30.0, 18.0), (30.0, 52.0), (80.0, 30.0)] {
                assert_eq!(at(x, y)[3], 0, "({x}, {y})");
            }
            assert_eq!(at(22.0, 48.0), [255, 0, 0, 255], "outer clip");
            assert!(at(50.0, 48.0)[2] > 250, "inner clip lies inside the outer one");
            assert_eq!(at(105.0, 72.0)[3], 255, "clip is gone again");
        });
    }

    #[test]
    fn wide_colours_mix_the_same() {
        for (a, b) in [(0xFF80_4001u32, 0x0012_FFFE), (u32::MAX, 0), (0x0102_0304, u32::MAX)] {
            for w in 0..=256 {
                let c = between(wide(a), wide(b), w as u64);
                assert_eq!(c as u32 | ((c >> 32) as u32) << 8, mix(a, b, w));
            }
        }
    }

    /// The quick way to draw a wave looks like the slow one, whole or in parts, at any scale: it is about
    /// as near to the true shape (the same, painted eight times as large).
    #[test]
    fn a_wavy_line_looks_like_a_polyline() {
        const FINE: u32 = 8;
        let mut text = TextEngine::new();
        let y = |x: f32| 10.0 + 3.5 * ((x - 6.0).min(150.3 - x) / 10.0).clamp(0.0, 1.0) * (x / 27.0 * std::f32::consts::TAU).sin();
        let points = |n: u32| (0..=n).map(|i| 6.0 + 144.3 * i as f32 / n as f32).map(|x| (x, y(x))).collect::<Vec<_>>();
        let (pts, many) = (points(97), points(1500));
        for s in [1.0f32, 1.25, 1.5, 2.0] {
            let (w, h) = ((160.0 * s) as u32, (20.0 * s) as u32);
            let mut paint = |k: u32, f: &dyn Fn(&mut Painter)| {
                let mut pm = Pixmap::new(w * k, h * k).unwrap();
                f(&mut Painter::new(pm.as_mut(), s * k as f32, &mut text));
                pm
            };
            let a = paint(1, &|p| p.polyline(&pts, 3.0, WHITE, 1.0));
            let b = paint(1, &|p| p.wavy(6.0, 150.3, 3.0, WHITE, 1.0, y));
            let large = paint(FINE, &|p| p.polyline(&many, 3.0, WHITE, 1.0));
            let (mut off, mut n) = ([0.0f32; 2], 0.0);
            for (x, y) in (0..w).flat_map(|x| (0..h).map(move |y| (x, y))) {
                let few = (0..FINE * FINE).map(|i| large.pixel(x * FINE + i % FINE, y * FINE + i / FINE).unwrap().alpha() as f32);
                let is = few.sum::<f32>() / (FINE * FINE) as f32;
                let [a, b] = [&a, &b].map(|p| (p.pixel(x, y).unwrap().alpha() as f32 - is).abs());
                assert!(b < 48.0, "at {s}, {x} {y}: {b}");
                off = [off[0] + a, off[1] + b];
                n += (is > 0.0 && is < 255.0) as u32 as f32;
            }
            assert!(off[1] < 1.6 * off[0], "at {s}: {:?} on average", off.map(|v| v / n));
            let mut part = Pixmap::new(40, 12).unwrap();
            Painter::part(part.as_mut(), (31, 7), s, &mut text).wavy(6.0, 150.3, 3.0, WHITE, 1.0, y);
            for (x, y) in (0..40).flat_map(|x| (0..12).map(move |y| (x, y))) {
                assert_eq!(part.pixel(x, y), b.pixel(x + 31, y + 7));
            }
        }
    }

    #[test]
    fn text_block_wraps_and_stops() {
        let mut text = TextEngine::new();
        if text.width("words", 10.0, false) == 0.0 {
            return; // a machine without fonts
        }
        let mut pm = Pixmap::new(W, H).unwrap();
        let mut p = Painter::new(pm.as_mut(), 1.0, &mut text);
        let long = "one two three four five six seven eight nine ten eleven twelve";
        let one = p.text_block("one", 0.0, 0.0, 100.0, 3, 8.0, false, WHITE, 1.0);
        let two = p.text_block(long, 0.0, 0.0, 100.0, 2, 8.0, false, WHITE, 1.0);
        let three = p.text_block(long, 0.0, 0.0, 100.0, 3, 8.0, false, WHITE, 1.0);
        assert!(one > 0.0);
        assert!((two - 2.0 * one).abs() < 0.1 && (three - 3.0 * one).abs() < 0.1, "{one} {two} {three}");
        assert_eq!(p.text_block("", 0.0, 0.0, 100.0, 3, 8.0, false, WHITE, 1.0), 0.0);

        let lines = text.split(long, 11.0, false, 100.0, 3);
        assert_eq!(lines.len(), 3);
        assert_eq!(lines.join(" "), long, "nothing lost, no spaces left at the ends");
        assert_eq!(text.split("a\nb\n\nc", 11.0, false, 100.0, 3), ["a", "b", "c"]);
        assert_eq!(text.split("a\nb", 11.0, false, 100.0, 5), ["a", "b"]);
        // Arabic and unbroken words must not split inside a character
        let arabic = "اجتماع الفريق الساعة العاشرة والنصف صباحا في المكتب";
        assert_eq!(text.split(arabic, 11.0, false, 100.0, 9).join(" "), arabic);
        assert_eq!(text.split(&"é😀".repeat(20), 11.0, false, 60.0, 50).concat(), "é😀".repeat(20));
    }

    /// What laying out a new line costs: cargo test --release line_times -- --ignored --nocapture
    #[test]
    #[ignore]
    fn line_times() {
        let mut text = TextEngine::new();
        for w in [None, Some(200.0)] {
            for (what, make) in [("times", (|i| format!("-{}:{:02}", i / 60, i % 60)) as fn(usize) -> String), ("words", |i| format!("Some words to sing {i}"))] {
                text.width("warm", 9.0, false);
                let mut all: Vec<f64> = (0..40).map(|i| {
                    std::thread::sleep(std::time::Duration::from_millis(50));
                    let t = std::time::Instant::now();
                    let l = text.buffer(&make(i), 12.0, false, w);
                    text.keep(l);
                    t.elapsed().as_secs_f64() * 1000.0
                }).collect();
                all.sort_by(f64::total_cmp);
                println!("{what} {w:?}: middle {:.2} ms, longest {:.2} ms", all[20], all[39]);
            }
        }
    }

    #[test]
    fn icon_names() {
        assert_eq!(Icon::from_name("water"), Icon::Drop);
        assert_eq!(Icon::from_name("microphone"), Icon::Mic);
        assert_eq!(Icon::from_name("weather-showers-symbolic"), Icon::Rain);
        assert_eq!(Icon::from_name("battery-full-charging-symbolic"), Icon::Battery(true));
        assert_eq!(Icon::from_name("spinner"), Icon::Info, "no 'pin' in there");
    }
}
