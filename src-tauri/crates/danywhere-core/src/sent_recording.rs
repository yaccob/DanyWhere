//! DanyWhere: a transcription that gave no text after a server got its
//! recording, all of it or a part, for its text or for the words it showed
//! while the recording ran. The dictation's entry says so in History's line
//! "Sent" as a recording that went to the server, as one that gave a text
//! does (`history_versions::StepServer::sent`); without this, an entry
//! whose transcription failed said that nothing left this computer.
//!
//! The transcription's error carries it ([`RecordingSent::wrap`]) and the
//! dictation's end takes it off again ([`RecordingSent::split`]) before it
//! reads the error, so the notice is the one the error gives without it.

use std::fmt;

use crate::history_versions::StepServer;

/// A failed transcription's `error`, after `server` got its recording.
/// Says and is what `error` says; only [`RecordingSent::split`] reads the
/// server.
pub struct RecordingSent {
    pub server: StepServer,
    pub error: anyhow::Error,
}

impl RecordingSent {
    /// `error`, carrying `server` where one got the recording; as it is
    /// otherwise.
    pub fn wrap(error: anyhow::Error, server: Option<StepServer>) -> anyhow::Error {
        match server.filter(|server| server.sent) {
            Some(server) => anyhow::Error::new(Self { server, error }),
            None => error,
        }
    }

    /// The error as it was before [`Self::wrap`], and the server that got
    /// the recording, if one did.
    pub fn split(error: anyhow::Error) -> (anyhow::Error, Option<StepServer>) {
        match error.downcast::<Self>() {
            Ok(sent) => (sent.error, Some(sent.server)),
            Err(error) => (error, None),
        }
    }
}

/// What two parts of one dictation's recording say of a server (its text
/// section and its spoken instruction, or what an error carried and what a
/// transcription that gave a text said): the server that got either, as one
/// step says it (`StepServer::of_runs`); `None` where neither reached one.
pub fn either(a: Option<StepServer>, b: Option<StepServer>) -> Option<StepServer> {
    let sent: Vec<StepServer> = a
        .into_iter()
        .chain(b)
        .filter(|server| server.sent)
        .collect();
    StepServer::of_runs(sent.into_iter().map(Some))
}

/// What History keeps of a recording the server `server` got for a
/// transcription whose text no version's step keeps (one that failed, was
/// cancelled or heard no speech), at `at`: that the recording reached it
/// (`failed_request::RequestKind::Recording`). `from_history`: History
/// transcribed the entry again. `None` where it didn't get it.
pub fn request_of(
    server: Option<StepServer>,
    at: i64,
    from_history: bool,
) -> Option<crate::failed_request::FailedRequest> {
    use crate::failed_request::{FailedRequest, Reached, RequestKind, ServerReached};
    let server = server.filter(|server| server.sent)?;
    Some(FailedRequest {
        kind: RequestKind::Recording,
        from_history,
        server: Some(ServerReached {
            name: server.name,
            reached: if server.unsure {
                Reached::Maybe
            } else {
                Reached::Yes
            },
            with_key: false,
        }),
        ..FailedRequest::new(at)
    })
}

impl fmt::Display for RecordingSent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.error, f)
    }
}

impl fmt::Debug for RecordingSent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&self.error, f)
    }
}

impl std::error::Error for RecordingSent {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        self.error.source()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history_versions::ServerPart;
    use crate::server_dictation::ServerNeededForModel;

    fn got_it() -> StepServer {
        StepServer::here(Some("Büro".to_string()), ServerPart::Failed, true)
    }

    #[test]
    fn a_server_that_got_the_recording_comes_off_the_error_again() {
        let error = RecordingSent::wrap(anyhow::anyhow!("the helper crashed"), Some(got_it()));
        // It says what the error said, for the log and the notice.
        assert_eq!(error.to_string(), "the helper crashed");
        let (error, server) = RecordingSent::split(error);
        assert_eq!(server, Some(got_it()));
        assert_eq!(error.to_string(), "the helper crashed");
    }

    #[test]
    fn the_error_under_it_is_read_as_before() {
        let needed = ServerNeededForModel {
            model: "parakeet-ultra".to_string(),
        };
        let (error, server) = RecordingSent::split(RecordingSent::wrap(
            anyhow::Error::new(needed.clone()),
            Some(got_it()),
        ));
        assert_eq!(server.map(|server| server.sent), Some(true));
        assert_eq!(error.downcast_ref::<ServerNeededForModel>(), Some(&needed));
    }

    #[test]
    fn either_part_that_reached_the_server_says_the_recording_did() {
        let not_sent = StepServer::here(None, ServerPart::Unreachable, false);
        assert_eq!(either(Some(got_it()), None).map(|s| s.sent), Some(true));
        assert_eq!(
            either(Some(not_sent.clone()), Some(got_it())).map(|s| s.sent),
            Some(true)
        );
        assert_eq!(either(Some(not_sent), None), None);
        assert_eq!(either(None, None), None);
    }

    #[test]
    fn a_server_that_got_nothing_leaves_the_error_alone() {
        let not_sent = StepServer::here(None, ServerPart::Unreachable, false);
        let (error, server) =
            RecordingSent::split(RecordingSent::wrap(anyhow::anyhow!("no"), Some(not_sent)));
        assert_eq!(server, None);
        assert_eq!(error.to_string(), "no");
        let (_, server) = RecordingSent::split(RecordingSent::wrap(anyhow::anyhow!("no"), None));
        assert_eq!(server, None);
    }
}
