//! What AI agents that write code (Claude Code, Codex) are doing: their steps, what they ask leave for, and
//! when they are done. They tell it themselves, through the hooks both offer for this (`hooks`), to a door
//! that is open on this computer only (`door`). Nothing of it is written down or sent anywhere.
//!
//! Without a click here an agent asks as it always does: whatever goes wrong, nobody allows anything.

pub mod door;
pub mod hooks;

use std::collections::VecDeque;
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// So long a question waits here; then the agent asks by itself.
pub const WAIT: Duration = Duration::from_secs(60);
/// A click this soon after a question has come was meant for what was there before.
const SURE: Duration = Duration::from_millis(600);
/// One that says nothing for so long is gone, though nobody said so.
const GONE: Duration = Duration::from_secs(2 * 3600);
/// Who works for less is still being looked at: no message that it is done.
const LONG: Duration = Duration::from_secs(10);
/// One that works and says nothing for so long was stopped, and has not told: while it thinks, and while a tool of it
/// runs (a command may take ten minutes).
const QUIET: (Duration, Duration) = (Duration::from_secs(5 * 60), Duration::from_secs(15 * 60));
const STEPS: usize = 30;
const SESSIONS: usize = 12;
/// What one asks leave for is shown whole, or can't be allowed here.
const MOST: usize = 32 * 1024;
/// Lines of a change that are kept, and how much of each.
const KEPT: (usize, usize) = (24, 200);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Claude,
    Codex,
}

impl Tool {
    pub const ALL: [Tool; 2] = [Tool::Claude, Tool::Codex];

    pub fn key(self) -> &'static str {
        match self {
            Tool::Claude => "claude",
            Tool::Codex => "codex",
        }
    }

    pub fn from_key(k: &str) -> Option<Tool> {
        Tool::ALL.into_iter().find(|t| t.key() == k)
    }

    pub fn name(self) -> &'static str {
        match self {
            Tool::Claude => "Claude Code",
            Tool::Codex => "Codex",
        }
    }
}

/// A line of what one asks leave for, or of what it has changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Plain,
    Added,
    Removed,
    /// What the agent says about it.
    Said,
}

pub type Line = (Kind, String);

/// What kind of thing a tool does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Does {
    Reads,
    Changes,
    Runs,
    Other,
}

pub fn does(tool: &str) -> Does {
    match tool {
        "Bash" | "PowerShell" | "shell" | "exec_command" | "local_shell" => Does::Runs,
        "Edit" | "Write" | "MultiEdit" | "NotebookEdit" | "apply_patch" => Does::Changes,
        "Read" | "Grep" | "Glob" | "LS" | "NotebookRead" | "WebFetch" | "WebSearch" | "read_file" | "view_image" | "web_search" => Does::Reads,
        _ => Does::Other,
    }
}

/// This command may run in this folder without a question: someone has said so here. Only when all of it is the same.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Always {
    /// The agent (`Tool::key`).
    pub agent: String,
    pub folder: String,
    pub command: String,
}

/// The command, when that is all there is to say about what one asks leave for. (One that is to run outside of the
/// agent's sandbox, say, is asked about each time.)
fn only_command(name: &str, input: &Value) -> Option<String> {
    let all = input.as_object().filter(|_| does(name) == Does::Runs)?;
    let mut command = None;
    for (k, v) in all {
        match k.as_str() {
            "command" | "cmd" if command.is_none() => command = Some(v.as_str()?),
            "description" | "timeout" | "timeout_ms" => {}
            _ => return None,
        }
    }
    command.filter(|c| !c.trim().is_empty() && c.len() <= MOST).map(Into::into)
}

/// The last change to a file: some lines round it, with their numbers where they are known.
#[derive(Clone, Debug, PartialEq)]
pub struct Change {
    pub file: String,
    pub lines: Vec<(Kind, Option<u32>, String)>,
}

fn file_name(path: &str) -> String {
    brief(path.trim().rsplit(['/', '\\']).next().unwrap_or_default())
}

/// What a tool changes, or (from what it says at its end) has changed.
fn change(name: &str, input: &Value, done: &Value) -> Option<Change> {
    if does(name) != Does::Changes {
        return None;
    }
    let s = |k: &str| input.get(k).and_then(Value::as_str);
    let mut lines: Vec<(Kind, Option<u32>, String)> = Vec::new();
    let mut put = |kind, n, l: &str| lines.push((kind, n, plain(l).replace('\n', " ").chars().take(KEPT.1).collect()));
    let patch = s("command").or(s("input")).or(s("patch")).filter(|_| name == "apply_patch");
    let path = s("file_path").or(s("notebook_path")).map(String::from);
    let path = path.or_else(|| patch?.lines().find_map(|l| l.strip_prefix("*** ")?.split_once(" File: ")).map(|(_, f)| f.into()))?;
    // Claude Code says where in the file it was
    let hunk = done.get("structuredPatch").and_then(|p| p.get(0));
    if let Some((h, rows)) = hunk.and_then(|h| Some((h, h.get("lines")?.as_array()?))) {
        let from = |k: &str| h.get(k).and_then(Value::as_u64).unwrap_or(1) as u32;
        let (mut old, mut new) = (from("oldStart"), from("newStart"));
        for l in rows.iter().filter_map(Value::as_str) {
            match (l.get(..1), l.get(1..)) {
                (Some("-"), Some(l)) => {
                    put(Kind::Removed, Some(old), l);
                    old += 1;
                }
                (Some("+"), Some(l)) => {
                    put(Kind::Added, Some(new), l);
                    new += 1;
                }
                (Some(" "), Some(l)) => {
                    put(Kind::Plain, Some(new), l);
                    (old, new) = (old + 1, new + 1);
                }
                _ => {}
            }
        }
    } else if let Some(p) = patch {
        for l in p.lines().skip_while(|l| !l.contains(" File: ")).skip(1).take_while(|l| !l.starts_with("*** ")) {
            match (l.get(..1), l.get(1..)) {
                (Some("-"), Some(l)) => put(Kind::Removed, None, l),
                (Some("+"), Some(l)) => put(Kind::Added, None, l),
                (Some(" "), Some(l)) => put(Kind::Plain, None, l),
                _ => {}
            }
        }
    } else if let Some(all) = s("content") {
        all.lines().take(KEPT.0).enumerate().for_each(|(i, l)| put(Kind::Added, Some(i as u32 + 1), l));
    } else {
        let edits = input.get("edits").and_then(|e| e.get(0)).unwrap_or(input);
        let of = |k: &str| edits.get(k).and_then(Value::as_str).unwrap_or_default().lines().collect::<Vec<_>>();
        let (old, new) = (of("old_string"), if edits.get("new_source").is_some() { of("new_source") } else { of("new_string") });
        let most = old.len().min(new.len());
        let head = (0..most).take_while(|i| old[*i] == new[*i]).count();
        let tail = (0..most - head).take_while(|i| old[old.len() - 1 - i] == new[new.len() - 1 - i]).count();
        old[..head].iter().for_each(|l| put(Kind::Plain, None, l));
        old[head..old.len() - tail].iter().for_each(|l| put(Kind::Removed, None, l));
        new[head..new.len() - tail].iter().for_each(|l| put(Kind::Added, None, l));
        new[new.len() - tail..].iter().for_each(|l| put(Kind::Plain, None, l));
    }
    // (what is changed is to be in sight at once)
    let first = lines.iter().position(|l| l.0 != Kind::Plain).unwrap_or(0).saturating_sub(2);
    lines.drain(..first);
    lines.truncate(KEPT.0);
    Some(Change { file: file_name(&path), lines })
}

/// A question that only the agent itself can take the answer to: a yes from here would answer nothing.
fn only_there(tool: &str) -> bool {
    matches!(tool, "AskUserQuestion" | "ExitPlanMode" | "request_user_input")
}

/// The answer to a question.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Allow,
    Deny,
    /// Let the agent ask by itself.
    There,
}

/// What an agent tells.
#[derive(Debug)]
pub struct Heard {
    pub tool: Tool,
    pub session: String,
    /// The folder it works in: its name, and all of its path.
    pub place: String,
    pub folder: String,
    pub what: What,
}

#[derive(Debug)]
pub enum What {
    Began,
    /// Someone has asked it something.
    Prompt(String),
    Step { id: String, name: String, about: String, change: Option<Change> },
    Stepped { id: String, name: String, about: String, change: Option<Change>, well: bool },
    /// It asks leave. The answer goes to `reply`. `command`: what could be allowed for good.
    Asks { id: u64, name: String, lines: Vec<Line>, whole: bool, command: Option<String>, reply: Sender<Verdict> },
    /// ... and has its answer from elsewhere, or is gone.
    Settled(u64),
    Done(String),
    Stopped,
    Ended,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Ready,
    Working,
    Done,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Went {
    On,
    Well,
    Badly,
}

#[derive(Clone, Debug)]
pub struct Step {
    id: String,
    pub name: String,
    pub about: String,
    pub went: Went,
}

pub struct Session {
    pub id: String,
    pub tool: Tool,
    pub place: String,
    pub state: State,
    /// What it was asked last.
    pub prompt: String,
    pub steps: VecDeque<Step>,
    /// What it has read, changed and run since then (`Does`), and which of these came last.
    pub been: [bool; 3],
    pub at: Option<Does>,
    pub change: Option<Change>,
    /// What it said at the end.
    pub said: String,
    /// When it took up its work, and for how long it did when it is done.
    pub since: Instant,
    pub took: Duration,
    /// Counted from the first one: each has a colour of its own.
    pub number: usize,
    last: Instant,
}

pub struct Ask {
    pub id: u64,
    pub session: String,
    pub tool: Tool,
    pub place: String,
    pub name: String,
    pub lines: Vec<Line>,
    /// All of it is in `lines`.
    pub whole: bool,
    /// What "always" would be about.
    pub always: Option<Always>,
    pub until: Instant,
    reply: Sender<Verdict>,
}

/// What is worth a message in the pill.
#[derive(Debug, PartialEq)]
pub enum News {
    Asks(u64),
    /// A question for which one has to go there.
    Question(Tool, String),
    /// Who, where, what it was asked (or what it says), and how long that took.
    Done(Tool, String, String, Duration),
}

#[derive(Default)]
pub struct Agents {
    /// The latest to come is the first.
    pub sessions: Vec<Session>,
    pub asks: Vec<Ask>,
    /// What is allowed for good.
    pub always: Vec<Always>,
    count: usize,
    /// The question in sight, whether that is on the page, and since when.
    seen: Option<(u64, bool, Instant)>,
}

impl Agents {
    pub fn hear(&mut self, now: Instant, h: Heard) -> Option<News> {
        if let What::Settled(id) = h.what {
            self.asks.retain(|a| a.id != id);
            return None;
        }
        if matches!(h.what, What::Ended) {
            self.sessions.retain(|s| s.id != h.session);
            self.asks.retain(|a| a.session != h.session);
            return None;
        }
        // (each keeps its place in the list, whatever it does)
        let i = self.sessions.iter().position(|s| s.id == h.session).unwrap_or_else(|| {
            self.sessions.insert(0, Session {
                id: h.session.clone(), tool: h.tool, place: String::new(), state: State::Ready, prompt: String::new(), steps: VecDeque::new(),
                been: [false; 3], at: None, change: None, said: String::new(), since: now, took: Duration::ZERO, number: self.count, last: now,
            });
            self.count += 1;
            self.sessions.truncate(SESSIONS);
            0
        });
        let s = &mut self.sessions[i];
        s.last = now;
        if !h.place.is_empty() {
            s.place = h.place;
        }
        let work = |s: &mut Session| {
            if s.state != State::Working {
                (s.state, s.since) = (State::Working, now);
            }
        };
        match h.what {
            What::Began => {}
            What::Prompt(p) => {
                (s.state, s.since) = (State::Working, now);
                // (nothing in it: the tool told itself something. What the person asked last stays)
                if !p.is_empty() {
                    s.prompt = p;
                }
                s.said.clear();
                s.steps.clear();
                (s.been, s.at, s.change) = ([false; 3], None, None);
                let id = s.id.clone();
                self.asks.retain(|a| a.session != id);
            }
            What::Step { id, name, about, change } => {
                // (they come by several ways at once: its end may be here already)
                if !s.steps.iter().any(|x| x.id == id) {
                    work(s);
                    s.change = change.or(s.change.take());
                    s.add(Step { id, name, about, went: Went::On });
                }
            }
            What::Stepped { id, name, about, change, well } => {
                let went = if well { Went::Well } else { Went::Badly };
                if well {
                    s.change = change.or(s.change.take());
                }
                match s.steps.iter_mut().find(|x| x.id == id) {
                    Some(x) => x.went = went,
                    None => s.add(Step { id, name, about, went }),
                }
            }
            What::Asks { id, name, lines, whole, command, reply } => {
                work(s);
                // (a path that was cut is no path)
                let folder = Some(h.folder).filter(|f| !f.is_empty() && f.len() < 1000);
                let always = command.zip(folder).filter(|_| whole).map(|(command, folder)| Always { agent: s.tool.key().into(), folder, command });
                if always.as_ref().is_some_and(|a| self.always.contains(a)) {
                    let _ = reply.send(Verdict::Allow);
                    return None;
                }
                if only_there(&name) {
                    let _ = reply.send(Verdict::There);
                    return Some(News::Question(s.tool, s.place.clone()));
                }
                let (session, tool, place) = (s.id.clone(), s.tool, s.place.clone());
                self.asks.push(Ask { id, session, tool, place, name, lines, whole, always, until: now + WAIT, reply });
                return Some(News::Asks(id));
            }
            What::Done(said) => {
                let worked = s.state == State::Working;
                if worked {
                    s.took = now.duration_since(s.since);
                }
                (s.state, s.said) = (State::Done, said);
                s.close();
                let long = worked && s.took >= LONG;
                let news = News::Done(s.tool, s.place.clone(), if s.prompt.is_empty() { s.said.clone() } else { s.prompt.clone() }, s.took);
                let id = s.id.clone();
                self.asks.retain(|a| a.session != id);
                return long.then_some(news);
            }
            What::Stopped => {
                s.state = State::Ready;
                s.close();
                let id = s.id.clone();
                self.asks.retain(|a| a.session != id);
            }
            What::Settled(_) | What::Ended => {}
        }
        None
    }

    /// The question that is next.
    pub fn front(&self) -> Option<&Ask> {
        self.asks.first()
    }

    /// One that works, or else the one that spoke last.
    pub fn liveliest(&self) -> Option<&Session> {
        self.sessions.iter().max_by_key(|s| (s.state == State::Working, s.last))
    }

    /// The one that works, if any does.
    pub fn working(&self) -> Option<&Session> {
        self.liveliest().filter(|s| s.state == State::Working)
    }

    /// Questions whose time is over go back to who asked. Returns whether something changed.
    pub fn tidy(&mut self, now: Instant) -> bool {
        let had = (self.asks.len(), self.sessions.len());
        self.asks.retain(|a| a.until > now); // (without `reply` the agent knows)
        self.sessions.retain(|s| now.duration_since(s.last) < GONE);
        let mut stopped = false;
        for s in self.sessions.iter_mut().filter(|s| s.state == State::Working && !self.asks.iter().any(|a| a.session == s.id)) {
            let runs = s.steps.iter().any(|x| x.went == Went::On);
            if now.duration_since(s.last) >= if runs { QUIET.1 } else { QUIET.0 } {
                s.state = State::Ready;
                s.close();
                stopped = true;
            }
        }
        stopped || had != (self.asks.len(), self.sessions.len())
    }

    /// This question is in sight now, on the page or in the pill.
    pub fn shown(&mut self, now: Instant, id: u64, page: bool) {
        if self.seen.is_none_or(|(i, p, _)| (i, p) != (id, page)) {
            self.seen = Some((id, page, now));
        }
    }

    /// Someone has clicked an answer. False: it was too soon to be meant for this one.
    pub fn answer(&mut self, now: Instant, id: u64, v: Verdict) -> bool {
        if !self.seen.is_some_and(|(i, _, at)| i == id && now >= at + SURE) {
            return false;
        }
        let Some(i) = self.asks.iter().position(|a| a.id == id) else { return false };
        if v == Verdict::Allow && !self.asks[i].whole {
            return false;
        }
        let _ = self.asks.remove(i).reply.send(v);
        true
    }

    /// Someone has clicked "Always allow": yes, and what is to be remembered.
    pub fn answer_always(&mut self, now: Instant, id: u64) -> Option<Always> {
        let always = self.asks.iter().find(|a| a.id == id)?.always.clone()?;
        if !self.answer(now, id, Verdict::Allow) {
            return None;
        }
        self.always.push(always.clone());
        Some(always)
    }

    /// Nobody listens to them any more.
    pub fn forget(&mut self, tool: Tool) {
        self.sessions.retain(|s| s.tool != tool);
        self.asks.retain(|a| a.tool != tool);
    }
}

impl Session {
    /// How long it has worked, or did.
    pub fn time(&self, now: Instant) -> Duration {
        if self.state == State::Working { now.saturating_duration_since(self.since) } else { self.took }
    }

    /// The last command, and how it went.
    pub fn command(&self) -> Option<&Step> {
        self.steps.iter().rev().find(|x| does(&x.name) == Does::Runs)
    }

    fn add(&mut self, s: Step) {
        let what = does(&s.name);
        if what != Does::Other {
            (self.been[what as usize], self.at) = (true, Some(what));
        }
        self.steps.push_back(s);
        if self.steps.len() > STEPS {
            self.steps.pop_front();
        }
    }

    /// Nothing goes on any more.
    fn close(&mut self) {
        for x in self.steps.iter_mut().filter(|x| x.went == Went::On) {
            x.went = Went::Well;
        }
    }
}

/// What can't be seen, or turns the text around, is written out: a command must look like what it is.
pub fn plain(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\n' => out.push('\n'),
            '\t' => out.push_str("    "),
            '\r' => out.push_str("\\r"),
            c if c.is_control()
                || matches!(c, '\u{ad}' | '\u{61c}' | '\u{180e}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}' | '\u{e0000}'..='\u{e007f}') =>
            {
                out.push_str(&format!("\\u{{{:x}}}", c as u32));
            }
            c => out.push(c),
        }
    }
    out
}

/// One line of it, not too long.
pub fn brief(s: &str) -> String {
    let words: Vec<&str> = s.split_whitespace().take(60).collect();
    plain(&words.join(" ")).chars().take(300).collect()
}

/// What the person has asked, without what the tool itself puts there. Empty: it is all its own, as when some work in
/// the background has ended or another session has written. (Only what is known: somebody may ask about a `<div>`.)
fn asked(s: &str) -> String {
    const NOTES: [&str; 1] = ["system-reminder"];
    const OWN: [&str; 3] = ["task-notification", "cross-session-message", "agent-message"];
    let mut rest = s.to_string();
    for name in NOTES {
        let (open, close) = (format!("<{name}>"), format!("</{name}>"));
        while let Some(from) = rest.find(&open) {
            // (one that does not end goes on to the end)
            let to = rest[from..].find(&close).map_or(rest.len(), |i| from + i + close.len());
            rest.replace_range(from..to, " ");
        }
    }
    let text = rest.trim();
    let tag = |name: &&str| text.strip_prefix('<').and_then(|t| t.strip_prefix(*name)).is_some_and(|t| t.is_empty() || t.starts_with(['>', ' ', '\n']));
    if OWN.iter().any(tag) || text.starts_with("[SYSTEM NOTIFICATION") || text.starts_with("Another Claude session sent a message") {
        return String::new();
    }
    text.to_string()
}

/// What a tool is used on, in a few words.
fn about(name: &str, input: &Value) -> String {
    let first = ["command", "cmd", "file_path", "notebook_path", "path", "pattern", "query", "url", "description", "prompt"];
    match first.iter().find_map(|k| input.get(*k)) {
        Some(Value::String(s)) if name == "apply_patch" => brief(s.lines().find_map(|l| l.strip_prefix("*** ").filter(|l| l.contains(" File: "))).unwrap_or(s)),
        Some(Value::String(s)) => brief(s),
        Some(Value::Array(a)) => brief(&a.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(" ")),
        _ => String::new(),
    }
}

/// All that a tool is to be used with. False: it is too much to be shown.
fn details(name: &str, input: &Value) -> (Vec<Line>, bool) {
    let mut out: Vec<Line> = Vec::new();
    let mut put = |kind, s: &str| out.extend(plain(s).split('\n').map(|l| (kind, l.to_string())));
    let text = |v: &Value| match v {
        Value::String(s) => s.clone(),
        v => v.to_string(),
    };
    match input {
        Value::Object(all) => {
            // what matters most first, then everything else by its name
            let first: &[&str] = if does(name) == Does::Changes { &["file_path", "notebook_path", "command", "input"] } else { &["command", "cmd"] };
            for k in first {
                if let Some(v) = all.get(*k) {
                    put(Kind::Plain, &text(v));
                }
            }
            for (k, v) in all.iter().filter(|(k, v)| !first.contains(&k.as_str()) && !v.is_null()) {
                match (does(name), k.as_str()) {
                    (Does::Changes, "old_string") => put(Kind::Removed, &text(v)),
                    (Does::Changes, "new_string" | "content" | "new_source") => put(Kind::Added, &text(v)),
                    (Does::Runs, "description") => put(Kind::Said, &text(v)),
                    _ => put(Kind::Plain, &format!("{k}: {}", text(v))),
                }
            }
        }
        Value::Null => {}
        v => put(Kind::Plain, &text(v)),
    }
    let whole = !out.is_empty() && out.iter().map(|l| l.1.len() + 1).sum::<usize>() <= MOST;
    if !whole {
        out.truncate(200);
        out.iter_mut().for_each(|l| l.1 = l.1.chars().take(400).collect());
    }
    (out, whole)
}

/// "mcp__github__open_issue": what people call it.
pub fn tool_name(name: &str) -> String {
    match name.strip_prefix("mcp__").and_then(|n| n.split_once("__")) {
        Some((server, tool)) => brief(&format!("{server}: {tool}")),
        None => brief(name),
    }
}

/// Make out what a hook was given. `ask`: where the answer goes, if it is a question.
fn read(tool: Tool, v: &Value, ask: Option<(u64, Sender<Verdict>)>) -> Option<Heard> {
    let s = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or_default();
    let session = format!("{}:{}", tool.key(), s("session_id"));
    let folder = s("cwd").to_string();
    let place = brief(folder.trim_end_matches(['/', '\\']).rsplit(['/', '\\']).next().unwrap_or_default());
    let input = v.get("tool_input").unwrap_or(&Value::Null);
    let (id, name) = (s("tool_use_id").to_string(), s("tool_name").to_string());
    let change = || change(&name, input, v.get("tool_response").unwrap_or(&Value::Null));
    let what = match s("hook_event_name") {
        "SessionStart" => What::Began,
        "UserPromptSubmit" => What::Prompt(brief(&asked(s("prompt")))),
        "PreToolUse" => What::Step { id, about: about(&name, input), change: change(), name: tool_name(&name) },
        e @ ("PostToolUse" | "PostToolUseFailure") => What::Stepped { id, about: about(&name, input), change: change(), name: tool_name(&name), well: e == "PostToolUse" },
        "PermissionRequest" => {
            let (id, reply) = ask?;
            let (lines, whole) = details(&name, input);
            What::Asks { id, command: only_command(&name, input), name, lines, whole, reply }
        }
        "Stop" => What::Done(brief(s("last_assistant_message"))),
        "Interrupt" | "StopFailure" => What::Stopped,
        "SessionEnd" => What::Ended,
        _ => return None,
    };
    Some(Heard { tool, session, place, folder, what })
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::mpsc::{channel, Receiver};

    pub fn heard(event: &str, more: Value) -> Heard {
        let mut v = json!({"session_id": "one", "cwd": "/home/me/garden", "hook_event_name": event});
        v.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        read(Tool::Claude, &v, None).unwrap()
    }

    pub fn question(id: u64, name: &str, input: Value) -> (Heard, Receiver<Verdict>) {
        let (tx, rx) = channel();
        let v = json!({"session_id": "one", "cwd": "/home/me/garden", "hook_event_name": "PermissionRequest", "tool_name": name, "tool_input": input});
        (read(Tool::Claude, &v, Some((id, tx))).unwrap(), rx)
    }

    #[test]
    fn follows_one_from_begin_to_end() {
        let (mut a, t) = (Agents::default(), Instant::now());
        a.hear(t, heard("SessionStart", json!({})));
        assert_eq!((a.sessions[0].state, a.sessions[0].place.as_str()), (State::Ready, "garden"));
        a.hear(t, heard("UserPromptSubmit", json!({"prompt": "Water\nthe roses"})));
        assert_eq!((a.sessions[0].state, a.sessions[0].prompt.as_str()), (State::Working, "Water the roses"));
        let step = |id: &str| json!({"tool_use_id": id, "tool_name": "Bash", "tool_input": {"command": "ls"}});
        a.hear(t, heard("PreToolUse", step("1")));
        a.hear(t, heard("PostToolUseFailure", step("1")));
        // (an end can come before its beginning)
        a.hear(t, heard("PostToolUse", step("2")));
        a.hear(t, heard("PreToolUse", step("2")));
        let went: Vec<_> = a.sessions[0].steps.iter().map(|s| (s.about.as_str(), s.went)).collect();
        assert_eq!(went, [("ls", Went::Badly), ("ls", Went::Well)]);
        let news = a.hear(t + LONG, heard("Stop", json!({"last_assistant_message": "All wet."})));
        assert_eq!(news, Some(News::Done(Tool::Claude, "garden".into(), "Water the roses".into(), LONG)));
        let mut other = heard("SessionStart", json!({}));
        other.session = "two".into();
        a.hear(t + LONG * 2, other);
        assert_eq!(a.liveliest().unwrap().id, "two", "nobody works: the one that spoke last");
        a.hear(t, heard("UserPromptSubmit", json!({"prompt": "More"})));
        assert_eq!(a.liveliest().unwrap().id, "claude:one");
        a.hear(t, heard("SessionEnd", json!({})));
        assert_eq!(a.sessions.len(), 1);
    }

    /// What a tool tells itself comes the same way as what the person asks, but is not that.
    #[test]
    fn only_what_the_person_asked_is_shown() {
        for own in [
            "<task-notification>\n<task-id>a1</task-id>\n<summary>done</summary>\n</task-notification>", "<task-notification>\n<task-id>a1", "  <cross-session-message from=\"x\">Hello</cross-session-message>",
            "<agent-message from=\"y\">Hello", "[SYSTEM NOTIFICATION - NOT USER INPUT]\nIt has ended.", "Another Claude session sent a message:\n<cross-session-message>Hi</cross-session-message>",
            "<system-reminder>The date has changed.</system-reminder>", "<system-reminder>It never ends", "", " \n ",
        ] {
            assert_eq!(asked(own), "", "{own}");
        }
        assert_eq!(asked("<system-reminder>a note</system-reminder>\nWater the roses<system-reminder>b</system-reminder>"), "Water the roses");
        assert_eq!(asked("Water the roses <system-reminder>it never ends"), "Water the roses");
        // (what somebody writes themselves stays)
        for theirs in ["<div> is not in the middle, why?", "why does it show <task-notification>?", "<task-notifications> is a table of ours", "Go"] {
            assert_eq!(asked(theirs), theirs);
        }
        // the last thing asked stays, and the work and its time begin anew
        let (mut a, t) = (Agents::default(), Instant::now());
        a.hear(t, heard("UserPromptSubmit", json!({"prompt": "Water the roses"})));
        a.hear(t + LONG, heard("Stop", json!({"last_assistant_message": "It runs."})));
        let long = format!("<system-reminder>{}</system-reminder>", "word ".repeat(200));
        a.hear(t + LONG * 3, heard("UserPromptSubmit", json!({"prompt": long + "<task-notification>x</task-notification>"})));
        assert_eq!((a.sessions[0].state, a.sessions[0].prompt.as_str()), (State::Working, "Water the roses"));
        let news = a.hear(t + LONG * 4, heard("Stop", json!({"last_assistant_message": "All wet."})));
        assert_eq!(news, Some(News::Done(Tool::Claude, "garden".into(), "Water the roses".into(), LONG)));
        // nothing was asked yet: what it says itself
        let mut b = Agents::default();
        b.hear(t, heard("UserPromptSubmit", json!({"prompt": "<task-notification>x"})));
        assert_eq!(b.hear(t + LONG, heard("Stop", json!({"last_assistant_message": "All wet."}))), Some(News::Done(Tool::Claude, "garden".into(), "All wet.".into(), LONG)));
    }

    #[test]
    fn short_work_is_no_news() {
        let (mut a, t) = (Agents::default(), Instant::now());
        a.hear(t, heard("UserPromptSubmit", json!({"prompt": "Hi"})));
        assert_eq!(a.hear(t + Duration::from_secs(2), heard("Stop", json!({}))), None);
    }

    #[test]
    fn an_answer_reaches_who_asked() {
        let (mut a, t) = (Agents::default(), Instant::now());
        let (h, rx) = question(7, "Bash", json!({"command": "rm -r build"}));
        assert_eq!(a.hear(t, h), Some(News::Asks(7)));
        assert!(!a.answer(t + SURE, 7, Verdict::Allow), "nobody has seen it");
        a.shown(t, 7, false);
        assert!(!a.answer(t + SURE / 2, 7, Verdict::Allow), "too soon");
        a.shown(t + SURE, 7, true);
        assert!(!a.answer(t + SURE, 7, Verdict::Allow), "somewhere else on the screen by now");
        assert!(rx.try_recv().is_err());
        assert!(a.answer(t + SURE * 2, 7, Verdict::Allow) && a.asks.is_empty());
        assert_eq!(rx.try_recv(), Ok(Verdict::Allow));
    }

    #[test]
    fn what_nobody_answers_is_never_allowed() {
        let (mut a, t) = (Agents::default(), Instant::now());
        let (h, rx) = question(1, "Bash", json!({"command": "ls"}));
        a.hear(t, h);
        assert!(!a.tidy(t + WAIT / 2) && a.tidy(t + WAIT));
        assert!(rx.recv().is_err());
        for e in ["Stop", "SessionEnd", "UserPromptSubmit"] {
            let (h, rx) = question(2, "Bash", json!({"command": "ls"}));
            a.hear(t, h);
            a.hear(t, heard(e, json!({})));
            assert!(a.asks.is_empty() && rx.recv().is_err(), "{e}");
        }
    }

    #[test]
    fn some_questions_are_not_for_yes_and_no() {
        let (mut a, t) = (Agents::default(), Instant::now());
        let (h, rx) = question(1, "AskUserQuestion", json!({"questions": []}));
        assert_eq!(a.hear(t, h), Some(News::Question(Tool::Claude, "garden".into())));
        assert!(a.asks.is_empty());
        assert_eq!(rx.try_recv(), Ok(Verdict::There));
    }

    #[test]
    fn too_much_to_show_is_not_allowed_here() {
        let (mut a, t) = (Agents::default(), Instant::now());
        let (h, rx) = question(1, "Write", json!({"file_path": "a", "content": "x\n".repeat(MOST)}));
        a.hear(t, h);
        a.shown(t, 1, true);
        assert!(!a.answer(t + SURE, 1, Verdict::Allow) && rx.try_recv().is_err());
        assert!(a.answer(t + SURE, 1, Verdict::Deny));
        let (h, _rx) = question(2, "Bash", Value::Null);
        a.hear(t, h);
        assert!(!a.asks[0].whole, "nothing to see is not all of it, either");
    }

    #[test]
    fn everything_it_asks_for_is_in_sight() {
        let (l, whole) = details("Bash", &json!({"description": "List", "command": "ls\u{202e}\u{200b}\r\nrm x", "dangerouslyDisableSandbox": true}));
        let l: Vec<&str> = l.iter().map(|l| l.1.as_str()).collect();
        assert!(whole);
        assert_eq!(l[..2], ["ls\\u{202e}\\u{200b}\\r", "rm x"]);
        assert!(l.contains(&"dangerouslyDisableSandbox: true") && l.contains(&"List"), "{l:?}");
        let (l, _) = details("Edit", &json!({"file_path": "/a.rs", "old_string": "one", "new_string": "two\nthree"}));
        assert_eq!(l[0], (Kind::Plain, "/a.rs".into()));
        for x in [(Kind::Removed, "one"), (Kind::Added, "two"), (Kind::Added, "three")] {
            assert!(l.contains(&(x.0, x.1.to_string())), "{l:?}");
        }
    }

    #[test]
    fn names_of_tools() {
        assert_eq!((tool_name("mcp__github__open_issue").as_str(), tool_name("Bash").as_str()), ("github: open_issue", "Bash"));
        assert_eq!(about("apply_patch", &json!({"command": "*** Begin Patch\n*** Update File: src/a.rs\n@@"})), "Update File: src/a.rs");
    }

    #[test]
    fn always_is_only_this_command_in_this_folder() {
        let (mut a, t) = (Agents::default(), Instant::now());
        let (h, rx) = question(1, "Bash", json!({"command": "npm test", "description": "Test"}));
        a.hear(t, h);
        assert_eq!(a.answer_always(t + SURE, 1), None, "nobody has seen it");
        a.shown(t, 1, true);
        let kept = a.answer_always(t + SURE, 1).unwrap();
        assert_eq!((rx.try_recv(), kept.folder.as_str(), kept.command.as_str()), (Ok(Verdict::Allow), "/home/me/garden", "npm test"));
        let mut asks = |id, input: Value, f: &dyn Fn(&mut Heard)| {
            let (mut h, rx) = question(id, "Bash", input);
            f(&mut h);
            let news = a.hear(t, h);
            assert_eq!(news.is_none(), rx.try_recv() == Ok(Verdict::Allow));
            news.is_some()
        };
        assert!(!asks(2, json!({"command": "npm test", "description": "Again", "timeout": 5}), &|_| {}));
        for (i, other) in ["npm test ", "npm test && rm x", "npm\u{a0}test", "npm tes\u{200b}t", "NPM test"].iter().enumerate() {
            assert!(asks(10 + i as u64, json!({"command": other}), &|_| {}), "{other:?}");
        }
        assert!(asks(3, json!({"command": "npm test", "dangerouslyDisableSandbox": true}), &|_| {}));
        assert!(asks(4, json!({"command": "npm test"}), &|h| h.folder += "/x"));
        assert!(asks(5, json!({"command": "npm test"}), &|h| (h.tool, h.session) = (Tool::Codex, "codex:1".into())));
    }

    #[test]
    fn only_a_command_can_be_allowed_for_good() {
        assert_eq!(only_command("Bash", &json!({"command": "ls", "description": "x"})).as_deref(), Some("ls"));
        for (name, input) in [("Edit", json!({"command": "ls"})), ("Bash", json!({"command": "ls", "run_in_background": true})), ("Bash", json!({"command": " "})), ("Bash", json!({"command": "a", "cmd": "b"})), ("Bash", json!({"command": ["ls"]}))] {
            assert_eq!(only_command(name, &input), None, "{name} {input}");
        }
        let (mut h, _rx) = question(1, "Bash", json!({"command": "ls"}));
        h.folder.clear();
        let mut a = Agents::default();
        a.hear(Instant::now(), h);
        assert_eq!(a.asks[0].always, None, "nobody knows where");
    }

    #[test]
    fn sees_what_has_changed() {
        let row = |c: &Change| c.lines.iter().map(|(k, n, l)| (*k, *n, l.clone())).collect::<Vec<_>>();
        let edit = json!({"file_path": "C:\\my\\a.rs", "old_string": "one\ntwo\nend", "new_string": "one\n2\n3\nend"});
        let c = change("Edit", &edit, &Value::Null).unwrap();
        assert_eq!(c.file, "a.rs");
        assert_eq!(row(&c), [(Kind::Plain, None, "one".into()), (Kind::Removed, None, "two".into()), (Kind::Added, None, "2".into()), (Kind::Added, None, "3".into()), (Kind::Plain, None, "end".into())]);
        let done = json!({"structuredPatch": [{"oldStart": 7, "newStart": 7, "lines": [" x", " y", " z", "-two", "+2", " end"]}]});
        let c = change("Edit", &edit, &done).unwrap();
        assert_eq!(row(&c), [(Kind::Plain, Some(8), "y".into()), (Kind::Plain, Some(9), "z".into()), (Kind::Removed, Some(10), "two".into()), (Kind::Added, Some(10), "2".into()), (Kind::Plain, Some(11), "end".into())]);
        let c = change("Write", &json!({"file_path": "/a/new.py", "content": "x\n".repeat(99)}), &Value::Null).unwrap();
        assert_eq!((c.lines.len(), c.lines[1].1), (KEPT.0, Some(2)));
        let patch = json!({"command": "*** Begin Patch\n*** Update File: src/a.rs\n@@\n fn a\n-old\n+new\n*** Add File: b\n+other\n*** End Patch"});
        let c = change("apply_patch", &patch, &Value::Null).unwrap();
        assert_eq!((c.file.as_str(), c.lines.len()), ("a.rs", 3));
        for odd in [json!({}), json!({"file_path": 5}), json!({"file_path": "a", "edits": 3}), json!({"command": "é"}), json!({"command": "*** Update File: a\né"})] {
            for name in ["Edit", "apply_patch", "Bash"] {
                let _ = change(name, &odd, &json!({"structuredPatch": [{"lines": ["é", 3]}]}));
            }
        }
    }

    #[test]
    fn knows_how_far_it_is() {
        let (mut a, t) = (Agents::default(), Instant::now());
        a.hear(t, heard("UserPromptSubmit", json!({"prompt": "Go"})));
        for (id, name) in [("1", "Read"), ("2", "Edit"), ("3", "TodoWrite")] {
            a.hear(t, heard("PreToolUse", json!({"tool_use_id": id, "tool_name": name, "tool_input": {"file_path": "/a.rs", "old_string": "a", "new_string": "b"}})));
        }
        let s = a.working().unwrap();
        assert_eq!((s.been, s.at, s.command().is_none()), ([true, true, false], Some(Does::Changes), true));
        a.hear(t, heard("PreToolUse", json!({"tool_use_id": "4", "tool_name": "Bash", "tool_input": {"command": "make"}})));
        let s = a.working().unwrap();
        assert_eq!((s.at, s.command().unwrap().about.as_str(), s.change.as_ref().unwrap().file.as_str()), (Some(Does::Runs), "make", "a.rs"));
        a.hear(t + LONG, heard("Stop", json!({})));
        assert_eq!((a.working().is_none(), a.sessions[0].time(t + LONG * 5)), (true, LONG));
        a.hear(t, heard("UserPromptSubmit", json!({"prompt": "More"})));
        assert_eq!((a.sessions[0].been, a.sessions[0].change.is_none()), ([false; 3], true));
    }

    #[test]
    fn one_that_was_stopped_does_not_work_for_ever() {
        let (mut a, t) = (Agents::default(), Instant::now());
        a.hear(t, heard("UserPromptSubmit", json!({"prompt": "Go"})));
        assert!(!a.tidy(t + QUIET.0 / 2) && a.working().is_some());
        a.hear(t, heard("PreToolUse", json!({"tool_use_id": "1", "tool_name": "Bash", "tool_input": {"command": "make"}})));
        assert!(!a.tidy(t + QUIET.0) && a.working().is_some(), "a long command");
        assert!(a.tidy(t + QUIET.1) && a.working().is_none());
        for e in ["Interrupt", "StopFailure"] {
            a.hear(t, heard("UserPromptSubmit", json!({"prompt": "Go"})));
            a.hear(t, heard(e, json!({})));
            assert!(a.working().is_none(), "{e}");
        }
    }
}
