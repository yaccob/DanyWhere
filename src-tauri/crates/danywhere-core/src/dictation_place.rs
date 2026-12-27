//! DanyWhere: where a dictation with the selected speech model is
//! transcribed now, said in one line that is seen without looking for it:
//! the tray's menu and the main window's footer (user, 2026-12-12, 298 b,
//! point 3). A tester signed in to DanyWhere's server may still dictate on
//! this computer without noticing; this line tells which.
//!
//! - **The server transcribes** while a session with it is open and it
//!   offers the model ([`crate::speech_server::place_of`]). DanyWhere's own
//!   service (a Sharplight server at [`FACTORY_ADDRESS`]'s host) is named
//!   as such; any other server by its name, as before.
//! - **This computer transcribes** wherever the model is chosen for it or is
//!   a file of the person's own (`crate::model_choice`), and wherever the
//!   model's files are here and no server takes it: no server is in use, the server doesn't offer the
//!   model, or no session with it is open (then with a warning).
//! - **Nothing transcribes now** where the files aren't here and no server
//!   takes the model: the recording waits in History
//!   (`crate::server_dictation`). The line never says "local" then. Where
//!   the server refuses the app because nobody is signed in, or the person
//!   isn't unlocked yet, it says that rather than "not connected" (finding
//!   3 of the sidecar's
//!   qa/2026-12-12_1257_auftrag-testerweg-probe-mit-zweitem-google-konto.md),
//!   by the same rule as a dictation's notice (`server_dictation::why`).
//! - **Nothing transcribes now** either where no model is chosen and the
//!   server, let in, writes none of the person's languages by its map: the
//!   line says so, as the dictation's notice does.
//! - **Nothing is said** while no model is chosen and no server says why,
//!   and while the first connection to the server is still being made: it
//!   is there or failed a moment later, and the link's change brings the
//!   next look.
//!
//! The rule takes values and the link ([`ServerLink`]); the app gathers
//! them (`src-tauri/src/dictation_place.rs`) and renders the result.

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::server_dictation::Blocked;
use crate::server_dictation::{ServerCredential, ServerNeeded};
use crate::settings::AppSettings;
use crate::sharplight_server::{sharplight_in_use, Endpoint, FACTORY_ADDRESS};
use crate::speech_server::{place_of, ServerLink, ServerModelPlace};

/// Where a dictation with the selected model is transcribed now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DictationPlace {
    /// DanyWhere's own server transcribes it.
    DanywhereServer,
    /// Another server transcribes it; its name, as its operator set it (a
    /// DanyWhere server's) or its host (a Sharplight server's).
    Server { name: String },
    /// This computer transcribes it, with the model of this shown name.
    Local { model: String },
    /// This computer transcribes it, since no session with the server in
    /// use is open, for `reason`, as a dictation's notice names it.
    LocalServerDown { model: String, reason: ServerNeeded },
    /// Nothing transcribes it now: the server doesn't offer the model of
    /// this shown name, and its files aren't on this computer.
    ServerDoesNotOfferNoFiles { model: String },
    /// Nothing transcribes it now, for `reason`, as a dictation's notice
    /// names it: no session with the server is open (signed out, not let
    /// in, busy, not reached), or the server writes none of the person's
    /// languages; the recordings wait in History.
    WaitsInHistory { reason: ServerNeeded },
    /// Nothing transcribes it now: no server is in use, or the model is
    /// chosen for this computer, and the files of the model of this shown
    /// name aren't here.
    NoServerNoFiles { model: String },
    /// Nothing transcribes it now: no server is in use, or the model is
    /// chosen for this computer, and the model of this shown name has its files here, but speech models don't run on
    /// this computer (`speech_here`).
    NoServerDoesNotRunHere { model: String },
}

impl DictationPlace {
    /// Whether the line warns: the dictation doesn't go as set up.
    pub fn warns(&self) -> bool {
        !matches!(
            self,
            Self::DanywhereServer | Self::Server { .. } | Self::Local { .. }
        )
    }
}

/// The selected speech model as this computer knows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelectedModel<'a> {
    /// Its id, as the app knows it; empty while none is chosen.
    pub id: &'a str,
    /// Its shown name.
    pub name: &'a str,
    /// Its files are on this computer, so this computer can load it.
    pub files_here: bool,
    /// Its files are on this computer, but speech models don't run here
    /// (`speech_here`), so it can't load all the same; never with
    /// `files_here`.
    pub files_idle: bool,
}

/// Whether the server `settings` use is DanyWhere's own service: a
/// Sharplight server in use at the host of [`FACTORY_ADDRESS`], whatever
/// the path or the scheme.
pub fn own_service(settings: &AppSettings) -> bool {
    let Some(address) = sharplight_in_use(settings) else {
        return false;
    };
    match (Endpoint::parse(address), Endpoint::parse(FACTORY_ADDRESS)) {
        (Ok(endpoint), Ok(factory)) => endpoint.host().eq_ignore_ascii_case(factory.host()),
        _ => false,
    }
}

/// Where a dictation with `model` is transcribed now, with the server
/// `settings` choose behind `link` (`None` in a run without a window) and
/// what the app asks it with (`credential`); `None` while there is nothing
/// to say (see the module's doc). Cheap, and it starts nothing.
pub fn of(
    settings: &AppSettings,
    link: Option<&dyn ServerLink>,
    model: &SelectedModel,
    credential: ServerCredential,
) -> Option<DictationPlace> {
    let named = || model.name.to_string();
    let chosen = !model.id.is_empty();
    // No server is in use, or the model is chosen for this computer: this
    // computer, where it has the files.
    let here = crate::model_choice::only_here(model.id);
    let Some(link) = link.filter(|link| link.wanted() && !here) else {
        return chosen.then(|| {
            if model.files_here {
                DictationPlace::Local { model: named() }
            } else if model.files_idle {
                DictationPlace::NoServerDoesNotRunHere { model: named() }
            } else {
                DictationPlace::NoServerNoFiles { model: named() }
            }
        });
    };
    // Why no session is open, once the link knows; `None` while one is
    // open and while the first connection is still being made. A failure a
    // dictation's start set aside counts, so the line doesn't change at
    // each start while the server is away.
    let why_down = link
        .last_down()
        .map(|down| crate::server_dictation::why(Blocked::Down(down), credential));
    // Nothing transcribes and no session is open: why, as a dictation's
    // notice says it.
    let missing = || why_down.map(|reason| DictationPlace::WaitsInHistory { reason });
    if !chosen {
        // On the server's way the server chooses the model once it lets
        // the person in (`server_model_choice`); until then it is what is
        // missing. Let in, and still none: the server writes none of the
        // person's languages, as a dictation's notice says
        // (`server_dictation::without_model`).
        // Until the choice is made a moment after the list came, a server
        // whose map has a model for them says nothing.
        let none_writes = link.offer().is_some()
            && link.speech_map().is_some_and(|map| {
                crate::server_model_choice::writer_for(&settings.spoken_languages, &map)
                    .model
                    .is_none()
            });
        if none_writes {
            return Some(DictationPlace::WaitsInHistory {
                reason: ServerNeeded::NoModelForLanguages,
            });
        }
        return missing();
    }
    match place_of(link, model.id)? {
        ServerModelPlace::Server => Some(if own_service(settings) {
            DictationPlace::DanywhereServer
        } else {
            DictationPlace::Server {
                name: link.name().unwrap_or_default(),
            }
        }),
        // The server doesn't offer the model. One it is never asked for
        // is answered above.
        ServerModelPlace::NotOffered
        | ServerModelPlace::NotAsked
        | ServerModelPlace::ChosenHere => Some(match (model.files_here, why_down) {
            (true, None) => DictationPlace::Local { model: named() },
            (true, Some(reason)) => DictationPlace::LocalServerDown {
                model: named(),
                reason,
            },
            (false, _) => DictationPlace::ServerDoesNotOfferNoFiles { model: named() },
        }),
        // No session: the first connection is still being made, or the
        // link knows why there is none.
        ServerModelPlace::NoSession => {
            if model.files_here {
                why_down.map(|reason| DictationPlace::LocalServerDown {
                    model: named(),
                    reason,
                })
            } else {
                missing()
            }
        }
    }
}

/// [`of`], while this computer keeps the dictation's model for now although
/// the server would take it, because the server refused it a moment ago
/// (`kept_back`: why, a busy server, say; the transcription manager's
/// `kept_back`): until the model goes back, a dictation is this
/// computer's, and the line says so and why.
pub fn of_kept(
    settings: &AppSettings,
    link: Option<&dyn ServerLink>,
    model: &SelectedModel,
    credential: ServerCredential,
    kept_back: Option<crate::speech_server::ServerDown>,
) -> Option<DictationPlace> {
    let place = of(settings, link, model, credential);
    match (kept_back, place) {
        (Some(down), Some(DictationPlace::DanywhereServer | DictationPlace::Server { .. }))
            if model.files_here =>
        {
            Some(DictationPlace::LocalServerDown {
                model: model.name.to_string(),
                reason: crate::server_dictation::why(Blocked::Down(down), credential),
            })
        }
        (_, place) => place,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sharplight_server::ServerKind;
    use crate::speech_server::testing::{offered, FakeLink, SERVER_NAME};
    use crate::speech_server::ServerDown;

    /// [`super::of`] with a key, so that the sign-in plays no part: the
    /// tests below from before the sign-in counted.
    fn of(
        settings: &AppSettings,
        link: Option<&dyn ServerLink>,
        model: &SelectedModel,
    ) -> Option<DictationPlace> {
        super::of(settings, link, model, ServerCredential::AccessKey)
    }

    /// The reason a server `down` for gives, asked with a key.
    fn with_key(down: ServerDown) -> ServerNeeded {
        crate::server_dictation::why(
            crate::server_dictation::Blocked::Down(down),
            ServerCredential::AccessKey,
        )
    }

    /// A model of the catalog that the server writes text with.
    const TEXT: &str = "parakeet-ultra";
    /// Its shown name, as the tests hand it over.
    const NAME: &str = "Parakeet Ultra";
    /// A file the user put into the models folder: no model of the catalog.
    const OWN_FILE: &str = "my-finetune.gguf";

    /// The id the app knows the catalog's model `catalog_id` under.
    fn app_id(catalog_id: &str) -> &'static str {
        crate::catalog::app_model_id(catalog_id).expect("a model of the catalog")
    }

    fn model(id: &str, files_here: bool) -> SelectedModel<'_> {
        SelectedModel {
            id,
            name: NAME,
            files_here,
            files_idle: false,
        }
    }

    /// Settings with a Sharplight server in use at `address`.
    fn sharplight_at(address: &str) -> AppSettings {
        let mut settings = crate::settings::get_default_settings();
        settings.server_kind = ServerKind::Sharplight;
        settings.sharplight_address = address.to_string();
        settings
    }

    /// Settings with a DanyWhere server in use.
    fn danywhere_server() -> AppSettings {
        let mut settings = crate::settings::get_default_settings();
        settings.server_kind = ServerKind::Danywhere;
        settings.server_address = "wss://studio.example:8443".to_string();
        settings
    }

    /// A link with a session open whose server writes text with `TEXT`.
    fn serving_text() -> FakeLink {
        let link = FakeLink::default();
        link.connected(vec![offered(TEXT, false, true)]);
        link
    }

    #[test]
    fn dictation_place_names_danywheres_own_service_by_the_host_of_its_address() {
        assert!(own_service(&sharplight_at("https://api.danywhere.net/v1")));
        // The same host, written otherwise.
        assert!(own_service(&sharplight_at(
            " https://API.danywhere.net/v1/ "
        )));
        assert!(own_service(&sharplight_at(
            "http://api.danywhere.net/other"
        )));
        // Another host is another server.
        assert!(!own_service(&sharplight_at(
            "https://sharplight.example/v1"
        )));
        assert!(!own_service(&sharplight_at("https://danywhere.net/v1")));
        // Not in use: the switch off, or the other kind of server, whose
        // own address isn't the service's.
        let mut off = sharplight_at("https://api.danywhere.net/v1");
        off.server_enabled = false;
        assert!(!own_service(&off));
        let mut other_kind = sharplight_at("https://api.danywhere.net/v1");
        other_kind.server_kind = ServerKind::Danywhere;
        assert!(!own_service(&other_kind));
        assert!(!own_service(&danywhere_server()));
    }

    /// A refused piece's reason is the dictation's it belongs to: the line
    /// says where the next dictation goes, and that is the server, which
    /// the next dictation asks first. It never says "local" while the
    /// server holds the model.
    #[test]
    fn dictation_place_follows_the_server_the_next_dictation_asks_never_a_refused_piece() {
        let settings = sharplight_at("https://api.danywhere.net/v1");
        let link = serving_text();
        for refused in [
            ServerDown::Busy,
            ServerDown::Unreachable,
            ServerDown::Unauthorized,
        ] {
            link.piece_refused(Some(refused));
            for files_here in [true, false] {
                assert_eq!(
                    of(&settings, Some(&link), &model(app_id(TEXT), files_here)),
                    Some(DictationPlace::DanywhereServer),
                    "{refused:?}, files here: {files_here}"
                );
            }
        }
    }

    /// This computer keeps the model for a while after the server refused
    /// it (busy, say): the line says "this computer", and why, as long as
    /// it does; without the files here it changes nothing, as nothing is
    /// kept here then.
    #[test]
    fn dictation_place_says_this_computer_while_it_keeps_the_model_back() {
        let settings = sharplight_at("https://api.danywhere.net/v1");
        let link = serving_text();
        for kept in [
            ServerDown::Busy,
            ServerDown::Unreachable,
            ServerDown::Unauthorized,
        ] {
            assert_eq!(
                of_kept(
                    &settings,
                    Some(&link),
                    &model(app_id(TEXT), true),
                    ServerCredential::SignedIn,
                    Some(kept),
                ),
                Some(DictationPlace::LocalServerDown {
                    model: NAME.to_string(),
                    reason: crate::server_dictation::why(
                        crate::server_dictation::Blocked::Down(kept),
                        ServerCredential::SignedIn,
                    ),
                }),
                "{kept:?}"
            );
            assert_eq!(
                of_kept(
                    &settings,
                    Some(&link),
                    &model(app_id(TEXT), false),
                    ServerCredential::SignedIn,
                    Some(kept),
                ),
                Some(DictationPlace::DanywhereServer),
                "{kept:?}, no files here"
            );
        }
        assert_eq!(
            of_kept(
                &settings,
                Some(&link),
                &model(app_id(TEXT), true),
                ServerCredential::SignedIn,
                None,
            ),
            Some(DictationPlace::DanywhereServer),
            "nothing kept back"
        );
    }

    #[test]
    fn dictation_place_is_danywheres_server_while_its_service_transcribes_the_model() {
        let settings = sharplight_at("https://api.danywhere.net/v1");
        let link = serving_text();
        for files_here in [true, false] {
            assert_eq!(
                of(&settings, Some(&link), &model(app_id(TEXT), files_here)),
                Some(DictationPlace::DanywhereServer),
                "files here: {files_here}"
            );
        }
    }

    #[test]
    fn dictation_place_names_another_server_as_before() {
        let link = serving_text();
        for settings in [
            danywhere_server(),
            sharplight_at("https://sharplight.example/v1"),
        ] {
            assert_eq!(
                of(&settings, Some(&link), &model(app_id(TEXT), true)),
                Some(DictationPlace::Server {
                    name: SERVER_NAME.to_string()
                }),
                "{:?}",
                settings.server_kind
            );
        }
    }

    #[test]
    fn dictation_place_is_local_without_a_server_where_the_files_are_here() {
        let settings = crate::settings::get_default_settings();
        // No server is set, or no link at all (a run without a window).
        let off = FakeLink::default();
        for link in [Some(&off as &dyn ServerLink), None] {
            assert_eq!(
                of(&settings, link, &model(app_id(TEXT), true)),
                Some(DictationPlace::Local {
                    model: NAME.to_string()
                })
            );
            assert_eq!(
                of(&settings, link, &model(OWN_FILE, true)),
                Some(DictationPlace::Local {
                    model: NAME.to_string()
                })
            );
        }
    }

    #[test]
    fn dictation_place_is_local_where_the_server_does_not_take_the_model_and_its_files_are_here() {
        let settings = sharplight_at("https://api.danywhere.net/v1");
        let link = FakeLink::default();
        link.connected(vec![offered("whisper-large-v3-turbo", false, true)]);
        // The server doesn't offer it, or it is a file of the user's.
        for id in [app_id(TEXT), OWN_FILE] {
            assert_eq!(
                of(&settings, Some(&link), &model(id, true)),
                Some(DictationPlace::Local {
                    model: NAME.to_string()
                }),
                "{id}"
            );
        }
    }

    #[test]
    fn dictation_place_warns_of_a_server_not_connected_and_says_local_only_with_the_files() {
        let settings = sharplight_at("https://api.danywhere.net/v1");
        for why in [
            ServerDown::Unreachable,
            ServerDown::Unauthorized,
            ServerDown::Refused,
            ServerDown::Busy,
        ] {
            let link = FakeLink::default();
            link.down_for(why);
            let reason = with_key(why);
            assert_eq!(
                of(&settings, Some(&link), &model(app_id(TEXT), true)),
                Some(DictationPlace::LocalServerDown {
                    model: NAME.to_string(),
                    reason,
                }),
                "{why:?}"
            );
            assert_eq!(
                of(&settings, Some(&link), &model(OWN_FILE, true)),
                Some(DictationPlace::Local {
                    model: NAME.to_string(),
                }),
                "{why:?}, a file of the user's needs no server"
            );
            // Without the files nothing transcribes: never "local".
            assert_eq!(
                of(&settings, Some(&link), &model(app_id(TEXT), false)),
                Some(DictationPlace::WaitsInHistory { reason }),
                "{why:?}, no files"
            );
            // No model chosen yet (a tester the server hasn't let in): the
            // server is what is missing.
            assert_eq!(
                of(&settings, Some(&link), &model("", false)),
                Some(DictationPlace::WaitsInHistory { reason }),
                "{why:?}, no model"
            );
        }
    }

    /// Chosen for this computer (`model_choice`): the server's state, its
    /// offer included, is nothing to warn of.
    #[test]
    fn dictation_place_of_a_model_chosen_here_names_no_server() {
        let settings = sharplight_at("https://api.danywhere.net/v1");
        let link = FakeLink::default();
        let here = crate::model_choice::on_this_computer(app_id(TEXT));
        let states: [&dyn Fn(); 3] = [
            &|| link.connected(vec![offered(TEXT, true, true)]),
            &|| link.down_for(ServerDown::Busy),
            &|| link.off(),
        ];
        for state in states {
            state();
            let model_name = NAME.to_string();
            assert_eq!(
                of(&settings, Some(&link), &model(&here, true)),
                Some(DictationPlace::Local { model: model_name })
            );
            let model_name = NAME.to_string();
            assert_eq!(
                of(&settings, Some(&link), &model(&here, false)),
                Some(DictationPlace::NoServerNoFiles { model: model_name })
            );
        }
    }

    #[test]
    fn dictation_place_never_says_local_where_the_server_does_not_offer_a_model_without_files() {
        let settings = sharplight_at("https://api.danywhere.net/v1");
        let link = FakeLink::default();
        link.connected(vec![offered("whisper-large-v3-turbo", false, true)]);
        assert_eq!(
            of(&settings, Some(&link), &model(app_id(TEXT), false)),
            Some(DictationPlace::ServerDoesNotOfferNoFiles {
                model: NAME.to_string()
            })
        );
        // It only shows words with it: no text either.
        let live_only = FakeLink::default();
        live_only.connected(vec![offered(TEXT, true, false)]);
        assert_eq!(
            of(&settings, Some(&live_only), &model(app_id(TEXT), false)),
            Some(DictationPlace::ServerDoesNotOfferNoFiles {
                model: NAME.to_string()
            })
        );
    }

    #[test]
    fn dictation_place_says_so_where_no_server_is_in_use_and_the_files_are_not_here() {
        let settings = crate::settings::get_default_settings();
        let off = FakeLink::default();
        for link in [Some(&off as &dyn ServerLink), None] {
            assert_eq!(
                of(&settings, link, &model(app_id(TEXT), false)),
                Some(DictationPlace::NoServerNoFiles {
                    model: NAME.to_string()
                })
            );
        }
    }

    /// Review of 2026-12-17, no. 6: files here on a computer that runs no
    /// speech models aren't "not on this computer".
    #[test]
    fn dictation_place_says_the_model_does_not_run_here_where_its_files_are_here_and_unused() {
        let settings = crate::settings::get_default_settings();
        let idle = SelectedModel {
            files_idle: true,
            ..model(app_id(TEXT), false)
        };
        assert_eq!(
            of(&settings, None, &idle),
            Some(DictationPlace::NoServerDoesNotRunHere {
                model: NAME.to_string()
            })
        );
    }

    #[test]
    fn dictation_place_says_nothing_while_the_first_connection_is_being_made() {
        let settings = sharplight_at("https://api.danywhere.net/v1");
        let link = FakeLink::default();
        // Set, no session yet, and nothing known to be wrong.
        link.set();
        for files_here in [true, false] {
            assert_eq!(
                of(&settings, Some(&link), &model(app_id(TEXT), files_here)),
                None,
                "files here: {files_here}"
            );
        }
        assert_eq!(of(&settings, Some(&link), &model("", false)), None);
    }

    #[test]
    fn dictation_place_says_nothing_without_a_model_unless_the_server_is_what_is_missing() {
        let none = model("", false);
        // No server: the model selector says that none is chosen.
        let settings = crate::settings::get_default_settings();
        assert_eq!(of(&settings, None, &none), None);
        assert_eq!(of(&settings, Some(&FakeLink::default()), &none), None);
        // A session is open: the server chooses its model a moment later
        // (`server_model_choice`), or says it has none for the languages.
        let sharplight = sharplight_at("https://api.danywhere.net/v1");
        assert_eq!(of(&sharplight, Some(&serving_text()), &none), None);
    }

    #[test]
    fn dictation_place_warns_only_where_the_dictation_does_not_go_as_set_up() {
        let model = || NAME.to_string();
        for place in [
            DictationPlace::DanywhereServer,
            DictationPlace::Server { name: model() },
            DictationPlace::Local { model: model() },
        ] {
            assert!(!place.warns(), "{place:?}");
        }
        for place in [
            DictationPlace::LocalServerDown {
                model: model(),
                reason: ServerNeeded::Unreachable,
            },
            DictationPlace::ServerDoesNotOfferNoFiles { model: model() },
            DictationPlace::WaitsInHistory {
                reason: ServerNeeded::Unreachable,
            },
            DictationPlace::WaitsInHistory {
                reason: ServerNeeded::NotSignedIn,
            },
            DictationPlace::WaitsInHistory {
                reason: ServerNeeded::NotUnlocked,
            },
            DictationPlace::NoServerNoFiles { model: model() },
        ] {
            assert!(place.warns(), "{place:?}");
        }
    }

    /// Finding 3 of the sidecar's
    /// qa/2026-12-12_1257_auftrag-testerweg-probe-mit-zweitem-google-konto.md:
    /// signed out of DanyWhere's server, the line said "Server not
    /// connected", as for a server that can't be reached. A server that
    /// refuses the app says why by what the app asks it with, as a
    /// dictation's notice does.
    #[test]
    fn dictation_place_says_signed_out_or_not_unlocked_where_the_server_refuses_the_sign_in() {
        use ServerCredential::*;
        let settings = sharplight_at("https://api.danywhere.net/v1");
        let link = FakeLink::default();
        link.down_for(ServerDown::Unauthorized);
        for (credential, reason) in [
            (Nothing, ServerNeeded::NotSignedIn),
            (Expired, ServerNeeded::SignInExpired),
            (NotUnlocked, ServerNeeded::NotUnlocked),
            // A key the server refuses.
            (PastedKey, ServerNeeded::KeyRefused),
            (AccessKey, ServerNeeded::KeyRefused),
            // A sign-in whose token the server refuses: the account isn't
            // let in (any more), as the notice says it.
            (SignedIn, ServerNeeded::NotUnlocked),
        ] {
            let place = DictationPlace::WaitsInHistory { reason };
            assert_eq!(
                super::of(
                    &settings,
                    Some(&link),
                    &model(app_id(TEXT), false),
                    credential
                ),
                Some(place.clone()),
                "{credential:?}"
            );
            // No model chosen yet: the server is what is missing, and why.
            assert_eq!(
                super::of(&settings, Some(&link), &model("", false), credential),
                Some(place),
                "{credential:?}, no model"
            );
            // With the files here this computer transcribes, as before.
            assert_eq!(
                super::of(
                    &settings,
                    Some(&link),
                    &model(app_id(TEXT), true),
                    credential
                ),
                Some(DictationPlace::LocalServerDown {
                    model: NAME.to_string(),
                    reason,
                }),
                "{credential:?}, files here"
            );
        }
    }

    #[test]
    fn dictation_place_says_why_the_server_is_down_whatever_the_sign_in() {
        use ServerCredential::*;
        let settings = sharplight_at("https://api.danywhere.net/v1");
        for (down, reason) in [
            (ServerDown::Unreachable, ServerNeeded::Unreachable),
            (ServerDown::Busy, ServerNeeded::Busy),
            (ServerDown::Refused, ServerNeeded::Unknown),
        ] {
            let link = FakeLink::default();
            link.down_for(down);
            for credential in [Nothing, Expired, NotUnlocked, SignedIn] {
                assert_eq!(
                    super::of(
                        &settings,
                        Some(&link),
                        &model(app_id(TEXT), false),
                        credential
                    ),
                    Some(DictationPlace::WaitsInHistory { reason }),
                    "{down:?}, {credential:?}"
                );
            }
        }
    }

    /// A link whose failure a dictation's start set aside until it asked
    /// again: `down` says nothing meanwhile, `last_down` keeps it.
    struct SetAside(FakeLink);

    impl ServerLink for SetAside {
        fn wanted(&self) -> bool {
            self.0.wanted()
        }
        fn offer(&self) -> Option<Vec<crate::server_protocol::OfferedModel>> {
            self.0.offer()
        }
        fn name(&self) -> Option<String> {
            self.0.name()
        }
        fn down(&self) -> Option<ServerDown> {
            None
        }
        fn last_down(&self) -> Option<ServerDown> {
            self.0.down()
        }
    }

    #[test]
    fn a_failure_set_aside_by_a_dictations_start_keeps_the_line_as_it_was() {
        let settings = sharplight_at("https://sharplight.example/v1");
        let link = FakeLink::default();
        link.down_for(ServerDown::Unreachable);
        let set_aside = SetAside(link);
        assert_eq!(
            of(&settings, Some(&set_aside), &model(app_id(TEXT), true)),
            Some(DictationPlace::LocalServerDown {
                model: NAME.to_string(),
                reason: ServerNeeded::Unreachable,
            })
        );
        assert_eq!(
            of(&settings, Some(&set_aside), &model(app_id(TEXT), false)),
            Some(DictationPlace::WaitsInHistory {
                reason: ServerNeeded::Unreachable
            })
        );
    }
}
