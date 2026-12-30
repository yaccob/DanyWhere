//! What a speech server's error answer leaves of itself (`text_of`).

use super::*;
use danywhere_core::llm_test_server::{http_server, Reply};
use danywhere_core::recognition::{LastPiece, RunText};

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

/// DanyWhere: where the answer names the pieces the model wrote, the last
/// one goes along with where it begins (`danywhere_core::made_up_ending`),
/// as Sharplight's server answers `verbose_json` (2026-12-29).
#[tokio::test]
async fn an_answer_s_last_piece_goes_along_with_where_it_begins() {
    let pieces = r#"[{"id":0,"start":0,"end":2.98,"text":"Bis morgen.","tokens":[]},
        {"id":1,"start":60,"end":89.9799995,"text":" Vielen Dank.","tokens":[]}]"#;
    let text = heard(&format!(
        r#"{{"task":"transcribe","language":"de","duration":60.06,"text":"Bis morgen. Vielen Dank.","segments":{pieces}}}"#
    ))
    .await;
    assert_eq!(text.text, "Bis morgen. Vielen Dank.");
    assert_eq!(
        text.last,
        Some(LastPiece {
            text: " Vielen Dank.".to_string(),
            start_ms: 60_000,
        })
    );
}

/// Another server may leave the pieces out or write them otherwise: its
/// text counts as ever.
#[tokio::test]
async fn an_answer_without_readable_pieces_is_a_text_all_the_same() {
    for pieces in [
        "",
        r#","segments":null"#,
        r#","segments":[]"#,
        r#","segments":[{"start":0.5,"text":"Vielen Dank."}]"#,
        r#","segments":"two""#,
        r#","segments":[1,2]"#,
        r#","segments":[{"text":"Bis morgen."},{"text":"Vielen Dank."}]"#,
        r#","segments":[{"start":0,"text":"Bis morgen."},{"start":-1,"text":"Vielen Dank."}]"#,
        r#","segments":[{"start":0,"text":"Bis morgen."},{"start":"3","text":"Vielen Dank."}]"#,
    ] {
        let text = heard(&format!(r#"{{"text":"Bis morgen."{pieces}}}"#)).await;
        assert_eq!(text.text, "Bis morgen.", "{pieces}");
        assert_eq!(text.last, None, "{pieces}");
    }
}

/// The text of an answer with `body`.
async fn heard(body: &str) -> RunText {
    text_of(answered("200 OK", "application/json", body).await)
        .await
        .expect("a text")
}
