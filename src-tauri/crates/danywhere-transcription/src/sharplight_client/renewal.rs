//! DanyWhere: what follows a request whose sign-in token the server
//! refused with 401 while the app still took it for valid (a clock that
//! differs, a token the server took back): the one rule the model list, a
//! piece, a recording's live words and a chat request follow alike.

use std::sync::Arc;

use log::{info, warn};

use super::{BearerFault, Credential, SharplightTarget};

/// What follows a request whose token the server refused with 401
/// ([`SharplightTarget::after_unauthorized`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Unauthorized {
    /// Ask once more, with this token, renewed for the refusal.
    AskAgain(String),
    /// The refusal stands: a key the person typed, never asked again.
    Stands,
    /// The sign-in gives no token now: its renewal failed as the fault
    /// says, or the renewed token was refused too and the sign-in has
    /// ended (`Expired`).
    NoToken(BearerFault),
}

impl SharplightTarget {
    /// What follows the server's 401 to `bearer`, the token one request
    /// carried, where `renewed` says that it was renewed for a refusal in
    /// that request already: the one rule every way with a token follows
    /// (the model list, a piece, a recording's live words, a chat request).
    ///
    /// - A key the person typed, or no key: the refusal stands, as before.
    /// - A sign-in's token, refused the first time: the sign-in renews it
    ///   once (two refusals of the same token at once renew once,
    ///   [`BearerSource::renew_refused`]), and the request is asked again.
    /// - The renewed token refused too: that is the truth, the sign-in has
    ///   ended ([`BearerSource::refused_again`]), and nothing asks again.
    ///
    /// The renewal runs on a task of its own, as [`bearer`](Self::bearer)
    /// does: whoever stops waiting doesn't end it halfway.
    pub(crate) async fn after_unauthorized(
        &self,
        bearer: Option<&str>,
        renewed: bool,
    ) -> Unauthorized {
        let (Credential::SignedIn { source, .. }, Some(token)) = (&self.credential, bearer) else {
            return Unauthorized::Stands;
        };
        let source = Arc::clone(source);
        let token = token.to_string();
        if renewed {
            warn!(
                "The Sharplight server refused the sign-in's token again right after its \
                 renewal; the sign-in has ended, and the person signs in again"
            );
            let _ = tokio::spawn(async move { source.refused_again(&token).await }).await;
            return Unauthorized::NoToken(BearerFault::Expired);
        }
        info!("The Sharplight server refused the sign-in's token (401); it is renewed once");
        let renewal = tokio::spawn(async move { source.renew_refused(&token).await })
            .await
            .unwrap_or(Err(BearerFault::Unreachable));
        match renewal {
            Ok(token) => Unauthorized::AskAgain(token),
            Err(fault) => {
                info!("The sign-in's token couldn't be renewed after the refusal ({fault:?})");
                Unauthorized::NoToken(fault)
            }
        }
    }
}
