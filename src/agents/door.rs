//! Between an agent's hook and the app. The hook is this program, started by the agent with
//! `--agent claude`: it hands on what it is given, waits for an answer if that is a question, and prints it.
//!
//! The app listens on a port of 127.0.0.1 that is another one each time. Port and two random words are in a
//! file that only its owner can read: with one the hook shows that it may speak, with the other the app
//! shows that it is the app, so that no other program can say "allow".

use std::io::{BufRead, BufReader, ErrorKind, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{channel, RecvTimeoutError};
use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Map, Value};

use super::{read, Heard, Tool, Verdict, What, WAIT};

pub const ARGUMENT: &str = "--agent";
const FILE: &str = "agents-door";
const LARGEST: usize = 4 << 20;
/// So many may speak at once.
const CROWD: usize = 64;
const SOON: Duration = Duration::from_secs(2);

fn word() -> Result<String, String> {
    let mut b = [0u8; 16];
    getrandom::fill(&mut b).map_err(|e| e.to_string())?;
    Ok(b.iter().map(|b| format!("{b:02x}")).collect())
}

/// Open until it is dropped.
pub struct Door {
    file: PathBuf,
    entry: String,
    at: SocketAddr,
    shut: Arc<AtomicBool>,
}

impl Door {
    /// `tell` returns false when nobody listens any more.
    pub fn open(dir: &Path, tell: impl Fn(Heard) -> bool + Send + Sync + 'static) -> Result<Door, String> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).map_err(|e| e.to_string())?;
        let at = listener.local_addr().map_err(|e| e.to_string())?;
        let (theirs, ours) = (word()?, word()?);
        let (file, entry) = (dir.join(FILE), format!("{} {theirs} {ours}\n", at.port()));
        // (one that others may read must not stay as it is)
        let _ = std::fs::remove_file(&file);
        crate::store::write_atomic(&file, entry.as_bytes(), true).map_err(|e| format!("{}: {e}", file.display()))?;
        let shut = Arc::new(AtomicBool::new(false));
        let (closed, tell) = (shut.clone(), Arc::new(tell));
        let (next, inside) = (Arc::new(AtomicU64::new(1)), Arc::new(AtomicUsize::new(0)));
        std::thread::Builder::new().name("agents".into()).spawn(move || {
            for s in listener.incoming() {
                if closed.load(Ordering::Relaxed) {
                    return;
                }
                let Ok(s) = s else {
                    std::thread::sleep(Duration::from_millis(50));
                    continue;
                };
                if inside.fetch_add(1, Ordering::Relaxed) >= CROWD {
                    inside.fetch_sub(1, Ordering::Relaxed);
                    continue;
                }
                let (theirs, ours, tell, next, crowd) = (theirs.clone(), ours.clone(), tell.clone(), next.clone(), inside.clone());
                let started = std::thread::Builder::new().name("agent".into()).spawn(move || {
                    let _ = receive(s, &theirs, &ours, &*tell, &next);
                    crowd.fetch_sub(1, Ordering::Relaxed);
                });
                if started.is_err() {
                    inside.fetch_sub(1, Ordering::Relaxed);
                }
            }
        }).map_err(|e| e.to_string())?;
        Ok(Door { file, entry, at, shut })
    }
}

impl Drop for Door {
    fn drop(&mut self) {
        self.shut.store(true, Ordering::Relaxed);
        let _ = TcpStream::connect_timeout(&self.at, Duration::from_millis(200)); // (it waits for someone)
        // (not that of a copy that came later)
        if std::fs::read_to_string(&self.file).is_ok_and(|s| s == self.entry) {
            let _ = std::fs::remove_file(&self.file);
        }
    }
}

/// The same time for right and wrong words.
fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0, |d, (a, b)| d | (a ^ b)) == 0
}

fn receive(s: TcpStream, theirs: &str, ours: &str, tell: &dyn Fn(Heard) -> bool, next: &AtomicU64) -> Option<()> {
    s.set_read_timeout(Some(SOON)).ok()?;
    s.set_write_timeout(Some(SOON)).ok()?;
    let mut r = BufReader::new(&s);
    let mut line = String::new();
    // (nobody makes us keep much before we know who it is)
    r.by_ref().take(128).read_line(&mut line).ok()?;
    let (word, tool) = line.trim_end().split_once(' ')?;
    if !same(word, theirs) {
        return None;
    }
    let tool = Tool::from_key(tool)?;
    let mut text = String::new();
    r.by_ref().take(LARGEST as u64).read_line(&mut text).ok()?;
    let v: Value = serde_json::from_str(&text).ok()?;
    if v["hook_event_name"] != "PermissionRequest" {
        tell(read(tool, &v, None)?);
        return Some(());
    }
    let (tx, rx) = channel();
    let id = next.fetch_add(1, Ordering::Relaxed);
    let h = read(tool, &v, Some((id, tx)))?;
    let gone = Heard { tool, session: h.session.clone(), place: String::new(), folder: String::new(), what: What::Settled(id) };
    if !tell(h) {
        return None;
    }
    let verdict = loop {
        match rx.recv_timeout(Duration::from_millis(200)) {
            Ok(v) => break v,
            Err(RecvTimeoutError::Disconnected) => break Verdict::There,
            Err(RecvTimeoutError::Timeout) if hung_up(&s) => {
                tell(gone);
                return None;
            }
            Err(RecvTimeoutError::Timeout) => {}
        }
    };
    let says = match verdict {
        Verdict::Allow => "allow",
        Verdict::Deny => "deny",
        Verdict::There => "there",
    };
    writeln!(&s, "{ours} {says}").ok()
}

/// The hook has ended: someone has answered in the agent itself.
fn hung_up(s: &TcpStream) -> bool {
    if s.set_nonblocking(true).is_err() {
        return true;
    }
    let end = match s.peek(&mut [0u8; 1]) {
        Ok(n) => n == 0,
        Err(e) => e.kind() != ErrorKind::WouldBlock,
    };
    end || s.set_nonblocking(false).is_err()
}

/// What of an event is of use to the app: the rest (whole files that were read, say) stays here.
fn of_use(v: &Value) -> Value {
    let mut out = Map::new();
    for k in ["session_id", "cwd", "hook_event_name", "tool_name", "tool_use_id", "tool_input", "prompt", "last_assistant_message"] {
        match v.get(k) {
            // (never what a question is about: all of it must be seen)
            Some(Value::String(s)) if s.len() > 4000 && k != "tool_input" => _ = out.insert(k.into(), s.chars().take(1000).collect::<String>().into()),
            Some(x) => _ = out.insert(k.into(), x.clone()),
            None => {}
        }
    }
    // (of what came of it only where a file was changed)
    if let Some(first) = v.pointer("/tool_response/structuredPatch/0") {
        out.insert("tool_response".into(), json!({"structuredPatch": [first]}));
    }
    Value::Object(out)
}

/// A program runs the agent, and nobody sits before it: `claude -p` in a script, say. It is not to wait for a click,
/// and nobody is to say yes here to what they have not begun. (Claude Code tells its hooks how it was started.)
fn by_itself(tool: Tool, how: Option<&str>) -> bool {
    tool == Tool::Claude && how.is_some_and(|h| h.starts_with("sdk"))
}

/// Hand this on. The answer, if it is a question and someone here has one.
fn hand_on(dir: &Path, tool: Tool, v: &Value) -> Option<Verdict> {
    let entry = std::fs::read_to_string(dir.join(FILE)).ok()?;
    let mut parts = entry.split_whitespace();
    let (port, theirs, ours) = (parts.next()?.parse::<u16>().ok()?, parts.next()?, parts.next()?);
    let mut s = TcpStream::connect_timeout(&(Ipv4Addr::LOCALHOST, port).into(), Duration::from_millis(500)).ok()?;
    s.set_write_timeout(Some(SOON)).ok()?;
    let text = of_use(v).to_string(); // (on one line)
    if text.len() >= LARGEST {
        return None;
    }
    s.write_all(format!("{theirs} {}\n{text}\n", tool.key()).as_bytes()).ok()?;
    if v["hook_event_name"] != "PermissionRequest" {
        return None;
    }
    s.set_read_timeout(Some(WAIT + Duration::from_secs(5))).ok()?;
    let mut answer = String::new();
    BufReader::new(Read::take(&s, 128)).read_line(&mut answer).ok()?;
    let (word, says) = answer.trim_end().split_once(' ')?;
    match says {
        _ if !same(word, ours) => None,
        "allow" => Some(Verdict::Allow),
        "deny" => Some(Verdict::Deny),
        _ => None,
    }
}

/// What the agent reads. (Both take the same.)
fn decision(v: Verdict) -> Option<Value> {
    let d = match v {
        Verdict::Allow => json!({"behavior": "allow"}),
        Verdict::Deny => json!({"behavior": "deny", "message": "The user said no, in creative-island."}),
        Verdict::There => return None,
    };
    Some(json!({"hookSpecificOutput": {"hookEventName": "PermissionRequest", "decision": d}}))
}

/// Be the hook. Whatever goes wrong: say nothing, and the agent goes on as without us.
pub fn run(tool: &str) {
    let Some(tool) = Tool::from_key(tool) else { return };
    if by_itself(tool, std::env::var("CLAUDE_CODE_ENTRYPOINT").ok().as_deref()) {
        return;
    }
    let mut text = Vec::new();
    if std::io::stdin().lock().take(4 * LARGEST as u64).read_to_end(&mut text).is_err() {
        return;
    }
    let Ok(v) = serde_json::from_slice::<Value>(&text) else { return };
    if let Some(d) = hand_on(&crate::store::data_dir(), tool, &v).and_then(decision) {
        let _ = writeln!(std::io::stdout(), "{d}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::TestDir;
    use std::sync::Mutex;

    fn ask() -> Value {
        json!({"session_id": "s", "cwd": "/a/b", "hook_event_name": "PermissionRequest", "tool_name": "Bash", "tool_input": {"command": "ls"}, "tool_response": "x"})
    }

    /// A door behind which someone always gives this answer.
    fn door(d: &TestDir, v: Option<Verdict>) -> Door {
        Door::open(&d.0, move |h| {
            if let (What::Asks { reply, .. }, Some(v)) = (h.what, v) {
                let _ = reply.send(v);
            }
            true
        }).unwrap()
    }

    #[test]
    fn brings_back_the_answer() {
        for (given, got) in [(Some(Verdict::Allow), Some(Verdict::Allow)), (Some(Verdict::Deny), Some(Verdict::Deny)), (Some(Verdict::There), None), (None, None)] {
            let d = TestDir::new(&format!("door-{given:?}"));
            let open = door(&d, given);
            assert_eq!(hand_on(&d.0, Tool::Codex, &ask()), got);
            drop(open);
            assert_eq!(hand_on(&d.0, Tool::Codex, &ask()), None, "nobody there");
            assert!(!d.0.join(FILE).exists());
        }
    }

    #[test]
    fn only_those_who_know_the_words() {
        let d = TestDir::new("door-words");
        let told = Arc::new(Mutex::new(0));
        let count = told.clone();
        let _open = Door::open(&d.0, move |h| {
            *count.lock().unwrap() += 1;
            if let What::Asks { reply, .. } = h.what {
                let _ = reply.send(Verdict::Allow);
            }
            true
        }).unwrap();
        let right = std::fs::read_to_string(d.0.join(FILE)).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(d.0.join(FILE)).unwrap().permissions().mode() & 0o777, 0o600);
        }
        let p: Vec<&str> = right.split_whitespace().collect();
        // a hook that does not know the word
        std::fs::write(d.0.join(FILE), format!("{} {} {}", p[0], "0".repeat(32), p[2])).unwrap();
        assert_eq!((hand_on(&d.0, Tool::Claude, &ask()), *told.lock().unwrap()), (None, 0));
        // an app that does not: its "allow" counts for nothing
        std::fs::write(d.0.join(FILE), format!("{} {} {}", p[0], p[1], "0".repeat(32))).unwrap();
        assert_eq!((hand_on(&d.0, Tool::Claude, &ask()), *told.lock().unwrap()), (None, 1));
    }

    #[test]
    fn knows_when_the_agent_has_its_answer() {
        let d = TestDir::new("door-gone");
        let (tx, rx) = channel();
        let tx = Mutex::new(tx);
        let _open = Door::open(&d.0, move |h| tx.lock().unwrap().send(h).is_ok()).unwrap();
        let p = std::fs::read_to_string(d.0.join(FILE)).unwrap();
        let p: Vec<&str> = p.split_whitespace().collect();
        let mut s = TcpStream::connect((Ipv4Addr::LOCALHOST, p[0].parse().unwrap())).unwrap();
        writeln!(s, "{} claude\n{}", p[1], ask()).unwrap();
        let first = rx.recv_timeout(SOON).unwrap();
        let What::Asks { id, .. } = first.what else { panic!("{first:?}") };
        drop(s);
        assert!(matches!(rx.recv_timeout(SOON).unwrap().what, What::Settled(i) if i == id));
    }

    #[test]
    fn says_it_as_the_agents_want_it() {
        assert_eq!(decision(Verdict::Allow).unwrap().to_string(), json!({"hookSpecificOutput": {"hookEventName": "PermissionRequest", "decision": {"behavior": "allow"}}}).to_string());
        assert_eq!(decision(Verdict::Deny).unwrap()["hookSpecificOutput"]["decision"]["behavior"], "deny");
        assert_eq!(decision(Verdict::There), None);
        assert!(of_use(&ask()).get("tool_response").is_none());
    }

    #[test]
    fn scripts_are_left_alone() {
        for (how, alone) in [(Some("sdk-cli"), true), (Some("sdk-py"), true), (Some("cli"), false), (Some("claude-desktop"), false), (Some("claude-vscode"), false), (None, false)] {
            assert_eq!(by_itself(Tool::Claude, how), alone, "{how:?}");
        }
        assert!(!by_itself(Tool::Codex, Some("sdk-cli")), "started from there, but one of its own");
    }

    #[test]
    fn hands_on_only_where_a_file_was_changed() {
        let v = json!({"tool_response": {"originalFile": "secret", "structuredPatch": [{"lines": ["+a"]}, {"lines": ["+b"]}]}});
        assert_eq!(of_use(&v), json!({"tool_response": {"structuredPatch": [{"lines": ["+a"]}]}}));
    }
}
