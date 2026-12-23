//! Dragging files from the shelf to another program on Windows.

use std::path::PathBuf;

/// Drag these files. Returns once they are dropped, or not.
pub fn drag_out(window: &winit::window::Window, paths: Vec<PathBuf>) {
    let sheet = {
        let mut png = std::io::Cursor::new(Vec::new());
        let picture = image::RgbaImage::from_fn(30, 38, |x, y| {
            let line = (6..24).contains(&x) && [8, 9, 15, 16, 22, 23].contains(&y);
            image::Rgba(if line { [255, 255, 255, 255] } else { [0x9A, 0x83, 0xFF, 255] })
        });
        let _ = picture.write_to(&mut png, image::ImageFormat::Png);
        drag::Image::Raw(png.into_inner())
    };
    if let Err(e) = drag::start_drag(window, drag::DragItem::Files(paths), sheet, |_, _| {}, drag::Options::default()) {
        eprintln!("creative-island: dragging: {e}");
    }
}
