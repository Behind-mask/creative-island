//! Which copies of the app there are on this computer, in copies.json: each one writes itself down
//! when it is started. When there are two, the one that runs says so. (Their settings and data are
//! the same files, so there is nothing to choose between them but the program itself.)

use std::path::{Path, PathBuf};
use std::time::Instant;

use serde::{Deserialize, Serialize};

use crate::store::Store;
use crate::update::newer;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Copy {
    pub path: PathBuf,
    pub version: String,
    /// Someone was told of it.
    told: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct List {
    all: Vec<Copy>,
}

fn load(dir: &Path) -> Store<List> {
    Store::load_in(dir, "copies", 1, |_, v| v).0
}

/// The copy at `path` is started. Those that are gone are forgotten.
pub fn note(dir: &Path, path: &Path, version: &str) {
    let mut list = load(dir);
    let before = list.get().all.clone();
    let mut all: Vec<Copy> = before.iter().filter(|c| c.path.is_file()).cloned().collect();
    match all.iter_mut().find(|c| c.path == path) {
        Some(c) if c.version != version => *c = Copy { path: path.into(), version: version.into(), told: false },
        Some(_) => {}
        None => all.push(Copy { path: path.into(), version: version.into(), told: false }),
    }
    if all != before {
        list.change(Instant::now(), |l| l.all = all);
        if let Err(e) = list.save() {
            eprintln!("creative-island: {e}");
        }
    }
}

/// A copy nobody was told of yet, other than the one at `me` in this version; the newest first.
/// One in the same place but in another version has taken the place of the one that runs.
pub fn other(dir: &Path, me: &Path, version: &str) -> Option<Copy> {
    let mut list = load(dir);
    let mut all: Vec<Copy> = list.get().all.iter()
        .filter(|c| !c.told && (c.path != me || c.version != version) && c.path.is_file())
        .cloned().collect();
    all.sort_by(|a, b| newer(&b.version, &a.version).cmp(&newer(&a.version, &b.version)));
    let found = all.into_iter().next()?;
    list.change(Instant::now(), |l| l.all.iter_mut().filter(|c| c.path == found.path).for_each(|c| c.told = true));
    if let Err(e) = list.save() {
        eprintln!("creative-island: {e}");
    }
    Some(found)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::TestDir;

    #[test]
    fn tells_of_another_copy_once() {
        let d = TestDir::new("copies");
        let at = |n: &str| {
            let p = d.0.join(n);
            std::fs::write(&p, "x").unwrap();
            p
        };
        let (a, b, c) = (at("a"), at("b"), at("c"));
        note(&d.0, &a, "1.0.0");
        assert_eq!(other(&d.0, &a, "1.0.0"), None);
        note(&d.0, &b, "1.9.0");
        note(&d.0, &c, "1.10.0");
        // the newest first, each of them once
        assert_eq!(other(&d.0, &a, "1.0.0").unwrap().path, c);
        assert_eq!(other(&d.0, &a, "1.0.0").unwrap().path, b);
        assert_eq!(other(&d.0, &a, "1.0.0"), None);
        // started again: known. In a new version: news
        note(&d.0, &b, "1.9.0");
        assert_eq!(other(&d.0, &a, "1.0.0"), None);
        note(&d.0, &b, "2.0.0");
        assert_eq!(other(&d.0, &a, "1.0.0").unwrap().version, "2.0.0");
        // one that was deleted is no copy
        note(&d.0, &c, "3.0.0");
        std::fs::remove_file(&c).unwrap();
        assert_eq!(other(&d.0, &a, "1.0.0"), None);
        // the running one was replaced by hand
        note(&d.0, &a, "1.1.0");
        let new = other(&d.0, &a, "1.0.0").unwrap();
        assert_eq!((new.path, new.version.as_str()), (a, "1.1.0"));
    }
}
