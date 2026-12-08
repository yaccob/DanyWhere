//! Test helpers of the client. [`provider`] is for the tests of other crates
//! too (the feature `test-support`); the rest is for this crate's own.

#[cfg(test)]
use super::body::{ChatCompletionRequest, ChatMessage, ReasoningParams};
#[cfg(test)]
use super::ReasoningRequest;
use danywhere_core::settings::{PostProcessApiFormat, PostProcessProvider};
#[cfg(test)]
use serde_json::Value;
#[cfg(test)]
use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// A provider `id` at `base_url` that speaks OpenAI's format, as a test
/// names a server of its own.
pub fn provider(id: &str, base_url: &str) -> PostProcessProvider {
    PostProcessProvider {
        id: id.to_string(),
        label: id.to_string(),
        base_url: base_url.to_string(),
        allow_base_url_edit: true,
        models_endpoint: None,
        supports_structured_output: false,
        api_format: PostProcessApiFormat::OpenAi,
    }
}

/// The custom provider at `base_url` in Anthropic's format.
#[cfg(test)]
pub(super) fn anthropic_format_provider(base_url: &str) -> PostProcessProvider {
    PostProcessProvider {
        api_format: PostProcessApiFormat::Anthropic,
        ..provider("custom", base_url)
    }
}

/// A chat completion request with `reasoning`'s fields, as it goes out.
#[cfg(test)]
pub(super) fn request_json(reasoning: ReasoningParams) -> Value {
    let request = ChatCompletionRequest {
        model: "test-model".to_string(),
        messages: vec![ChatMessage {
            role: "user".to_string(),
            content: "hi".to_string(),
        }],
        stream: false,
        response_format: None,
        reasoning,
        max_tokens: None,
        extra: serde_json::Map::new(),
    };
    serde_json::to_value(&request).unwrap()
}

/// The address of a server that answers one request with `status` and
/// `body`.
#[cfg(test)]
pub(super) async fn serve_one_response(status: &str, body: &str) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let response = format!(
        "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );

    tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        let mut request = [0_u8; 2048];
        let _ = stream.read(&mut request).await.unwrap();
        stream.write_all(response.as_bytes()).await.unwrap();
    });

    format!("http://{address}")
}

/// A request that asks for the effort `level`.
#[cfg(test)]
pub(super) fn effort(level: &str) -> ReasoningRequest {
    ReasoningRequest {
        disable_by_default: false,
        effort: Some(level.to_string()),
        ..Default::default()
    }
}
