//! Dragging files from the shelf to another program on X11 (the XDND protocol, version 5).
//! winit can only be dropped on, so this is a source of our own: a thread with its own
//! connection that follows the pointer until the button is let go.

use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use x11rb::connection::Connection;
use x11rb::protocol::shape::{self, ConnectionExt as _};
use x11rb::protocol::xproto::*;
use x11rb::protocol::Event;
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;
use x11rb::{COPY_DEPTH_FROM_PARENT, CURRENT_TIME};

type Failed = Box<dyn std::error::Error>;

const VERSION: u32 = 5;
const EVERY: Duration = Duration::from_millis(12);
/// How long a program may take to fetch what was dropped on it.
const PATIENCE: Duration = Duration::from_secs(20);
const SHEET: (u16, u16) = (30, 38);

x11rb::atom_manager! {
    Atoms: AtomsCookie {
        XdndAware, XdndProxy, XdndSelection, XdndEnter, XdndPosition, XdndStatus, XdndLeave, XdndDrop, XdndFinished,
        XdndActionCopy, TARGETS, UTF8_STRING,
        LIST: b"text/uri-list",
    }
}

/// Drag these files. The button is down; letting it go drops them. `window` is our own: nothing
/// is dropped there.
pub fn drag_out(window: &winit::window::Window, paths: Vec<PathBuf>) {
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let own = match window.window_handle().map(|h| h.as_raw()) {
        Ok(RawWindowHandle::Xlib(h)) => h.window as u32,
        Ok(RawWindowHandle::Xcb(h)) => h.window.get(),
        _ => return,
    };
    let _ = std::thread::Builder::new().name("drag".into()).spawn(move || {
        if let Err(e) = drag(own, &paths) {
            eprintln!("creative-island: dragging: {e}");
        }
    });
}

/// "file:///home/me/a%20b.txt"
pub fn uri(p: &Path) -> String {
    let mut out = String::from("file://");
    for &b in p.as_os_str().as_bytes() {
        if b.is_ascii_alphanumeric() || b"/-_.~".contains(&b) {
            out.push(b as char);
        } else {
            out += &format!("%{b:02X}");
        }
    }
    out
}

#[derive(Clone, Copy, PartialEq)]
struct Target {
    /// The one under the pointer, and the one that gets the messages for it.
    window: Window,
    to: Window,
    version: u32,
}

struct Drag<'a> {
    c: &'a RustConnection,
    a: Atoms,
    root: Window,
    own: Window,
    source: Window,
    list: String,
    names: String,
    target: Option<Target>,
    /// It would take the files.
    willing: bool,
    /// A position was sent that it has not answered.
    waiting: Option<Instant>,
    sent: Option<(i16, i16)>,
}

fn drag(own: Window, paths: &[PathBuf]) -> Result<(), Failed> {
    let (c, screen) = x11rb::connect(None)?;
    let screen = &c.setup().roots[screen];
    let a = Atoms::new(&c)?.reply()?;
    let source = c.generate_id()?;
    // the sheet that goes with the pointer; clicks and drops go through it
    let look = CreateWindowAux::new().override_redirect(1).background_pixel(0x9A83FF).border_pixel(0xFFFFFF).event_mask(EventMask::PROPERTY_CHANGE);
    c.create_window(COPY_DEPTH_FROM_PARENT, source, screen.root, -100, -100, SHEET.0, SHEET.1, 1, WindowClass::INPUT_OUTPUT, 0, &look)?;
    c.shape_rectangles(shape::SO::SET, shape::SK::INPUT, ClipOrdering::UNSORTED, source, 0, 0, &[])?;
    c.set_selection_owner(source, a.XdndSelection, CURRENT_TIME)?;
    c.map_window(source)?;
    let pen = c.generate_id()?;
    c.create_gc(pen, source, &CreateGCAux::new().foreground(0xFFFFFF))?;
    c.flush()?;
    let list = paths.iter().map(|p| uri(p) + "\r\n").collect();
    let names = paths.iter().map(|p| p.to_string_lossy()).collect::<Vec<_>>().join("\n");
    let mut d = Drag { c: &c, a, root: screen.root, own, source, list, names, target: None, willing: false, waiting: None, sent: None };
    let mut dropped: Option<Instant> = None;
    loop {
        while let Some(e) = c.poll_for_event()? {
            match e {
                Event::SelectionRequest(r) => d.hand_over(&r)?,
                Event::ClientMessage(m) if m.type_ == a.XdndStatus => {
                    let v = m.data.as_data32();
                    if d.target.is_some_and(|t| t.window == v[0]) {
                        (d.willing, d.waiting) = (v[1] & 1 == 1, None);
                    }
                }
                Event::ClientMessage(m) if m.type_ == a.XdndFinished && dropped.is_some() => return Ok(()),
                _ => {}
            }
        }
        if let Some(t) = dropped {
            if t.elapsed() > PATIENCE {
                return Ok(());
            }
            std::thread::sleep(EVERY);
            continue;
        }
        let p = c.query_pointer(d.root)?.reply()?;
        let escape = c.query_keymap()?.reply()?.keys[1] & 2 != 0; // key 9
        if escape {
            d.leave()?;
            return Ok(());
        }
        if u16::from(p.mask) & u16::from(ButtonMask::M1) == 0 {
            // let go: the last answer counts, so wait a moment for one that is on its way
            if d.waiting.is_some_and(|t| t.elapsed() < Duration::from_millis(500)) {
                std::thread::sleep(EVERY);
                continue;
            }
            c.unmap_window(source)?;
            match d.target.filter(|_| d.willing) {
                Some(t) => d.send(t, a.XdndDrop, [source, 0, CURRENT_TIME, 0, 0])?,
                None => {
                    d.leave()?;
                    return Ok(());
                }
            }
            dropped = Some(Instant::now());
            continue;
        }
        let at = ConfigureWindowAux::new().x(p.root_x as i32 + 12).y(p.root_y as i32 + 14).stack_mode(StackMode::ABOVE);
        c.configure_window(source, &at)?;
        let line = |i: i16| Rectangle { x: 6, y: 8 + 7 * i, width: if i == 2 { 10 } else { 18 }, height: 2 };
        c.poly_fill_rectangle(source, pen, &[line(0), line(1), line(2)])?;
        d.over(p.root_x, p.root_y)?;
        c.flush()?;
        std::thread::sleep(EVERY);
    }
}

impl Drag<'_> {
    fn number(&self, w: Window, name: Atom, kind: AtomEnum) -> Option<u32> {
        self.c.get_property(false, w, name, kind, 0, 1).ok()?.reply().ok()?.value32()?.next()
    }

    /// The window under the pointer that takes drops, if there is one.
    fn find(&self) -> Option<Target> {
        let mut w = self.root;
        loop {
            // (a window may be gone a moment later: that is no reason to stop)
            let proxy = self.number(w, self.a.XdndProxy, AtomEnum::WINDOW)
                .filter(|p| self.number(*p, self.a.XdndProxy, AtomEnum::WINDOW) == Some(*p));
            let to = proxy.unwrap_or(w);
            if let Some(v) = self.number(to, self.a.XdndAware, AtomEnum::ATOM) {
                return (w != self.own && v >= 3).then_some(Target { window: w, to, version: v.min(VERSION) });
            }
            let next = self.c.query_pointer(w).ok()?.reply().ok()?.child;
            if next == x11rb::NONE || next == self.own {
                return None;
            }
            w = next;
        }
    }

    /// The pointer is here now.
    fn over(&mut self, x: i16, y: i16) -> Result<(), Failed> {
        let moved = self.sent != Some((x, y));
        if self.waiting.is_some_and(|t| t.elapsed() < Duration::from_millis(500)) || !moved {
            return Ok(());
        }
        let now = self.find();
        if now != self.target {
            self.leave()?;
            self.target = now;
            if let Some(t) = now {
                self.send(t, self.a.XdndEnter, [self.source, t.version << 24, self.a.LIST, self.a.UTF8_STRING, 0])?;
            }
        }
        self.sent = Some((x, y));
        if let Some(t) = self.target {
            let place = (x as u16 as u32) << 16 | y as u16 as u32;
            self.send(t, self.a.XdndPosition, [self.source, 0, place, CURRENT_TIME, self.a.XdndActionCopy])?;
            self.waiting = Some(Instant::now());
        }
        Ok(())
    }

    fn leave(&mut self) -> Result<(), Failed> {
        (self.willing, self.waiting) = (false, None);
        if let Some(t) = self.target.take() {
            self.send(t, self.a.XdndLeave, [self.source, 0, 0, 0, 0])?;
        }
        Ok(())
    }

    fn send(&self, t: Target, what: Atom, data: [u32; 5]) -> Result<(), Failed> {
        self.c.send_event(false, t.to, EventMask::NO_EVENT, ClientMessageEvent::new(32, t.window, what, data))?;
        self.c.flush()?;
        Ok(())
    }

    /// The other program asks for the files' names.
    fn hand_over(&self, r: &SelectionRequestEvent) -> Result<(), Failed> {
        let to = if r.property == x11rb::NONE { r.target } else { r.property };
        let a = &self.a;
        let good = match r.target {
            t if t == a.TARGETS => {
                self.c.change_property32(PropMode::REPLACE, r.requestor, to, AtomEnum::ATOM, &[a.TARGETS, a.LIST, a.UTF8_STRING])?;
                true
            }
            t if t == a.LIST || t == a.UTF8_STRING => {
                let text = if t == a.LIST { &self.list } else { &self.names };
                self.c.change_property8(PropMode::REPLACE, r.requestor, to, t, text.as_bytes())?;
                true
            }
            _ => false,
        };
        let answer = SelectionNotifyEvent {
            response_type: SELECTION_NOTIFY_EVENT, sequence: 0, time: r.time, requestor: r.requestor, selection: r.selection,
            target: r.target, property: if good { to } else { x11rb::NONE },
        };
        self.c.send_event(false, r.requestor, EventMask::NO_EVENT, answer)?;
        self.c.flush()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_of_files() {
        assert_eq!(uri(Path::new("/home/me/a b#1%.txt")), "file:///home/me/a%20b%231%25.txt");
        assert_eq!(uri(Path::new("/tmp/ملف.pdf")), "file:///tmp/%D9%85%D9%84%D9%81.pdf");
    }
}
