//! DanyWhere: a post-processing provider on this computer, for tests that
//! post-process for real (the whole dictation, `word_list_check`,
//! `profile_redo`). Moved out of the dictation's fakes in step 1g of the
//! backend rework, so the core's tests reach it without the app layer.

/// A post-processing provider on this computer: answers one request per
/// entry of `responses` (status line, body), in turn, and hands over each
/// request's JSON body. Returns its URL and the bodies.
pub fn llm_server(
    responses: Vec<(&'static str, &'static str)>,
) -> (String, std::sync::mpsc::Receiver<serde_json::Value>) {
    use std::io::{Read, Write};

    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for (status, body) in responses {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = Vec::new();
            let mut buffer = [0; 8192];
            loop {
                let n = stream.read(&mut buffer).unwrap_or(0);
                if n == 0 {
                    break;
                }
                request.extend_from_slice(&buffer[..n]);
                let text = String::from_utf8_lossy(&request).to_string();
                if let Some(end) = text.find("\r\n\r\n") {
                    let length = text[..end]
                        .lines()
                        .find_map(|line| {
                            line.to_ascii_lowercase()
                                .strip_prefix("content-length:")
                                .map(|v| v.trim().parse::<usize>().unwrap_or(0))
                        })
                        .unwrap_or(0);
                    if request.len() >= end + 4 + length {
                        let _ = tx.send(
                            serde_json::from_str(&text[end + 4..])
                                .unwrap_or(serde_json::Value::Null),
                        );
                        break;
                    }
                }
            }
            let response = format!(
                "HTTP/1.1 {status}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            stream.write_all(response.as_bytes()).unwrap();
        }
    });
    (format!("http://{address}"), rx)
}

/// A URL where no provider listens: every request fails at once.
pub fn no_server() -> String {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    drop(listener);
    format!("http://{address}")
}

/// A provider's reply "polished", without structured output.
pub const POLISHED: &str = r#"{"choices":[{"message":{"content":"polished"}}]}"#;
