//! The fake provider of the dry run, on 127.0.0.1, which answers without
//! a network, beside the counter and the server of `common/counter.rs`.

use std::sync::Arc;

use serde_json::{json, Value};

use crate::cases::{Case, Kind};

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

/// How the fake provider answers a case.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fake {
    /// With the text as dictated.
    Echo,
    /// As the reported model did: every watched word becomes its term, a
    /// right one too.
    Swap,
}

/// What the fake answers to the text of `case`.
fn fake_text(fake: Fake, case: &Case) -> String {
    match (fake, case.kind, &case.watch) {
        (Fake::Echo, _, _) => case.text.clone(),
        (Fake::Swap, Kind::Keep | Kind::Mend, Some(watch)) => {
            case.text.replacen(&watch.heard, &watch.term, 1)
        }
        (Fake::Swap, _, _) => case.text.clone(),
    }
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

/// Starts a fake provider that answers every case of `cases` as `fake`
/// says, in OpenAI's format at `/chat/completions` and Anthropic's at
/// `/messages`, with a `usage` of a token per four bytes; `seen` gets what
/// it was sent, for the tests.
pub async fn fake_provider(
    cases: Vec<Case>,
    fake: Fake,
    seen: Arc<Seen>,
) -> std::io::Result<String> {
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
            // The longest text of a case that the request holds: one text
            // may begin another.
            let Some(case) = cases
                .iter()
                .filter(|case| text.contains(&case.text))
                .max_by_key(|case| case.text.len())
            else {
                return Response {
                    status: 400,
                    body: b"{\"error\":\"no case\"}".to_vec(),
                };
            };
            let answer = fake_text(fake, case);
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
