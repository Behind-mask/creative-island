//! Questions to a language model of the user's choice, with the user's own key. Each service has
//! a file here that knows how its requests and answers look; the rest is shared. A question goes
//! out only when someone presses Enter or a button, with the date and the last few answers.

mod claude;
mod gemini;
mod openai;
mod openrouter;

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Value};

use crate::i18n::{t, tf};
use crate::model::{AppEvent, Tx};
use crate::net::Request;

/// Earlier questions with their answers that go along.
const PAIRS: usize = 6;
/// No sign of life for this long: given up. (They may think for a while before they write.)
const SILENCE: Duration = Duration::from_secs(120);
const LONGEST: usize = 200_000; // bytes of an answer

/// What a question consists of.
pub struct Question {
    /// Who is to answer how, and what day it is.
    pub system: String,
    pub pairs: Vec<(String, String)>,
    pub text: String,
    /// The answer has to be JSON of this form.
    pub form: Option<Value>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum End {
    Done,
    /// The answer is as long as it may get.
    Cut,
    Refused,
    /// Why; may be empty.
    Failed(String),
}

#[derive(Clone, Debug, PartialEq)]
enum Piece {
    Text(String),
    /// A new part begins. An answer in a form is only what the last part holds.
    Part,
    End(End),
}

/// A service that answers questions.
pub trait Provider: Sync {
    /// Its name in the settings and in the key store.
    fn key(&self) -> &'static str;
    fn name(&self) -> &'static str;
    /// The model it uses when the settings name none.
    fn model(&self) -> &'static str;
    /// Where to get a key.
    fn page(&self) -> &'static str;
    fn address(&self) -> &'static str;
    fn request(&self, base: &str, key: &str, model: &str, q: &Question) -> Request;
    /// One message of the answer as it streams in.
    fn read(&self, message: &Value) -> Vec<PieceOf>;
}

/// (its inside is this module's business)
pub struct PieceOf(Piece);

fn text(v: &Value) -> Vec<PieceOf> {
    v.as_str().filter(|s| !s.is_empty()).map(|s| PieceOf(Piece::Text(s.into()))).into_iter().collect()
}

fn end(e: End) -> Vec<PieceOf> {
    vec![PieceOf(Piece::End(e))]
}

fn failed(message: &Value) -> Vec<PieceOf> {
    end(End::Failed(message.as_str().unwrap_or("").into()))
}

pub const ALL: [&dyn Provider; 4] = [&gemini::Gemini, &openai::OpenAi, &claude::Claude, &openrouter::OpenRouter];

pub fn provider(key: &str) -> &'static dyn Provider {
    ALL.into_iter().find(|p| p.key() == key).unwrap_or(ALL[0])
}

// -- asking -------------------------------------------------------------------

/// Ask and hand on the text as it comes; `more` returns false to stop.
fn run(p: &dyn Provider, base: &str, key: &str, model: &str, q: &Question, mut more: impl FnMut(&str) -> bool) -> (String, End) {
    let (mut all, mut over) = (String::new(), None);
    let request = p.request(base, key, model, q).header("Content-Type", "application/json").timeout(SILENCE);
    let r = request.send_streaming(|line| {
        // (lines without "data:" are names of events and signs of life)
        let Some(data) = line.strip_prefix("data:").map(str::trim) else { return more("") };
        let Ok(v) = serde_json::from_str::<Value>(data) else { return true };
        for piece in p.read(&v) {
            match piece.0 {
                Piece::Text(s) => {
                    if all.len() + s.len() > LONGEST {
                        over = Some(End::Cut);
                        return false;
                    }
                    all.push_str(&s);
                    if !more(&s) {
                        return false;
                    }
                }
                Piece::Part if q.form.is_some() => all.clear(),
                Piece::Part => {}
                Piece::End(e) => {
                    over = Some(e);
                    return false;
                }
            }
        }
        true
    });
    let end = match r {
        Err(e) => End::Failed(e),
        Ok(r) if !r.ok() => End::Failed(refusal(r.status, &r.body)),
        Ok(_) => over.unwrap_or_else(|| End::Failed(t("ask.broke_off").into())),
    };
    let end = match end {
        // some services repeat a part of the key in their messages
        End::Failed(e) if !key.is_empty() => End::Failed(without_key(&e, key)),
        e => e,
    };
    (all, end)
}

/// What an answer that is none says.
fn refusal(status: u16, body: &[u8]) -> String {
    match status {
        401 | 403 => return t("ask.bad_key").into(),
        402 => return t("ask.no_credit").into(),
        429 => return t("ask.too_many").into(),
        _ => {}
    }
    let v: Value = serde_json::from_slice(body).unwrap_or_default();
    let v = if v.is_array() { &v[0] } else { &v };
    let what = v["error"]["message"].as_str().unwrap_or("").trim();
    let said = tf("net.status", &[("status", &status.to_string())]);
    if what.is_empty() { said } else { format!("{said}: {}", what.chars().take(300).collect::<String>()) }
}

fn without_key(s: &str, key: &str) -> String {
    let s = s.replace(key, "…");
    // "sk-ab*****yz" gives away both ends
    s.split(' ').map(|w| if w.contains("***") { "…" } else { w }).collect::<Vec<_>>().join(" ")
}

// -- a conversation -----------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Wish {
    Answer,
    Translate,
    Summarize,
    Tidy,
    /// Make a task or an event of it.
    Plan,
}

#[derive(Clone, Debug, PartialEq)]
pub enum State {
    Empty,
    Busy,
    Over(End),
}

/// Something to keep, if the user wants.
#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    pub event: bool,
    pub title: String,
    /// Unix seconds.
    pub start: Option<f64>,
    pub end: Option<f64>,
}

/// A question on its way, for a thread of its own.
pub struct Job {
    run: u64,
    provider: &'static dyn Provider,
    model: String,
    question: Question,
    stop: Arc<AtomicBool>,
}

#[derive(Debug)]
pub struct Reply {
    run: u64,
    what: News,
}

#[derive(Debug)]
enum News {
    Text(String),
    End(String, End),
}

pub struct Talk {
    pub provider: &'static dyn Provider,
    /// Another model than the usual one.
    pub model: String,
    /// The question the answer below is for.
    pub question: String,
    pub answer: String,
    pub state: State,
    pub plan: Option<Plan>,
    pub planned: bool, // it is saved
    wish: Wish,
    pairs: VecDeque<(String, String)>,
    run: u64,
    stop: Arc<AtomicBool>,
    pub job: Option<Job>,
}

impl Default for Talk {
    fn default() -> Self {
        Talk {
            provider: ALL[0], model: String::new(), question: String::new(), answer: String::new(), state: State::Empty, plan: None, planned: false,
            wish: Wish::Answer, pairs: VecDeque::new(), run: 0, stop: Arc::default(), job: None,
        }
    }
}

fn system(time: f64, wish: Wish) -> String {
    let now = crate::days::local(time).map(|d| d.format("%A, %-d %B %Y, %H:%M (UTC%:z)").to_string()).unwrap_or_default();
    let language = crate::i18n::current().english();
    let task = match wish {
        Wish::Answer => "Answer the user's question in the language it is written in. Your answer appears in a small panel: \
            keep it short and complete, in plain text without Markdown.".into(),
        Wish::Translate => format!("Translate the user's text into {language}; if it is in {language} already, into English. \
            Write only the translation, in plain text."),
        Wish::Summarize => "Summarize the user's text in at most three short sentences, in the language it is written in. \
            Write only the summary, in plain text.".into(),
        Wish::Tidy => "Correct spelling, grammar and punctuation of the user's text and make it read well, in the language it is \
            written in. Keep its meaning, tone and form. Write only the corrected text.".into(),
        Wish::Plan => "Find the one thing in the user's message to put in a calendar (kind \"event\": it takes place at a time) or on a \
            to-do list (kind \"task\"). Use a short title in the language of the message. Work out dates such as \"tomorrow\" from \
            the current one. Leave out times that are not given or implied; for a task, \"end\" is when it is due. When there is \
            nothing of the kind, the kind is \"none\".".into(),
    };
    format!("You are Ask, a helper in a desktop app. It is {now} where the user is.\n{task}")
}

/// The form of a suggestion.
fn plan_form() -> Value {
    let time = |what: &str| json!({ "type": ["string", "null"], "description": format!("{what}, local time, as 2026-12-31T18:30, or null") });
    json!({
        "type": "object",
        "properties": {
            "kind": { "type": "string", "enum": ["event", "task", "none"] },
            "title": { "type": "string" },
            "start": time("When it starts"),
            "end": time("When it ends or is due"),
        },
        "required": ["kind", "title", "start", "end"],
        "additionalProperties": false,
    })
}

/// None: it is no suggestion.
fn read_plan(text: &str) -> Option<Plan> {
    let v: Value = serde_json::from_str(text.trim()).ok()?;
    let event = match v["kind"].as_str()? {
        "event" => true,
        "task" => false,
        _ => return None,
    };
    let time = |k: &str| {
        let s = v[k].as_str()?;
        let d = ["%Y-%m-%dT%H:%M", "%Y-%m-%dT%H:%M:%S"].iter().find_map(|f| chrono::NaiveDateTime::parse_from_str(s, f).ok())?;
        use chrono::Timelike;
        Some(crate::days::at(d.date(), d.hour() * 60 + d.minute()))
    };
    let title: String = v["title"].as_str()?.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(200).collect();
    let (start, end) = (time("start"), time("end"));
    // an event without a time can only be a task
    let event = event && start.is_some();
    (!title.is_empty()).then(|| Plan { event, title, start, end: end.filter(|e| start.is_none_or(|s| *e > s || !event)) })
}

impl Talk {
    pub fn busy(&self) -> bool {
        self.state == State::Busy
    }

    /// Put a question. The app starts the job.
    pub fn ask(&mut self, text: &str, wish: Wish, time: f64) {
        self.halt();
        let text = text.trim();
        if text.is_empty() {
            return;
        }
        self.run += 1;
        self.wish = wish;
        (self.plan, self.planned) = (None, false);
        if wish != Wish::Plan || self.question != text {
            (self.question, self.answer) = (text.into(), String::new());
        }
        self.state = State::Busy;
        self.stop = Arc::new(AtomicBool::new(false));
        let mut text = text.to_string();
        if wish == Wish::Plan && !self.answer.is_empty() {
            text = format!("{text}\n\n{}", self.answer);
        }
        self.job = Some(Job {
            run: self.run,
            provider: self.provider,
            model: if self.model.trim().is_empty() { self.provider.model().into() } else { self.model.trim().into() },
            question: Question {
                system: system(time, wish),
                pairs: if wish == Wish::Answer { self.pairs.iter().cloned().collect() } else { Vec::new() },
                text,
                form: (wish == Wish::Plan).then(plan_form),
            },
            stop: self.stop.clone(),
        });
    }

    /// Something this app has worked out itself. It does not go to a service later.
    pub fn answered(&mut self, question: &str, answer: Result<String, String>) {
        self.halt();
        self.run += 1;
        (self.plan, self.planned, self.wish) = (None, false, Wish::Answer);
        self.question = question.trim().into();
        (self.answer, self.state) = match answer {
            Ok(a) => (a, State::Over(End::Done)),
            Err(e) => (String::new(), State::Over(End::Failed(e))),
        };
    }

    /// Stop the answer that is coming. What is there stays.
    pub fn halt(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        self.job = None;
        if self.busy() {
            self.run += 1; // (what still comes is not wanted)
            self.state = if self.answer.is_empty() { State::Empty } else { State::Over(End::Done) };
        }
    }

    /// Forget all of it.
    pub fn clear(&mut self) {
        self.halt();
        self.pairs.clear();
        (self.question, self.answer, self.state, self.plan) = (String::new(), String::new(), State::Empty, None);
    }

    /// Another service must not get what the one before was told.
    pub fn choose(&mut self, provider: &'static dyn Provider, model: String) {
        if provider.key() != self.provider.key() {
            self.clear();
        }
        (self.provider, self.model) = (provider, model);
    }

    /// Returns whether there is something new to show.
    pub fn take(&mut self, r: Reply) -> bool {
        if r.run != self.run || !self.busy() {
            return false;
        }
        match r.what {
            News::Text(s) if self.wish != Wish::Plan => self.answer.push_str(&s),
            News::Text(_) => return false,
            News::End(all, end) => {
                if self.wish == Wish::Plan {
                    self.state = State::Over(match end {
                        // only a whole answer is one to read
                        End::Done => {
                            self.plan = read_plan(&all);
                            if self.plan.is_some() { End::Done } else { End::Failed(t("ask.no_plan").into()) }
                        }
                        End::Cut => End::Failed(t("ask.no_plan").into()),
                        e => e,
                    });
                    return true;
                }
                self.answer = all.trim().into();
                if end == End::Refused {
                    self.answer.clear(); // half of it means nothing
                }
                if matches!(end, End::Done | End::Cut) && self.wish == Wish::Answer && !self.answer.is_empty() {
                    self.pairs.push_back((self.question.clone(), self.answer.clone()));
                    if self.pairs.len() > PAIRS {
                        self.pairs.pop_front();
                    }
                }
                self.state = State::Over(end);
            }
        }
        true
    }
}

impl Drop for Talk {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

pub fn start(job: Job, tx: Tx) {
    let _ = std::thread::Builder::new().name("ask".into()).spawn(move || {
        let tell = |what| tx.send_event(AppEvent::Ask(Reply { run: job.run, what })).is_ok();
        let p = job.provider;
        let (all, end) = match crate::secrets::get(p.key()) {
            Err(e) => (String::new(), End::Failed(e)),
            Ok(None) => (String::new(), End::Failed(tf("ask.no_key", &[("name", p.name())]))),
            Ok(Some(key)) => run(p, p.address(), key.trim(), &job.model, &job.question, |s| {
                !job.stop.load(Ordering::Relaxed) && (s.is_empty() || tell(News::Text(s.into())))
            }),
        };
        tell(News::End(all, end));
    });
}

/// Whether there is a key for a service, or why nobody knows.
pub type Kept = Result<bool, String>;

/// Look for the key, or change it first: Some("") removes it. `AppEvent::AskKey` tells how it went.
pub fn keep_key(p: &'static dyn Provider, new: Option<String>, tx: Tx) {
    let _ = std::thread::Builder::new().name("key".into()).spawn(move || {
        let done = match new.as_deref() {
            Some("") => crate::secrets::remove(p.key()),
            Some(k) => crate::secrets::set(p.key(), k),
            None => Ok(()),
        };
        let kept: Kept = done.and_then(|_| crate::secrets::get(p.key())).map(|k| k.is_some());
        let _ = tx.send_event(AppEvent::AskKey(p.key(), kept));
    });
}

/// A key as it was copied. None: this is something else.
pub fn looks_like_key(s: &str) -> Option<String> {
    let s = s.trim();
    let good = (16..=512).contains(&s.len()) && s.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c));
    good.then(|| s.into())
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::net::tests::{reply, server};

    fn question(form: bool) -> Question {
        Question {
            system: "It is Wednesday.".into(), pairs: vec![("Q1".into(), "A1".into())], text: "Say \"hi\"".into(), form: form.then(plan_form),
        }
    }

    /// Ask `p`, which answers with these lines; returns the request, what came and how it ended.
    fn ask(p: &dyn Provider, lines: &str, form: bool) -> (String, String, End) {
        let lines = lines.to_string();
        let (url, got) = server(move |_, s| {
            use std::io::Write;
            let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n{lines}");
        });
        let mut seen = String::new();
        let (all, end) = run(p, &url, "sk-secret-key", "some-model", &question(form), |s| { seen.push_str(s); true });
        if !form {
            assert_eq!(all, seen);
        }
        (got.recv().unwrap(), all, end)
    }

    fn body(request: &str) -> Value {
        serde_json::from_str(request.split_once("\r\n\r\n").unwrap().1).unwrap()
    }

    #[test]
    fn claude() {
        let ok = "event: message_start\ndata: {\"type\":\"message_start\",\"message\":{}}\n\nevent: ping\ndata: {\"type\":\"ping\"}\n\n\
            data: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"thinking\"}}\n\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"thinking_delta\",\"thinking\":\"hm\"}}\n\n\
            data: {\"type\":\"content_block_start\",\"index\":1,\"content_block\":{\"type\":\"text\",\"text\":\"\"}}\n\n\
            data: {\"type\":\"content_block_delta\",\"index\":1,\"delta\":{\"type\":\"text_delta\",\"text\":\"Hi \"}}\n\ndata: {\"type\":\"content_block_delta\",\"index\":1,\"delta\":{\"type\":\"text_delta\",\"text\":\"there\"}}\n\n";
        let stop = |r: &str| format!("{ok}data: {{\"type\":\"message_delta\",\"delta\":{{\"stop_reason\":\"{r}\"}}}}\n\ndata: {{\"type\":\"message_stop\"}}\n\n");
        let (request, text, end) = ask(&claude::Claude, &stop("end_turn"), false);
        assert_eq!((text.as_str(), end), ("Hi there", End::Done));
        assert!(request.starts_with("POST /v1/messages ") && request.contains("x-api-key: sk-secret-key\r\n") && request.contains("anthropic-version: 2026-10-21\r\n"), "{request}");
        let b = body(&request);
        assert_eq!((b["model"].as_str(), b["stream"].as_bool(), b["system"].as_str()), (Some("some-model"), Some(true), Some("It is Wednesday.")));
        assert_eq!(b["messages"], json!([{"role":"user","content":"Q1"},{"role":"assistant","content":"A1"},{"role":"user","content":"Say \"hi\""}]));
        assert!(b.get("temperature").is_none() && b.get("thinking").is_none());
        for (r, e) in [("max_tokens", End::Cut), ("refusal", End::Refused)] {
            assert_eq!(ask(&claude::Claude, &stop(r), false).2, e);
        }
        assert!(matches!(ask(&claude::Claude, &stop("schema_enforcement_failed"), true).2, End::Failed(_)));
        assert!(matches!(ask(&claude::Claude, ok, false).2, End::Failed(_)), "it broke off");
        let bad = "event: error\ndata: {\"type\":\"error\",\"error\":{\"type\":\"overloaded_error\",\"message\":\"Overloaded\"}}\n\n";
        assert_eq!(ask(&claude::Claude, bad, false).2, End::Failed("Overloaded".into()));
        // in a form, only the last part counts
        let two = ok.replace("there\"}}\n\n", "there\"}}\n\ndata: {\"type\":\"content_block_start\",\"index\":2,\"content_block\":{\"type\":\"text\",\"text\":\"\"}}\n\ndata: {\"type\":\"content_block_delta\",\"index\":2,\"delta\":{\"type\":\"text_delta\",\"text\":\"{}\"}}\n\ndata: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"}}\n\n");
        let (request, text, end) = ask(&claude::Claude, &two, true);
        assert_eq!((text.as_str(), end), ("{}", End::Done));
        assert_eq!(body(&request)["output_config"]["format"]["type"], "json_schema");
    }

    #[test]
    fn openai() {
        let ok = "event: response.created\ndata: {\"type\":\"response.created\"}\n\ndata: {\"type\":\"response.output_text.delta\",\"delta\":\"Hi\"}\n\n";
        let (request, text, end) = ask(&openai::OpenAi, &format!("{ok}data: {{\"type\":\"response.completed\",\"response\":{{}}}}\n\n"), false);
        assert_eq!((text.as_str(), end), ("Hi", End::Done));
        assert!(request.starts_with("POST /v1/responses ") && request.contains("Authorization: Bearer sk-secret-key\r\n"));
        let b = body(&request);
        assert_eq!((b["store"].as_bool(), b["instructions"].as_str()), (Some(false), Some("It is Wednesday.")));
        assert_eq!(b["input"][1], json!({"role":"assistant","content":"A1"}));
        for (last, want) in [
            ("{\"type\":\"response.incomplete\",\"response\":{\"incomplete_details\":{\"reason\":\"max_output_tokens\"}}}", End::Cut),
            ("{\"type\":\"response.incomplete\",\"response\":{\"incomplete_details\":{\"reason\":\"content_filter\"}}}", End::Refused),
            ("{\"type\":\"response.refusal.delta\",\"delta\":\"No\"}", End::Refused),
            ("{\"type\":\"response.failed\",\"response\":{\"error\":{\"message\":\"Broken\"}}}", End::Failed("Broken".into())),
            ("{\"type\":\"error\",\"code\":\"x\",\"message\":\"Bad\"}", End::Failed("Bad".into())),
        ] {
            assert_eq!(ask(&openai::OpenAi, &format!("{ok}data: {last}\n\n"), false).2, want);
        }
        let b = body(&ask(&openai::OpenAi, ok, true).0);
        assert_eq!((b["text"]["format"]["type"].as_str(), b["text"]["format"]["strict"].as_bool()), (Some("json_schema"), Some(true)));
    }

    #[test]
    fn gemini() {
        let ok = "event: interaction.created\ndata: {\"event_type\":\"interaction.created\"}\n\ndata: {\"event_type\":\"step.start\",\"index\":0}\n\n\
            data: {\"event_type\":\"step.delta\",\"delta\":{\"type\":\"thought_summary\",\"text\":\"hm\"}}\n\ndata: {\"event_type\":\"step.delta\",\"delta\":{\"type\":\"text\",\"text\":\"Hi\"}}\n\n";
        let done = |s: &str| format!("{ok}data: {{\"event_type\":\"interaction.completed\",\"interaction\":{{\"status\":\"{s}\"}}}}\n\n");
        let (request, text, end) = ask(&gemini::Gemini, &done("completed"), false);
        assert_eq!((text.as_str(), end), ("Hi", End::Done));
        assert!(request.starts_with("POST /v1beta/interactions ") && request.contains("x-goog-api-key: sk-secret-key\r\n"));
        let b = body(&request);
        assert_eq!((b["store"].as_bool(), b["input"][1]["type"].as_str(), b["input"][1]["content"][0]["text"].as_str()), (Some(false), Some("model_output"), Some("A1")));
        assert_eq!(ask(&gemini::Gemini, &done("incomplete"), false).2, End::Cut);
        assert!(matches!(ask(&gemini::Gemini, &done("failed"), false).2, End::Failed(_)));
        let bad = "data: {\"event_type\":\"error\",\"error\":{\"code\":\"x\",\"message\":\"Bad\"}}\n\n";
        assert_eq!(ask(&gemini::Gemini, bad, false).2, End::Failed("Bad".into()));
        assert_eq!(body(&ask(&gemini::Gemini, ok, true).0)["response_format"]["mime_type"], "application/json");
    }

    #[test]
    fn openrouter() {
        let ok = ": OPENROUTER PROCESSING\n\ndata: {\"choices\":[{\"delta\":{\"role\":\"assistant\",\"content\":\"\"}}]}\n\ndata: {\"choices\":[{\"delta\":{\"content\":\"Hi\"},\"finish_reason\":null}]}\n\n";
        let done = |r: &str| format!("{ok}data: {{\"choices\":[{{\"delta\":{{\"content\":\"!\"}},\"finish_reason\":\"{r}\"}}]}}\n\ndata: {{\"choices\":[],\"usage\":{{}}}}\n\ndata: [DONE]\n\n");
        let (request, text, end) = ask(&openrouter::OpenRouter, &done("stop"), false);
        assert_eq!((text.as_str(), end), ("Hi!", End::Done));
        let small = request.to_lowercase();
        assert!(request.starts_with("POST /api/v1/chat/completions ") && !small.contains("referer") && !small.contains("x-title"));
        assert_eq!(body(&request)["messages"][0], json!({"role":"system","content":"It is Wednesday."}));
        assert_eq!((ask(&openrouter::OpenRouter, &done("length"), false).2, ask(&openrouter::OpenRouter, &done("content_filter"), false).2), (End::Cut, End::Refused));
        let bad = format!("{ok}data: {{\"error\":{{\"code\":502,\"message\":\"Gone\"}},\"choices\":[{{\"delta\":{{\"content\":\"\"}},\"finish_reason\":\"error\"}}]}}\n\n");
        assert_eq!(ask(&openrouter::OpenRouter, &bad, false).2, End::Failed("Gone".into()));
        let b = body(&ask(&openrouter::OpenRouter, ok, true).0);
        assert_eq!((b["response_format"]["type"].as_str(), b["provider"]["require_parameters"].as_bool()), (Some("json_schema"), Some(true)));
    }

    #[test]
    fn errors_say_what_to_do_and_never_the_key() {
        for (status, body, want) in [
            ("401 Unauthorized", "{\"error\":{\"message\":\"Incorrect API key provided: sk-secret-key\"}}", t("ask.bad_key")),
            ("429 Too Many Requests", "{}", t("ask.too_many")), ("402 Payment Required", "", t("ask.no_credit")),
            ("400 Bad Request", "{\"error\":{\"message\":\"bad sk-secret-key or sk-s***key\"}}", "the server answered 400: bad … or …"),
            ("500 Oops", "<html>", "the server answered 500"), ("404 Not Found", "[{\"error\":{\"message\":\"no such model\"}}]", "the server answered 404: no such model"),
        ] {
            for p in ALL {
                let (url, _g) = server(move |_, s| reply(s, status, body));
                let (all, end) = run(p, &url, "sk-secret-key", "m", &question(false), |_| true);
                assert_eq!((all.as_str(), end), ("", End::Failed(want.into())), "{} {status}", p.name());
            }
        }
    }

    #[test]
    fn stops_when_asked_to() {
        let (url, _g) = server(|_, s| {
            use std::io::Write;
            let _ = write!(s, "HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n");
            while write!(s, "data: {{\"type\":\"response.output_text.delta\",\"delta\":\"x\"}}\n\n").is_ok() {
                std::thread::sleep(Duration::from_millis(5));
            }
        });
        let mut n = 0;
        let (all, _) = run(&openai::OpenAi, &url, "k", "m", &question(false), |_| { n += 1; n < 4 });
        assert!(all.len() <= 4, "{all}");
    }

    pub fn answer(k: &mut Talk, text: &str) {
        let run = k.run;
        k.job = None;
        assert!(k.take(Reply { run, what: News::End(text.into(), End::Done) }));
    }

    pub fn stream(k: &mut Talk, text: &str) {
        let run = k.run;
        assert!(k.take(Reply { run, what: News::Text(text.into()) }));
    }

    #[test]
    fn a_conversation() {
        let mut k = Talk::default();
        k.ask("  ", Wish::Answer, 0.0);
        assert!(k.job.is_none());
        for i in 0..8 {
            k.ask(&format!("Q{i}"), Wish::Answer, 1_790_000_000.0);
            let q = &k.job.as_ref().unwrap().question;
            assert_eq!(q.pairs.len(), i.min(PAIRS));
            assert!(q.system.contains("September 2026"), "{}", q.system);
            answer(&mut k, &format!(" A{i}\n"));
        }
        assert_eq!((k.pairs[0].0.as_str(), k.pairs[5].1.as_str()), ("Q2", "A7"));
        // a stopped answer keeps what is there; late words are not wanted
        k.ask("long", Wish::Answer, 0.0);
        let old = k.run;
        stream(&mut k, "half");
        k.halt();
        assert!(!k.take(Reply { run: old, what: News::Text("late".into()) }));
        assert_eq!((k.answer.as_str(), &k.state, k.pairs.len()), ("half", &State::Over(End::Done), PAIRS));
        // a text to translate goes alone, and nothing of it later
        k.ask("Hola", Wish::Translate, 0.0);
        assert!(k.job.as_ref().unwrap().question.pairs.is_empty());
        answer(&mut k, "Hello");
        assert_eq!(k.pairs[5].1, "A7");
        k.answered("2+2=", Ok("4".into()));
        assert_eq!((k.answer.as_str(), k.pairs.len(), k.job.is_none()), ("4", PAIRS, true));
        k.choose(provider("claude"), String::new());
        assert!(k.pairs.is_empty() && k.answer.is_empty(), "another service starts anew");
    }

    #[test]
    fn suggestions() {
        let mut k = Talk::default();
        k.ask("Dinner with Ana tomorrow at 7", Wish::Plan, 1_790_000_000.0);
        assert!(k.job.as_ref().unwrap().question.form.is_some());
        answer(&mut k, r#"{"kind":"event","title":"Dinner with Ana","start":"2026-12-24T19:00","end":null}"#);
        let p = k.plan.clone().unwrap();
        assert_eq!((p.event, p.title.as_str(), crate::pages::clock_time(p.start.unwrap()).as_str(), p.end), (true, "Dinner with Ana", "19:00", None));
        for (s, event) in [
            (r#"{"kind":"event","title":"x","start":null,"end":null}"#, Some(false)), (r#"{"kind":"task","title":"x","start":"nonsense","end":"2026-12-24T19:00:00"}"#, Some(false)),
            (r#"{"kind":"none","title":"","start":null,"end":null}"#, None), (r#"{"kind":"task","title":" ","start":null,"end":null}"#, None), ("{\"kind\":\"ta", None), ("[]", None),
        ] {
            assert_eq!(read_plan(s).map(|p| p.event), event, "{s}");
        }
    }

    #[test]
    fn keys() {
        assert_eq!(looks_like_key(" ab-cd_12345678901234567890\n").as_deref(), Some("ab-cd_12345678901234567890"));
        assert!(["short", "two words that are long enough", "https://example.com/some/long/address", ""].iter().all(|s| looks_like_key(s).is_none()));
    }
}
