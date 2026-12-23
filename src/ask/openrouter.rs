//! OpenRouter: one key for models of many makers. (Read on 23 Dec 2026.)

use serde_json::{json, Value};

use super::{end, failed, text, End, PieceOf, Provider, Question};
use crate::net::Request;

pub struct OpenRouter;

impl Provider for OpenRouter {
    fn key(&self) -> &'static str {
        "openrouter"
    }

    fn name(&self) -> &'static str {
        "OpenRouter"
    }

    fn model(&self) -> &'static str {
        "openrouter/auto"
    }

    fn page(&self) -> &'static str {
        "https://openrouter.ai/settings/keys"
    }

    fn address(&self) -> &'static str {
        "https://openrouter.ai"
    }

    // (it also takes the name of the app that asks; that is nobody's business)
    fn request(&self, base: &str, key: &str, model: &str, q: &Question) -> Request {
        let mut messages = vec![json!({ "role": "system", "content": q.system })];
        for (question, answer) in &q.pairs {
            messages.push(json!({ "role": "user", "content": question }));
            messages.push(json!({ "role": "assistant", "content": answer }));
        }
        messages.push(json!({ "role": "user", "content": q.text }));
        let mut body = json!({ "model": model, "messages": messages, "stream": true });
        if let Some(form) = &q.form {
            body["response_format"] = json!({ "type": "json_schema", "json_schema": { "name": "suggestion", "strict": true, "schema": form } });
            // only makers that keep to the form
            body["provider"] = json!({ "require_parameters": true });
        }
        Request::post(&format!("{base}/api/v1/chat/completions"), body.to_string()).header("Authorization", &format!("Bearer {key}"))
    }

    fn read(&self, m: &Value) -> Vec<PieceOf> {
        if m["error"].is_object() {
            return failed(&m["error"]["message"]);
        }
        let c = &m["choices"][0];
        let mut out = text(&c["delta"]["content"]);
        out.extend(match c["finish_reason"].as_str() {
            None => Vec::new(),
            Some("length") => end(End::Cut),
            Some("content_filter") => end(End::Refused),
            Some("error") => end(End::Failed(String::new())),
            Some(_) => end(End::Done),
        });
        out
    }
}
