//! Linux: PulseAudio or PipeWire say who records; for the camera, who has its file open.

use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde_json::Value;

use super::{gather, User};

const LOOK: Duration = Duration::from_secs(3);

pub fn watch(over: &AtomicBool, tell: &mut dyn FnMut(Vec<User>) -> bool) {
    while !over.load(Ordering::Relaxed) {
        let own = std::process::id();
        let mics = ask("source-outputs").map(|outs| recorders(&outs, &ask("sources").unwrap_or_default(), own)).unwrap_or_default();
        let all = mics.into_iter().map(|n| (n, false)).chain(cameras(Path::new("/proc"), own).into_iter().map(|n| (n, true)));
        if !tell(gather(all, |id| Some(id.into()))) {
            return;
        }
        std::thread::sleep(LOOK);
    }
}

fn ask(what: &str) -> Option<String> {
    let out = Command::new("pactl").env("LC_ALL", "C").args(["-f", "json", "list", what]).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

/// The names of the programs that record, but not what the computer itself plays.
fn recorders(outputs: &str, sources: &str, own: u32) -> Vec<String> {
    let list = |s: &str| serde_json::from_str::<Vec<Value>>(s).unwrap_or_default();
    let echoes: Vec<u64> = list(sources).iter().filter(|s| s["name"].as_str().is_some_and(|n| n.ends_with(".monitor"))).filter_map(|s| s["index"].as_u64()).collect();
    list(outputs).iter().filter(|o| o["source"].as_u64().is_none_or(|s| !echoes.contains(&s))).filter_map(|o| {
        let p = |key: &str| o["properties"][key].as_str().filter(|s| !s.trim().is_empty());
        if p("application.process.id").and_then(|i| i.parse().ok()) == Some(own) {
            return None;
        }
        p("application.name").or(p("application.process.binary")).map(String::from)
    }).collect()
}

/// The names of the programs that have a camera open. (Those of other users can't be seen.)
fn cameras(proc: &Path, own: u32) -> Vec<String> {
    let mut out = Vec::new();
    for p in std::fs::read_dir(proc).into_iter().flatten().flatten() {
        let Some(pid) = p.file_name().to_str().and_then(|n| n.parse::<u32>().ok()).filter(|p| *p != own) else { continue };
        let files = std::fs::read_dir(p.path().join("fd")).into_iter().flatten().flatten();
        if files.filter_map(|f| std::fs::read_link(f.path()).ok()).any(|to| to.to_str().is_some_and(|t| t.starts_with("/dev/video"))) {
            let name = std::fs::read_to_string(proc.join(pid.to_string()).join("comm")).unwrap_or_default().trim().to_string();
            // (it hands the camera on to others, whom nobody can tell apart here)
            if !name.is_empty() && !out.contains(&name) && !["pipewire", "wireplumber"].contains(&name.as_str()) {
                out.push(name);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn who_records() {
        let outputs = r#"[{"source": 1, "properties": {"application.name": "Talk", "application.process.id": "12"}},
            {"source": 2, "properties": {"application.name": "Bars", "application.process.id": "13"}},
            {"source": 1, "properties": {"application.process.binary": "note"}},
            {"source": 1, "properties": {"application.name": "us", "application.process.id": "99"}}]"#;
        let sources = r#"[{"index": 1, "name": "mic"}, {"index": 2, "name": "speaker.monitor"}]"#;
        assert_eq!(recorders(outputs, sources, 99), ["Talk", "note"]);
        assert!(recorders("", "", 1).is_empty());
    }
}
