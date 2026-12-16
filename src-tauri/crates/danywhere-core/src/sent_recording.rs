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

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::history_versions::{HistoryVersion, StepServer, VersionAuthor};

/// A server that got an entry's recording, for its text or for the words
/// it showed while the recording ran, as the entry keeps it apart from its
/// versions (`HistoryEntry::recording_servers`, the column
/// `recording_servers`): deleting the version it wrote, transcribing again
/// with the same text or starting the stack anew takes the step that said
/// so, and History's line "Sent" still names the server. One per server,
/// with the first time it got the recording.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct RecordingServer {
    /// The server's name as its operator set it, as the app knew it then;
    /// `None` when no session had told it (and left out of the column).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// When it first got the recording, Unix milliseconds; `None` where
    /// that isn't known.
    pub at: Option<i64>,
    /// Whether it isn't sure that the server got it
    /// (`StepServer::unsure`); sure as soon as one time was.
    #[serde(skip_serializing_if = "is_false", default)]
    pub unsure: bool,
}

fn is_false(flag: &bool) -> bool {
    !*flag
}

/// The servers the transcription steps of `versions` say got the
/// recording (`StepServer::sent`), in the steps' order.
pub fn servers_of(versions: &[HistoryVersion]) -> Vec<RecordingServer> {
    versions
        .iter()
        .flat_map(|version| &version.steps)
        .filter(|step| step.by == VersionAuthor::Transcription)
        .filter_map(|step| server_of(step.server.as_ref(), step.at))
        .collect()
}

/// The server a transcription at `at` (Unix milliseconds) says of itself,
/// where it got the recording.
pub fn server_of(server: Option<&StepServer>, at: Option<i64>) -> Option<RecordingServer> {
    let server = server.filter(|server| server.sent)?;
    Some(RecordingServer {
        name: server.name.clone(),
        at,
        unsure: server.unsure,
    })
}

/// `kept` with `more`, each server once: by its name, with the first time
/// it got the recording, sure where any time was. `None` where nothing
/// changes.
pub fn keep(
    kept: &[RecordingServer],
    more: impl IntoIterator<Item = RecordingServer>,
) -> Option<Vec<RecordingServer>> {
    let mut servers = kept.to_vec();
    for server in more {
        match servers.iter_mut().find(|known| known.name == server.name) {
            Some(known) => {
                known.at = first_of(known.at, server.at);
                known.unsure &= server.unsure;
            }
            None => servers.push(server),
        }
    }
    (servers != kept).then_some(servers)
}

/// The earlier of two times; one that isn't known gives way to one that is.
pub(crate) fn first_of(a: Option<i64>, b: Option<i64>) -> Option<i64> {
    match (a, b) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (a, b) => a.or(b),
    }
}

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
pub(crate) mod tests {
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

    // ---- What the entry keeps of the servers (`RecordingServer`) --------

    use crate::history_versions::{HistoryVersion, VersionAuthor, VersionStep};

    /// The three kinds of server a recording goes to: DanyWhere's service,
    /// a DanyWhere server of one's own and a Sharplight server of one's
    /// own, each by the name its operator gave it.
    pub(crate) const SERVERS: [&str; 3] = ["DanyWhere", "trooper-frankfurt", "sharplight-büro"];

    fn transcribed_on(server: Option<StepServer>, at: i64) -> HistoryVersion {
        let mut version = HistoryVersion::transcribed("raw", Some(at));
        version.steps[0].server = server;
        version
    }

    fn kept(name: &str, at: i64) -> RecordingServer {
        RecordingServer {
            name: Some(name.to_string()),
            at: Some(at),
            unsure: false,
        }
    }

    #[test]
    fn the_steps_name_every_server_that_got_the_recording() {
        for name in SERVERS {
            let wrote = StepServer::ran(Some(name.to_string()));
            let showed = StepServer::here(Some(name.to_string()), ServerPart::Failed, true);
            let versions = vec![
                transcribed_on(None, 1),
                transcribed_on(Some(wrote), 2),
                transcribed_on(Some(showed), 3),
            ];
            assert_eq!(servers_of(&versions), vec![kept(name, 2), kept(name, 3)]);
        }
    }

    #[test]
    fn a_server_that_got_nothing_and_a_post_processing_name_no_recording() {
        // Transcribed here although a server was set, without sending.
        let here = StepServer::here(
            Some("trooper-frankfurt".into()),
            ServerPart::Unreachable,
            false,
        );
        // A post-processing the server ran: a request, not the recording.
        let mut post = VersionStep::new(VersionAuthor::Ai, Some(5));
        post.server = Some(StepServer::ran(Some("trooper-frankfurt".into())));
        let versions = vec![
            transcribed_on(Some(here), 1),
            HistoryVersion {
                text: "Clean.".into(),
                steps: vec![post],
            },
        ];
        assert_eq!(servers_of(&versions), Vec::new());
        assert_eq!(server_of(None, Some(1)), None);
        let here = StepServer::here(None, ServerPart::NotAsked, false);
        assert_eq!(server_of(Some(&here), Some(1)), None);
    }

    #[test]
    fn a_transcription_names_the_server_that_got_it() {
        for name in SERVERS {
            let ran = StepServer::ran(Some(name.to_string()));
            assert_eq!(server_of(Some(&ran), Some(7)), Some(kept(name, 7)));
        }
        let unnamed = StepServer::here(None, ServerPart::Failed, true).sent_unsure();
        assert_eq!(
            server_of(Some(&unnamed), None),
            Some(RecordingServer {
                name: None,
                at: None,
                unsure: true
            })
        );
    }

    #[test]
    fn each_server_is_kept_once_with_the_first_time_it_got_the_recording() {
        let mut servers = Vec::new();
        for round in 0..200 {
            for (offset, name) in SERVERS.iter().enumerate() {
                let at = 1_000 + round * 10 + offset as i64;
                if let Some(more) = keep(&servers, [kept(name, at)]) {
                    servers = more;
                }
            }
        }
        assert_eq!(
            servers,
            vec![
                kept("DanyWhere", 1_000),
                kept("trooper-frankfurt", 1_001),
                kept("sharplight-büro", 1_002)
            ]
        );
        // An earlier time found later takes the place of the later one.
        let earlier = keep(&servers, [kept("trooper-frankfurt", 3)]).expect("earlier");
        assert_eq!(earlier[1], kept("trooper-frankfurt", 3));
        // Nothing new changes nothing.
        assert_eq!(keep(&servers, [kept("DanyWhere", 5_000)]), None);
        assert_eq!(keep(&servers, []), None);
    }

    #[test]
    fn a_server_once_sure_stays_sure() {
        let unsure = RecordingServer {
            unsure: true,
            ..kept("trooper-frankfurt", 1)
        };
        let servers = keep(&[], [unsure.clone()]).expect("kept");
        assert_eq!(servers, vec![unsure.clone()]);
        let sure = keep(&servers, [kept("trooper-frankfurt", 9)]).expect("sure");
        assert_eq!(sure, vec![kept("trooper-frankfurt", 1)]);
        assert_eq!(keep(&sure, [unsure]), None);
    }

    #[test]
    fn a_server_without_a_name_is_one_of_its_own() {
        let unnamed = RecordingServer {
            name: None,
            at: Some(4),
            unsure: false,
        };
        let servers = keep(&[kept("DanyWhere", 2)], [unnamed.clone()]).expect("kept");
        assert_eq!(servers, vec![kept("DanyWhere", 2), unnamed]);
    }
}
