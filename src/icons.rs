//! Icons for the Dock from somewhere else than the programs: a folder with pictures (an "icon
//! pack"), or our own theme, which puts every icon on an equally large rounded square.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use tiny_skia::{Color, FillRule, GradientStop, LinearGradient, Mask, Paint, Pixmap, Point, Rect, SpreadMode, Transform};

use crate::draw::Rgb;
use crate::shell::Art;

/// The pixels of an icon, each way.
const SIDE: u32 = 128;
/// What is looked at of a folder: so many pictures, this deep, and this many names at all (it may
/// be the wrong folder).
const MOST: usize = 2000;
const DEEP: usize = 2;
const NAMES: usize = 20_000;
/// No icon is larger: bytes, and pixels each way.
const LARGEST: (u64, u32) = (16 << 20, 2048);
/// ... and one made of lines, in bytes.
const LARGEST_SVG: u64 = 2 << 20;

/// The pictures of a folder. It is read once; they are only opened when someone asks for them.
#[derive(Default)]
pub struct Pack {
    /// By their names, as `plain` makes them.
    files: HashMap<String, PathBuf>,
    /// Those that were asked for; None: it can't be read.
    known: Mutex<HashMap<PathBuf, Option<Arc<Art>>>>,
}

impl Pack {
    /// Empty when the folder is not there. It reads names only, but not on the window's thread:
    /// the folder may be far away.
    pub fn load(folder: &Path) -> Pack {
        // (whichever is better stands first: its whole name fits, then the larger one)
        let mut best: HashMap<String, (bool, u32, PathBuf)> = HashMap::new();
        for file in pictures(folder) {
            let Some(stem) = file.file_stem().map(|s| s.to_string_lossy().into_owned()) else { continue };
            let (short, size) = without_end(&stem);
            for (name, whole) in [(plain(&stem), true), (short, false)] {
                let new = (whole, size, file.clone());
                if !name.is_empty() && best.get(&name).is_none_or(|b| (new.0, new.1) > (b.0, b.1)) {
                    best.insert(name, new);
                }
            }
        }
        Pack { files: best.into_iter().map(|(k, (.., f))| (k, f)).collect(), known: Mutex::default() }
    }

    #[cfg(test)]
    fn is_empty(&self) -> bool {
        self.files.is_empty()
    }

    /// For a program, by its name, its file or its id (`key`: as in `shell::Program`). The first
    /// time it opens the picture, which takes some milliseconds; the next time it has it.
    pub fn find(&self, name: &str, key: &str) -> Option<Arc<Art>> {
        let file = names(name, key).iter().find_map(|n| self.files.get(n))?;
        let mut known = self.known.lock().unwrap_or_else(PoisonError::into_inner);
        known.entry(file.clone()).or_insert_with(|| open(file).and_then(Art::new).map(Arc::new)).clone()
    }
}

/// The pictures in it, always in the same order.
fn pictures(folder: &Path) -> Vec<PathBuf> {
    let (mut found, mut seen) = (Vec::new(), 0);
    let mut folders = vec![(folder.to_path_buf(), 0)];
    while let Some((dir, deep)) = folders.pop() {
        let Ok(all) = std::fs::read_dir(&dir) else { continue };
        let mut all: Vec<_> = all.flatten().take(NAMES - seen).collect();
        seen += all.len();
        all.sort_by_key(|e| e.file_name());
        for e in all {
            // (links are left alone: they may lead round in a circle)
            let Ok(kind) = e.file_type() else { continue };
            if kind.is_dir() && deep < DEEP {
                folders.push((e.path(), deep + 1));
            } else if kind.is_file() && is_picture(&e.path()) {
                found.push(e.path());
                if found.len() == MOST {
                    return found;
                }
            }
        }
    }
    found
}

fn is_picture(file: &Path) -> bool {
    file.extension().is_some_and(|e| ["png", "jpg", "jpeg", "webp", "svg"].iter().any(|k| e.eq_ignore_ascii_case(k)))
}

/// Without capitals, spaces, dashes and the like.
fn plain(name: &str) -> String {
    name.chars().filter(|c| !is_gap(*c)).flat_map(char::to_lowercase).collect()
}

fn is_gap(c: char) -> bool {
    c.is_whitespace() || "-_.()[]@".contains(c)
}

/// Its name without "-icon" and "-128x128" at the end, and that size (0: it does not say).
fn without_end(name: &str) -> (String, u32) {
    let mut parts: Vec<String> = name.split(is_gap).filter(|p| !p.is_empty()).map(str::to_lowercase).collect();
    let mut size = 0;
    while let [_, .., last] = &parts[..] {
        match size_of_name(last) {
            Some(s) => size = size.max(s),
            None if ["icon", "icons", "2x", "3x"].contains(&last.as_str()) => {}
            None => break,
        }
        parts.pop();
    }
    (parts.concat(), size)
}

/// "64", "64px" or "64x64".
fn size_of_name(s: &str) -> Option<u32> {
    let s = s.strip_suffix("px").unwrap_or(s);
    let one = |s: &str| s.parse().ok().filter(|n| [16, 20, 22, 24, 32, 36, 40, 48, 64, 72, 96, 128, 144, 180, 192, 256, 384, 512, 1024, 2048].contains(n));
    match s.split_once('x') {
        Some((a, b)) if a == b => one(a),
        Some(_) => None,
        None => one(s),
    }
}

/// What a picture for this program may be called, the best first.
fn names(name: &str, key: &str) -> Vec<String> {
    let mut all = vec![plain(name), without_end(name).0];
    let (kind, place) = key.split_once(':').unwrap_or(("", key));
    // the last part of a path; also ids may be one, for programs without an own id
    let last = place.rsplit(['\\', '/']).next().unwrap_or_default();
    let is_exe = last.len() > 4 && last.is_char_boundary(last.len() - 4) && last[last.len() - 4..].eq_ignore_ascii_case(".exe");
    if kind == "file" || is_exe {
        let stem = if is_exe { &last[..last.len() - 4] } else { last };
        all.extend([plain(stem), without_end(stem).0]);
        // ("something64.exe")
        all.extend(["64", "32"].iter().filter_map(|n| stem.strip_suffix(n)).map(plain));
    } else {
        // "Maker.Program_abc123!App", "org.maker.Program", "Program"
        let (family, inner) = last.split_once('!').unwrap_or((last, ""));
        let family = family.split_once('_').map_or(family, |(f, _)| f);
        let end = |s: &str| plain(s.rsplit('.').next().unwrap_or_default());
        all.extend([Some(inner).filter(|i| !i.eq_ignore_ascii_case("app")).map(end), Some(end(family)), Some(plain(family))].into_iter().flatten());
    }
    let mut each = Vec::new();
    for n in all {
        if !n.is_empty() && !each.contains(&n) {
            each.push(n);
        }
    }
    each
}

/// A picture made of lines (.svg), in the middle of a square. Words in it are left out, and so are
/// other files that it names.
fn from_lines(data: &[u8]) -> Option<Pixmap> {
    use resvg::usvg::{ImageHrefResolver, Options, Tree};
    let nothing_else = ImageHrefResolver { resolve_string: Box::new(|_, _| None), ..Default::default() };
    let tree = Tree::from_data(data, &Options { image_href_resolver: nothing_else, ..Default::default() }).ok()?;
    let (w, h, side) = (tree.size().width(), tree.size().height(), SIDE as f32);
    let k = side / w.max(h);
    let mut pm = Pixmap::new(SIDE, SIDE)?;
    resvg::render(&tree, Transform::from_scale(k, k).post_translate((side - w * k) / 2.0, (side - h * k) / 2.0), &mut pm.as_mut());
    Some(pm)
}

/// A picture as an icon: square, whatever it was, and not larger than needed.
pub fn open(file: &Path) -> Option<Pixmap> {
    let long = std::fs::metadata(file).ok()?.len();
    if file.extension().is_some_and(|e| e.eq_ignore_ascii_case("svg")) {
        return (long <= LARGEST_SVG).then(|| std::fs::read(file).ok()).flatten().and_then(|d| from_lines(&d));
    }
    if long > LARGEST.0 {
        return None;
    }
    let mut r = image::ImageReader::open(file).ok()?.with_guessed_format().ok()?;
    let mut limits = image::Limits::default();
    (limits.max_image_width, limits.max_image_height, limits.max_alloc) = (Some(LARGEST.1), Some(LARGEST.1), Some(64 << 20));
    r.limits(limits);
    let img = r.decode().ok()?.into_rgba8();
    let mut pm = Pixmap::new(img.width(), img.height())?;
    for (to, c) in pm.pixels_mut().iter_mut().zip(img.pixels()) {
        *to = tiny_skia::ColorU8::from_rgba(c.0[0], c.0[1], c.0[2], c.0[3]).premultiply();
    }
    let (w, h) = (pm.width(), pm.height());
    if w == h && w <= SIDE {
        return Some(pm);
    }
    let all = Part { x: 0, y: 0, w, h };
    let side = w.max(h).min(SIDE);
    let mut to = Pixmap::new(side, side)?;
    lay(&pm, all, side, &mut to);
    Some(to)
}

/// A part of a picture, in pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Part {
    x: u32,
    y: u32,
    w: u32,
    h: u32,
}

/// Put a part into the middle of `to`; its longer side becomes `side` pixels.
fn lay(from: &Pixmap, part: Part, side: u32, to: &mut Pixmap) {
    // (the colours are multiplied already, so nothing see-through bleeds in)
    let Some(img) = image::ImageBuffer::<image::Rgba<u8>, _>::from_raw(from.width(), from.height(), from.data()) else { return };
    let k = side as f32 / part.w.max(part.h).max(1) as f32;
    let size = |v: u32| ((v as f32 * k).round() as u32).clamp(1, side);
    let (w, h) = (size(part.w), size(part.h));
    let cut = image::imageops::crop_imm(&img, part.x, part.y, part.w, part.h);
    let new = image::imageops::resize(&*cut, w, h, image::imageops::FilterType::Triangle);
    let Some(new) = tiny_skia::IntSize::from_wh(w, h).and_then(|s| Pixmap::from_vec(new.into_raw(), s)) else { return };
    let middle = |all: u32, own: u32| (all as i32 - own as i32) / 2;
    to.draw_pixmap(middle(to.width(), w), middle(to.height(), h), new.as_ref(), &Default::default(), Transform::identity(), None);
}

/// How round the plates are, as a part of their side: the Dock may cut other icons to the same shape.
pub const ROUND: f32 = 0.235;
/// How large an icon is on its plate.
const ON_PLATE: f32 = 0.68;
/// How different the light of two colours has to be, to tell one from the other (from 1 to 21).
const CONTRAST: f32 = 1.7;

/// Our own theme. An icon that is a rounded or a whole square already stays as it is (one with
/// room around it is made as large as the others); any other goes on a plate in a soft colour
/// of its own. Some milliseconds: keep what it gives.
pub fn plate(art: &Arc<Art>, dark: bool) -> Arc<Art> {
    let from = art.large();
    let Some(part) = outline(from) else { return art.clone() };
    let made = if is_square(from, part) {
        let near = |a: u32, all: u32| a as f32 >= all as f32 * 0.95;
        if near(part.w, from.width()) && near(part.h, from.height()) {
            return art.clone();
        }
        Pixmap::new(SIDE, SIDE).map(|mut to| {
            lay(from, part, SIDE, &mut to);
            to
        })
    } else {
        on_plate(from, part, dark)
    };
    made.and_then(Art::new).map_or_else(|| art.clone(), Arc::new)
}

/// The part with something in it, without soft shadows; None: there is nothing.
fn outline(p: &Pixmap) -> Option<Part> {
    let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0, 0);
    for (y, row) in p.pixels().chunks_exact(p.width() as usize).enumerate() {
        for (x, _) in row.iter().enumerate().filter(|(_, c)| c.alpha() > 127) {
            (x0, x1) = (x0.min(x as u32), x1.max(x as u32 + 1));
            (y0, y1) = (y0.min(y as u32), y1.max(y as u32 + 1));
        }
    }
    (x0 < x1).then(|| Part { x: x0, y: y0, w: x1 - x0, h: y1 - y0 })
}

/// Whether it fills a rounded square: a circle does not, nor does a letter.
fn is_square(p: &Pixmap, part: Part) -> bool {
    let (w, h) = (part.w as f32, part.h as f32);
    if (w / h - 1.0).abs() > 0.08 {
        return false;
    }
    // rounder than any theme has them, and a little within
    let round = 0.32;
    let within = |x: f32, y: f32| {
        let over = |v: f32| ((v - 0.5).abs() - (0.48 - round)).max(0.0);
        over(x).hypot(over(y)) <= round
    };
    let (mut all, mut full) = (0u32, 0u32);
    for y in 0..part.h {
        for x in 0..part.w {
            if within((x as f32 + 0.5) / w, (y as f32 + 0.5) / h) {
                all += 1;
                full += p.pixel(part.x + x, part.y + y).is_some_and(|c| c.alpha() > 200) as u32;
            }
        }
    }
    full as f32 >= all as f32 * 0.98
}

fn on_plate(from: &Pixmap, part: Part, dark: bool) -> Option<Pixmap> {
    let mut to = Pixmap::new(SIDE, SIDE)?;
    let side = SIDE as f32;
    let (h, s, l) = colour(from, dark);
    let shade = |by: f32| {
        let (r, g, b) = from_hsl(h, s, (l + by).clamp(0.0, 1.0));
        Color::from_rgba(r, g, b, 1.0)
    };
    // (a little light from above)
    let stops = vec![GradientStop::new(0.0, shade(0.03)?), GradientStop::new(1.0, shade(-0.03)?)];
    let shader = LinearGradient::new(Point::from_xy(0.0, 0.0), Point::from_xy(0.0, side), stops, SpreadMode::Pad, Transform::identity())?;
    let mut mask = Mask::new(SIDE, SIDE)?;
    mask.fill_path(&crate::draw::rounded(0.0, 0.0, side, side, side * ROUND)?, FillRule::Winding, true, Transform::identity());
    to.fill_rect(Rect::from_xywh(0.0, 0.0, side, side)?, &Paint { shader, ..Default::default() }, Transform::identity(), Some(&mask));
    lay(from, part, (side * ON_PLATE) as u32, &mut to);
    Some(to)
}

/// The plate's colour (hue, saturation, lightness): the icon's own, as light or dark as the
/// theme, unless the icon would be lost on it.
fn colour(p: &Pixmap, dark: bool) -> (f32, f32, f32) {
    // every few pixels are enough
    let some: Vec<Rgb> = p.pixels().iter().step_by(7).filter(|c| c.alpha() > 127).map(|c| {
        let c = c.demultiply();
        (c.red() as f32 / 255.0, c.green() as f32 / 255.0, c.blue() as f32 / 255.0)
    }).collect();
    // the hue most of its colours are near to: around a circle, the vivid ones count for more
    let (mut x, mut y, mut vivid) = (0.0, 0.0, 0.0);
    for (h, s) in some.iter().map(|c| to_hue(*c)) {
        let (sin, cos) = (h * std::f32::consts::TAU).sin_cos();
        (x, y, vivid) = (x + cos * s, y + sin * s, vivid + s);
    }
    let hue = (y.atan2(x) / std::f32::consts::TAU).rem_euclid(1.0);
    // (all colours at once, or none: grey)
    let one = if some.is_empty() { 0.0 } else { x.hypot(y) / some.len() as f32 };
    let vivid = if vivid > 0.0 { one.min(1.0) } else { 0.0 };
    let lights = if dark { [0.21, 0.32, 0.46, 0.64, 0.84] } else { [0.92, 0.80, 0.64, 0.42, 0.24] };
    let full = if dark { 0.42 } else { 0.75 };
    let of = |l: f32| (hue, full * (vivid * 2.0).min(1.0), l);
    // how much of the icon one can tell from the plate
    let clear = |l: f32| {
        let (h, s, l) = of(l);
        let back = light(from_hsl(h, s, l));
        some.iter().filter(|c| contrast(light(**c), back) >= CONTRAST).count() as f32 / some.len().max(1) as f32
    };
    let mut best = (lights[0], clear(lights[0]));
    for l in &lights[1..] {
        if best.1 >= 0.6 {
            break;
        }
        let c = clear(*l);
        if c > best.1 {
            best = (*l, c);
        }
    }
    of(best.0)
}

/// How bright a colour is to the eye.
fn light((r, g, b): Rgb) -> f32 {
    let one = |v: f32| if v <= 0.040_45 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
    0.2126 * one(r) + 0.7152 * one(g) + 0.0722 * one(b)
}

fn contrast(a: f32, b: f32) -> f32 {
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// The hue, from 0 to 1, and how far from grey it is.
fn to_hue((r, g, b): Rgb) -> (f32, f32) {
    let (most, least) = (r.max(g).max(b), r.min(g).min(b));
    let d = most - least;
    if d < 0.001 {
        return (0.0, 0.0);
    }
    let h = if most == r { ((g - b) / d).rem_euclid(6.0) } else if most == g { (b - r) / d + 2.0 } else { (r - g) / d + 4.0 };
    (h / 6.0, d)
}

fn from_hsl(h: f32, s: f32, l: f32) -> Rgb {
    let a = s * l.min(1.0 - l);
    let one = |n: f32| {
        let k = (n + h * 12.0) % 12.0;
        l - a * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0)
    };
    (one(0.0), one(8.0), one(4.0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::draw::rounded;

    const RED: [u8; 4] = [220, 40, 40, 255];

    fn drawn(paths: &[(tiny_skia::Path, [u8; 4])]) -> Arc<Art> {
        let mut p = Pixmap::new(SIDE, SIDE).unwrap();
        for (path, [r, g, b, a]) in paths {
            let mut paint = Paint::default();
            paint.set_color_rgba8(*r, *g, *b, *a);
            p.fill_path(path, &paint, FillRule::Winding, Transform::identity(), None);
        }
        Arc::new(Art::new(p).unwrap())
    }

    fn square(at: f32, side: f32, round: f32, c: [u8; 4]) -> (tiny_skia::Path, [u8; 4]) {
        (rounded(at, at, side, side, side * round).unwrap(), c)
    }

    fn circle(r: f32, c: [u8; 4]) -> (tiny_skia::Path, [u8; 4]) {
        (tiny_skia::PathBuilder::from_circle(64.0, 64.0, r).unwrap(), c)
    }

    fn at(p: &Pixmap, x: u32, y: u32) -> [u8; 4] {
        let c = p.pixel(x, y).unwrap().demultiply();
        [c.red(), c.green(), c.blue(), c.alpha()]
    }

    fn light_at(p: &Pixmap, x: u32, y: u32) -> f32 {
        let c = at(p, x, y);
        light((c[0] as f32 / 255.0, c[1] as f32 / 255.0, c[2] as f32 / 255.0))
    }

    #[test]
    fn squares_stay_as_they_are() {
        for round in [0.0, 0.1, 0.225, 0.3] {
            let a = drawn(&[square(0.0, 128.0, round, RED), circle(20.0, [255; 4])]);
            assert!([true, false].iter().all(|d| Arc::ptr_eq(&plate(&a, *d), &a)), "{round}");
        }
        // one with room around it: as large as the others, on no plate
        let p = plate(&drawn(&[square(14.0, 100.0, 0.225, RED)]), false);
        assert_eq!([at(p.large(), 64, 1), at(p.large(), 1, 64), at(p.large(), 64, 126)], [RED; 3]);
        assert_eq!(at(p.large(), 0, 0)[3], 0);
        // nothing at all
        let none = drawn(&[]);
        assert!(Arc::ptr_eq(&plate(&none, true), &none));
    }

    #[test]
    fn others_go_on_a_plate() {
        let shapes = [drawn(&[circle(64.0, RED)]), drawn(&[(rounded(50.0, 4.0, 28.0, 120.0, 4.0).unwrap(), RED)])];
        for (dark, a) in [(true, &shapes[0]), (false, &shapes[0]), (true, &shapes[1]), (false, &shapes[1])] {
            let p = plate(a, dark);
            let p = p.large();
            assert_eq!((p.width(), at(p, 0, 0)[3], at(p, 64, 0)[3], at(p, 127, 64)[3]), (SIDE, 0, 255, 255), "a rounded square");
            assert_eq!(at(p, 64, 64), RED, "the icon in its middle");
            let [r, g, b, _] = at(p, 64, 8);
            assert!(r > g && r > b, "a red tint: {r} {g} {b}");
            assert!(if dark { r < 110 } else { g > 200 }, "dark {dark}: {r} {g} {b}");
            assert_eq!(at(p, 64, 13), at(p, 20, 13), "it ends within the plate");
        }
    }

    #[test]
    fn never_lost_on_its_plate() {
        for c in [[255, 255, 255, 255], [0, 0, 0, 255], [250, 240, 60, 255], [20, 20, 90, 255], [128, 128, 128, 255], [90, 200, 250, 255]] {
            for dark in [true, false] {
                let p = plate(&drawn(&[circle(60.0, c)]), dark);
                let k = contrast(light_at(p.large(), 64, 64), light_at(p.large(), 64, 10));
                assert!(k > 1.5, "{c:?}, dark {dark}: {k}");
            }
        }
        // grey ones get no colour
        let [r, g, b, _] = at(plate(&drawn(&[circle(60.0, [0, 0, 0, 255])]), false).large(), 64, 8);
        assert!(r == g && g == b && r > 200);
    }

    #[test]
    fn made_of_lines() {
        let svg = |size: &str, inside: &str| from_lines(format!(r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" {size}>{inside}</svg>"#).as_bytes());
        // (however small it says it is, it has all pixels; one that is not square is in the middle)
        let p = svg(r#"width="16" height="8""#, r##"<rect width="16" height="8" fill="#dc2828"/>"##).unwrap();
        assert_eq!((p.width(), p.height()), (SIDE, SIDE));
        assert_eq!([at(&p, 1, 34), at(&p, 126, 93), at(&p, 64, 64)], [RED; 3]);
        assert_eq!([at(&p, 64, 30)[3], at(&p, 64, 98)[3]], [0, 0]);
        let p = svg(r#"viewBox="0 0 1000 1000""#, r##"<defs><linearGradient id="a"><stop stop-color="#dc2828"/><stop offset="1" stop-color="#dc2828"/></linearGradient></defs><circle cx="500" cy="500" r="500" fill="url(#a)"/>"##).unwrap();
        assert_eq!((at(&p, 64, 64), at(&p, 0, 0)[3]), (RED, 0));
        // it opens no other files
        let other = std::env::temp_dir().join(format!("creative-island-other-{}.png", std::process::id()));
        let mut red = Pixmap::new(8, 8).unwrap();
        red.fill(Color::from_rgba8(220, 40, 40, 255));
        red.save_png(&other).unwrap();
        let p = svg(r#"width="8" height="8""#, &format!(r#"<image width="8" height="8" xlink:href="{}"/>"#, other.display())).unwrap();
        assert!(p.data().iter().all(|b| *b == 0));
        std::fs::remove_file(&other).unwrap();
        for bad in ["", "<svg", "<html/>", "\0\u{1}", r#"<svg xmlns="http://www.w3.org/2000/svg" width="0" height="0"/>"#] {
            assert!(from_lines(bad.as_bytes()).is_none(), "{bad}");
        }
    }

    #[test]
    fn colours_there_and_back() {
        for c in [(1.0, 0.0, 0.0), (0.0, 1.0, 0.0), (0.0, 0.0, 1.0), (0.0, 1.0, 1.0), (1.0, 0.0, 1.0)] {
            let (h, s) = to_hue(c);
            let n = from_hsl(h, s, 0.5);
            assert!((n.0 - c.0).abs() + (n.1 - c.1).abs() + (n.2 - c.2).abs() < 0.01, "{c:?} {n:?}");
        }
        assert_eq!(from_hsl(0.3, 0.0, 0.5), (0.5, 0.5, 0.5));
    }

    #[test]
    fn what_a_picture_may_be_called() {
        assert_eq!(names("Paint Box", r"file:C:\x\PaintBox64.exe"), ["paintbox", "paintbox64"]);
        assert_eq!(names("Notes", "id:Maker.QuickNotes_8abc!App"), ["notes", "quicknotes", "makerquicknotes"]);
        assert_eq!(names("Mail", "id:maker.suite_8abc!Maker.Letters"), ["mail", "letters", "suite", "makersuite"]);
        assert_eq!(names("Files", "org.maker.Folders"), ["files", "folders", "orgmakerfolders"]);
        assert_eq!(names("", r"id:{0-1}\tool\Draw.EXE"), ["draw"]);
        assert_eq!(names("", "ééé"), ["ééé"]);
        assert!(names("", "").is_empty());
        for (n, short) in [
            ("Paint Box-icon", ("paintbox", 0)), ("paint_box_icon_64", ("paintbox", 64)), ("Paint-Box 128x128@2x", ("paintbox", 128)), ("icon", ("icon", 0)),
            ("64", ("64", 0)), ("player 3", ("player3", 0)), ("notes-256px", ("notes", 256)), ("a-64x32", ("a64x32", 0)),
        ] {
            assert_eq!(without_end(n), (short.0.to_string(), short.1), "{n}");
        }
    }

    /// Gone when it is dropped.
    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Folder {
            let f = std::env::temp_dir().join(format!("creative-island-{name}-{}", std::process::id()));
            std::fs::create_dir_all(&f).unwrap();
            Folder(f)
        }

        fn put(&self, name: &str, (w, h): (u32, u32), red: u8) {
            let file = self.0.join(name);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            image::RgbImage::from_pixel(w, h, image::Rgb([red, 0, 0])).save(file).unwrap();
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn a_folder_of_icons() {
        let f = Folder::new("pack");
        f.put("Paint Box-icon-64.png", (64, 64), 64);
        f.put("Paint Box-icon-256.png", (256, 256), 200);
        f.put("a/letters.jpg", (40, 20), 100);
        f.put("a/b/deep.png", (8, 8), 1);
        f.put("a/b/c/too_deep.png", (8, 8), 1);
        std::fs::write(f.0.join("broken.png"), b"no picture").unwrap();
        std::fs::write(f.0.join("notes.txt"), b"text").unwrap();
        let p = Pack::load(&f.0);
        let red = |name: &str, key: &str| p.find(name, key).map(|a| (a.large().width(), a.large().height(), a.large().pixel(a.large().width() / 2, a.large().height() / 2).unwrap().red()));
        assert_eq!(red("Paint Box", ""), Some((SIDE, SIDE, 200)), "the larger one, made to fit");
        assert_eq!(red("Something", r"file:C:\x\paintbox.exe").map(|r| r.2), Some(200));
        let (w, h, r) = red("Mail", "id:Maker.Letters_1!App").unwrap();
        assert!((w, h) == (40, 40) && r.abs_diff(100) < 4, "square, but not stretched");
        assert!(red("deep", "").is_some() && red("too deep", "").is_none() && red("broken", "").is_none() && red("notes", "").is_none());
        assert!(Arc::ptr_eq(&p.find("deep", "").unwrap(), &p.find("Deep", "").unwrap()), "opened once");
        // it goes away meanwhile
        let q = Pack::load(&f.0);
        drop(f);
        assert!(!q.is_empty() && q.find("deep", "").is_none());
        assert!(p.find("deep", "").is_some());
        assert!(Pack::load(&q.files["deep"]).is_empty(), "no such folder");
    }

    /// UI_GALLERY=/some/folder cargo test icons_gallery -- --ignored
    #[test]
    #[ignore]
    fn icons_gallery() {
        let Some(dir) = std::env::var_os("UI_GALLERY").map(PathBuf::from) else { return };
        let mut star = tiny_skia::PathBuilder::new();
        for i in 0..10 {
            let (r, a) = (if i % 2 == 0 { 62.0 } else { 27.0 }, i as f32 * std::f32::consts::PI / 5.0);
            let (x, y) = (64.0 + r * a.sin(), 66.0 - r * a.cos());
            if i == 0 { star.move_to(x, y) } else { star.line_to(x, y) }
        }
        star.close();
        let star = star.finish().unwrap();
        let bar = |x, y, w, h| rounded(x, y, w, h, 6.0).unwrap();
        let all = [
            drawn(&[square(0.0, 128.0, 0.225, [60, 120, 240, 255]), circle(30.0, [255; 4])]),
            drawn(&[square(13.0, 102.0, 0.225, [250, 150, 30, 255]), circle(26.0, [255; 4])]),
            drawn(&[square(0.0, 128.0, 0.0, [40, 160, 90, 255])]),
            drawn(&[circle(62.0, RED), circle(24.0, [255; 4])]),
            drawn(&[(star.clone(), [250, 200, 40, 255])]),
            drawn(&[(star, [255; 4])]),
            drawn(&[(bar(20.0, 10.0, 88.0, 24.0), [20, 20, 24, 255]), (bar(52.0, 10.0, 24.0, 108.0), [20, 20, 24, 255])]),
            drawn(&[(bar(4.0, 30.0, 120.0, 68.0), [120, 80, 230, 255]), (bar(16.0, 42.0, 60.0, 10.0), [255; 4])]),
            drawn(&[(bar(10.0, 10.0, 50.0, 50.0), [240, 80, 60, 255]), (bar(68.0, 10.0, 50.0, 50.0), [90, 190, 60, 255]),
                (bar(10.0, 68.0, 50.0, 50.0), [50, 150, 240, 255]), (bar(68.0, 68.0, 50.0, 50.0), [250, 190, 40, 255])]),
            drawn(&[circle(60.0, [128, 128, 132, 255])]),
        ];
        let mut to = Pixmap::new(all.len() as u32 * 144 + 16, 3 * 144 + 16).unwrap();
        to.fill(Color::from_rgba8(150, 156, 166, 255));
        let mut took = std::time::Duration::ZERO;
        for (i, a) in all.iter().enumerate() {
            let t = std::time::Instant::now();
            let rows = [a.clone(), plate(a, false), plate(a, true)];
            took = took.max(t.elapsed());
            for (j, a) in rows.iter().enumerate() {
                to.draw_pixmap(16 + i as i32 * 144, 16 + j as i32 * 144, a.large().as_ref(), &Default::default(), Transform::identity(), None);
            }
        }
        println!("both plates of an icon: {took:?} at most");
        image::save_buffer(dir.join("icons.png"), to.data(), to.width(), to.height(), image::ColorType::Rgba8).unwrap();
    }
}
