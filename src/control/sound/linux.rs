//! Linux: `pactl`.

use super::{pactl, Do, State};
use crate::sys::quiet;

fn ask(args: &[&str]) -> Option<String> {
    let out = std::process::Command::new("pactl").env("LC_ALL", "C").args(args).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

fn tell(args: &[&str]) -> Result<(), String> {
    match quiet("pactl").args(args).status() {
        Ok(s) if s.success() => Ok(()),
        Ok(s) => Err(format!("pactl: {s}")),
        Err(e) => Err(format!("pactl: {e}")),
    }
}

fn list(what: &str) -> String {
    ask(&["-f", "json", "list", what]).unwrap_or_default()
}

pub fn look() -> State {
    let default = ask(&["get-default-sink"]).unwrap_or_default();
    // (a computer without a microphone names an output's "monitor" here)
    let mic = ask(&["get-default-source"]).filter(|s| !s.trim().is_empty() && !s.trim().ends_with(".monitor"));
    State {
        outputs: pactl::outputs(&list("sinks"), &default),
        apps: pactl::apps(&list("sink-inputs")),
        mic: mic.and_then(|_| ask(&["get-source-mute", "@DEFAULT_SOURCE@"])).map(|m| m.contains("yes")),
    }
}

pub fn change(d: &Do) -> Result<(), String> {
    let each = |of: Option<&str>, f: &dyn Fn(&str) -> Result<(), String>| {
        let all = pactl::streams(&list("sink-inputs"), of);
        all.iter().map(|n| f(&n.to_string())).fold(Ok(()), |r, one| r.and(one))
    };
    match d {
        Do::Output(id) => {
            tell(&["set-default-sink", id])?;
            // what plays already comes along (some of it can't: that is no failure)
            let _ = each(None, &|n| tell(&["move-sink-input", n, id]));
            Ok(())
        }
        Do::App(id, level) => {
            let percent = format!("{}%", (level.clamp(0.0, 1.0) * 100.0).round());
            each(Some(id), &|n| tell(&["set-sink-input-volume", n, &percent]).and(tell(&["set-sink-input-mute", n, "0"])))
        }
        Do::MuteApp(id, on) => each(Some(id), &|n| tell(&["set-sink-input-mute", n, if *on { "1" } else { "0" }])),
        Do::MuteMic(on) => tell(&["set-source-mute", "@DEFAULT_SOURCE@", if *on { "1" } else { "0" }]),
    }
}
