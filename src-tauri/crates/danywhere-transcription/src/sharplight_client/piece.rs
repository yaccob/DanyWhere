//! DanyWhere: one piece of a dictation as it goes to a Sharplight server
//! (`POST /v1/audio/transcriptions`): its form, its token, its tries, and
//! its text or why the server, the sign-in or something in between didn't
//! take it.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use danywhere_core::recognition::{LastPiece, RunError, RunRequest, RunText};
use danywhere_core::sharplight_server::{vocabulary_prompt, wait_after_busy};
use danywhere_core::speech_model_map::MapModel;
use danywhere_core::speech_server::ServerDown;

use super::form::{boundary_for, multipart, wav_of};
use super::{
    answered_by, authorized, down_of, in_between, is_code, kind_of, Answered, BearerFault,
    ErrorBody, SharplightTarget, Transcript, Unauthorized,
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
    /// A sign-in's token the server refuses (401) is renewed once and the
    /// piece sent again with the new one; a key the person typed isn't
    /// ([`SharplightTarget::after_unauthorized`]).
    ///
    /// `refused` says why, where the server, the sign-in or something in
    /// between said at once that the piece isn't taken: a token the sign-in
    /// doesn't give or the server refuses (401, 403; a sign-in's after its
    /// renewal), a server busy again after the wait (429, 503), a page of
    /// something in between.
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
        let mut bearer = match target.bearer().await {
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
        let mut renewed = false;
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
            if answered == Answered::Server && status == 401 {
                match target.after_unauthorized(bearer.as_deref(), renewed).await {
                    Unauthorized::AskAgain(token) => {
                        bearer = Some(token);
                        renewed = true;
                        continue;
                    }
                    Unauthorized::NoToken(fault) => {
                        if let Some(down) = LinkState::Down(down_of(fault)).server_down() {
                            refuse(down);
                        }
                        return Err(renewal_error(fault));
                    }
                    Unauthorized::Stands => {}
                }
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

/// The error of a piece the server refused with 401 and whose sign-in gives
/// no new token, as `fault` says: the audio reached the server, which took
/// none of it.
fn renewal_error(fault: BearerFault) -> RunError {
    match fault {
        BearerFault::Unreachable => RunError::Unreachable {
            reason: "the server refused the sign-in's token, and its renewal wasn't reached"
                .to_string(),
            sent: true,
        },
        other => RunError::Failed(format!(
            "the Sharplight server answered 401, and the sign-in gives no new token ({other:?})"
        )),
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
        last: last_of(&text.segments),
    })
}

/// The last of the pieces an answer names (`segments`, as OpenAI's
/// `verbose_json` has them), where there are several and it says where it
/// begins.
fn last_of(segments: &serde_json::Value) -> Option<LastPiece> {
    let [_, .., last] = segments.as_array()?.as_slice() else {
        return None;
    };
    let start = last.get("start")?.as_f64().filter(|start| *start >= 0.0)?;
    Some(LastPiece {
        text: last.get("text")?.as_str()?.to_string(),
        start_ms: (start * 1000.0).round() as u64,
    })
}
