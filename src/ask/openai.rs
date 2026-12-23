//! OpenAI: the Responses API. (Read on 23 Dec 2026.)

use serde_json::{json, Value};

use super::{end, failed, text, End, PieceOf, Provider, Question};
use crate::net::Request;

pub struct OpenAi;

impl Provider for OpenAi {
    fn key(&self) -> &'static str {
        "openai"
    }

    fn name(&self) -> &'static str {
        "OpenAI"
    }

    fn model(&self) -> &'static str {
        "gpt-6.3-astra"
    }

    fn page(&self) -> &'static str {
        "https://platform.openai.com/api-keys"
    }

    fn address(&self) -> &'static str {
        "https://api.openai.com"
    }

    fn request(&self, base: &str, key: &str, model: &str, q: &Question) -> Request {
        let mut input = Vec::new();
        for (question, answer) in &q.pairs {
            input.push(json!({ "role": "user", "content": question }));
            input.push(json!({ "role": "assistant", "content": answer }));
        }
        input.push(json!({ "role": "user", "content": q.text }));
        // (store: they need not keep the conversation, it is sent along each time)
        let mut body = json!({ "model": model, "instructions": q.system, "input": input, "stream": true, "store": false });
        if let Some(form) = &q.form {
            body["text"] = json!({ "format": { "type": "json_schema", "name": "suggestion", "strict": true, "schema": form } });
        }
        Request::post(&format!("{base}/v1/responses"), body.to_string()).header("Authorization", &format!("Bearer {key}"))
    }

    fn read(&self, m: &Value) -> Vec<PieceOf> {
        match m["type"].as_str().unwrap_or("") {
            "response.output_text.delta" => text(&m["delta"]),
            "response.refusal.delta" | "response.refusal.done" => end(End::Refused),
            "response.completed" => end(End::Done),
            "response.incomplete" => end(match m["response"]["incomplete_details"]["reason"].as_str() {
                Some("content_filter") => End::Refused,
                _ => End::Cut,
            }),
            "response.failed" => failed(&m["response"]["error"]["message"]),
            "error" => failed(&m["message"]),
            _ => Vec::new(),
        }
    }
}
