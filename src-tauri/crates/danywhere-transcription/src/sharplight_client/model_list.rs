//! DanyWhere: the server's model list (`GET /models`), as the link asks it
//! with a key or a sign-in's token, the dictation's start included.

use std::time::Duration;

use danywhere_core::server_protocol::Refused;
use danywhere_core::sharplight_server::ListedModel;
use serde::Deserialize;

use super::{
    answered_by, authorized, down_of, Answered, BearerFault, SharplightTarget, Unauthorized,
};
use crate::server_client::Down;

/// The models the server's model list gives, with the kind Sharplight
/// gives each; else why the server isn't one to use. A server that is busy
/// says so (429, a full server or its front's limit, and 503, a server
/// that can't take more now), and a front whose server is gone (502, 504)
/// is a server that doesn't answer: the link asks both again in its rhythm,
/// and neither is "no Sharplight server". Something in between that
/// answers in the server's place ([`in_between`]: a hotel's or a company's
/// sign-in or block page) is a server that isn't reached, never a list
/// without models nor a refused sign-in. `limit` holds for the
/// token and the list together: a token whose renewal takes longer is a
/// sign-in that isn't reached.
pub(super) async fn ask_models(
    http: &reqwest::Client,
    target: &SharplightTarget,
    limit: Duration,
) -> Result<Vec<ListedModel>, AskFailed> {
    let ends = tokio::time::Instant::now() + limit;
    let no_token = |fault| AskFailed {
        down: down_of(fault),
        fault: Some(fault),
    };
    let mut bearer = tokio::time::timeout_at(ends, target.bearer())
        .await
        .unwrap_or(Err(BearerFault::Unreachable))
        .map_err(no_token)?;
    let mut renewed = false;
    loop {
        match list_models(http, target, bearer.as_deref(), ends).await {
            Ok(listed) => return Ok(listed),
            Err(Listing::Down(down)) => return Err(AskFailed { down, fault: None }),
            Err(Listing::Unauthorized) => {
                let after = target.after_unauthorized(bearer.as_deref(), renewed);
                match tokio::time::timeout_at(ends, after)
                    .await
                    .unwrap_or(Unauthorized::NoToken(BearerFault::Unreachable))
                {
                    Unauthorized::AskAgain(token) => {
                        bearer = Some(token);
                        renewed = true;
                    }
                    Unauthorized::Stands => {
                        return Err(AskFailed {
                            down: Down::Refused(Refused::Unauthorized),
                            fault: None,
                        })
                    }
                    Unauthorized::NoToken(fault) => return Err(no_token(fault)),
                }
            }
        }
    }
}

/// Why [`list_models`] gave no list.
enum Listing {
    /// Why the server isn't one to use.
    Down(Down),
    /// The server refused the token or the key with 401, which a sign-in
    /// renews once ([`SharplightTarget::after_unauthorized`]).
    Unauthorized,
}

/// Why an ask gave no model list: why the server isn't one to use, and why
/// the sign-in gave no token where that was it.
pub(super) struct AskFailed {
    pub(super) down: Down,
    pub(super) fault: Option<BearerFault>,
}

/// The server's model list, asked with `bearer`, until `ends`. A connection
/// that was kept open and died meanwhile (the computer slept) says nothing
/// of the server: the list is asked once more then, on a new one.
async fn list_models(
    http: &reqwest::Client,
    target: &SharplightTarget,
    bearer: Option<&str>,
    ends: tokio::time::Instant,
) -> Result<Vec<ListedModel>, Listing> {
    let ask = || {
        authorized(http.get(target.endpoint.models()), bearer)
            .timeout(ends.saturating_duration_since(tokio::time::Instant::now()))
            .send()
    };
    let mut answer = ask().await;
    if answer
        .as_ref()
        .is_err_and(|error| !error.is_builder() && !error.is_connect() && !error.is_timeout())
    {
        answer = ask().await;
    }
    let response = answer.map_err(|error| {
        Listing::Down(if error.is_builder() {
            Down::Invalid
        } else {
            Down::Unreachable
        })
    })?;
    match answered_by(&response) {
        Answered::InBetween => return Err(Listing::Down(Down::Unreachable)),
        Answered::Busy => return Err(Listing::Down(Down::Busy)),
        Answered::Server => {}
    }
    match response.status().as_u16() {
        401 => return Err(Listing::Unauthorized),
        403 => return Err(Listing::Down(Down::Refused(Refused::Unauthorized))),
        502 | 504 => return Err(Listing::Down(Down::Unreachable)),
        200..=299 => {}
        _ => return Err(Listing::Down(Down::NotAServer)),
    }
    let list: ModelList = response
        .json()
        .await
        .map_err(|_| Listing::Down(Down::NotAServer))?;
    Ok(list
        .data
        .into_iter()
        .map(|model| ListedModel {
            name: model.id,
            kind: model.sharplight.and_then(|about| about.kind),
        })
        .collect())
}

/// OpenAI's model list, as far as the app reads it.
#[derive(Deserialize)]
struct ModelList {
    data: Vec<ModelEntry>,
}

#[derive(Deserialize)]
struct ModelEntry {
    id: String,
    /// What Sharplight adds of its own: the model's kind.
    #[serde(default)]
    sharplight: Option<SharplightAbout>,
}

#[derive(Deserialize)]
struct SharplightAbout {
    #[serde(default)]
    kind: Option<String>,
}
