//! DanyWhere: a dictation whose speech model has no files on this computer.
//! A tester without a strong computer dictates through the server in use
//! (a DanyWhere server or a Sharplight server, `server_kind`), and nothing
//! of the model is downloaded: the server alone holds it.
//!
//! - **Such a dictation always records.** When the server takes the model
//!   now, or its session isn't open yet and nothing says it is down, the
//!   dictation goes as any other. When the server can't take it, the
//!   microphone opens all the same, a notice says at once why the text
//!   can't come (`NoticeCode::ServerNeededForDictation`), and the recording
//!   waits in History for "Transcribe Again" (user, 2026-12-11).
//! - **No way back to this computer.** A model without files can't be
//!   loaded here, so a server that doesn't run the recording makes the
//!   transcription fail with [`ServerNeededForModel`], and the dictation's
//!   end says why instead of "Transcription Failed".
//! - **With the files on this computer nothing changes**: the server comes
//!   first, and this computer takes over when it doesn't answer, with
//!   `ServerDidNotTranscribe`.
//!
//! The rules here take values and the link ([`ServerLink`]); what the app
//! knows of a sign-in comes as a value too ([`ServerCredential`]).

use std::fmt;

use crate::settings::AppSettings;
use crate::speech_server::{ServerDown, ServerLink};

/// What [`ServerNeeded::detail`] appends on a computer that dictates on a
/// server only (`crate::speech_here`).
pub const SERVER_ONLY: &str = "/server_only";

/// Why the server in use can't take a dictation whose model has no files
/// on this computer. Its [`id`](Self::id) is the notice's detail, which the
/// frontend says in words. The tray's and the footer's line name the same
/// reason (`dictation_place`), serialized as that id.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum ServerNeeded {
    /// The settings use no server.
    NoServer,
    /// The model is chosen for this computer (`model_choice`), and its files
    /// aren't here: no server steps in, whichever offers it.
    NotHere,
    /// A Sharplight server, and nobody is signed in to it, and no key is
    /// pasted.
    NotSignedIn,
    /// Signed in, and the server doesn't let the person in: not yet, or no
    /// longer.
    NotUnlocked,
    /// The sign-in has ended.
    SignInExpired,
    /// The server's sign-in is set up in a way that can't work (its
    /// exchange answers 404 or `invalid_client`, say): nothing the person
    /// does mends it; whoever runs the server does.
    SignInMisconfigured,
    /// The server refuses the key the app asks with: a DanyWhere server's
    /// access key, or a pasted key.
    KeyRefused,
    /// The server isn't reached, or something in between answers in its
    /// place.
    Unreachable,
    /// The server is busy.
    Busy,
    /// A session is open, and the server doesn't offer the model for whole
    /// recordings.
    NotOffered,
    /// No model is chosen, and the server in use writes none of the
    /// person's languages with a model it lists now
    /// (`server_model_choice`).
    NoModelForLanguages,
    /// Anything else, or nothing the app knows.
    Unknown,
}

impl ServerNeeded {
    /// Every reason.
    pub const ALL: [Self; 12] = [
        Self::NoServer,
        Self::NotHere,
        Self::NotSignedIn,
        Self::NotUnlocked,
        Self::SignInExpired,
        Self::SignInMisconfigured,
        Self::KeyRefused,
        Self::Unreachable,
        Self::Busy,
        Self::NotOffered,
        Self::NoModelForLanguages,
        Self::Unknown,
    ];

    /// The reason as the notice's detail names it.
    pub fn id(&self) -> &'static str {
        match self {
            Self::NoServer => "no_server",
            Self::NotHere => "not_here",
            Self::NotSignedIn => "not_signed_in",
            Self::NotUnlocked => "not_unlocked",
            Self::SignInExpired => "sign_in_expired",
            Self::SignInMisconfigured => "sign_in_misconfigured",
            Self::KeyRefused => "key_refused",
            Self::Unreachable => "unreachable",
            Self::Busy => "busy",
            Self::NotOffered => "not_offered",
            Self::NoModelForLanguages => "no_model_for_languages",
            Self::Unknown => "unknown",
        }
    }

    /// The reason whose [`id`](Self::id) is `id`; an id this build doesn't
    /// know (a later build's) is [`Self::Unknown`].
    pub fn from_id(id: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|reason| reason.id() == id)
            .unwrap_or(Self::Unknown)
    }

    /// The notice's detail: the reason's id, and on a computer that runs no
    /// speech models itself (`runs_speech_here`: false) [`SERVER_ONLY`]
    /// after it, since a download wouldn't help there.
    pub fn detail(&self, runs_speech_here: bool) -> String {
        let id = self.id();
        if runs_speech_here {
            id.to_string()
        } else {
            format!("{id}{SERVER_ONLY}")
        }
    }
}

/// What the app asks the server in use with, as far as it bears on why the
/// server refused it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServerCredential {
    /// The access key from the settings: a DanyWhere server's.
    AccessKey,
    /// Nothing: a Sharplight server, nobody signed in to it from the app,
    /// and no key pasted.
    Nothing,
    /// A key the user pasted for a Sharplight server.
    PastedKey,
    /// A sign-in from the app that gave a token last time, or wasn't asked
    /// yet.
    SignedIn,
    /// A sign-in the server doesn't let in yet.
    NotUnlocked,
    /// A sign-in that has ended.
    Expired,
    /// A sign-in whose last request found the server's sign-in set up in a
    /// way that can't work.
    Misconfigured,
}

/// Why the server can't take the model now, before the sign-in is weighed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Blocked {
    /// The settings use no server.
    NoServer,
    /// The model is chosen for this computer, or a file of the person's own,
    /// so no server is asked for it.
    ChosenHere,
    /// No session is open, and the link knows why.
    Down(ServerDown),
    /// A session is open, and the server doesn't offer the model for whole
    /// recordings.
    NotOffered,
}

/// Whether the server behind `link` takes a dictation with the model the
/// app knows as `model_id`, whose files aren't on this computer: `Ok` while
/// a session is open and the server offers the model for whole recordings,
/// and while the session isn't open yet and the link doesn't know it down.
/// A model chosen for this computer (`model_choice`) is no server's, whoever
/// offers it: [`Blocked::ChosenHere`]. So is a file of the person's own while
/// a server is in use; without one `None`: it goes as it went before there
/// were servers. `link`: `None` without one. Cheap, and it starts nothing.
pub fn takes_without_files(
    link: Option<&dyn ServerLink>,
    model_id: &str,
) -> Option<Result<(), Blocked>> {
    let link = link.filter(|link| link.wanted());
    let Some(catalog_id) = crate::catalog::catalog_id(model_id) else {
        let said = crate::model_choice::stays_here(model_id)
            || (link.is_some() && crate::model_choice::only_here(model_id));
        return said.then_some(Err(Blocked::ChosenHere));
    };
    let Some(link) = link else {
        return Some(Err(Blocked::NoServer));
    };
    Some(match link.offer() {
        Some(offer) => {
            if offer
                .iter()
                .any(|offered| offered.id == catalog_id && offered.whole)
            {
                Ok(())
            } else {
                Err(Blocked::NotOffered)
            }
        }
        // Not open yet: the load waits for it (`RunEngine::load` of either
        // kind), and a session that doesn't come makes the end say so.
        None => match link.down() {
            None => Ok(()),
            Some(down) => Err(Blocked::Down(down)),
        },
    })
}

/// Why a server [`Blocked`] as `blocked` can't take the dictation, with what
/// the app asks it with (`credential`).
pub fn why(blocked: Blocked, credential: ServerCredential) -> ServerNeeded {
    match blocked {
        Blocked::NoServer => ServerNeeded::NoServer,
        Blocked::ChosenHere => ServerNeeded::NotHere,
        Blocked::NotOffered => ServerNeeded::NotOffered,
        Blocked::Down(ServerDown::Unreachable) => ServerNeeded::Unreachable,
        Blocked::Down(ServerDown::Busy) => ServerNeeded::Busy,
        Blocked::Down(ServerDown::Refused) => ServerNeeded::Unknown,
        // The server doesn't let the app in: what it asks with says why.
        Blocked::Down(ServerDown::Unauthorized) => match credential {
            ServerCredential::Nothing => ServerNeeded::NotSignedIn,
            ServerCredential::NotUnlocked => ServerNeeded::NotUnlocked,
            ServerCredential::Expired => ServerNeeded::SignInExpired,
            ServerCredential::AccessKey | ServerCredential::PastedKey => ServerNeeded::KeyRefused,
            // The sign-in gave a token and the server refused it: the server
            // doesn't let this account in, yet or any more. It is no key of
            // the person's to check.
            ServerCredential::SignedIn => ServerNeeded::NotUnlocked,
            // The server's sign-in can't work as it is set up: whoever runs
            // it mends it, as the page Server says.
            ServerCredential::Misconfigured => ServerNeeded::SignInMisconfigured,
        },
    }
}

/// Whether the server in use lets nobody in until the person does
/// something: signs in again, or is let in by the server, or the server's
/// operator mends its sign-in (`credential`), or the server refused what
/// the app asks with (`down`, as the link last found it). Without a sign-in
/// or a key (`ServerCredential::Nothing`) the app asks all the same, and a
/// server of one's own may take that: only its refusal shuts the person out
/// (DanyWhere's service refuses a person signed out). Unlike a server away
/// for a moment, nothing goes to it until then: no session comes within a
/// dictation's wait for one (`words_go`).
pub fn shut_out(down: Option<ServerDown>, credential: ServerCredential) -> bool {
    down == Some(ServerDown::Unauthorized)
        || matches!(
            credential,
            ServerCredential::NotUnlocked
                | ServerCredential::Expired
                | ServerCredential::Misconfigured
        )
}

/// [`takes_without_files`], with why not. For no model at all (`model_id`
/// empty), [`without_model`].
pub fn without_files(
    link: Option<&dyn ServerLink>,
    credential: ServerCredential,
    model_id: &str,
) -> Option<Result<(), ServerNeeded>> {
    if model_id.is_empty() {
        return without_model(link, credential).map(Err);
    }
    // A reason kept from an earlier dictation's refused piece doesn't
    // count: the server may well take this one ([`why_not_written`]).
    Some(takes_without_files(link, model_id)?.map_err(|blocked| why(blocked, credential)))
}

/// Why the server behind `link` wrote nothing for a dictation with the
/// model the app knows as `model_id`, whose files aren't on this computer,
/// said at the dictation's end: why it can't take the model now
/// ([`without_files`]), else why it refused the dictation's last piece
/// ([`ServerLink::refused_piece`]), else `Unknown` (it took the piece and
/// failed it). A server not reached now that refused the piece before
/// refused it (`speech_server::why_no_text`). Only the dictation the piece belongs to reads that reason;
/// the next one's start asks [`without_files`].
pub fn why_not_written(
    link: Option<&dyn ServerLink>,
    credential: ServerCredential,
    model_id: &str,
) -> ServerNeeded {
    let refused = link
        .and_then(|link| link.refused_piece())
        .map(|down| why(Blocked::Down(down), credential));
    match without_files(link, credential, model_id) {
        Some(Err(ServerNeeded::Unreachable)) => refused.unwrap_or(ServerNeeded::Unreachable),
        Some(Err(reason)) => reason,
        _ => refused.unwrap_or(ServerNeeded::Unknown),
    }
}

/// Why the server behind `link` writes nothing for a dictation with no
/// model chosen: on the server's way the model comes from the server
/// (`server_model_choice`), so its absence is the server's to explain:
/// the sign-in, the unlock, the connection, or, with a session open, that
/// it writes none of the person's languages. `None` without a server in
/// use: no model is chosen, as before there were servers.
pub fn without_model(
    link: Option<&dyn ServerLink>,
    credential: ServerCredential,
) -> Option<ServerNeeded> {
    let link = link.filter(|link| link.wanted())?;
    Some(match link.offer() {
        Some(_) => ServerNeeded::NoModelForLanguages,
        None => match link.down() {
            Some(down) => why(Blocked::Down(down), credential),
            None => ServerNeeded::Unknown,
        },
    })
}

/// Whether the model the app knows as `model_id`, whose files aren't on this
/// computer, may be chosen: the server behind `link` offers it for whole
/// recordings now. A server still connecting doesn't count: a choice is
/// made against what is known.
pub fn may_select_without_files(link: Option<&dyn ServerLink>, model_id: &str) -> bool {
    crate::catalog::catalog_id(model_id).is_some_and(|catalog_id| {
        link.is_some_and(|link| {
            link.wanted() && crate::speech_server::offers_whole(link, catalog_id)
        })
    })
}

/// Whether a chosen model whose files are gone stays chosen: while the
/// settings use a server, of either kind, a model of the catalog stays,
/// for the server to hold. Without one, or for a file of the user's, the
/// choice is cleared as it was before there were servers.
pub fn keeps_selection_without_files(settings: &AppSettings, model_id: &str) -> bool {
    crate::catalog::catalog_id(model_id).is_some() && uses_a_server(settings)
}

/// Whether the settings use a server, of either kind.
fn uses_a_server(settings: &AppSettings) -> bool {
    crate::speech_server::server_in_use(settings).is_some()
        || crate::sharplight_server::sharplight_in_use(settings).is_some()
}

/// Whether deleting the files of the chosen model `model_id` keeps it
/// chosen, for the server to hold: the start's rule
/// ([`keeps_selection_without_files`]), unless the server's offer is known
/// and doesn't have the model for whole recordings, where nothing would
/// transcribe with it. While the offer isn't known (no session open, the
/// server away for a moment) the choice stays. A choice for this computer stays
/// chosen too, so that nothing puts a server's model in its place, and with
/// it a file of the person's own while the settings use a server. The question before the
/// delete (`model_removal::speech_model_users`) and the delete itself
/// (`model_removal::delete_model`) both ask this.
pub fn keeps_selection_at_delete(
    settings: &AppSettings,
    link: Option<&dyn ServerLink>,
    model_id: &str,
) -> bool {
    let offer_lacks_it = || {
        let Some(catalog_id) = crate::catalog::catalog_id(model_id) else {
            return false;
        };
        link.filter(|link| link.wanted()).is_some_and(|link| {
            link.offer().is_some() && !crate::speech_server::offers_whole(link, catalog_id)
        })
    };
    crate::model_choice::stays_here(model_id)
        || (crate::model_choice::only_here(model_id) && uses_a_server(settings))
        || (keeps_selection_without_files(settings, model_id) && !offer_lacks_it())
}

/// The error of a transcription that couldn't run: its model has no files
/// on this computer, and the server didn't take or didn't run the
/// recording. The dictation's end says so (`ServerNeededForDictation`),
/// with why as the link knows it then, and keeps the recording for
/// "Transcribe Again".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerNeededForModel {
    /// The model, by the id the app knows it under.
    pub model: String,
}

impl fmt::Display for ServerNeededForModel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "the model '{}' has no files on this computer, and the server didn't transcribe",
            crate::model_choice::for_log(&self.model)
        )
    }
}

impl std::error::Error for ServerNeededForModel {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::speech_server::testing::{offered, FakeLink};

    /// The catalog's Parakeet Ultra, by its id in the catalog.
    const ULTRA: &str = "parakeet-ultra";
    const PREVIEW: &str = "nemotron-3.5-asr-streaming-0.6b";

    /// The id the app knows the catalog's model `catalog_id` under.
    fn app_id(catalog_id: &str) -> &'static str {
        crate::catalog::app_model_id(catalog_id).expect("a model of the catalog")
    }

    fn takes(link: &FakeLink) -> Option<Result<(), Blocked>> {
        takes_without_files(Some(link), app_id(ULTRA))
    }

    #[test]
    fn a_server_that_offers_the_model_takes_a_dictation_without_files() {
        let link = FakeLink::default();
        link.connected(vec![offered(ULTRA, false, true)]);
        assert_eq!(takes(&link), Some(Ok(())));
    }

    #[test]
    fn a_server_still_connecting_takes_it_until_the_link_knows_it_down() {
        let link = FakeLink::default();
        link.set();
        assert_eq!(takes(&link), Some(Ok(())));
        for down in [
            ServerDown::Unreachable,
            ServerDown::Unauthorized,
            ServerDown::Refused,
            ServerDown::Busy,
        ] {
            link.down_for(down);
            assert_eq!(takes(&link), Some(Err(Blocked::Down(down))), "{down:?}");
        }
    }

    #[test]
    fn a_server_that_does_not_offer_the_model_for_whole_recordings_does_not_take_it() {
        let link = FakeLink::default();
        link.connected(vec![
            offered(ULTRA, true, false),
            offered(PREVIEW, true, false),
        ]);
        assert_eq!(takes(&link), Some(Err(Blocked::NotOffered)));
        link.connected(Vec::new());
        assert_eq!(takes(&link), Some(Err(Blocked::NotOffered)));
    }

    #[test]
    fn without_a_server_in_use_nothing_takes_it() {
        assert_eq!(
            takes_without_files(None, app_id(ULTRA)),
            Some(Err(Blocked::NoServer))
        );
        // A link whose settings name no server.
        let link = FakeLink::default();
        assert_eq!(takes(&link), Some(Err(Blocked::NoServer)));
        link.connected(vec![offered(ULTRA, false, true)]);
        link.off();
        assert_eq!(takes(&link), Some(Err(Blocked::NoServer)));
    }

    #[test]
    fn a_model_no_server_gets_is_this_computers_to_miss() {
        let link = FakeLink::default();
        link.connected(vec![
            offered("my-finetune.gguf", false, true),
            offered(ULTRA, false, true),
        ]);
        let missing = Some(Err(Blocked::ChosenHere));
        assert_eq!(
            takes_without_files(Some(&link), "my-finetune.gguf"),
            missing
        );
        let here = crate::model_choice::on_this_computer(app_id(ULTRA));
        assert_eq!(takes_without_files(Some(&link), &here), missing);
        assert_eq!(takes_without_files(None, &here), missing);
        // Without a server a file of the person's own goes as before.
        assert_eq!(takes_without_files(None, "my-finetune.gguf"), None);
    }

    /// Finding 4 of the sidecar's
    /// qa/2026-12-11_1606_auftrag-onboarding-fehler-beheben.md: without a
    /// model on the server's way the start said "No Model Selected" and sent
    /// the tester to Models, where nothing helps. The server in use says
    /// why none writes; without one, nothing changes.
    #[test]
    fn without_a_model_the_server_in_use_says_why_none_writes() {
        use ServerCredential::*;
        assert_eq!(without_files(None, Nothing, ""), None);
        let link = FakeLink::default();
        assert_eq!(without_files(Some(&link), Nothing, ""), None);
        // Signed in, waiting for the unlock.
        link.down_for(ServerDown::Unauthorized);
        assert_eq!(
            without_files(Some(&link), NotUnlocked, ""),
            Some(Err(ServerNeeded::NotUnlocked))
        );
        link.down_for(ServerDown::Unreachable);
        assert_eq!(
            without_files(Some(&link), SignedIn, ""),
            Some(Err(ServerNeeded::Unreachable))
        );
        // Let in, and still no model: none for his languages.
        link.connected(vec![offered(ULTRA, false, true)]);
        assert_eq!(
            without_files(Some(&link), SignedIn, ""),
            Some(Err(ServerNeeded::NoModelForLanguages))
        );
        // Switched off: as before.
        link.off();
        assert_eq!(without_files(Some(&link), SignedIn, ""), None);
    }

    #[test]
    fn why_names_the_sign_in_when_the_server_refuses_the_app() {
        use ServerCredential::*;
        let refused = Blocked::Down(ServerDown::Unauthorized);
        assert_eq!(why(refused, Nothing), ServerNeeded::NotSignedIn);
        assert_eq!(why(refused, NotUnlocked), ServerNeeded::NotUnlocked);
        assert_eq!(why(refused, Expired), ServerNeeded::SignInExpired);
        // A token the server refuses: not let in (any more), not a key.
        assert_eq!(why(refused, SignedIn), ServerNeeded::NotUnlocked);
        for credential in [AccessKey, PastedKey] {
            assert_eq!(
                why(refused, credential),
                ServerNeeded::KeyRefused,
                "{credential:?}"
            );
        }
    }

    /// Not let in yet, a sign-in ended or set up wrongly, or what the app
    /// asks with refused: nothing goes to the server until the person (or
    /// its operator) acts. Without a sign-in or a key the app asks all the
    /// same, and only a server that refused it shuts the person out: one of
    /// one's own may ask for nothing. Away for a moment, busy, or a session
    /// open: it may come back within a dictation's wait.
    #[test]
    fn a_server_shuts_the_person_out_until_they_sign_in_not_while_away() {
        use ServerCredential::*;
        let mut wrong = Vec::new();
        for credential in [NotUnlocked, Expired, Misconfigured] {
            for down in [
                None,
                Some(ServerDown::Unreachable),
                Some(ServerDown::Unauthorized),
            ] {
                if !shut_out(down, credential) {
                    wrong.push(format!("{credential:?} {down:?}: not shut out"));
                }
            }
        }
        for credential in [Nothing, AccessKey, PastedKey, SignedIn] {
            if !shut_out(Some(ServerDown::Unauthorized), credential) {
                wrong.push(format!("{credential:?} refused: not shut out"));
            }
            for down in [
                None,
                Some(ServerDown::Unreachable),
                Some(ServerDown::Busy),
                Some(ServerDown::Refused),
            ] {
                if shut_out(down, credential) {
                    wrong.push(format!("{credential:?} {down:?}: shut out"));
                }
            }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    #[test]
    fn why_names_what_the_link_knows_whatever_the_sign_in() {
        use ServerCredential::*;
        for credential in [
            AccessKey,
            Nothing,
            PastedKey,
            SignedIn,
            NotUnlocked,
            Expired,
        ] {
            let said = |blocked| why(blocked, credential);
            assert_eq!(said(Blocked::NoServer), ServerNeeded::NoServer);
            assert_eq!(
                said(Blocked::Down(ServerDown::Unreachable)),
                ServerNeeded::Unreachable
            );
            assert_eq!(said(Blocked::Down(ServerDown::Busy)), ServerNeeded::Busy);
            assert_eq!(
                said(Blocked::Down(ServerDown::Refused)),
                ServerNeeded::Unknown
            );
            assert_eq!(said(Blocked::NotOffered), ServerNeeded::NotOffered);
        }
    }

    /// At a dictation's start only what the server takes counts: a reason
    /// kept from an earlier dictation's refused piece doesn't refuse the
    /// next one, which may well go through.
    #[test]
    fn a_refused_piece_does_not_refuse_the_next_dictation_at_its_start() {
        use ServerCredential::*;
        let link = FakeLink::default();
        link.connected(vec![offered(ULTRA, false, true)]);
        for refused in [
            ServerDown::Busy,
            ServerDown::Unreachable,
            ServerDown::Unauthorized,
        ] {
            link.piece_refused(Some(refused));
            for credential in [PastedKey, SignedIn, Expired] {
                assert_eq!(
                    without_files(Some(&link), credential, app_id(ULTRA)),
                    Some(Ok(())),
                    "{refused:?}, {credential:?}"
                );
            }
        }
    }

    /// At the end of the dictation the piece belongs to, the reason the
    /// server refused it is what the person reads.
    #[test]
    fn the_end_of_a_dictation_names_why_the_server_refused_its_piece() {
        use ServerCredential::*;
        let link = FakeLink::default();
        link.connected(vec![offered(ULTRA, false, true)]);
        assert_eq!(
            why_not_written(Some(&link), PastedKey, app_id(ULTRA)),
            ServerNeeded::Unknown
        );
        for (refused, credential, reason) in [
            (ServerDown::Busy, PastedKey, ServerNeeded::Busy),
            (ServerDown::Unreachable, SignedIn, ServerNeeded::Unreachable),
            (
                ServerDown::Unauthorized,
                SignedIn,
                ServerNeeded::NotUnlocked,
            ),
            (
                ServerDown::Unauthorized,
                Expired,
                ServerNeeded::SignInExpired,
            ),
        ] {
            link.piece_refused(Some(refused));
            assert_eq!(
                why_not_written(Some(&link), credential, app_id(ULTRA)),
                reason,
                "{refused:?}"
            );
        }
        // A model the server doesn't offer stays what it is.
        assert_eq!(
            why_not_written(Some(&link), PastedKey, app_id(PREVIEW)),
            ServerNeeded::NotOffered
        );
        // The server down: why, as at the start.
        link.down_for(ServerDown::Busy);
        assert_eq!(
            why_not_written(Some(&link), PastedKey, app_id(ULTRA)),
            ServerNeeded::Busy
        );
    }

    /// The link's ask after a refused piece may get no answer: the server
    /// that refused the piece was reached, so its reason is said, and only
    /// the next dictation's start hears that it isn't reached now.
    #[test]
    fn a_server_lost_after_it_refused_the_piece_is_said_to_have_refused_it() {
        use ServerCredential::*;
        for (refused, down, reason) in [
            (
                Some(ServerDown::Busy),
                ServerDown::Unreachable,
                ServerNeeded::Busy,
            ),
            (
                Some(ServerDown::Unauthorized),
                ServerDown::Unreachable,
                ServerNeeded::NotUnlocked,
            ),
            (
                Some(ServerDown::Unreachable),
                ServerDown::Unreachable,
                ServerNeeded::Unreachable,
            ),
            (None, ServerDown::Unreachable, ServerNeeded::Unreachable),
            // What the server itself answered since is newer.
            (
                Some(ServerDown::Busy),
                ServerDown::Unauthorized,
                ServerNeeded::NotUnlocked,
            ),
            (
                Some(ServerDown::Unauthorized),
                ServerDown::Busy,
                ServerNeeded::Busy,
            ),
        ] {
            let link = FakeLink::default();
            link.down_for(down);
            link.piece_refused(refused);
            let recognition = crate::speech_server::ServerRecognition::new(
                std::sync::Arc::new(crate::recognition::testing::RecordingRuns::default()),
                std::sync::Arc::new(link.clone()),
            )
            .with_credential(std::sync::Arc::new(|| SignedIn));
            assert_eq!(
                why_not_written(Some(&link), SignedIn, app_id(ULTRA)),
                reason,
                "{refused:?}, then {down:?}"
            );
            assert_eq!(
                recognition.reason(),
                reason,
                "the notice: {refused:?}, then {down:?}"
            );
            assert_eq!(
                without_files(Some(&link), SignedIn, app_id(ULTRA)),
                Some(Err(why(Blocked::Down(down), SignedIn))),
                "the next dictation's start: {refused:?}, then {down:?}"
            );
        }
    }

    /// A sign-in the server's side set up in a way that can't work is no
    /// person "not let in": the page Server's sentence, everywhere.
    #[test]
    fn a_sign_in_set_up_wrongly_is_said_as_such() {
        assert_eq!(
            why(
                Blocked::Down(ServerDown::Unauthorized),
                ServerCredential::Misconfigured
            ),
            ServerNeeded::SignInMisconfigured
        );
    }

    #[test]
    fn without_files_says_why_with_the_sign_in() {
        let link = FakeLink::default();
        link.down_for(ServerDown::Unauthorized);
        assert_eq!(
            without_files(Some(&link), ServerCredential::Nothing, app_id(ULTRA)),
            Some(Err(ServerNeeded::NotSignedIn))
        );
        link.connected(vec![offered(ULTRA, false, true)]);
        assert_eq!(
            without_files(Some(&link), ServerCredential::Nothing, app_id(ULTRA)),
            Some(Ok(()))
        );
    }

    #[test]
    fn the_notices_detail_names_each_reason_by_an_id_of_its_own() {
        let ids: Vec<&str> = ServerNeeded::ALL.iter().map(ServerNeeded::id).collect();
        assert_eq!(
            ids,
            vec![
                "no_server",
                "not_here",
                "not_signed_in",
                "not_unlocked",
                "sign_in_expired",
                "sign_in_misconfigured",
                "key_refused",
                "unreachable",
                "busy",
                "not_offered",
                "no_model_for_languages",
                "unknown",
            ]
        );
    }

    #[test]
    fn a_model_without_files_may_be_chosen_only_while_the_server_offers_it() {
        let link = FakeLink::default();
        assert!(!may_select_without_files(None, app_id(ULTRA)));
        assert!(!may_select_without_files(Some(&link), app_id(ULTRA)));
        link.set();
        assert!(
            !may_select_without_files(Some(&link), app_id(ULTRA)),
            "still connecting"
        );
        link.connected(vec![offered(ULTRA, false, true)]);
        assert!(may_select_without_files(Some(&link), app_id(ULTRA)));
        assert!(
            !may_select_without_files(Some(&link), app_id(PREVIEW)),
            "not offered"
        );
        link.down_for(ServerDown::Unauthorized);
        assert!(!may_select_without_files(Some(&link), app_id(ULTRA)));
        link.connected(vec![offered("my-finetune.gguf", false, true)]);
        assert!(!may_select_without_files(Some(&link), "my-finetune.gguf"));
    }

    #[test]
    fn a_choice_without_files_stays_while_the_settings_use_a_server() {
        let ultra = app_id(ULTRA);
        let mut settings = crate::settings::get_default_settings();
        // As the settings come: a DanyWhere server, and no address.
        assert!(!keeps_selection_without_files(&settings, ultra));
        settings.server_address = "wss://studio.example:8443".to_string();
        assert!(keeps_selection_without_files(&settings, ultra));
        assert!(
            !keeps_selection_without_files(&settings, "my-finetune.gguf"),
            "a file of the user's"
        );
        settings.server_enabled = false;
        assert!(!keeps_selection_without_files(&settings, ultra));
        // A Sharplight server, with its address as it comes.
        let mut settings = crate::settings::get_default_settings();
        settings.server_kind = crate::sharplight_server::ServerKind::Sharplight;
        assert!(keeps_selection_without_files(&settings, ultra));
        settings.server_enabled = false;
        assert!(!keeps_selection_without_files(&settings, ultra));
    }

    #[test]
    fn the_detail_says_where_this_computer_runs_no_speech_models() {
        assert_eq!(ServerNeeded::Busy.detail(true), "busy");
        assert_eq!(ServerNeeded::Busy.detail(false), "busy/server_only");
    }

    #[test]
    fn the_error_names_the_model() {
        let error = anyhow::Error::new(ServerNeededForModel {
            model: "a-model".to_string(),
        });
        assert!(error.to_string().contains("'a-model'"), "{error}");
        assert_eq!(
            error.downcast_ref::<ServerNeededForModel>(),
            Some(&ServerNeededForModel {
                model: "a-model".to_string()
            })
        );
    }
}
