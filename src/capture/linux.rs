//! Linux: the screen from the X server; on Wayland the desktop's own dialog, by its portal.
//! The text by `tesseract`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use tiny_skia::Pixmap;
use x11rb::connection::Connection as _;
use x11rb::protocol::xproto::{AtomEnum, ConnectionExt, ImageFormat, Window};
use zbus::blocking::{Connection, MessageIterator};
use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};
use zbus::{message::Type, MatchRule};

use super::Area;
use crate::i18n::t;
use crate::surface::Place;

pub fn by_desktop() -> bool {
    std::env::var_os("WAYLAND_DISPLAY").is_some()
}

/// Ask org.freedesktop.portal.Screenshot for something. None: called off.
fn portal(what: &str) -> Result<Option<HashMap<String, OwnedValue>>, String> {
    const REQUEST: &str = "org.freedesktop.portal.Request";
    let ask = || -> zbus::Result<Option<HashMap<String, OwnedValue>>> {
        let conn = Connection::session()?;
        // listen before asking: the answer may be there at once
        let me = conn.unique_name().map(|n| n.trim_start_matches(':').replace('.', "_")).unwrap_or_default();
        let token = format!("creative_island_{}", std::process::id());
        let path = format!("/org/freedesktop/portal/desktop/request/{me}/{token}");
        let rule = MatchRule::builder().msg_type(Type::Signal).interface(REQUEST)?.member("Response")?.path(path)?.build();
        let mut answers = MessageIterator::for_match_rule(rule, &conn, Some(4))?;
        let mut how = HashMap::from([("handle_token", Value::from(token))]);
        if what == "Screenshot" {
            how.insert("interactive", Value::from(true));
        }
        let portal = "org.freedesktop.portal.Desktop";
        conn.call_method(Some(portal), "/org/freedesktop/portal/desktop", Some("org.freedesktop.portal.Screenshot"), what, &("", how))?
            .body().deserialize::<OwnedObjectPath>()?;
        let Some(answer) = answers.next() else { return Ok(None) };
        let (result, what) = answer?.body().deserialize::<(u32, HashMap<String, OwnedValue>)>()?;
        Ok((result == 0).then_some(what))
    };
    ask().map_err(|e| e.to_string())
}

pub fn ask_desktop() -> Result<Option<PathBuf>, String> {
    let uri = portal("Screenshot")?.and_then(|w| match w.get("uri").map(|v| &**v) {
        Some(Value::Str(uri)) => Some(uri.to_string()),
        _ => None,
    });
    Ok(uri.and_then(|u| u.strip_prefix("file://").map(|p| PathBuf::from(decoded(p)))))
}

pub fn ask_colour() -> Result<Option<[u8; 3]>, String> {
    let Some(what) = portal("PickColor")? else { return Ok(None) };
    let part = |v: f64| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    let colour = what.get("color").and_then(|v| <(f64, f64, f64)>::try_from(v.try_clone().ok()?).ok());
    Ok(colour.map(|(r, g, b)| [part(r), part(g), part(b)]))
}

/// "%20" is a space.
fn decoded(s: &str) -> String {
    let (b, mut out, mut i) = (s.as_bytes(), Vec::new(), 0);
    while i < b.len() {
        match b.get(i + 1..i + 3).and_then(|h| std::str::from_utf8(h).ok()).and_then(|h| u8::from_str_radix(h, 16).ok()) {
            Some(c) if b[i] == b'%' => {
                out.push(c);
                i += 3;
            }
            _ => {
                out.push(b[i]);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub fn pictures() -> PathBuf {
    folder("PICTURES", "Pictures")
}

pub fn music() -> PathBuf {
    folder("MUSIC", "Music")
}

/// One of the user's folders, as user-dirs.dirs names it.
fn folder(which: &str, usual: &str) -> PathBuf {
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    let config = crate::settings::config_dir().parent().map(|p| p.join("user-dirs.dirs")).unwrap_or_default();
    let text = std::fs::read_to_string(config).unwrap_or_default();
    let set = text.lines().find_map(|l| l.trim().strip_prefix(&format!("XDG_{which}_DIR="))).map(|v| v.trim_matches('"').replace("$HOME", &home.to_string_lossy()));
    set.map(PathBuf::from).filter(|p| p.is_absolute() && p.components().ne(home.components())).unwrap_or(home.join(usual))
}

pub fn grab(at: Place) -> Result<Pixmap, String> {
    let read = || -> Result<Vec<u8>, Box<dyn std::error::Error>> {
        let (conn, n) = x11rb::connect(None)?;
        let root = conn.setup().roots[n].root;
        Ok(conn.get_image(ImageFormat::Z_PIXMAP, root, at.x as i16, at.y as i16, at.w as u16, at.h as u16, !0)?.reply()?.data)
    };
    let data = read().map_err(|e| e.to_string())?;
    let mut pm = Pixmap::new(at.w, at.h).ok_or("no size")?;
    if data.len() != pm.data().len() {
        return Err(t("control.failed").into()); // (not 32 bits for a pixel)
    }
    for (to, c) in pm.data_mut().chunks_exact_mut(4).zip(data.chunks_exact(4)) {
        to.copy_from_slice(&[c[2], c[1], c[0], 255]);
    }
    Ok(pm)
}

/// The topmost first. In pixels of the whole desktop.
pub fn windows() -> Vec<Area> {
    let read = || -> Result<Vec<Area>, Box<dyn std::error::Error>> {
        let (conn, n) = x11rb::connect(None)?;
        let root = conn.setup().roots[n].root;
        let atom = |name: &str| -> Result<u32, Box<dyn std::error::Error>> { Ok(conn.intern_atom(false, name.as_bytes())?.reply()?.atom) };
        let (list, edges, pid, desk, now) = (atom("_NET_CLIENT_LIST_STACKING")?, atom("_NET_FRAME_EXTENTS")?, atom("_NET_WM_PID")?, atom("_NET_WM_DESKTOP")?, atom("_NET_CURRENT_DESKTOP")?);
        let numbers = |w: Window, p: u32, kind: AtomEnum| -> Vec<u32> {
            conn.get_property(false, w, p, kind, 0, 1024).ok().and_then(|c| c.reply().ok()).and_then(|r| r.value32().map(|v| v.collect())).unwrap_or_default()
        };
        let today = numbers(root, now, AtomEnum::CARDINAL).first().copied();
        let one = |w: Window| -> Option<Area> {
            let on = numbers(w, desk, AtomEnum::CARDINAL).first().copied();
            if numbers(w, pid, AtomEnum::CARDINAL).first() == Some(&std::process::id()) || on.is_some_and(|d| d != u32::MAX && Some(d) != today) {
                return None;
            }
            // (one that is minimized is not mapped)
            if conn.get_window_attributes(w).ok()?.reply().ok()?.map_state != x11rb::protocol::xproto::MapState::VIEWABLE {
                return None;
            }
            let size = conn.get_geometry(w).ok()?.reply().ok()?;
            let at = conn.translate_coordinates(w, root, 0, 0).ok()?.reply().ok()?;
            let e = numbers(w, edges, AtomEnum::CARDINAL);
            let edge = |i: usize| e.get(i).copied().unwrap_or(0) as i32; // left, right, top, bottom
            let a = Area {
                x: at.dst_x as i32 - edge(0), y: at.dst_y as i32 - edge(2),
                w: size.width as i32 + edge(0) + edge(1), h: size.height as i32 + edge(2) + edge(3),
            };
            (a.w > 20 && a.h > 20).then_some(a)
        };
        Ok(numbers(root, list, AtomEnum::WINDOW).into_iter().rev().filter_map(one).collect())
    };
    read().unwrap_or_default()
}

pub fn read_text(path: &Path) -> Result<String, String> {
    let out = Command::new("tesseract").arg(path).arg("stdout").stdin(Stdio::null()).output().map_err(|_| t("capture.no_reader").to_string())?;
    if out.status.success() { Ok(String::from_utf8_lossy(&out.stdout).into_owned()) } else { Err(String::from_utf8_lossy(&out.stderr).trim().to_string()) }
}

#[cfg(test)]
#[test]
fn file_names() {
    assert_eq!(decoded("/home/a/Pictures/Screenshot%20from%202026%C3%A9.png"), "/home/a/Pictures/Screenshot from 2026é.png");
    assert_eq!(decoded("/100%/%zz%2"), "/100%/%zz%2");
}
