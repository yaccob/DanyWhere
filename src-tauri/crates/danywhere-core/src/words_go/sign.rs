//! DanyWhere: the overlay's sign for where a dictation's text goes
//! (`src/overlay/TextSign.tsx`), beside the cloud for its audio
//! ([`crate::server_sign`]) (user, 2026-12-16, on the draft "Das Overlay
//! zeigt auch, wohin der Text geht", way 2):
//!
//! - **➤ with the receiver's name** where the text goes to somebody else
//!   than the server that gets the audio: a provider asked from here, a
//!   server that gets the text only, a provider a server hands it on to.
//! - **No ➤ where audio and text go to the same server**: one cloud, whose
//!   sentence names both ([`TextSign::with_audio`]).
//! - **Nothing where the text stays here**: no sign for "everything stays
//!   here".
//! - **What goes along with the text** (earlier dictations, the selected
//!   text, the collected pieces) goes to whom its post-processing goes to
//!   ([`TextSign::along`]); their signs name the receiver or say that it
//!   stays on this computer.
//!
//! The sign decides nothing of its own: where the text goes is
//! [`super::text_goes`]'s answer for the dictation as it runs (or
//! [`super::fallen_back`]'s once the server didn't post-process and the
//! profile's provider takes over from here), and whether the audio goes to
//! a server is the cloud's ([`crate::server_sign::ServerSign`]).

use serde::{Deserialize, Serialize};
use specta::Type;

use super::{Asked, Recipient, ServerSide, TextGoes, TextTo};
use crate::post_process_place::ServerOffer;
use crate::server_sign::ServerSign;
use crate::settings::AppSettings;

/// What the text goes out for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum Purpose {
    /// The dictation's post-processing.
    PostProcessing,
    /// The check of the word lists' names.
    NameCheck,
}

/// Who gets the text, and the server it goes by on the way.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct Receiver {
    /// Whom it reaches in the end, the name ➤ shows.
    pub to: Recipient,
    /// The server it goes by, which hands it on to [`Self::to`]; `None`:
    /// straight from this computer.
    pub via: Option<Recipient>,
}

/// ➤: the text goes to somebody else than the server that gets the audio.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct SentText {
    pub receiver: Receiver,
    pub purpose: Purpose,
    /// The server was to post-process it and didn't: the profile's provider
    /// takes it from this computer now.
    pub fallback: bool,
}

/// What the overlay shows of a dictation's text; [`Default`]: it stays on
/// this computer, and nothing shows.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct TextSign {
    /// ➤ with the receiver's name; `None`: no ➤.
    pub sent: Option<SentText>,
    /// The server that gets the audio gets the text too, for this: the
    /// cloud's sentence names both; `None`: the cloud is the audio's alone.
    pub with_audio: Option<Purpose>,
    /// Whom earlier dictations, the selected text and the collected pieces
    /// go to with the post-processing; `None`: they stay on this computer.
    pub along: Option<Receiver>,
    /// The other receivers of the runs on the overlay's board whose text
    /// goes out or may go out (`server_sign::told`), behind
    /// [`Self::sent`]'s, each once: ➤ names them all.
    #[serde(default)]
    pub others: Vec<SentText>,
}

impl TextSign {
    /// Whether any of the text leaves this computer by this sign.
    pub fn goes_out(&self) -> bool {
        self.sent.is_some() || self.with_audio.is_some() || !self.others.is_empty()
    }
}

/// Whether the cloud `audio` says that the dictation's audio goes to the
/// server in use, or went there: a text for "the server" goes to the same
/// one. A recording that waits in History goes nowhere now.
pub fn audio_at_server(audio: Option<&ServerSign>) -> bool {
    matches!(
        audio,
        Some(
            ServerSign::DanywhereServer | ServerSign::Server { .. } | ServerSign::PartlySent { .. }
        )
    )
}

/// Where the text of a run with `settings` goes while its audio has the
/// cloud `audio` (`words_go::text_goes` with `Asked::Running`), with what
/// the server offers now (`offer`); `post_process`: whether it
/// post-processes; `model_takes_vocabulary`: whether its speech model takes
/// the word lists when it decodes on this computer
/// (`ModelInfo::supports_vocabulary`); `server_takes_vocabulary`: whether
/// the server in use gives them to it (a Sharplight server's map says so,
/// `MapModel::takes_prompt`; never a DanyWhere server, whose runs get their
/// language and nothing else). The app's port and the tests' ask this one
/// function.
///
/// The check is asked as it counts the run at its end: the server heard
/// the transcript only where it writes it (`ServerSide::of`), never where
/// only the live preview or a part went there ([`server_writes`]); and the
/// model takes the word lists as whoever writes the transcript gives them
/// to it. `shut_out`: the server lets the person in only after a sign-in or
/// a key (`ServerSide::shut_out`).
pub fn text_of_run(
    settings: &AppSettings,
    offer: Option<ServerOffer>,
    shut_out: bool,
    post_process: bool,
    audio: Option<&ServerSign>,
    model_takes_vocabulary: bool,
    server_takes_vocabulary: bool,
) -> TextGoes {
    let writes = server_writes(audio);
    let server = ServerSide {
        offer,
        heard_there: writes,
        shut_out,
    };
    super::text_goes(
        settings,
        &server,
        Asked::Running {
            post_process,
            takes_vocabulary: if writes {
                server_takes_vocabulary
            } else {
                model_takes_vocabulary
            },
        },
    )
}

/// Whether the cloud `audio` says that a server writes the run's whole
/// transcript: it holds the model. Audio of which only a part went out
/// ([`ServerSign::PartlySent`]: the live preview, a piece, a run that
/// failed) leaves the transcript this computer's.
pub fn server_writes(audio: Option<&ServerSign>) -> bool {
    matches!(
        audio,
        Some(ServerSign::DanywhereServer | ServerSign::Server { .. })
    )
}

/// The sign of a dictation whose text goes where `text` says, while its
/// audio has the cloud `audio`; `fallback`: `text` is the way back from
/// this computer after the server didn't post-process.
pub fn text_sign(text: &TextGoes, audio: Option<&ServerSign>, fallback: bool) -> TextSign {
    // A recording that waits in History is neither transcribed nor
    // post-processed now: nothing of its text goes anywhere. A text the
    // profile's provider took over has a transcript, and goes.
    if !fallback && matches!(audio, Some(ServerSign::Waiting { .. })) {
        return TextSign::default();
    }
    let at_server = audio_at_server(audio);
    // A running dictation either post-processes or may get the check, not
    // both (`word_list_check`); the post-processing is what it asked for.
    let Some((to, purpose)) = text
        .post_processing
        .as_ref()
        .map(|to| (to, Purpose::PostProcessing))
        .or_else(|| text.name_check.as_ref().map(|to| (to, Purpose::NameCheck)))
    else {
        return TextSign::default();
    };
    let receiver = match to {
        TextTo::Provider { provider } => Receiver {
            to: provider.clone(),
            via: None,
        },
        TextTo::Server { server } => Receiver {
            to: server.clone(),
            via: None,
        },
        TextTo::ServerOnTo { server, provider } => Receiver {
            to: provider.clone(),
            via: Some(server.clone()),
        },
    };
    // Only the post-processing carries what goes along; the check sends the
    // transcript and the candidates alone (`Job::name_check`).
    let along = (purpose == Purpose::PostProcessing).then(|| receiver.clone());
    // Audio and text to the same server: one cloud that names both.
    if at_server && matches!(to, TextTo::Server { .. }) {
        return TextSign {
            sent: None,
            with_audio: Some(purpose),
            along,
            others: Vec::new(),
        };
    }
    TextSign {
        sent: Some(SentText {
            receiver,
            purpose,
            fallback,
        }),
        with_audio: None,
        along,
        others: Vec::new(),
    }
}
