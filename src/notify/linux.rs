//! Linux: calls of `Notify`, as they pass by on the session bus.

use std::collections::HashMap;

use zbus::blocking::{fdo::MonitoringProxy, Connection, MessageIterator};
use zbus::zvariant::{OwnedValue, Value};
use zbus::{message::Type, MatchRule};

use super::{Note, Teller};
use crate::model::{decode_art, AppEvent};

const NAME: &str = "org.freedesktop.Notifications";

pub struct Watch(Option<Connection>);

impl Drop for Watch {
    fn drop(&mut self) {
        if let Some(c) = self.0.take() {
            let _ = c.close();
        }
    }
}

pub fn start(mut teller: Teller, _: std::sync::mpsc::Receiver<Vec<u32>>) -> Watch {
    // (a connection of its own: a monitor can do nothing else)
    let conn = match monitor() {
        Ok(c) => c,
        Err(e) => {
            let _ = teller.tx.send_event(AppEvent::Notify(Err(e.to_string())));
            return Watch(None);
        }
    };
    let all = MessageIterator::from(&conn);
    let _ = std::thread::Builder::new().name("notify".into()).spawn(move || {
        for m in all {
            let Ok(m) = m else { return };
            if m.header().member().is_none_or(|n| n.as_str() != "Notify") || m.message_type() != Type::MethodCall {
                continue;
            }
            if let Some(n) = m.body().deserialize::<Call>().ok().and_then(read) {
                if !teller.tell(n) {
                    return;
                }
            }
        }
    });
    Watch(Some(conn))
}

fn monitor() -> zbus::Result<Connection> {
    let conn = Connection::session()?;
    let rule = MatchRule::builder().msg_type(Type::MethodCall).interface(NAME)?.member("Notify")?.build();
    MonitoringProxy::new(&conn)?.become_monitor(&[rule], 0)?;
    Ok(conn)
}

/// Program, the one it replaces, picture, title, text, buttons, hints, how long.
type Call = (String, u32, String, String, String, Vec<String>, HashMap<String, OwnedValue>, i32);

fn read((app, _, icon, title, body, _, hints, _): Call) -> Option<Note> {
    let hint = |k: &str| match hints.get(k).map(|v| &**v) {
        Some(Value::Str(s)) => Some(s.to_string()),
        _ => None,
    };
    // (levels of volume and brightness: the pill has its own)
    if ["synchronous", "x-canonical-private-synchronous", "value"].iter().any(|k| hints.contains_key(*k)) {
        return None;
    }
    let entry = hint("desktop-entry").and_then(|id| crate::apps::by_id(&id).map(|a| (id, a.name)));
    let mut n = Note::new(entry.as_ref().map_or(&app, |(_, name)| name), &title, &plain(&body))?;
    n.open = entry.map(|(id, _)| id);
    let file = |s: &str| std::path::PathBuf::from(s.strip_prefix("file://").unwrap_or(s));
    let art = [hint("image-path"), Some(icon)].into_iter().flatten().map(|s| file(&s)).find(|p| p.is_absolute());
    n.art = art.filter(|p| std::fs::metadata(p).is_ok_and(|m| m.is_file() && m.len() < 8_000_000)).and_then(|p| std::fs::read(p).ok()).and_then(|b| decode_art(&b));
    Some(n)
}

/// The text without the few tags that are allowed in it.
fn plain(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find('<') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let tag = rest[1..].trim_start_matches('/').to_ascii_lowercase();
        let known = ["b", "i", "u", "a", "img", "br", "p"].iter().any(|t| tag.strip_prefix(t).is_some_and(|r| r.starts_with(['>', ' ', '/'])));
        match rest.find('>').filter(|_| known) {
            Some(end) => {
                if tag.starts_with("br") || tag.starts_with("p") {
                    out.push(' ');
                }
                rest = &rest[end + 1..];
            }
            None => {
                out.push('<');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    // (the & itself comes last, or it would make new ones)
    out.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&#39;", "'").replace("&amp;", "&")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(title: &str, body: &str, hints: &[(&str, Value<'static>)]) -> Call {
        let hints = hints.iter().map(|(k, v)| (k.to_string(), v.try_to_owned().unwrap())).collect();
        ("Mail".into(), 0, "mail".into(), title.into(), body.into(), vec![], hints, -1)
    }

    #[test]
    fn reads_a_call() {
        let n = read(call("Hi", "<b>Ann</b> &amp; Bo<br/>1 &lt; 2 < 3", &[])).unwrap();
        assert_eq!((n.app.as_str(), n.title.as_str(), n.body.as_str()), ("Mail", "Hi", "Ann & Bo 1 < 2 < 3"));
        assert_eq!((n.open, n.art), (None, None));
        assert_eq!(read(call("Volume", "", &[("value", Value::from(40i32))])), None);
        assert_eq!(plain("&amp;lt;a href <x> <a href=\"y\">z</a>"), "&lt;a href <x> z");
    }
}
