//! The fake provider of the dry run, on 127.0.0.1, which answers without
//! a network, beside the counter and the server of `common/counter.rs`.

use std::sync::Arc;

use serde_json::{json, Value};

use crate::cases::Cases;

#[path = "../common/counter.rs"]
mod counter;
pub use counter::{counter, serve, Request, Response, Tokens};

/// What the fake provider was sent: the keys in the headers, and the text
/// of each request's messages.
#[derive(Default)]
pub struct Seen {
    pub keys: std::sync::Mutex<Vec<String>>,
    pub texts: std::sync::Mutex<Vec<String>>,
}

/// The text of every message of an OpenAI or Anthropic request, joined.
fn messages_text(request: &Value) -> String {
    let mut text = request["system"].as_str().unwrap_or_default().to_string();
    for message in request["messages"].as_array().into_iter().flatten() {
        match &message["content"] {
            Value::String(content) => text.push_str(content),
            Value::Array(blocks) => blocks
                .iter()
                .filter_map(|block| block["text"].as_str())
                .for_each(|block| text.push_str(block)),
            _ => {}
        }
    }
    text
}

/// Starts a fake provider that answers with what the request gives it to
/// work on as it is (every text of `cases` and the piece it holds, joined
/// by an empty line), as a model that leaves the text as without an
/// instruction would, in OpenAI's format at `/chat/completions` and
/// Anthropic's at `/messages`, with a `usage` of a token per four bytes;
/// `seen` gets what it was sent, for the tests.
pub async fn fake_provider(cases: Cases, seen: Arc<Seen>) -> std::io::Result<String> {
    let cases = Arc::new(cases);
    serve(move |request: Request| {
        let cases = cases.clone();
        let seen = seen.clone();
        async move {
            for (name, value) in &request.headers {
                if name == "authorization" || name == "x-api-key" {
                    seen.keys.lock().unwrap().push(value.clone());
                }
            }
            let Ok(asked) = serde_json::from_slice::<Value>(&request.body) else {
                return Response {
                    status: 400,
                    body: b"{}".to_vec(),
                };
            };
            let text = messages_text(&asked);
            seen.texts.lock().unwrap().push(text.clone());
            let mut found: Vec<&str> = cases
                .texts
                .iter()
                .map(|case| case.text.as_str())
                .filter(|case| text.contains(case))
                .collect();
            if text.contains(&cases.piece.text) {
                found.push(&cases.piece.text);
            }
            if found.is_empty() {
                return Response {
                    status: 400,
                    body: b"{\"error\":\"no case\"}".to_vec(),
                };
            }
            let answer = found.join("\n\n");
            let content = if asked.get("response_format").is_some() {
                json!({ "parts": [answer] }).to_string()
            } else {
                answer
            };
            let input = (text.len() / 4) as u64;
            let output = (content.len() / 4) as u64;
            let body = if request.path.ends_with("/messages") {
                json!({
                    "content": [{ "type": "text", "text": content }],
                    "stop_reason": "end_turn",
                    "usage": { "input_tokens": input, "output_tokens": output }
                })
            } else {
                json!({
                    "choices": [{
                        "message": { "role": "assistant", "content": content },
                        "finish_reason": "stop"
                    }],
                    "usage": { "prompt_tokens": input, "completion_tokens": output }
                })
            };
            Response {
                status: 200,
                body: body.to_string().into_bytes(),
            }
        }
    })
    .await
}
