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
    /// The refusal stands, as any 401 did before there was a renewal: a
    /// key the person typed, never asked again, or a renewed token the
    /// server refused too. The sign-in stays: its exchange took the person
    /// a moment ago, so signing in again wouldn't help, and a server out of
    /// order or something in between would sign everybody out.
    Stands,
    /// The sign-in gives no token now: its renewal failed as the fault
    /// says (not reached, busy, the person not let in).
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
    ///   [`renew_refused`]), and the request is asked again.
    /// - A sign-in that is no longer the one the token came from (another
    ///   server, another person, signed out) renews nothing, and the
    ///   refusal stands: a token goes only to its own server.
    /// - The renewed token refused too: the refusal stands, as a 401 did
    ///   before, and the sign-in stays; nothing asks again in this request.
    ///
    /// The renewal runs on a task of its own, as [`bearer`](Self::bearer)
    /// does: whoever stops waiting doesn't end it halfway.
    ///
    /// [`renew_refused`]: super::BearerSource::renew_refused
    pub(crate) async fn after_unauthorized(
        &self,
        bearer: Option<&str>,
        renewed: bool,
    ) -> Unauthorized {
        let (Credential::SignedIn { source, .. }, Some(token)) = (&self.credential, bearer) else {
            return Unauthorized::Stands;
        };
        if renewed {
            warn!(
                "The Sharplight server refused the sign-in's token again right after its \
                 renewal; the refusal stands, and the sign-in stays"
            );
            return Unauthorized::Stands;
        }
        let source = Arc::clone(source);
        let refused = token.to_string();
        info!("The Sharplight server refused the sign-in's token (401); it is renewed once");
        let renewal = tokio::spawn(async move { source.renew_refused(&refused).await })
            .await
            .unwrap_or(Err(BearerFault::Unreachable));
        match renewal {
            Ok(renewed) if renewed == token => {
                info!("The refused token is of a sign-in no longer in use; the refusal stands");
                Unauthorized::Stands
            }
            Ok(renewed) => Unauthorized::AskAgain(renewed),
            Err(fault) => {
                info!("The sign-in's token couldn't be renewed after the refusal ({fault:?})");
                Unauthorized::NoToken(fault)
            }
        }
    }
}
