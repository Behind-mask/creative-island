//! What other programs tell: read along, and shown in the pill. The system keeps them, too; its
//! own popup is out of sight meanwhile on Windows, and still shows on Linux. Nothing of it is written down or sent anywhere.
//!   Windows: the notification listener. It can't tell when something new comes, and asking it
//!            is slow, so that is only done when the file changes where Windows keeps them.
//!   Linux:   a monitor on the session bus (org.freedesktop.Notifications)

#[cfg_attr(windows, path = "windows.rs")]
#[cfg_attr(unix, path = "linux.rs")]
mod imp;
#[cfg(windows)]
pub use imp::{icon_of, thumbnail_of};

use std::sync::Arc;
use std::time::{Duration, Instant};

use tiny_skia::Pixmap;

use crate::model::{AppEvent, Tx};

/// Longer texts are of no use in a pill.
const LONGEST: usize = 400;
/// The same once more within this time is the same one, passed on.
const ECHO: Duration = Duration::from_secs(2);

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Note {
    /// The program's name.
    pub app: String,
    pub title: String,
    pub body: String,
    pub art: Option<Arc<Pixmap>>,
    /// What `apps::open_id` needs to open the program. None: it can't be opened.
    pub open: Option<String>,
}

/// Words with one space between them; too long ones cut off.
fn tidy(s: &str) -> String {
    let mut out = String::new();
    for w in s.split_whitespace() {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(w);
        if out.len() > LONGEST {
            return out.chars().take(LONGEST).collect();
        }
    }
    out
}

impl Note {
    /// None: there is nothing to read in it.
    fn new(app: &str, title: &str, body: &str) -> Option<Note> {
        let (app, mut title, mut body) = (tidy(app), tidy(title), tidy(body));
        if title.is_empty() {
            title = std::mem::take(&mut body);
        }
        (!title.is_empty()).then(|| Note { app, title, body, ..Note::default() })
    }

    /// Only that there is something, and from whom.
    pub fn without_text(self) -> Note {
        let title = if self.app.is_empty() { crate::i18n::t("notify.new").to_string() } else { self.app.clone() };
        let body = if self.app.is_empty() { String::new() } else { crate::i18n::t("notify.new").to_string() };
        Note { title, body, ..self }
    }
}

/// Hands them on, but no echo.
struct Teller {
    tx: Tx,
    last: Option<(Instant, String, String)>,
}

impl Teller {
    /// False once the window is gone.
    fn tell(&mut self, n: Note) -> bool {
        echo(&mut self.last, Instant::now(), &n) || self.tx.send_event(AppEvent::Notify(Ok(n))).is_ok()
    }
}

fn echo(last: &mut Option<(Instant, String, String)>, now: Instant, n: &Note) -> bool {
    let same = last.as_ref().is_some_and(|(t, title, body)| now < *t + ECHO && *title == n.title && *body == n.body);
    if !same {
        *last = Some((now, n.title.clone(), n.body.clone()));
    }
    same
}

/// Reads along until it is dropped.
pub struct Watch(#[allow(dead_code)] imp::Watch);

impl Watch {
    /// Sends `AppEvent::Notify`: what came, or once why it can't be read.
    pub fn start(tx: Tx) -> Watch {
        Watch(imp::start(Teller { tx, last: None }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn made_fit_for_a_pill() {
        let n = Note::new(" Mail ", "Lunch\r\n", "  At\n noon? ").unwrap();
        assert_eq!((n.app.as_str(), n.title.as_str(), n.body.as_str()), ("Mail", "Lunch", "At noon?"));
        let n = Note::new("Mail", " ", "Only this").unwrap();
        assert_eq!((n.title.as_str(), n.body.as_str()), ("Only this", ""));
        assert_eq!(Note::new("Mail", "", "\n"), None);
        assert_eq!(Note::new("", &"ä ".repeat(900), "").unwrap().title.chars().count() <= LONGEST, true);
    }

    #[test]
    fn hides_what_they_say() {
        let n = Note { open: Some("x".into()), ..Note::new("Bank", "Your code", "481516").unwrap() }.without_text();
        assert_eq!((n.title.as_str(), n.body.as_str(), n.open.as_deref()), ("Bank", "New notification", Some("x")));
        let n = Note::new("", "Your code", "481516").unwrap().without_text();
        assert_eq!((n.title.as_str(), n.body.as_str()), ("New notification", ""));
    }

    #[test]
    fn an_echo_counts_once() {
        let (t, mut last) = (Instant::now(), None);
        let n = |s| Note::new("a", s, "").unwrap();
        assert!(!echo(&mut last, t, &n("one")) && echo(&mut last, t, &n("one")));
        assert!(!echo(&mut last, t, &n("two")) && !echo(&mut last, t + ECHO, &n("two")));
    }
}
