//! Drawing helpers: rounded shapes, simple vector icons and text, on a tiny-skia pixmap.
//! Everything is given in window points; `Painter` scales to the screen's pixels.

use cosmic_text::{
    Attrs, Buffer, Color, Ellipsize, EllipsizeHeightLimit, Family, FontSystem, Metrics, Shaping,
    SwashCache, Weight, Wrap,
};
use tiny_skia::{
    FillRule, FilterQuality, LineCap, LineJoin, Paint, Path, PathBuilder, Pattern, Pixmap,
    PixmapMut, Rect, SpreadMode, Stroke, Transform,
};

pub type Rgb = (f32, f32, f32);

pub const WHITE: Rgb = (1.0, 1.0, 1.0);
pub const DIM: Rgb = (0.63, 0.63, 0.65);
pub const ORANGE: Rgb = (1.0, 0.62, 0.04);
pub const GREEN: Rgb = (0.19, 0.82, 0.35);
pub const BLUE: Rgb = (0.04, 0.52, 1.0);
pub const GREY: Rgb = (0.25, 0.25, 0.27);
pub const RED: Rgb = (1.0, 0.27, 0.23);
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
    Note,
    Alarm,
    Calendar,
    Speaker(u8), // 0 muted, 1..3 waves
    Sun,
    Info,
    Battery(bool), // charging
    Bluetooth,
    Wifi(bool), // connected
}

impl Icon {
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
            Icon::Info
        }
    }
}

/// Fonts and the glyph cache, kept for the life of the app.
pub struct TextEngine {
    fonts: FontSystem,
    cache: SwashCache,
    family: Option<String>,
}

impl TextEngine {
    pub fn new() -> TextEngine {
        let fonts = FontSystem::new();
        // A clean UI face when there is one; else the system's sans-serif.
        let wanted = [
            "Inter", "SF Pro Text", "SF Pro", "Helvetica Neue", "Segoe UI Variable Text",
            "Segoe UI", "Roboto", "Noto Sans", "Ubuntu", "Cantarell", "DejaVu Sans",
        ];
        let family = wanted.iter().find_map(|w| {
            fonts.db().faces().find_map(|f| {
                f.families.iter().find(|(n, _)| n == w).map(|(n, _)| n.clone())
            })
        });
        TextEngine { fonts, cache: SwashCache::new(), family }
    }

    fn buffer(&mut self, s: &str, px: f32, bold: bool, max_w: Option<f32>) -> Buffer {
        let mut buf = Buffer::new(&mut self.fonts, Metrics::new(px, (px * 1.25).ceil()));
        buf.set_wrap(Wrap::None);
        if max_w.is_some() {
            buf.set_ellipsize(Ellipsize::End(EllipsizeHeightLimit::Lines(1)));
        }
        buf.set_size(max_w, None);
        let fam = match &self.family {
            Some(f) => Family::Name(f.as_str()),
            None => Family::SansSerif,
        };
        let attrs = Attrs::new().family(fam).weight(if bold { Weight::SEMIBOLD } else { Weight::NORMAL });
        buf.set_text(s, &attrs, Shaping::Advanced, None);
        buf.shape_until_scroll(&mut self.fonts, false);
        buf
    }

    fn width_of(buf: &Buffer) -> f32 {
        buf.layout_runs().map(|r| r.line_w).fold(0.0, f32::max)
    }

    /// Width in points of one line of text at `size` (typographic points, as before).
    pub fn width(&mut self, s: &str, size: f32, bold: bool) -> f32 {
        let buf = self.buffer(s, pt(size), bold, None);
        Self::width_of(&buf)
    }
}

/// Font points to pixels at 96 dpi (what the GTK island used).
fn pt(size: f32) -> f32 {
    size * 96.0 / 72.0
}

pub struct Painter<'a> {
    pub pm: PixmapMut<'a>,
    pub scale: f32,
    pub text: &'a mut TextEngine,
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

impl Painter<'_> {
    fn ts(&self) -> Transform {
        Transform::from_scale(self.scale, self.scale)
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

    pub fn fill(&mut self, path: Option<Path>, rgb: Rgb, a: f32) {
        if let Some(p) = path {
            let t = self.ts();
            self.pm.fill_path(&p, &paint(rgb, a), FillRule::Winding, t, None);
        }
    }

    pub fn round_rect(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, rgb: Rgb, a: f32) {
        self.fill(rounded(x, y, w, h, r), rgb, a);
    }

    pub fn circle(&mut self, cx: f32, cy: f32, r: f32, rgb: Rgb, a: f32) {
        self.fill(PathBuilder::from_circle(cx, cy, r), rgb, a);
    }

    fn stroke(&mut self, path: Option<Path>, width: f32, rgb: Rgb, a: f32) {
        if let Some(p) = path {
            let st = Stroke { width, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Stroke::default() };
            let t = self.ts();
            self.pm.stroke_path(&p, &paint(rgb, a), &st, t, None);
        }
    }

    /// A square picture (a cover) with rounded corners.
    pub fn image(&mut self, img: &Pixmap, x: f32, y: f32, size: f32, radius: f32, a: f32) {
        let Some(path) = rounded(x, y, size, size, radius) else { return };
        let sx = size / img.width() as f32;
        let sy = size / img.height() as f32;
        let shader = Pattern::new(
            img.as_ref(),
            SpreadMode::Pad,
            FilterQuality::Bilinear,
            a.clamp(0.0, 1.0),
            Transform::from_row(sx, 0.0, 0.0, sy, x, y),
        );
        let p = Paint { shader, anti_alias: true, ..Paint::default() };
        let t = self.ts();
        self.pm.fill_path(&path, &p, FillRule::Winding, t, None);
    }

    /// One line of text with its top at y; `size` in points. Returns its width.
    #[allow(clippy::too_many_arguments)]
    pub fn text(&mut self, s: &str, x: f32, y: f32, size: f32, bold: bool, rgb: Rgb, a: f32,
                max_w: Option<f32>, align: Align) -> f32 {
        if s.is_empty() || a <= 0.0 {
            return 0.0;
        }
        let sc = self.scale;
        let mut buf = self.text.buffer(s, pt(size) * sc, bold, max_w.map(|w| w * sc));
        let w = TextEngine::width_of(&buf);
        let x0 = match align {
            Align::Left => x * sc,
            Align::Right => x * sc - w,
            Align::Center => x * sc - w / 2.0,
        };
        let (ox, oy) = (x0.round() as i32, (y * sc).round() as i32);
        let color = Color::rgba(
            (rgb.0 * 255.0) as u8, (rgb.1 * 255.0) as u8, (rgb.2 * 255.0) as u8, 255,
        );
        let (pw, ph) = (self.pm.width() as i32, self.pm.height() as i32);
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
                    let i = ((py * pw + px) * 4) as usize;
                    let inv = 1.0 - sa;
                    data[i] = (r + data[i] as f32 * inv).round().min(255.0) as u8;
                    data[i + 1] = (g + data[i + 1] as f32 * inv).round().min(255.0) as u8;
                    data[i + 2] = (b + data[i + 2] as f32 * inv).round().min(255.0) as u8;
                    data[i + 3] = (sa * 255.0 + data[i + 3] as f32 * inv).round().min(255.0) as u8;
                }
            }
        });
        w / sc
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
        }
    }
}

/// The tray / menu-bar icon: a small pill with two dots, drawn at `size` pixels.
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
