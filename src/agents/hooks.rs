//! The entries in an agent's own settings that make it tell us what it does. They are put there when
//! someone turns this on, and taken out again when it is turned off; everything else in the file stays.
//!   Claude Code: ~/.claude/settings.json (https://code.claude.com/docs/en/hooks)
//!   Codex:       ~/.codex/hooks.json (https://developers.openai.com/codex/hooks). It asks its user first
//!                whether they trust them.

use std::path::{Path, PathBuf};

use serde_json::{json, Map, Value};

use super::{door, Tool, WAIT};

/// How the agent's file was before we first wrote in it.
const BEFORE: &str = "before-creative-island";

/// (an event that an agent does not know could spoil its whole file: only those each has had for long)
fn events(tool: Tool) -> &'static [&'static str] {
    match tool {
        Tool::Claude => &["SessionStart", "UserPromptSubmit", "PreToolUse", "PostToolUse", "PostToolUseFailure", "PermissionRequest", "Stop", "SessionEnd"],
        Tool::Codex => &["SessionStart", "UserPromptSubmit", "PreToolUse", "PostToolUse", "PermissionRequest", "Stop", "Interrupt", "SessionEnd"],
    }
}

/// Claude Code knows these since not so long ago (that is the version), and an older one would complain about them at
/// each start. Without them, one that was stopped seems to go on for some minutes.
const LATE: [&str; 2] = ["StopFailure", "Interrupt"];
const LATE_FROM: [u32; 3] = [2, 1, 335];

/// "2.1.358" as numbers.
fn version(s: &str) -> Option<[u32; 3]> {
    let p: Vec<u32> = s.trim_end_matches(".exe").split('.').map(|n| n.parse().ok()).collect::<Option<_>>()?;
    p.try_into().ok()
}

/// Whether every Claude Code on this computer knows the late ones, as far as one can tell from where they are: its own
/// installer and the desktop app put each version in a place with its number.
fn knows_late() -> bool {
    let var = |n: &str| std::env::var_os(n).map(PathBuf::from).filter(|p| p.is_absolute());
    let home = var(if cfg!(windows) { "USERPROFILE" } else { "HOME" });
    let own = home.as_ref().and_then(|h| std::fs::canonicalize(h.join(".local/bin/claude")).ok());
    let apps = if cfg!(windows) { var("APPDATA") } else { var("XDG_CONFIG_HOME").or_else(|| Some(home.as_ref()?.join(".config"))) };
    let desktop = apps.and_then(|a| std::fs::read_dir(a.join("Claude/claude-code")).ok()).into_iter().flatten().flatten().map(|e| e.path());
    let mut all: Vec<_> = desktop.filter_map(|p| version(p.file_name()?.to_str()?)).collect();
    if let Some(p) = own {
        let Some(v) = p.file_name().and_then(|n| version(n.to_str()?)) else { return false };
        all.push(v);
    }
    all.iter().min().is_some_and(|v| *v >= LATE_FROM)
}

/// Its folder; None: it is not on this computer.
fn folder(tool: Tool) -> Option<PathBuf> {
    let var = |n: &str| std::env::var_os(n).map(PathBuf::from).filter(|p| p.is_absolute());
    let (own, usual) = match tool {
        Tool::Claude => ("CLAUDE_CONFIG_DIR", ".claude"),
        Tool::Codex => ("CODEX_HOME", ".codex"),
    };
    var(own).or_else(|| Some(var(if cfg!(windows) { "USERPROFILE" } else { "HOME" })?.join(usual))).filter(|p| p.is_dir())
}

pub fn file(tool: Tool) -> Option<PathBuf> {
    folder(tool).map(|d| d.join(match tool {
        Tool::Claude => "settings.json",
        Tool::Codex => "hooks.json",
    }))
}

/// As a word for the shell that Codex starts it with.
fn quoted(path: &str) -> String {
    let easy = |c: char| c.is_alphanumeric() || matches!(c, '/' | '\\' | ':' | '.' | '_' | '-');
    if path.chars().all(easy) && !(cfg!(unix) && path.contains('\\')) {
        path.into()
    } else if cfg!(windows) {
        format!("\"{path}\"")
    } else {
        format!("'{}'", path.replace('\'', r"'\''"))
    }
}

fn entry(tool: Tool, event: &str, exe: &str) -> Value {
    let mut h = match tool {
        Tool::Claude => json!({"type": "command", "command": exe, "args": [door::ARGUMENT, tool.key()]}),
        Tool::Codex => json!({"type": "command", "command": format!("{} {} {}", quoted(exe), door::ARGUMENT, tool.key())}),
    };
    match event {
        "PermissionRequest" => h["timeout"] = json!(WAIT.as_secs() + 10),
        // (these are quick, and the agent goes away with them)
        "SessionEnd" | "Interrupt" => h["timeout"] = json!(1),
        // the agent does not wait for us
        _ => (h["async"], h["timeout"]) = (json!(true), json!(10)),
    }
    json!({"hooks": [h]})
}

/// One of ours, wherever the program was then.
fn ours(h: &Value, tool: Tool) -> bool {
    let word = |v: &Value| v.as_str().unwrap_or_default().to_string();
    let mut all = word(&h["command"]);
    for a in h["args"].as_array().into_iter().flatten() {
        all = format!("{all} {}", word(a));
    }
    all.contains("creative-island") && all.ends_with(&format!("{} {}", door::ARGUMENT, tool.key()))
}

/// The file with our entries, or without them. Err: it is not as it should be, and is left alone.
fn changed(text: &str, tool: Tool, exe: Option<&str>, late: bool) -> Result<String, String> {
    let mut all: Value = if text.trim().is_empty() { json!({}) } else { serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|e| e.to_string())? };
    let top = all.as_object_mut().ok_or("{ … } ?")?;
    let hooks = top.entry("hooks").or_insert_with(|| json!({})).as_object_mut().ok_or("hooks: { … } ?")?;
    for (_, groups) in hooks.iter_mut() {
        let Some(groups) = groups.as_array_mut() else { continue };
        groups.retain_mut(|g| {
            let Some(list) = g.get_mut("hooks").and_then(Value::as_array_mut) else { return true };
            let had = list.len();
            list.retain(|h| !ours(h, tool));
            !list.is_empty() || had == 0
        });
    }
    if let Some(exe) = exe {
        for e in events(tool).iter().chain(LATE.iter().filter(|_| late && tool == Tool::Claude)) {
            hooks.entry(*e).or_insert_with(|| json!([])).as_array_mut().ok_or_else(|| format!("{e}: [ … ] ?"))?.push(entry(tool, e, exe));
        }
    }
    let empty = |v: &Value| v.as_array().is_some_and(Vec::is_empty);
    let left: Map<String, Value> = std::mem::take(hooks).into_iter().filter(|(k, v)| !(empty(v) && events(tool).iter().chain(&LATE).any(|e| e == k))).collect();
    *hooks = left;
    if hooks.is_empty() {
        top.shift_remove("hooks");
    }
    serde_json::to_string_pretty(&all).map(|s| s + "\n").map_err(|e| e.to_string())
}

fn write(file: &Path, tool: Tool, exe: Option<&str>) -> Result<(), String> {
    let text = match std::fs::read_to_string(file) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e.to_string()),
    };
    if text.is_empty() && exe.is_none() {
        return Ok(());
    }
    let new = changed(&text, tool, exe, exe.is_some() && knows_late())?;
    if !text.is_empty() {
        let mut name = file.file_name().unwrap_or_default().to_os_string();
        name.push(format!(".{BEFORE}"));
        let kept = file.with_file_name(name);
        if !kept.exists() {
            crate::store::write_atomic(&kept, text.as_bytes(), true).map_err(|e| e.to_string())?;
        }
    }
    crate::store::write_atomic(file, new.as_bytes(), true).map_err(|e| e.to_string())
}

/// Make this agent tell us what it does, or no longer.
pub fn set(tool: Tool, on: bool) -> Result<(), String> {
    let Some(file) = file(tool) else { return if on { Err(crate::i18n::t("agents.missing").into()) } else { Ok(()) } };
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let exe = exe.to_str().ok_or("?")?;
    write(&file, tool, on.then_some(exe)).map_err(|e| format!("{}: {e}", file.display()))
}

/// For the uninstaller: the agents must not go on calling a program that is gone.
pub const LEAVE: &str = "--leave-agents";

pub fn leave() {
    for tool in Tool::ALL {
        if let Err(e) = set(tool, false) {
            eprintln!("creative-island: {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::TestDir;

    const EXE: &str = "/opt/my apps/creative-island";
    const THEIRS: &str = r#"{"zeta": 1, "hooks": {"Stop": [{"hooks": [{"type": "command", "command": "say done"}]}], "Other": []}, "alpha": [2]}"#;

    #[test]
    fn puts_them_in_and_takes_them_out() {
        for (tool, late) in [(Tool::Claude, false), (Tool::Claude, true), (Tool::Codex, false)] {
            let with = changed(THEIRS, tool, Some(EXE), late).unwrap();
            let v: Value = serde_json::from_str(&with).unwrap();
            for e in events(tool) {
                let mine = v["hooks"][*e].as_array().unwrap().iter().flat_map(|g| g["hooks"].as_array().unwrap()).filter(|h| ours(h, tool)).count();
                assert_eq!(mine, 1, "{e}");
            }
            assert_eq!(v["hooks"]["Stop"][0]["hooks"][0]["command"], "say done");
            assert!(with.find("zeta") < with.find("hooks") && with.find("hooks") < with.find("alpha"), "their order stays");
            assert_eq!(changed(&with, tool, Some(EXE), late).unwrap(), with, "never twice");
            assert_eq!(v["hooks"].get("StopFailure").is_some(), late);
            let back: Value = serde_json::from_str(&changed(&with, tool, None, false).unwrap()).unwrap();
            assert_eq!(back, serde_json::from_str::<Value>(THEIRS).unwrap());
        }
        assert_eq!(changed(&changed("", Tool::Codex, Some(EXE), false).unwrap(), Tool::Codex, None, false).unwrap(), "{}\n");
    }

    #[test]
    fn only_a_question_makes_the_agent_wait() {
        for tool in Tool::ALL {
            for e in events(tool) {
                let h = &entry(tool, e, EXE)["hooks"][0];
                assert_eq!(h["async"] == json!(true), !matches!(*e, "PermissionRequest" | "SessionEnd" | "Interrupt"), "{e}");
            }
        }
    }

    #[test]
    fn a_file_it_can_t_read_stays_as_it_is() {
        let d = TestDir::new("agent-hooks");
        let f = d.0.join("settings.json");
        for bad in ["{ // mine\n}", "[]", r#"{"hooks": 5}"#, r#"{"hooks": {"Stop": 5}}"#] {
            std::fs::create_dir_all(&d.0).unwrap();
            std::fs::write(&f, bad).unwrap();
            assert!(write(&f, Tool::Claude, Some(EXE)).is_err(), "{bad}");
            assert_eq!(std::fs::read_to_string(&f).unwrap(), bad);
        }
        std::fs::write(&f, THEIRS).unwrap();
        write(&f, Tool::Claude, Some(EXE)).unwrap();
        write(&f, Tool::Claude, None).unwrap();
        assert_eq!(std::fs::read_to_string(d.0.join(format!("settings.json.{BEFORE}"))).unwrap(), THEIRS);
    }

    #[test]
    fn reads_versions() {
        assert_eq!((version("2.1.358"), version("2.1.400.exe"), version("claude"), version("2.1")), (Some([2, 1, 358]), Some([2, 1, 400]), None, None));
        assert!(version("2.1.358") >= Some(LATE_FROM) && version("2.0.999") < Some(LATE_FROM));
    }

    #[cfg(unix)]
    #[test]
    fn a_path_is_one_word() {
        assert_eq!((quoted("/usr/bin/creative-island").as_str(), quoted("/my apps/it's").as_str()), ("/usr/bin/creative-island", r"'/my apps/it'\''s'"));
    }
}
