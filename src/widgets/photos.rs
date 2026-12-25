//! A picture; a click goes on to the next one in its folder.

use std::path::{Path, PathBuf};

use tiny_skia::Pixmap;

use super::{nothing, Do, Size, Widget, ROUND};
use crate::draw::Icon;
use crate::i18n::t;
use crate::pages::{Action, Cx};
use crate::ui::{Rect, Ui};

/// The largest file that is opened.
const MOST: u64 = 60 << 20;

#[derive(Default)]
pub struct Photos {
    path: PathBuf,
    picture: Option<Pixmap>,
    /// What was asked for last: the file, and how large.
    asked: Option<(PathBuf, (u32, u32))>,
    failed: bool,
}

impl Widget for Photos {
    fn draw(&mut self, ui: &mut Ui<Action>, _: &Cx, r: Rect, _: Size) {
        if self.path.as_os_str().is_empty() {
            ui.click(r, t("widget.photos"), Action::Widget(Do::Choose));
            return nothing(ui, r, Icon::Plus, t("pick.picture"));
        }
        ui.click(r, t("widget.photos"), Action::Widget(Do::Next));
        match &self.picture {
            Some(p) => {
                // (made for another size, until the right one is there: the middle of it)
                let (w, h) = (p.width() as f32, p.height() as f32);
                let k = (w / r.w).min(h / r.h);
                let (cw, ch) = ((r.w * k).round().max(1.0), (r.h * k).round().max(1.0));
                let part = ((w - cw).abs() > 2.0 || (h - ch).abs() > 2.0)
                    .then(|| tiny_skia::IntRect::from_xywh(((w - cw) / 2.0) as i32, ((h - ch) / 2.0) as i32, cw as u32, ch as u32).and_then(|c| p.clone_rect(c))).flatten();
                ui.p.picture(part.as_ref().unwrap_or(p), r.x, r.y, r.w, r.h, ROUND, ui.a);
            }
            None if self.failed => nothing(ui, r, Icon::Info, t("pick.not_a_picture")),
            None => {}
        }
    }

    fn fills(&self) -> bool {
        self.picture.is_some()
    }

    fn looks(&self, _: &Cx, _: Size) -> String {
        format!("{:?} {} {:?}", self.path, self.failed, self.picture.as_ref().map(|p| (p.width(), p.height())))
    }

    fn set(&mut self, data: &str) {
        if self.path != Path::new(data) {
            (self.path, self.failed) = (data.into(), false);
        }
    }

    fn wants(&mut self, size: (u32, u32)) -> Option<PathBuf> {
        let new = (self.path.clone(), size);
        if self.path.as_os_str().is_empty() || self.asked.as_ref() == Some(&new) {
            return None;
        }
        self.asked = Some(new);
        Some(self.path.clone())
    }

    fn chooses(&self) -> bool {
        true
    }

    fn give(&mut self, path: &Path, size: (u32, u32), picture: &Option<Pixmap>) -> bool {
        // (it may be another one by now, or have another size)
        if self.path != path || self.asked.as_ref().is_none_or(|a| a.1 != size) {
            return false;
        }
        (self.failed, self.picture) = (picture.is_none(), picture.clone());
        true
    }
}

/// The picture, upright, its middle in this size.
pub fn read(path: &Path, (w, h): (u32, u32)) -> Option<Pixmap> {
    if std::fs::metadata(path).ok()?.len() > MOST {
        return None;
    }
    let mut from = image::ImageReader::open(path).ok()?.with_guessed_format().ok()?.into_decoder().ok()?;
    let turned = image::ImageDecoder::orientation(&mut from).unwrap_or(image::metadata::Orientation::NoTransforms);
    let mut img = image::DynamicImage::from_decoder(from).ok()?;
    img.apply_orientation(turned);
    crate::model::picture_of(&img.to_rgba8(), w, h)
}

/// The next picture in the same folder, by name; after the last comes the first.
pub fn next(path: &Path) -> Option<PathBuf> {
    let picture = |p: &Path| p.extension().is_some_and(|e| ["png", "jpg", "jpeg", "webp"].iter().any(|k| e.eq_ignore_ascii_case(k)));
    let mut all: Vec<PathBuf> = std::fs::read_dir(path.parent()?).ok()?.flatten().map(|e| e.path()).filter(|p| picture(p)).collect();
    all.sort();
    let after = all.iter().find(|p| p.as_path() > path).or(all.first())?;
    (after != path).then(|| after.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn through_the_folder() {
        let dir = crate::store::TestDir::new("photos");
        for f in ["b.jpg", "a.PNG", "c.webp", "notes.txt"] {
            std::fs::write(dir.0.join(f), "").unwrap();
        }
        let go = |f: &str| next(&dir.0.join(f)).map(|p| p.file_name().unwrap().to_string_lossy().into_owned());
        assert_eq!((go("a.PNG"), go("b.jpg"), go("c.webp")), (Some("b.jpg".into()), Some("c.webp".into()), Some("a.PNG".into())));
        assert_eq!(go("bb.jpg"), Some("c.webp".into()), "one that is gone");
        assert_eq!(next(Path::new("/nonexistent/x.png")), None);
    }

    #[test]
    fn asks_once() {
        let mut p = Photos::default();
        assert_eq!(p.wants((160, 160)), None);
        p.set("/x/a.png");
        assert_eq!(p.wants((160, 160)), Some("/x/a.png".into()));
        assert_eq!(p.wants((160, 160)), None);
        assert_eq!(p.wants((336, 160)), Some("/x/a.png".into()), "in another size");
        p.set("/x/b.png");
        assert!(!p.give(Path::new("/x/a.png"), (336, 160), &None) && !p.failed);
        assert!(p.wants((160, 160)).is_some());
        assert!(!p.give(Path::new("/x/b.png"), (336, 160), &None), "too late for that size");
        assert!(p.give(Path::new("/x/b.png"), (160, 160), &None) && p.failed);
    }
}
