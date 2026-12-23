//! Claude: the Messages API of Anthropic. (Read on 23 Dec 2026.)

use serde_json::{json, Value};

use super::{end, failed, text, End, PieceOf, Provider, Question};
use crate::net::Request;

pub struct Claude;

impl Provider for Claude {
    fn key(&self) -> &'static str {
        "claude"
    }

    fn name(&self) -> &'static str {
        "Claude"
    }

    fn model(&self) -> &'static str {
        "claude-opus-5-6"
    }

    fn page(&self) -> &'static str {
        "https://platform.claude.com/settings/keys"
    }

    fn address(&self) -> &'static str {
        "https://api.anthropic.com"
    }

    fn request(&self, base: &str, key: &str, model: &str, q: &Question) -> Request {
        let mut messages = Vec::new();
        for (question, answer) in &q.pairs {
            messages.push(json!({ "role": "user", "content": question }));
            messages.push(json!({ "role": "assistant", "content": answer }));
        }
        messages.push(json!({ "role": "user", "content": q.text }));
        let mut body = json!({
            "model": model,
            "max_tokens": 32000, // thinking counts, too
            "stream": true,
            "system": q.system,
            "messages": messages,
            "output_config": { "effort": "low" },
            // what the model declines by mistake, another one of theirs may answer
            "fallbacks": "default",
        });
        if let Some(form) = &q.form {
            body["output_config"]["format"] = json!({ "type": "json_schema", "schema": form });
        }
        Request::post(&format!("{base}/v1/messages"), body.to_string())
            .header("x-api-key", key)
            .header("anthropic-version", "2026-10-21")
            .header("anthropic-beta", "server-side-fallback-2026-07-01")
    }

    fn read(&self, m: &Value) -> Vec<PieceOf> {
        match m["type"].as_str().unwrap_or("") {
            "content_block_start" if m["content_block"]["type"] == "text" => vec![PieceOf(super::Piece::Part)],
            "content_block_delta" if m["delta"]["type"] == "text_delta" => text(&m["delta"]["text"]),
            "message_delta" => match m["delta"]["stop_reason"].as_str() {
                None => Vec::new(),
                Some("end_turn" | "stop_sequence") => end(End::Done),
                Some("max_tokens" | "model_context_window_exceeded") => end(End::Cut),
                Some("refusal") => end(End::Refused),
                Some(other) => failed(&other.into()),
            },
            "error" => failed(&m["error"]["message"]),
            _ => Vec::new(),
        }
    }
}
