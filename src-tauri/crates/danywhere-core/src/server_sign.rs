//! DanyWhere: the overlay's sign that a dictation's audio goes to a server
//! (`src/overlay/ServerSign.tsx`). The tray and the footer say in a line
//! where a dictation with the selected model is transcribed
//! ([`crate::dictation_place`]), but nobody looks there while speaking; the
//! overlay shows a small cloud from the recording's first moment instead.
//!
//! The sign says what this dictation does, not what the settings want:
//!
//! - **Where its audio goes from now on decides.** A model this computer
//!   holds shows nothing, one a server holds shows the server ([`Holder`],
//!   the transcription manager's `dictation_holder`). While a load is
//!   under way or was due at the model's next use before the dictation
//!   began (`Holder::Loading`: the server was reached again and the model
//!   goes back to it, say), while no engine holds a
//!   model yet, while an engine holds another model (the previous
//!   dictation's, where a profile has a model of its own) and while a
//!   server holds it although none is wanted any more, the place's rule
//!   says where the load puts it ([`crate::dictation_place::of`], which
//!   follows the same `speech_server::place_of` as the load).
//! - **A model a server holds whose run would hand it nothing** shows
//!   nothing where its files are here: a server the link found
//!   unreachable or busy (this computer takes the model back at once,
//!   `TranscriptionManager::server_away`), a sign-in to a Sharplight
//!   server that has ended (a run asks for its token before anything goes
//!   out, and gets none), a DanyWhere server that refuses the key or the
//!   session. A server that refuses a Sharplight key or sign-in gets the
//!   audio with the request it answers: the cloud stays. Why the server
//!   refused a dictation's piece is that dictation's alone
//!   (`ServerLink::refused_piece`), never the sign's: the next dictation's
//!   audio goes to the server all the same.
//! - **A server that can't take the model and no files here** show the
//!   cloud crossed out: the recording waits in History. Its words are the
//!   tray's for that place, with the same reason
//!   (`server_dictation::ServerNeeded`).
//! - **What went out stays said** ([`AudioSent`]): once audio of the
//!   dictation went to a server (its live preview ran there, a run or a
//!   piece reached it), a dictation this computer takes over shows
//!   [`ServerSign::PartlySent`] until it ends, and a crossed-out cloud says
//!   so too.
//! - **The sign is one dictation's.** A load that becomes due while the
//!   dictation is under way (the server was reached again in the middle)
//!   is the next dictation's: this one keeps what it holds, unless it loads
//!   again at its end (its profile changed), which shows as a load under
//!   way. And only the dictation's own runs and preview say its audio went
//!   out; History's "Transcribe Again" or an earlier dictation's run that
//!   ends late say nothing of it.
//! - **Only a server gets a sign**: whoever dictates on this computer sees
//!   the overlay as before.
//!
//! - **The sign is one run's**: it asks with the settings the run of audio
//!   is transcribed with ([`SignRun`]), a dictation's or the profile's a
//!   redo transcribes the recording again for, never another profile's
//!   ([`told`]).
//!
//! The app asks [`of`] on each of the tray's looks, which follow every
//! change of the link, the model and the settings, and at each run's start,
//! and tells the overlay when the sign changed ([`SignTold`], which the
//! app's `DictationState` keeps: `DictationState::dictation_profile` at a
//! run's start, `look_at_sign` in `src-tauri/src/dictation_place.rs` at the
//! tray's looks).

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::dictation_place::{own_service, DictationPlace, SelectedModel};
use crate::server_dictation::{ServerCredential, ServerNeeded};
use crate::settings::AppSettings;
use crate::sharplight_server::ServerKind;
use crate::speech_server::{ServerDown, ServerLink};

pub mod told;
pub use told::{RedoSign, RunAudio, SignPort, SignRun, SignTold, Signs};

/// Who holds a model now, and which, as the transcription knows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Holder {
    /// No engine holds a model: none is loaded yet.
    Nobody,
    /// A load is under way, or due at the model's next use (the server was
    /// reached again, a setting changed): whatever an engine still holds,
    /// the load puts the dictation's model where the place's rule says.
    Loading,
    /// This computer's speech helper holds the model `model_id`.
    Here { model_id: String },
    /// A server holds the model `model_id`.
    Server {
        model_id: String,
        /// The server's name when it took the model, where it was known.
        name: Option<String>,
        /// The model runs on this computer too, which takes it back when
        /// the server isn't reached.
        runs_here: bool,
    },
}

impl Holder {
    /// The model held; `None` while nobody holds one.
    pub fn model_id(&self) -> Option<&str> {
        match self {
            Holder::Nobody | Holder::Loading => None,
            Holder::Here { model_id } | Holder::Server { model_id, .. } => Some(model_id),
        }
    }
}

/// The overlay's sign for a dictation whose audio goes to a server; `None`
/// (no sign) while this computer transcribes it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ServerSign {
    /// DanyWhere's own server transcribes it.
    DanywhereServer,
    /// Another server transcribes it; its name.
    Server { name: String },
    /// The server is to transcribe it and can't now, for `reason`, as the
    /// tray's line and a dictation's notice name it, and the model's files
    /// aren't here: the recording waits in History. `sent`: part of its
    /// audio went to the server before.
    Waiting { reason: ServerNeeded, sent: bool },
    /// Part of the dictation's audio went to the server `to` (its live
    /// preview, a piece, a run that failed), and this computer transcribes
    /// it now: once audio went out, the overlay says so until the dictation
    /// ends.
    PartlySent { to: SentTo },
}

/// The server part of a dictation's audio went to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SentTo {
    /// DanyWhere's own server.
    DanywhereServer,
    /// Another server; its name.
    Server { name: String },
}

/// That audio of the dictation went to a server, as the transcription saw
/// it go: its live preview ran in the server, or a run or a piece reached
/// it. `name`: the server's name then, where it was known.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AudioSent {
    pub name: Option<String>,
}

/// The audio that went out as it counts for a run's sign (`sent`: the last
/// dictation's, as the transcription saw it, `AudioSent`): a dictation's run
/// counts its own; a redo outside a dictation counts none of it, since only
/// the redo's own audio is its, and the transcription counts none of a
/// redo's (`TranscriptionManager::dictation_named`).
pub fn sent_for_run(
    dictation: bool,
    sent: impl FnOnce() -> Option<AudioSent>,
) -> Option<AudioSent> {
    if dictation {
        sent()
    } else {
        None
    }
}

/// The sign for a dictation with `model`, whose model `holder` holds now,
/// with the server `settings` choose behind `link` and what the app asks it
/// with (`credential`); `sent`: audio of this dictation went to a server
/// already. Cheap, and it starts nothing.
pub fn of(
    settings: &AppSettings,
    link: Option<&dyn ServerLink>,
    model: &SelectedModel,
    credential: ServerCredential,
    holder: &Holder,
    sent: Option<&AudioSent>,
) -> Option<ServerSign> {
    let ahead = goes_to(settings, link, model, credential, holder);
    let Some(sent) = sent else {
        return ahead;
    };
    // What went out stays said until the dictation ends.
    match ahead {
        None => Some(ServerSign::PartlySent {
            to: if own_service(settings) {
                SentTo::DanywhereServer
            } else {
                SentTo::Server {
                    name: sent
                        .name
                        .clone()
                        .or_else(|| link.and_then(|link| link.name()))
                        .unwrap_or_default(),
                }
            },
        }),
        Some(ServerSign::Waiting { reason, .. }) => {
            Some(ServerSign::Waiting { reason, sent: true })
        }
        shown => shown,
    }
}

/// Whether the audio of a dictation with `model` goes to the server from now
/// on, to be transcribed there, asked as [`of`] is before anything went out:
/// where this says no, the sign shows no cloud but a crossed-out one. The
/// live preview asks it too: a server shows the words only of a recording
/// it transcribes (`danywhere_transcription::transcription`).
pub fn audio_goes_to_server(
    settings: &AppSettings,
    link: Option<&dyn ServerLink>,
    model: &SelectedModel,
    credential: ServerCredential,
    holder: &Holder,
) -> bool {
    matches!(
        goes_to(settings, link, model, credential, holder),
        Some(ServerSign::DanywhereServer | ServerSign::Server { .. })
    )
}

/// Where the dictation's audio goes from now on, by what it will do: the
/// sign of [`of`] before anything went out.
fn goes_to(
    settings: &AppSettings,
    link: Option<&dyn ServerLink>,
    model: &SelectedModel,
    credential: ServerCredential,
    holder: &Holder,
) -> Option<ServerSign> {
    let place = crate::dictation_place::of(settings, link, model, credential);
    let waiting = place.as_ref().and_then(waits_for);
    // A holder of another model (the previous dictation's, where a profile
    // has a model of its own) says nothing of this one: its load is still
    // to come, and the place's rule says where it goes. Nor does a server
    // that holds the model while no server is wanted any more (switched
    // off, its address gone): the model is loaded here at its next use.
    let wanted = link.is_some_and(|link| link.wanted());
    let holder = match holder {
        Holder::Server { .. } if !wanted => &Holder::Loading,
        Holder::Here { .. } | Holder::Server { .. } if holder.model_id() != Some(model.id) => {
            &Holder::Loading
        }
        _ => holder,
    };
    match holder {
        Holder::Here { .. } => None,
        Holder::Nobody | Holder::Loading => match place? {
            // The load goes to the server, and its run would hand it
            // nothing: this computer runs the model whose files are here.
            DictationPlace::DanywhereServer | DictationPlace::Server { .. }
                if model.files_here && !reaches_server(settings, link, credential) =>
            {
                None
            }
            DictationPlace::DanywhereServer => Some(ServerSign::DanywhereServer),
            DictationPlace::Server { name } => Some(ServerSign::Server { name }),
            _ => waiting.map(|reason| ServerSign::Waiting {
                reason,
                sent: false,
            }),
        },
        Holder::Server {
            name, runs_here, ..
        } => {
            if let Some(reason) = waiting {
                return Some(ServerSign::Waiting {
                    reason,
                    sent: false,
                });
            }
            if *runs_here && !reaches_server(settings, link, credential) {
                // This computer runs the audio, and none of it goes out.
                return None;
            }
            Some(if own_service(settings) {
                ServerSign::DanywhereServer
            } else {
                ServerSign::Server {
                    name: name
                        .clone()
                        .or_else(|| link.and_then(|link| link.name()))
                        .unwrap_or_default(),
                }
            })
        }
    }
}

/// Whether a run with the model a server holds would hand it audio, as the
/// link and the sign-in say now ([`run_hands_audio`]); `false` without a
/// link.
fn reaches_server(
    settings: &AppSettings,
    link: Option<&dyn ServerLink>,
    credential: ServerCredential,
) -> bool {
    // Not a refused piece's reason (`ServerLink::refused_piece`): that is
    // its own dictation's.
    run_hands_audio(
        settings.server_kind,
        link.and_then(|link| link.last_down()),
        credential == ServerCredential::Expired,
    )
}

/// Whether a run of a model whose files are here hands the server of `kind`
/// its audio now, as the link says (`down`: why it found the server away,
/// `ServerLink::last_down`) and the sign-in (`sign_in_ended`: a sign-in to a
/// Sharplight server that has run its time). Where it doesn't, the run
/// sends nothing and this computer runs the audio at once.
///
/// The one answer to "does audio go out for this run": the overlay's sign
/// asks it ([`of`]), and so do the runs that send the audio, a Sharplight
/// server's (`SharplightRuns::run`) and a DanyWhere server's (`ServerRuns`'
/// `run`), before anything goes out.
///
/// - **A Sharplight server** gets nothing while its link found it away for
///   any reason (not reached, busy, the key or the token refused, a person
///   not let in), nor where the sign-in has ended: a run asks for its token
///   first and gets none.
/// - **A DanyWhere server** that refuses the key or the session opens none,
///   and a run would wait for one in vain. A busy one is asked again, and
///   one not reached is dialled again while the run waits three seconds for
///   a session (right after sleep or a change of the network the server
///   often gets the dictation after all): a session may open in time.
pub fn run_hands_audio(kind: ServerKind, down: Option<ServerDown>, sign_in_ended: bool) -> bool {
    match kind {
        ServerKind::Sharplight => !sign_in_ended && down.is_none(),
        ServerKind::Danywhere => {
            !matches!(down, Some(ServerDown::Unauthorized | ServerDown::Refused))
        }
    }
}

/// Why the recording waits in History at `place`; `None` where it doesn't.
fn waits_for(place: &DictationPlace) -> Option<ServerNeeded> {
    match place {
        DictationPlace::WaitsInHistory { reason } => Some(*reason),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sharplight_server::ServerKind;
    use crate::speech_server::testing::{offered, FakeLink, SERVER_NAME};

    /// A model of the catalog that the server writes text with.
    const TEXT: &str = "parakeet-ultra";

    fn model(files_here: bool) -> SelectedModel<'static> {
        SelectedModel {
            id: crate::catalog::app_model_id(TEXT).expect("a model of the catalog"),
            name: "Parakeet Ultra",
            files_here,
            files_idle: false,
        }
    }

    fn sharplight_at(address: &str) -> AppSettings {
        let mut settings = crate::settings::get_default_settings();
        settings.server_kind = ServerKind::Sharplight;
        settings.sharplight_address = address.to_string();
        settings
    }

    /// Another server than DanyWhere's own.
    fn other_server() -> AppSettings {
        sharplight_at("https://sharplight.example/v1")
    }

    fn serving() -> FakeLink {
        let link = FakeLink::default();
        link.connected(vec![offered(TEXT, false, true)]);
        link
    }

    fn unreachable() -> FakeLink {
        let link = FakeLink::default();
        link.down_for(ServerDown::Unreachable);
        link
    }

    fn sign(
        settings: &AppSettings,
        link: &FakeLink,
        files_here: bool,
        holder: Holder,
    ) -> Option<ServerSign> {
        of(
            settings,
            Some(link),
            &model(files_here),
            ServerCredential::AccessKey,
            &holder,
            None,
        )
    }

    /// A model of the catalog the server doesn't offer in these tests.
    const OTHER: &str = "whisper-large-v3-turbo";

    fn id_of(model: &str) -> String {
        crate::catalog::app_model_id(model)
            .expect("a model of the catalog")
            .to_string()
    }

    /// A server holds the dictation's model.
    fn server(runs_here: bool) -> Holder {
        Holder::Server {
            model_id: id_of(TEXT),
            name: Some(SERVER_NAME.to_string()),
            runs_here,
        }
    }

    /// This computer holds the dictation's model.
    fn here() -> Holder {
        Holder::Here {
            model_id: id_of(TEXT),
        }
    }

    fn named() -> Option<ServerSign> {
        Some(ServerSign::Server {
            name: SERVER_NAME.to_string(),
        })
    }

    #[test]
    fn server_sign_shows_the_server_that_is_reached_and_holds_the_model() {
        let link = serving();
        for files_here in [true, false] {
            assert_eq!(
                sign(&other_server(), &link, files_here, server(files_here)),
                named(),
                "files here: {files_here}"
            );
            assert_eq!(
                sign(
                    &sharplight_at("https://api.danywhere.net/v1"),
                    &link,
                    files_here,
                    server(files_here)
                ),
                Some(ServerSign::DanywhereServer)
            );
        }
    }

    #[test]
    fn server_sign_shows_the_server_from_the_first_moment_while_the_model_loads() {
        // The load puts the model where the place's rule says.
        assert_eq!(
            sign(&other_server(), &serving(), true, Holder::Nobody),
            named()
        );
        assert_eq!(
            sign(
                &sharplight_at("https://api.danywhere.net/v1"),
                &serving(),
                false,
                Holder::Nobody
            ),
            Some(ServerSign::DanywhereServer)
        );
    }

    #[test]
    fn server_sign_is_none_where_this_computer_holds_the_model() {
        // Whatever the server would do: the model is here.
        for link in [serving(), unreachable(), FakeLink::default()] {
            assert_eq!(sign(&other_server(), &link, true, here()), None);
        }
    }

    #[test]
    fn server_sign_is_none_without_a_server() {
        let settings = crate::settings::get_default_settings();
        let off = FakeLink::default();
        assert_eq!(sign(&settings, &off, true, Holder::Nobody), None);
        assert_eq!(sign(&settings, &off, true, here()), None);
        assert_eq!(
            of(
                &settings,
                None,
                &model(true),
                ServerCredential::AccessKey,
                &Holder::Nobody,
                None
            ),
            None
        );
    }

    #[test]
    fn server_sign_is_none_once_a_busy_server_leaves_the_model_to_this_computer() {
        let link = FakeLink::default();
        link.down_for(ServerDown::Busy);
        assert_eq!(sign(&other_server(), &link, true, server(true)), None);
        assert_eq!(sign(&other_server(), &link, true, here()), None);
    }

    #[test]
    fn server_sign_is_none_once_an_unreached_server_leaves_the_model_to_this_computer() {
        let link = unreachable();
        // The server held it when the link found it away: this computer
        // takes it back at once, and holds it after.
        assert_eq!(sign(&other_server(), &link, true, server(true)), None);
        assert_eq!(sign(&other_server(), &link, true, here()), None);
        // Its load isn't through yet: it goes here.
        assert_eq!(sign(&other_server(), &link, true, Holder::Nobody), None);
    }

    #[test]
    fn server_sign_says_the_recording_waits_where_an_unreached_server_holds_a_model_without_files()
    {
        let link = unreachable();
        let waiting = Some(ServerSign::Waiting {
            reason: ServerNeeded::Unreachable,
            sent: false,
        });
        assert_eq!(sign(&other_server(), &link, false, server(false)), waiting);
        assert_eq!(sign(&other_server(), &link, false, Holder::Nobody), waiting);
    }

    #[test]
    fn server_sign_waits_for_a_sign_in_as_the_trays_line_says() {
        let link = FakeLink::default();
        link.down_for(ServerDown::Unauthorized);
        let settings = sharplight_at("https://api.danywhere.net/v1");
        for (credential, reason) in [
            (ServerCredential::Nothing, ServerNeeded::NotSignedIn),
            (ServerCredential::Expired, ServerNeeded::SignInExpired),
            (ServerCredential::NotUnlocked, ServerNeeded::NotUnlocked),
        ] {
            assert_eq!(
                of(
                    &settings,
                    Some(&link),
                    &model(false),
                    credential,
                    &Holder::Nobody,
                    None
                ),
                Some(ServerSign::Waiting {
                    reason,
                    sent: false
                }),
                "{credential:?}"
            );
        }
    }

    /// A refused piece's reason is its own dictation's: while the server
    /// holds the model, the next dictation's audio goes there, and the
    /// cloud shows it, files here or not.
    #[test]
    fn server_sign_shows_the_server_that_holds_the_model_whatever_a_piece_was_refused_for() {
        let link = serving();
        for refused in [
            ServerDown::Busy,
            ServerDown::Unreachable,
            ServerDown::Unauthorized,
        ] {
            link.piece_refused(Some(refused));
            for files_here in [true, false] {
                // From the recording's start on: while the load is due and
                // once the server holds the model.
                for holder in [Holder::Nobody, Holder::Loading, server(files_here)] {
                    assert_eq!(
                        sign(&other_server(), &link, files_here, holder.clone()),
                        named(),
                        "{refused:?}, files here: {files_here}, {holder:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn server_sign_follows_the_server_that_is_reached_again() {
        let link = unreachable();
        assert_eq!(
            sign(&other_server(), &link, false, server(false)),
            Some(ServerSign::Waiting {
                reason: ServerNeeded::Unreachable,
                sent: false
            })
        );
        link.connected(vec![offered(TEXT, false, true)]);
        assert_eq!(sign(&other_server(), &link, false, server(false)), named());
    }

    #[test]
    fn server_sign_names_the_server_the_link_names_where_the_load_knew_none() {
        let link = serving();
        let holder = Holder::Server {
            model_id: id_of(TEXT),
            name: None,
            runs_here: true,
        };
        assert_eq!(sign(&other_server(), &link, true, holder), named());
    }

    /// A profile with a model of its own starts a dictation while the
    /// previous dictation's model is still held: until its load is through,
    /// the place's rule speaks for it, as in its first moment.
    #[test]
    fn server_sign_is_none_while_a_server_holds_another_model_and_this_computer_runs_the_dictations(
    ) {
        let link = FakeLink::default();
        link.connected(vec![offered(OTHER, false, true)]);
        let previous = Holder::Server {
            model_id: id_of(OTHER),
            name: Some(SERVER_NAME.to_string()),
            runs_here: true,
        };
        assert_eq!(sign(&other_server(), &link, true, previous), None);
    }

    #[test]
    fn server_sign_shows_the_server_while_this_computer_holds_another_model_and_the_server_runs_the_dictations(
    ) {
        let previous = Holder::Here {
            model_id: id_of(OTHER),
        };
        assert_eq!(sign(&other_server(), &serving(), true, previous), named());
    }

    /// With the server switched off, the model a server still holds is
    /// loaded here at its next use: the dictation's audio stays here.
    #[test]
    fn server_sign_is_none_once_no_server_is_wanted_although_one_still_holds_the_model() {
        let link = serving();
        link.off();
        for files_here in [true, false] {
            assert_eq!(
                sign(&other_server(), &link, files_here, server(files_here)),
                None,
                "files here: {files_here}"
            );
        }
        assert_eq!(
            of(
                &other_server(),
                None,
                &model(true),
                ServerCredential::AccessKey,
                &server(true),
                None
            ),
            None
        );
    }

    fn signed_in_at_own_service() -> AppSettings {
        sharplight_at("https://api.danywhere.net/v1")
    }

    fn sent_to(name: Option<&str>) -> AudioSent {
        AudioSent {
            name: name.map(str::to_string),
        }
    }

    fn sign_after(
        settings: &AppSettings,
        link: Option<&FakeLink>,
        files_here: bool,
        holder: Holder,
        credential: ServerCredential,
        sent: Option<&AudioSent>,
    ) -> Option<ServerSign> {
        of(
            settings,
            link.map(|link| link as &dyn ServerLink),
            &model(files_here),
            credential,
            &holder,
            sent,
        )
    }

    /// The server is reached again while this computer holds the model it
    /// took back: the model is marked to go back at its next use, so the
    /// dictation that loads it next sends its audio there. Its sign is the
    /// server's from the first moment, and stays so while the load runs.
    #[test]
    fn server_sign_shows_the_server_while_a_load_that_puts_the_model_there_is_due_or_runs() {
        assert_eq!(
            sign(&other_server(), &serving(), true, Holder::Loading),
            named()
        );
        assert_eq!(
            sign(
                &signed_in_at_own_service(),
                &serving(),
                true,
                Holder::Loading
            ),
            Some(ServerSign::DanywhereServer)
        );
        // A load due while the server isn't reached keeps the model here.
        assert_eq!(
            sign(&other_server(), &unreachable(), true, Holder::Loading),
            None
        );
    }

    /// A sign-in that has run its time while the link still names the
    /// server's offer (the link hasn't asked since): the load goes to the
    /// server, but its run asks for a token first, gets none and sends
    /// nothing, and this computer runs the model whose files are here. No
    /// cloud then, whoever holds the model yet; without the files the
    /// server is still the only place, and its line says why.
    #[test]
    fn server_sign_is_none_while_a_load_goes_to_a_server_whose_sign_in_has_run_out() {
        let settings = signed_in_at_own_service();
        for holder in [Holder::Nobody, Holder::Loading] {
            assert_eq!(
                sign_after(
                    &settings,
                    Some(&serving()),
                    true,
                    holder.clone(),
                    ServerCredential::Expired,
                    None
                ),
                None,
                "{holder:?}"
            );
            // Still signed in: the cloud from the first moment.
            assert_eq!(
                sign_after(
                    &settings,
                    Some(&serving()),
                    true,
                    holder,
                    ServerCredential::SignedIn,
                    None
                ),
                Some(ServerSign::DanywhereServer)
            );
        }
    }

    /// The server went away in the middle of a dictation whose audio had
    /// gone out (its preview, a piece, a run the server failed): this
    /// computer runs it now, and the cloud stays, saying that part was
    /// sent, until the dictation ends.
    #[test]
    fn server_sign_says_part_was_sent_once_audio_went_out_and_this_computer_took_over() {
        let link = unreachable();
        let sent = sent_to(Some(SERVER_NAME));
        for holder in [here(), server(true), Holder::Loading] {
            assert_eq!(
                sign_after(
                    &other_server(),
                    Some(&link),
                    true,
                    holder.clone(),
                    ServerCredential::AccessKey,
                    Some(&sent)
                ),
                Some(ServerSign::PartlySent {
                    to: SentTo::Server {
                        name: SERVER_NAME.to_string()
                    }
                }),
                "{holder:?}"
            );
        }
        assert_eq!(
            sign_after(
                &signed_in_at_own_service(),
                Some(&link),
                true,
                here(),
                ServerCredential::SignedIn,
                Some(&sent_to(None))
            ),
            Some(ServerSign::PartlySent {
                to: SentTo::DanywhereServer
            })
        );
        // Switched off after the audio went: the name it went to stays.
        assert_eq!(
            sign_after(
                &other_server(),
                None,
                true,
                here(),
                ServerCredential::AccessKey,
                Some(&sent)
            ),
            Some(ServerSign::PartlySent {
                to: SentTo::Server {
                    name: SERVER_NAME.to_string()
                }
            })
        );
    }

    #[test]
    fn server_sign_keeps_the_server_or_the_wait_and_says_that_part_was_sent() {
        let sent = sent_to(Some(SERVER_NAME));
        // The server goes on with it: the cloud as it was.
        assert_eq!(
            sign_after(
                &other_server(),
                Some(&serving()),
                true,
                server(true),
                ServerCredential::AccessKey,
                Some(&sent)
            ),
            named()
        );
        // No files here: the rest waits in History, and part went out.
        assert_eq!(
            sign_after(
                &other_server(),
                Some(&unreachable()),
                false,
                server(false),
                ServerCredential::AccessKey,
                Some(&sent)
            ),
            Some(ServerSign::Waiting {
                reason: ServerNeeded::Unreachable,
                sent: true
            })
        );
        // Nothing went out: nothing is said of it.
        assert_eq!(
            sign_after(
                &other_server(),
                Some(&unreachable()),
                true,
                here(),
                ServerCredential::AccessKey,
                None
            ),
            None
        );
    }

    /// A sign-in that has run its time gives a run no token, and a run asks
    /// for it before anything goes out: a model the server held runs here,
    /// and the dictation's audio stays here.
    #[test]
    fn server_sign_is_none_once_the_sign_in_has_run_out_and_the_model_runs_here() {
        let link = FakeLink::default();
        link.down_for(ServerDown::Unauthorized);
        let settings = signed_in_at_own_service();
        assert_eq!(
            sign_after(
                &settings,
                Some(&link),
                true,
                server(true),
                ServerCredential::Expired,
                None
            ),
            None
        );
        // Without the files the recording waits, as the tray says.
        assert_eq!(
            sign_after(
                &settings,
                Some(&link),
                false,
                server(false),
                ServerCredential::Expired,
                None
            ),
            Some(ServerSign::Waiting {
                reason: ServerNeeded::SignInExpired,
                sent: false
            })
        );
        // A token the server refused at the link's ask sends nothing either:
        // the run takes the model back here before anything goes out.
        assert_eq!(
            sign_after(
                &settings,
                Some(&link),
                true,
                server(true),
                ServerCredential::SignedIn,
                None
            ),
            None
        );
    }

    /// A Sharplight link that found the server away for any reason (not
    /// reached, busy, the key or the token refused) has a run whose files
    /// are here send nothing (`SharplightRuns::run`): the sign says so, as
    /// the tray's line does, from the recording's start on.
    #[test]
    fn server_sign_is_none_wherever_a_sharplight_link_is_down_and_the_files_are_here() {
        let settings = signed_in_at_own_service();
        for why in [
            ServerDown::Unreachable,
            ServerDown::Busy,
            ServerDown::Unauthorized,
            ServerDown::Refused,
        ] {
            let link = FakeLink::default();
            link.down_for(why);
            for credential in [ServerCredential::SignedIn, ServerCredential::AccessKey] {
                for holder in [server(true), Holder::Nobody, Holder::Loading] {
                    assert_eq!(
                        sign_after(
                            &settings,
                            Some(&link),
                            true,
                            holder.clone(),
                            credential,
                            None
                        ),
                        None,
                        "{why:?}, {credential:?}, {holder:?}"
                    );
                }
            }
        }
    }

    /// A DanyWhere server that refuses the key or the session opens none,
    /// and a run waits for one in vain: the audio stays here. A busy one is
    /// asked again, and one not reached is dialled again: a session may
    /// open in time.
    #[test]
    fn server_sign_is_none_where_a_danywhere_server_opens_no_session_for_the_run() {
        let settings = crate::settings::get_default_settings();
        let mut settings = settings;
        settings.server_address = "wss://speech.example".to_string();
        for (why, shown) in [
            (ServerDown::Unauthorized, false),
            (ServerDown::Refused, false),
            (ServerDown::Busy, true),
            // Away for a moment (right after sleep, a change of the
            // network): the run waits three seconds and dials again, and
            // the server often gets the dictation after all.
            (ServerDown::Unreachable, true),
        ] {
            let link = FakeLink::default();
            link.down_for(why);
            let sign = sign_after(
                &settings,
                Some(&link),
                true,
                server(true),
                ServerCredential::AccessKey,
                None,
            );
            assert_eq!(sign.is_some(), shown, "{why:?}: {sign:?}");
        }
    }

    /// The sign and the runs that send the audio answer "does audio go out
    /// for this run" by the one rule [`run_hands_audio`]: for a model whose
    /// files are here and that a server holds, or that the load puts there,
    /// the sign shows a cloud exactly where the rule says that a run hands
    /// the server audio, for both kinds of server, every reason the link
    /// found it away for, and every sign-in.
    #[test]
    fn server_sign_shows_a_cloud_exactly_where_a_run_hands_the_server_audio() {
        let mut danywhere = crate::settings::get_default_settings();
        danywhere.server_address = "wss://speech.example".to_string();
        let mut checked = 0;
        for settings in [danywhere, other_server(), signed_in_at_own_service()] {
            for down in [
                None,
                Some(ServerDown::Unreachable),
                Some(ServerDown::Unauthorized),
                Some(ServerDown::Refused),
                Some(ServerDown::Busy),
            ] {
                for credential in [
                    ServerCredential::AccessKey,
                    ServerCredential::PastedKey,
                    ServerCredential::SignedIn,
                    ServerCredential::Expired,
                ] {
                    let link = serving();
                    if let Some(down) = down {
                        link.down_for(down);
                    }
                    let hands = run_hands_audio(
                        settings.server_kind,
                        down,
                        credential == ServerCredential::Expired,
                    );
                    for holder in [server(true), Holder::Nobody, Holder::Loading] {
                        let sign = sign_after(
                            &settings,
                            Some(&link),
                            true,
                            holder.clone(),
                            credential,
                            None,
                        );
                        // Where the place's rule puts the model on this
                        // computer anyway, no run goes to a server at all.
                        let place = crate::dictation_place::of(
                            &settings,
                            Some(&link),
                            &model(true),
                            credential,
                        );
                        let to_server = matches!(holder, Holder::Server { .. })
                            || matches!(
                                place,
                                Some(
                                    DictationPlace::DanywhereServer | DictationPlace::Server { .. }
                                )
                            );
                        assert_eq!(
                            sign.is_some(),
                            to_server && hands,
                            "{:?}, {down:?}, {credential:?}, {holder:?}: {sign:?}",
                            settings.server_kind
                        );
                        checked += 1;
                    }
                }
            }
        }
        assert_eq!(checked, 3 * 5 * 4 * 3);
    }
}
