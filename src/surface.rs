//! A window of ours with the picture on it. The notch is an overlay; Settings is an ordinary
//! window; widgets lie on the desktop.

use std::sync::Arc;
use std::time::Instant;

use tiny_skia::Pixmap;
use winit::dpi::{LogicalSize, PhysicalPosition, PhysicalSize};
use winit::event_loop::ActiveEventLoop;
use winit::window::{Window, WindowId, WindowLevel};

use crate::draw::{Painter, TextEngine};
use crate::model::{AppEvent, Tx};
use crate::platform;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    /// See-through, on top, out of the task bar; it never takes the keyboard by itself.
    Overlay,
    /// With a frame, in the task bar, resizable.
    Ordinary,
    /// See-through, too, but below all other windows; it never takes the keyboard.
    Desktop,
}

/// A window's top-left corner and size, in pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
}

/// How long a frame took, in ms: making the picture, and with handing it to the screen.
pub struct Took {
    pub drawing: f64,
    pub all: f64,
}

pub struct Surface {
    /// For screen readers, and whether one listens. (It goes before the window does.)
    access: Option<(accesskit_winit::Adapter, bool)>,
    pub window: Arc<Window>,
    kind: Kind,
    presenter: Option<platform::Presenter>,
    pixmap: Option<Pixmap>,
    pub scale: f64,
    /// Top-left corner, in pixels.
    pub pos: (f64, f64),
    placed: Option<Place>, // where we last asked it to be
    /// It gets its place and size together with its next picture, so that both change at once.
    at_once: bool,
    /// ... and that is due.
    due: bool,
    /// How much was reserved at the top when `go_back` last looked.
    tried: Option<i32>,
    pub shown: bool,
    /// It is hidden once nothing flies any more.
    hides: bool,
    areas: Vec<(i32, i32, u32, u32)>, // pixels
    pointer_beside: bool,
}

impl Surface {
    /// Not on screen yet: `show` it.
    pub fn overlay(el: &ActiveEventLoop, title: &str, at: Option<Place>) -> Result<Surface, String> {
        Surface::bare(el, title, at, Kind::Overlay)
    }

    /// The same for a window that lies on the desktop.
    pub fn desktop(el: &ActiveEventLoop, title: &str, at: Place) -> Result<Surface, String> {
        Surface::bare(el, title, Some(at), Kind::Desktop)
    }

    /// Without a frame.
    fn bare(el: &ActiveEventLoop, title: &str, at: Option<Place>, kind: Kind) -> Result<Surface, String> {
        let attrs = Window::default_attributes()
            .with_title(title)
            .with_decorations(false)
            .with_resizable(false)
            .with_window_level(if kind == Kind::Desktop { WindowLevel::AlwaysOnBottom } else { WindowLevel::AlwaysOnTop })
            .with_visible(false)
            .with_active(false);
        // the place is given up front: window managers place a window when it first shows
        let attrs = match at {
            Some(at) => attrs
                .with_position(PhysicalPosition::new(at.x, at.y))
                .with_inner_size(PhysicalSize::new(at.w, at.h)),
            None => attrs,
        };
        let window = el.create_window(platform::window_attributes(attrs, kind)).map_err(|e| e.to_string())?;
        platform::prepare_window(&window, kind);
        let mut s = Surface::on(window, kind);
        if let Some(at) = at {
            s.pos = (at.x as f64, at.y as f64);
            s.placed = Some(at);
        }
        Ok(s)
    }

    /// Sizes in points.
    pub fn ordinary(el: &ActiveEventLoop, title: &str, size: (f64, f64), min: (f64, f64), tx: &Tx) -> Result<Surface, String> {
        let icon = winit::window::Icon::from_rgba(crate::draw::tray_icon_rgba(64, (0.24, 0.6, 1.0)), 64, 64).ok();
        let attrs = Window::default_attributes()
            .with_title(title)
            .with_window_icon(icon)
            .with_inner_size(LogicalSize::new(size.0, size.1))
            .with_min_inner_size(LogicalSize::new(min.0, min.1))
            .with_visible(false);
        let window = el.create_window(platform::window_attributes(attrs, Kind::Ordinary)).map_err(|e| e.to_string())?;
        platform::prepare_window(&window, Kind::Ordinary);
        let mut s = Surface::on(window, Kind::Ordinary);
        s.accessible(el, tx);
        s.window.set_visible(true);
        s.shown = true;
        s.window.request_redraw();
        Ok(s)
    }

    fn on(window: Window, kind: Kind) -> Surface {
        let window = Arc::new(window);
        let presenter = platform::Presenter::new(window.clone(), kind);
        if presenter.is_none() {
            eprintln!("creative-island: could not draw on the window");
        }
        Surface {
            access: None,
            scale: window.scale_factor(),
            window,
            kind,
            presenter,
            pixmap: None,
            pos: (0.0, 0.0),
            placed: None,
            at_once: cfg!(windows) && kind != Kind::Ordinary,
            due: false,
            tried: None,
            shown: false,
            hides: false,
            areas: Vec::new(),
            pointer_beside: false,
        }
    }

    /// Moving to a screen with another scale, Windows gives it another size too: ask again.
    pub fn keep_place(&self) {
        if let Some(at) = self.placed.filter(|a| cfg!(windows) && !self.due && self.window.inner_size() != PhysicalSize::new(a.w, a.h)) {
            platform::set_geometry(&self.window, at.x, at.y, at.w, at.h);
        }
    }

    pub fn id(&self) -> WindowId {
        self.window.id()
    }

    // -- screen readers -----------------------------------------------------

    /// Let screen readers know of it. Only before it shows for the first time.
    pub fn accessible(&mut self, el: &ActiveEventLoop, tx: &Tx) {
        self.access = Some((accesskit_winit::Adapter::with_event_loop_proxy::<AppEvent>(el, &self.window, tx.clone()), false));
    }

    /// Whether a screen reader wants to know what is on it. Until then nothing is gathered.
    pub fn listened(&self) -> bool {
        self.access.as_ref().is_some_and(|(_, on)| *on)
    }

    pub fn listen(&mut self, on: bool) {
        if let Some((_, is)) = &mut self.access {
            *is = on;
        }
    }

    pub fn tell(&mut self, tree: impl FnOnce() -> accesskit::TreeUpdate) {
        if let Some((a, true)) = &mut self.access {
            a.update_if_active(tree);
        }
    }

    /// Every event of the window, before we look at it.
    pub fn heard(&mut self, ev: &winit::event::WindowEvent) {
        if let Some((a, _)) = &mut self.access {
            a.process_event(&self.window, ev);
        }
    }

    /// Something else has changed its size: the next `place` asks for it again.
    pub fn place_again(&mut self) {
        self.placed = None;
    }

    /// Put a window without a frame on the screen, or take it off. It comes with the picture it was last given.
    pub fn show(&mut self, on: bool) {
        self.shown = on;
        self.hides = !on && platform::genie::busy();
        if self.hides {
            return; // (see `hide_late`)
        }
        platform::show(&self.window, on);
        if on {
            platform::prepare_window(&self.window, self.kind); // some systems reset these when showing
            self.click_areas_again();
        }
    }

    /// It was to be hidden while something flew.
    pub fn hide_late(&mut self) {
        if self.hides && !platform::genie::busy() {
            self.show(false);
        }
    }

    /// Move and resize it, but only when something changed. The window manager may put it
    /// somewhere else (below a top panel, say); `go_back` ends that.
    pub fn place(&mut self, at: Place) {
        if Some(at) != self.placed {
            if self.at_once {
                self.due = true;
            } else {
                platform::set_geometry(&self.window, at.x, at.y, at.w, at.h);
            }
            // with only a new size, no event would correct a wrong guess
            if self.placed.is_none_or(|p| (p.x, p.y) != (at.x, at.y)) {
                self.pos = (at.x as f64, at.y as f64);
            }
            self.placed = Some(at);
            self.tried = None;
        }
    }

    /// Everything on it is to be painted anew: it is another size, or another scale.
    pub fn again(&mut self) {
        self.pixmap = None;
    }

    /// It has a new place or size, which it gets when it is painted.
    pub fn is_due(&self) -> bool {
        self.due
    }

    /// Whether a new size is only what we asked for with its last picture.
    pub fn as_painted(&self) -> bool {
        self.at_once && !self.due && self.placed.is_some_and(|a| self.window.inner_size() == PhysicalSize::new(a.w, a.h))
    }

    /// A panel that was showing pushed the window down: back to its place once that is free.
    pub fn go_back(&mut self) {
        let Some(at) = self.placed.filter(|p| (p.x as f64, p.y as f64) != self.pos) else { return };
        let Some(top) = platform::reserved_top() else { return };
        if ask_again(at.y, top, self.tried) {
            platform::set_geometry(&self.window, at.x, at.y, at.w, at.h);
        }
        self.tried = Some(top);
    }

    /// The window manager lets it to its place now, though it did not before.
    pub fn may_go_back(&mut self) {
        self.tried = None;
    }

    /// Where it takes clicks and touches (points: x, y, width, height); elsewhere they go to the
    /// window below. `pointer_beside`: the pointer is over the window, but not on those.
    pub fn click_areas(&mut self, areas: &[crate::ui::Rect], pointer_beside: bool) {
        let px = |v: f32| (v as f64 * self.scale).round() as i32;
        let areas: Vec<_> = areas.iter()
            .map(|r| (px(r.x), px(r.y), px(r.w).max(0) as u32, px(r.h).max(0) as u32))
            .collect();
        if self.areas != areas || self.pointer_beside != pointer_beside {
            (self.areas, self.pointer_beside) = (areas, pointer_beside);
            self.click_areas_again();
        }
    }

    /// The system forgot them: some reset them when the window shows.
    pub fn click_areas_again(&self) {
        platform::set_click_areas(&self.window, self.kind, &self.areas, self.pointer_beside);
    }

    /// Paint and show it. `full`: send the whole window (it was just shown or exposed).
    /// `draw` gets that, and the size in points; it returns the part it changed (points: x, y,
    /// width, height), or tells several in `Painter::changed`.
    pub fn paint(
        &mut self, mut full: bool, text: &mut TextEngine,
        draw: impl FnOnce(&mut Painter, bool, (f32, f32)) -> (f32, f32, f32, f32),
    ) -> Option<Took> {
        let presenter = self.presenter.as_mut()?;
        let at = self.placed.filter(|_| self.at_once);
        let size = at.map_or_else(|| self.window.inner_size(), |a| PhysicalSize::new(a.w, a.h));
        full |= std::mem::take(&mut self.due);
        if size.width == 0 || size.height == 0 {
            return None;
        }
        if self.pixmap.as_ref().is_none_or(|p| p.width() != size.width || p.height() != size.height) {
            self.pixmap = Pixmap::new(size.width, size.height);
            full = true;
        }
        let pm = self.pixmap.as_mut()?;
        let t = Instant::now();
        let ms = |t: Instant| t.elapsed().as_secs_f64() * 1000.0;
        let scale = self.scale as f32;
        let mut p = Painter::new(pm.as_mut(), scale, text);
        let (x, y, w, h) = draw(&mut p, full, (size.width as f32 / scale, size.height as f32 / scale));
        let several = std::mem::take(&mut p.changed);
        let px = |v: f32| (v * scale).max(0.0);
        let pixels = |(x, y, w, h)| (px(x).floor() as u32, px(y).floor() as u32, px(w).ceil() as u32 + 2, px(h).ceil() as u32 + 2);
        let damage = if full {
            vec![(0, 0, size.width, size.height)]
        } else if several.is_empty() {
            vec![pixels((x, y, w, h))]
        } else {
            several.into_iter().map(pixels).collect()
        };
        let drawing = ms(t);
        if !full && (w <= 0.0 || h <= 0.0) {
            return Some(Took { drawing, all: drawing }); // (nothing has changed)
        }
        presenter.present(pm, &damage, at.map(|a| (a.x, a.y)));
        Some(Took { drawing, all: ms(t) })
    }
}

/// Whether asking for the place at `y` can help: nothing is reserved there, or (another
/// screen's panel may be what is counted) the reserved height is not what it was.
fn ask_again(y: i32, reserved: i32, tried: Option<i32>) -> bool {
    reserved <= y || tried != Some(reserved)
}

#[cfg(test)]
mod tests {
    use super::ask_again;

    #[test]
    fn goes_back_when_the_panel_is_gone() {
        assert!(ask_again(0, 0, Some(30)));
        assert!(ask_again(0, 0, Some(0)));
        assert!(ask_again(0, 30, None));
        assert!(!ask_again(0, 30, Some(30)));
        assert!(ask_again(0, 24, Some(30)));
        assert!(ask_again(40, 30, Some(30)));
    }
}
