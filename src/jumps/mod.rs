//! What a right-click on a program's icon offers besides its windows: documents it had open, and
//! things it can do at once.
//!   Windows: the program's jump list, as the task bar shows it
//!   Linux:   the actions of its .desktop file, and the desktop's list of recent files; the list of
//!            its own for VS Code and the like

#[cfg(any(unix, test))]
mod editors;
#[cfg(any(unix, test))]
mod linux;
#[cfg(windows)]
mod windows;

#[cfg(unix)]
use self::linux as imp;
#[cfg(windows)]
use self::windows as imp;
#[cfg(windows)]
pub(crate) use self::windows::installed;

use crate::model::{AppEvent, Tx};

/// So many files that were used lately are looked at in all.
const FILES: usize = 60;
/// At most so many of each kind.
const MOST: usize = 10;

#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(unix, allow(dead_code))] // (only Windows has them all)
pub enum Kind {
    /// Someone pinned it to the program's list.
    Pinned,
    Recent,
    /// Opened often: some programs show these instead of the recent ones.
    Frequent,
    /// A group of the program's own, by its name.
    Own(String),
    /// Something the program does, such as open a new window.
    Task,
}

/// One line of the menu. They come in the order of the task bar: pinned, the program's groups,
/// tasks.
#[derive(Clone, Debug, PartialEq)]
pub struct Jump {
    pub title: String,
    pub kind: Kind,
    what: imp::What,
}

#[cfg(test)]
impl Jump {
    pub fn test(title: &str, kind: Kind) -> Jump {
        #[cfg(windows)]
        let what = imp::What::Link(Vec::new());
        #[cfg(unix)]
        let what = imp::What::Words(Vec::new());
        Jump { title: title.into(), kind, what }
    }
}

/// Sends `AppEvent::Jumps` with what there is for this program: nothing for many.
pub fn ask(key: String, tx: Tx) {
    let _ = std::thread::Builder::new().name("jumps".into()).spawn(move || {
        let all = imp::ask(&key);
        let _ = tx.send_event(AppEvent::Jumps(key, all));
    });
}

/// Sends `AppEvent::RecentFiles` with the files that were used lately, whatever opened them.
pub fn ask_recent(tx: Tx) {
    let _ = std::thread::Builder::new().name("recent files".into()).spawn(move || {
        let _ = tx.send_event(AppEvent::RecentFiles(imp::files()));
    });
}

/// Do it, on a thread of its own.
pub fn run(j: &Jump) {
    let what = j.what.clone();
    let _ = std::thread::Builder::new().name("jump".into()).spawn(move || {
        if let Err(e) = imp::run(&what) {
            eprintln!("creative-island: could not open an entry of a program's list: {e}");
        }
    });
}
