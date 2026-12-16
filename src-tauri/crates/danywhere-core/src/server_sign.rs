//! DanyWhere: the overlay's sign that a dictation's audio goes to a server
//! (`src/overlay/ServerSign.tsx`). The tray and the footer say in a line
//! where a dictation with the selected model is transcribed
//! ([`crate::dictation_place`]), but nobody looks there while speaking; the
//! overlay shows a small cloud from the recording's first moment instead.
//!
//! The sign says what is true for this dictation, not what the settings
//! want:
//!
//! - **Who holds the model decides** ([`Holder`], the transcription
//!   manager's `holder`): a model this computer holds shows nothing, one a
//!   server holds shows the server. While no engine holds it yet (the
//!   dictation's load is under way), or an engine holds another model (the
//!   previous dictation's, where a profile has a model of its own), or a
//!   server holds it although none is wanted any more (its next load puts
//!   it here), the place's rule says where the load puts it
//!   ([`crate::dictation_place::of`], which follows the same
//!   `speech_server::place_of` as the load).
//! - **A server that isn't reached or is busy and a model whose files are
//!   here** show nothing: this computer takes the model back at once and
//!   transcribes (`TranscriptionManager::server_away`, which acts on the
//!   same fact: the link's `last_down` is `Unreachable` or `Busy` and the
//!   model runs here). Why the server refused a dictation's piece is that
//!   dictation's alone (`ServerLink::refused_piece`), never the sign's.
//! - **A server that can't take the model and no files here** show the
//!   cloud crossed out: the recording waits in History. Its words are the
//!   tray's for that place, with the same reason
//!   (`server_dictation::ServerNeeded`).
//! - **Only a server gets a sign**: whoever dictates on this computer sees
//!   the overlay as before.
//!
//! The app asks [`of`] on each of the tray's looks, which follow every
//! change of the link, the model and the settings, and at each dictation's
//! start, and tells the overlay when the sign changed
//! (`begin_sign` and `look_at_sign` in `src-tauri/src/dictation_place.rs`).

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::dictation_place::{own_service, DictationPlace, SelectedModel};
use crate::server_dictation::{ServerCredential, ServerNeeded};
use crate::settings::AppSettings;
use crate::speech_server::{ServerDown, ServerLink};

/// Who holds a model now, and which, as the transcription knows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Holder {
    /// No engine holds a model: none is loaded yet, or its load is under
    /// way.
    Nobody,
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
            Holder::Nobody => None,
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
    /// aren't here: the recording waits in History.
    Waiting { reason: ServerNeeded },
}

/// The sign for a dictation with `model`, whose model `holder` holds now,
/// with the server `settings` choose behind `link` and what the app asks it
/// with (`credential`). Cheap, and it starts nothing.
pub fn of(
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
        Holder::Server { .. } if !wanted => &Holder::Nobody,
        _ if holder.model_id() != Some(model.id) => &Holder::Nobody,
        _ => holder,
    };
    match holder {
        Holder::Here { .. } => None,
        Holder::Nobody => match place? {
            DictationPlace::DanywhereServer => Some(ServerSign::DanywhereServer),
            DictationPlace::Server { name } => Some(ServerSign::Server { name }),
            _ => waiting.map(|reason| ServerSign::Waiting { reason }),
        },
        Holder::Server {
            name, runs_here, ..
        } => {
            if let Some(reason) = waiting {
                return Some(ServerSign::Waiting { reason });
            }
            let away = matches!(
                link.and_then(|link| link.last_down()),
                Some(ServerDown::Unreachable | ServerDown::Busy)
            );
            if *runs_here && away {
                // This computer takes the model back now.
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
                &Holder::Nobody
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
                    &Holder::Nobody
                ),
                Some(ServerSign::Waiting { reason }),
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
                assert_eq!(
                    sign(&other_server(), &link, files_here, server(files_here)),
                    named(),
                    "{refused:?}, files here: {files_here}"
                );
            }
        }
    }

    #[test]
    fn server_sign_follows_the_server_that_is_reached_again() {
        let link = unreachable();
        assert_eq!(
            sign(&other_server(), &link, false, server(false)),
            Some(ServerSign::Waiting {
                reason: ServerNeeded::Unreachable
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
                &server(true)
            ),
            None
        );
    }
}
