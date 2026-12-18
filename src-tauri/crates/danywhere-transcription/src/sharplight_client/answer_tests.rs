//! What a speech server's error answer leaves of itself (`text_of`).

use super::*;
use danywhere_core::llm_test_server::{http_server, Reply};

/// The sentence a server repeats in its error answer.
const MARK: &str = "Die Zitronenfalter tanzen um Mitternacht im Treppenhaus";

/// A response of a server that answers `status` with `kind` and `body`
/// (`llm_test_server::http_server`: only a request below its own path,
/// each connection on a thread of its own).
async fn answered(status: &'static str, kind: &'static str, body: &str) -> reqwest::Response {
    let (url, _requests) = http_server(vec![Reply::whole(status, kind, body)]);
    reqwest::get(format!("{url}/v1/audio/transcriptions"))
        .await
        .unwrap()
}

/// DanyWhere: a speech server's error answer that repeats what was
/// said reaches neither the run's error, which the log and History
/// read, nor anything else: only its status and a code of the form of
/// an identifier do (`log_without_words`).
#[tokio::test]
async fn a_speech_server_s_error_answer_leaves_only_its_status_and_code() {
    for status in [
        "400 Bad Request",
        "401 Unauthorized",
        "429 Too Many Requests",
        "500 Internal Server Error",
    ] {
        let json = format!(r#"{{"error":{{"message":"{MARK}","code":"bad_audio"}}}}"#);
        let error = text_of(answered(status, "application/json", &json).await)
            .await
            .expect_err("an error");
        let said = format!("{error:?}");
        assert!(!said.contains("Zitronenfalter"), "{status}: {said}");
        assert!(
            said.contains(&status[..3]) && said.contains("bad_audio"),
            "{said}"
        );

        let code = format!(r#"{{"error":{{"message":"x","code":"{MARK}"}}}}"#);
        let error = text_of(answered(status, "application/json", &code).await)
            .await
            .expect_err("an error");
        assert!(!format!("{error:?}").contains("Zitronenfalter"), "{status}");

        let html = format!("<html><body>{MARK}</body></html>");
        let error = text_of(answered(status, "text/html", &html).await)
            .await
            .expect_err("an error");
        let said = format!("{error:?}");
        assert!(!said.contains("Zitronenfalter"), "{status}: {said}");
        assert!(said.contains(&status[..3]), "{said}");
    }
}
