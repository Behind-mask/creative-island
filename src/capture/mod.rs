//! Pictures of the screen: a frozen picture lies over it, on which an area is drawn or a window
//! is clicked (`select`). The result is saved as a PNG file and copied; its text can be read.
//!   Windows: GDI; the text by Windows' own reader
//!   Linux:   X11, or the desktop's own dialog on Wayland; the text by `tesseract`, if installed
//! A picture never leaves the computer. Its text does only when Search or Translate is clicked.

#[cfg_attr(windows, path = "windows.rs")]
#[cfg_attr(unix, path = "linux.rs")]
mod imp;
pub mod loupe;
pub mod select;
#[cfg(windows)]
pub mod theirs;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use tiny_skia::Pixmap;

use crate::model::{AppEvent, Tx};
use crate::surface::Place;

/// The address of a web page can't be much longer than this.
const LONGEST: usize = 1800;

/// In pixels, from the top left corner of the picture.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Area {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Area {
    pub fn between(a: (i32, i32), b: (i32, i32)) -> Area {
        Area { x: a.0.min(b.0), y: a.1.min(b.1), w: (a.0 - b.0).abs(), h: (a.1 - b.1).abs() }
    }

    /// What is in both.
    pub fn within(self, o: Area) -> Option<Area> {
        let (x, y) = (self.x.max(o.x), self.y.max(o.y));
        let (w, h) = ((self.x + self.w).min(o.x + o.w) - x, (self.y + self.h).min(o.y + o.h) - y);
        (w > 0 && h > 0).then_some(Area { x, y, w, h })
    }

    pub fn contains(self, (x, y): (i32, i32)) -> bool {
        (self.x..self.x + self.w).contains(&x) && (self.y..self.y + self.h).contains(&y)
    }
}

/// What lies over the frozen screen.
pub enum Over {
    Area(Box<select::Select>),
    Colour(Box<loupe::Loupe>),
}

impl Over {
    pub fn moved(&mut self, to: (i32, i32)) -> bool {
        match self {
            Over::Area(s) => s.moved(to),
            Over::Colour(l) => l.moved(to),
        }
    }

    pub fn press(&mut self) {
        match self {
            Over::Area(s) => s.press(),
            Over::Colour(l) => l.press(),
        }
    }

    pub fn release(&mut self) -> Option<select::Done> {
        match self {
            Over::Area(s) => s.release(),
            Over::Colour(l) => l.release(),
        }
    }

    /// What it is over with, and whether to draw it again.
    pub fn key(&mut self, k: &winit::keyboard::Key) -> (Option<select::Done>, bool) {
        match self {
            Over::Area(s) => (s.key(k), false),
            Over::Colour(l) => l.key(k),
        }
    }

    pub fn draw(&mut self, p: &mut crate::draw::Painter, theme: &crate::ui::theme::Theme, full: bool) -> (f32, f32, f32, f32) {
        match self {
            Over::Area(s) => s.draw(p, theme, full),
            Over::Colour(l) => l.draw(p, full),
        }
    }
}

/// One screen as it was, and where the windows on it are: the topmost first.
pub struct Shot {
    pub image: Pixmap,
    pub windows: Vec<Area>,
}

impl Shot {
    pub fn all(&self) -> Area {
        Area { x: 0, y: 0, w: self.image.width() as i32, h: self.image.height() as i32 }
    }
}

/// Saved.
#[derive(Clone, Debug)]
pub struct Picture {
    pub path: PathBuf,
    pub image: Pixmap,
    pub small: Arc<Pixmap>,
    /// It is on the clipboard already.
    pub copied: bool,
    /// Windows has taken it.
    pub theirs: bool,
    /// Nobody has saved it: its file is only there for now.
    pub draft: bool,
}

/// What can be done with one, or with the text in it.
#[derive(Clone, Debug, PartialEq)]
pub enum After {
    Folder(PathBuf),
    /// With the program for that.
    Edit(PathBuf),
    /// Keep one that was only copied.
    Save(PathBuf),
    Read(PathBuf),
    Copy(String),
    Search(String),
    Translate(String),
    /// The same buttons are under what is said of updates and other copies: a web page, the new
    /// version, and this copy instead of the one that runs.
    Page(String),
    Update,
    UseCopy(PathBuf),
}

/// The desktop asks itself what to take: it does not let us look at the screen.
pub fn by_desktop() -> bool {
    imp::by_desktop()
}

/// ... and answers with `AppEvent::Captured`, or with nothing when it was called off.
pub fn ask_desktop(tx: Tx) {
    let _ = std::thread::Builder::new().name("capture".into()).spawn(move || {
        let done = imp::ask_desktop().and_then(|p| match p {
            Some(p) => open(&p).map(Some),
            None => Ok(None),
        });
        if let Some(done) = done.transpose() {
            let _ = tx.send_event(AppEvent::Captured(done));
        }
    });
}

/// The desktop lets someone take a colour, where we can't look at the screen.
pub fn ask_colour(tx: Tx) {
    let _ = std::thread::Builder::new().name("colour".into()).spawn(move || {
        let _ = tx.send_event(AppEvent::Tool(crate::dock::modules::tools::News::Colour(imp::ask_colour())));
    });
}

fn open(path: &Path) -> Result<Picture, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let img = image::load_from_memory(&bytes).map_err(|e| e.to_string())?.to_rgba8();
    let (w, h) = img.dimensions();
    let mut image = Pixmap::new(w, h).ok_or("empty")?;
    for (to, from) in image.data_mut().chunks_exact_mut(4).zip(img.pixels()) {
        to.copy_from_slice(&[from.0[0], from.0[1], from.0[2], 255]);
    }
    Ok(Picture { small: Arc::new(small(&image)), image, path: path.into(), copied: false, theirs: false, draft: false })
}

/// This part of the screen, as it is now.
pub fn take(at: Place) -> Result<Shot, String> {
    let image = imp::grab(at)?;
    let all = Area { x: 0, y: 0, w: at.w as i32, h: at.h as i32 };
    let windows = imp::windows().into_iter().filter_map(|w| Area { x: w.x - at.x, y: w.y - at.y, ..w }.within(all)).collect();
    Ok(Shot { image, windows })
}

/// Save this part of it. Answers with `AppEvent::Captured`.
pub fn save(image: Pixmap, area: Area, tx: Tx) {
    let _ = std::thread::Builder::new().name("capture".into()).spawn(move || {
        let _ = tx.send_event(AppEvent::Captured(keep(&image, area, &folder())));
    });
}

fn keep(image: &Pixmap, area: Area, folder: &Path) -> Result<Picture, String> {
    let image = cut(image, area).ok_or("empty")?;
    std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
    let path = write_png(&image, folder)?;
    Ok(Picture { small: Arc::new(small(&image)), image, path, copied: false, theirs: false, draft: false })
}

fn write_png(image: &Pixmap, folder: &Path) -> Result<PathBuf, String> {
    let mut png = Vec::new();
    // (nothing in it is see-through: three bytes are enough)
    let rgb: Vec<u8> = image.data().chunks_exact(4).flat_map(|c| [c[0], c[1], c[2]]).collect();
    image::ImageEncoder::write_image(
        image::codecs::png::PngEncoder::new(&mut png), &rgb, image.width(), image.height(), image::ExtendedColorType::Rgb8,
    ).map_err(|e| e.to_string())?;
    write_new(folder, &chrono::Local::now().format("%Y-%m-%d %H%M%S").to_string(), &png).map_err(|e| e.to_string())
}

/// A file that was not there before.
fn write_new(folder: &Path, when: &str, bytes: &[u8]) -> std::io::Result<PathBuf> {
    use std::io::Write;
    for n in 1.. {
        let more = if n == 1 { String::new() } else { format!(" ({n})") };
        let path = folder.join(format!("Screenshot {when}{more}.png"));
        #[cfg(windows)]
        theirs::is_ours(&path);
        match std::fs::File::create_new(&path) {
            Ok(mut f) => return f.write_all(bytes).map(|_| path),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && n < 100 => {}
            Err(e) => return Err(e),
        }
    }
    unreachable!()
}

fn cut(from: &Pixmap, area: Area) -> Option<Pixmap> {
    let a = area.within(Area { x: 0, y: 0, w: from.width() as i32, h: from.height() as i32 })?;
    let mut to = Pixmap::new(a.w as u32, a.h as u32)?;
    let (all, wide) = (from.width() as usize * 4, a.w as usize * 4);
    for (row, line) in to.data_mut().chunks_exact_mut(wide).enumerate() {
        let at = (a.y as usize + row) * all + a.x as usize * 4;
        line.copy_from_slice(&from.data()[at..at + wide]);
    }
    Some(to)
}

/// The middle of it, for the pill.
fn small(image: &Pixmap) -> Pixmap {
    const SIDE: u32 = 128;
    let mut to = Pixmap::new(SIDE, SIDE).expect("not empty");
    let (w, h) = (image.width() as f32, image.height() as f32);
    let k = SIDE as f32 / w.min(h);
    let place = tiny_skia::Transform::from_row(k, 0.0, 0.0, k, (SIDE as f32 - w * k) / 2.0, (SIDE as f32 - h * k) / 2.0);
    let paint = tiny_skia::PixmapPaint { quality: tiny_skia::FilterQuality::Bilinear, ..Default::default() };
    to.draw_pixmap(0, 0, image.as_ref(), &paint, place, None);
    to
}

/// The user's folder for music and recordings.
pub fn music() -> PathBuf {
    imp::music()
}

/// Where the system keeps its own pictures of the screen.
fn folder() -> PathBuf {
    imp::pictures().join("Screenshots")
}

/// Read the text in a picture. Answers with `AppEvent::TextRead`.
pub fn read_text(path: PathBuf, tx: Tx) {
    let _ = std::thread::Builder::new().name("read-text".into()).spawn(move || {
        crate::control::prepare_thread();
        let _ = tx.send_event(AppEvent::TextRead(imp::read_text(&path).map(|t| t.trim().to_string())));
    });
}

/// As much of `text` as fits into the address of a web page.
fn fits(text: &str) -> String {
    let mut all = text.split_whitespace().collect::<Vec<_>>().join(" ");
    while crate::net::encode_query(&[("q", &all)]).len() > LONGEST {
        let n = all.chars().count();
        all = all.chars().take(n - (n / 10).max(1)).collect();
    }
    all
}

pub fn search_page(text: &str) -> String {
    format!("https://www.google.com/search?{}", crate::net::encode_query(&[("q", &fits(text))]))
}

/// Into the language of the app.
pub fn translate_page(text: &str) -> String {
    let to = crate::i18n::current().code();
    format!("https://translate.google.com/?{}", crate::net::encode_query(&[("sl", "auto"), ("tl", to), ("op", "translate"), ("text", &fits(text))]))
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// Each pixel says where it is.
    pub fn picture(w: u32, h: u32) -> Pixmap {
        let mut pm = Pixmap::new(w, h).unwrap();
        for (i, c) in pm.data_mut().chunks_exact_mut(4).enumerate() {
            c.copy_from_slice(&[(i as u32 % w) as u8, (i as u32 / w) as u8, 7, 255]);
        }
        pm
    }

    #[test]
    fn areas() {
        assert_eq!(Area::between((30, 5), (10, 25)), Area { x: 10, y: 5, w: 20, h: 20 });
        let a = Area { x: -10, y: 5, w: 20, h: 20 };
        assert_eq!(a.within(Area { x: 0, y: 0, w: 100, h: 10 }), Some(Area { x: 0, y: 5, w: 10, h: 5 }));
        assert_eq!(a.within(Area { x: 50, y: 0, w: 9, h: 9 }), None);
    }

    #[test]
    fn saves_exactly_the_part() {
        let dir = std::env::temp_dir().join(format!("creative-island-capture-{}", std::process::id()));
        let all = picture(200, 100);
        let p = keep(&all, Area { x: 150, y: 40, w: 90, h: 30 }, &dir).unwrap();
        let q = keep(&all, Area { x: 0, y: 0, w: 1, h: 1 }, &dir).unwrap();
        assert_ne!(p.path, q.path, "in the same second");
        let read = image::load_from_memory(&std::fs::read(&p.path).unwrap()).unwrap().to_rgb8();
        assert_eq!(read.dimensions(), (50, 30), "only what is on the screen");
        assert_eq!((read.get_pixel(0, 0).0, read.get_pixel(49, 29).0), ([150, 40, 7], [199, 69, 7]));
        assert_eq!((p.image.width(), p.small.width()), (50, 128));
        assert_eq!(open(&p.path).unwrap().image.data(), p.image.data());
        assert!(keep(&all, Area { x: 300, y: 0, w: 5, h: 5 }, &dir).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn only_so_much_text_goes_into_an_address() {
        assert_eq!(search_page("two\n words & more"), "https://www.google.com/search?q=two%20words%20%26%20more");
        for long in ["word ".repeat(2000), "слово ".repeat(2000)] {
            let page = translate_page(&long);
            assert!(page.len() < LONGEST + 100 && page.len() > LONGEST / 2 && page.contains("tl=en"));
        }
    }

    /// Looks at the screen, and keeps nothing.
    #[test]
    #[ignore]
    fn real_capture() {
        crate::control::prepare_thread();
        let t = std::time::Instant::now();
        let shot = take(Place { x: 0, y: 0, w: 1920, h: 1200 }).unwrap();
        let first = shot.image.pixels()[0];
        println!("in {:?}: one colour only {}, {} windows, into {}", t.elapsed(), shot.image.pixels().iter().all(|p| *p == first), shot.windows.len(), folder().is_dir());
    }

    /// A picture with words on it, drawn here.
    #[test]
    #[ignore]
    fn real_text() {
        use crate::draw::{Align, Painter, TextEngine, BLACK};
        crate::control::prepare_thread();
        let mut pm = Pixmap::new(900, 200).unwrap();
        pm.fill(tiny_skia::Color::WHITE);
        let mut text = TextEngine::new();
        let mut p = Painter::new(pm.as_mut(), 2.0, &mut text);
        p.text("The train leaves at noon", 20.0, 15.0, 14.0, false, BLACK, 1.0, None, Align::Left);
        p.text("from platform seven", 20.0, 50.0, 14.0, false, BLACK, 1.0, None, Align::Left);
        let dir = std::env::temp_dir().join(format!("creative-island-text-{}", std::process::id()));
        let saved = keep(&pm, Area { x: 0, y: 0, w: 900, h: 200 }, &dir).unwrap();
        let t = std::time::Instant::now();
        let read = imp::read_text(&saved.path);
        println!("in {:?}: {read:?}", t.elapsed());
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(read.unwrap().split_whitespace().collect::<Vec<_>>().join(" "), "The train leaves at noon from platform seven");
    }
}
