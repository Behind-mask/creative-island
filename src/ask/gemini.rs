//! Gemini: the Interactions API of Google. (Read on 23 Dec 2026.)

use serde_json::{json, Value};

use super::{end, failed, text, End, PieceOf, Provider, Question};
use crate::i18n::t;
use crate::net::Request;

pub struct Gemini;

impl Provider for Gemini {
    fn key(&self) -> &'static str {
        "gemini"
    }

    fn name(&self) -> &'static str {
        "Gemini"
    }

    fn model(&self) -> &'static str {
        "gemini-helium"
    }

    fn page(&self) -> &'static str {
        "https://aistudio.google.com/apikey"
    }

    fn address(&self) -> &'static str {
        "https://generativelanguage.googleapis.com"
    }

    fn request(&self, base: &str, key: &str, model: &str, q: &Question) -> Request {
        let mut input = Vec::new();
        for (question, answer) in &q.pairs {
            input.push(json!({ "type": "user_input", "content": question }));
            input.push(json!({ "type": "model_output", "content": [{ "type": "text", "text": answer }] }));
        }
        input.push(json!({ "type": "user_input", "content": q.text }));
        let mut body = json!({ "model": model, "system_instruction": q.system, "input": input, "stream": true, "store": false });
        if let Some(form) = &q.form {
            body["response_format"] = json!({ "type": "text", "mime_type": "application/json", "schema": form });
        }
        Request::post(&format!("{base}/v1beta/interactions"), body.to_string())
            .header("x-goog-api-key", key)
            .header("Api-Revision", "2026-05-20")
    }

    fn read(&self, m: &Value) -> Vec<PieceOf> {
        match m["event_type"].as_str().unwrap_or("") {
            "step.delta" if m["delta"]["type"] == "text" => text(&m["delta"]["text"]),
            "interaction.completed" => match m["interaction"]["status"].as_str().unwrap_or("completed") {
                "completed" => end(End::Done),
                "incomplete" => end(End::Cut),
                _ => end(End::Failed(t("ask.broke_off").into())),
            },
            "error" => failed(&m["error"]["message"]),
            _ => Vec::new(),
        }
    }
}
