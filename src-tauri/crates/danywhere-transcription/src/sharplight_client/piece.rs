//! DanyWhere: one piece of a dictation as it goes to a Sharplight server
//! (`POST /v1/audio/transcriptions`): its form, its token, its tries, and
//! its text or why the server, the sign-in or something in between didn't
//! take it.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use danywhere_core::recognition::{RunError, RunRequest, RunText};
use danywhere_core::sharplight_server::{vocabulary_prompt, wait_after_busy};
use danywhere_core::speech_model_map::MapModel;
use danywhere_core::speech_server::ServerDown;

use super::form::{boundary_for, multipart, wav_of};
use super::{
    answered_by, authorized, down_of, in_between, is_code, kind_of, Answered, BearerFault,
    ErrorBody, SharplightTarget, Transcript,
};
use crate::server_client::LinkState;

/// One piece as it goes out: where to, and the form with its WAV.
pub(super) struct Piece {
    translate: bool,
    boundary: String,
    body: Vec<u8>,
}

impl Piece {
    pub(super) fn of(model: &MapModel, request: &RunRequest, pcm: &[f32]) -> Self {
        let boundary = boundary_for(pcm.len());
        Self {
            translate: request.translate && model.translates,
            body: multipart(&boundary, &fields_of(model, request), &wav_of(pcm)),
            boundary,
        }
    }

    /// Sends the piece to `target` and reads its text: once more, `again`
    /// later, after a connection that couldn't be made, and once more after a
    /// busy model. `unsent` says, for a caller whose limit ends first,
    /// that the audio didn't reach the server: no connection was tried yet,
    /// since the sign-in was still giving its token, or the server refused
    /// the last connection that was tried. A try that is still connecting
    /// then counts as refused too: the server refused a moment ago. A first
    /// try that hangs without being refused can't be told from one whose
    /// audio went out.
    ///
    /// `refused` says why, where the server, the sign-in or something in
    /// between said at once that the piece isn't taken: a token the sign-in
    /// doesn't give or the server refuses (401, 403), a server busy again
    /// after the wait (429, 503), a page of something in between.
    pub(super) async fn send(
        &self,
        http: &reqwest::Client,
        target: &SharplightTarget,
        again: Duration,
        unsent: &AtomicBool,
        refused: &Mutex<Option<ServerDown>>,
    ) -> Result<RunText, RunError> {
        let url = if self.translate {
            target.endpoint.translations()
        } else {
            target.endpoint.transcriptions()
        };
        // Once per piece: a token holds for minutes at least. Until it is
        // there, nothing has gone out.
        unsent.store(true, Ordering::SeqCst);
        let refuse = |fault| {
            *refused.lock().unwrap_or_else(PoisonError::into_inner) = Some(fault);
        };
        let bearer = match target.bearer().await {
            Ok(bearer) => bearer,
            Err(fault) => {
                if let Some(down) = LinkState::Down(down_of(fault)).server_down() {
                    refuse(down);
                }
                return Err(token_error(fault));
            }
        };
        unsent.store(false, Ordering::SeqCst);
        let mut connected_again = false;
        let mut asked_again = false;
        loop {
            let sent = authorized(http.post(&url), bearer.as_deref())
                .header(
                    reqwest::header::CONTENT_TYPE,
                    format!("multipart/form-data; boundary={}", self.boundary),
                )
                .body(self.body.clone())
                .send()
                .await;
            let response = match sent {
                Err(error) if error.is_connect() && !connected_again => {
                    unsent.store(true, Ordering::SeqCst);
                    connected_again = true;
                    tokio::time::sleep(again).await;
                    continue;
                }
                Err(error) => {
                    return Err(RunError::Unreachable {
                        reason: format!(
                            "the Sharplight server wasn't reached ({})",
                            kind_of(&error)
                        ),
                        sent: !error.is_connect(),
                    });
                }
                Ok(response) => {
                    unsent.store(false, Ordering::SeqCst);
                    response
                }
            };
            let status = response.status().as_u16();
            // Busy: a full model (429) or a server that can't take more
            // now (503), not something in between (`answered_by`, the one
            // rule the model list and the sign-in follow too).
            let answered = answered_by(&response);
            let busy = answered == Answered::Busy;
            if busy && !asked_again {
                asked_again = true;
                let seconds = response
                    .headers()
                    .get(reqwest::header::RETRY_AFTER)
                    .and_then(|value| value.to_str().ok())
                    .and_then(|value| value.trim().parse().ok());
                tokio::time::sleep(wait_after_busy(seconds)).await;
                continue;
            }
            if answered == Answered::InBetween {
                refuse(ServerDown::Unreachable);
            } else if busy {
                refuse(ServerDown::Busy);
            } else if matches!(status, 401 | 403) {
                refuse(ServerDown::Unauthorized);
            }
            return text_of(response).await;
        }
    }
}

/// The form's text fields for a piece `model` runs as `request` says.
pub(super) fn fields_of(model: &MapModel, request: &RunRequest) -> Vec<(&'static str, String)> {
    let mut fields = vec![
        ("model", model.name.clone()),
        ("response_format", "verbose_json".to_string()),
    ];
    if let Some(language) = request
        .language
        .as_deref()
        .filter(|language| !language.is_empty())
    {
        fields.push(("language", language.to_string()));
    }
    if model.takes_prompt {
        if let Some(prompt) = vocabulary_prompt(&request.vocabulary) {
            fields.push(("prompt", prompt));
        }
    }
    fields
}

/// The token a piece goes to `target` with. It is asked for before anything
/// of the piece goes out: a sign-in whose server isn't reached, or that has
/// ended, says that the audio didn't go.
pub(super) async fn token_of(target: &SharplightTarget) -> Result<Option<String>, RunError> {
    target.bearer().await.map_err(token_error)
}

/// The error of a piece the sign-in gives no token for, as `fault` says.
fn token_error(fault: BearerFault) -> RunError {
    match fault {
        BearerFault::Unreachable => RunError::Unreachable {
            reason: "the sign-in gives no token (unreachable)".to_string(),
            sent: false,
        },
        BearerFault::Expired => RunError::Unreachable {
            reason: "the sign-in gives no token (it has ended)".to_string(),
            sent: false,
        },
        other => RunError::Failed(format!("the sign-in gives no token ({other:?})")),
    }
}

/// The text of a piece from the server's answer, or the answer's status and
/// error code; an answer of something in between ([`in_between`]) is one of
/// a server that wasn't reached.
pub(super) async fn text_of(response: reqwest::Response) -> Result<RunText, RunError> {
    if in_between(&response) {
        // The audio went out, to whatever answered: never the server.
        return Err(RunError::Unreachable {
            reason: format!(
                "something in between answered {} in the Sharplight server's place",
                response.status().as_u16()
            ),
            sent: true,
        });
    }
    let status = response.status();
    if !status.is_success() {
        let code = response
            .json::<ErrorBody>()
            .await
            .ok()
            .and_then(|body| body.error.code)
            .filter(|code| is_code(code));
        return Err(RunError::Failed(match code {
            Some(code) => format!(
                "the Sharplight server answered {} ({code})",
                status.as_u16()
            ),
            None => format!("the Sharplight server answered {}", status.as_u16()),
        }));
    }
    let text: Transcript = response.json().await.map_err(|_| {
        RunError::Failed("the Sharplight server's answer holds no text".to_string())
    })?;
    Ok(RunText {
        text: text.text,
        language: text.language.filter(|language| !language.is_empty()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    /// The sentence a server repeats in its error answer.
    const MARK: &str = "Die Zitronenfalter tanzen um Mitternacht im Treppenhaus";

    /// A response of a server that answers `status` with `kind` and `body`.
    async fn answered(status: &str, kind: &str, body: &str) -> reqwest::Response {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let reply = format!(
            "HTTP/1.1 {status}\r\ncontent-type: {kind}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
            body.len()
        );
        tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut request = [0_u8; 4096];
            let _ = stream.read(&mut request).await;
            stream.write_all(reply.as_bytes()).await.unwrap();
        });
        reqwest::get(format!("http://{address}/v1/audio/transcriptions"))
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
}
