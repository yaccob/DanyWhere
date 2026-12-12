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
//! - **This computer transcribes** wherever the model's files are here and
//!   no server takes it: no server is in use, the server doesn't offer the
//!   model, or no session with it is open (then with a warning).
//! - **Nothing transcribes now** where the files aren't here and no server
//!   takes the model: the recording waits in History
//!   (`crate::server_dictation`). The line never says "local" then.
//! - **Nothing is said** while no model is chosen and no server says why,
//!   and while the first connection to the server is still being made: it
//!   is there or failed a moment later, and the link's change brings the
//!   next look.
//!
//! The rule takes values and the link ([`ServerLink`]); the app gathers
//! them (`src-tauri/src/dictation_place.rs`) and renders the result.

use serde::{Deserialize, Serialize};
use specta::Type;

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
    /// use is open.
    LocalServerNotConnected { model: String },
    /// Nothing transcribes it now: the server doesn't offer the model of
    /// this shown name, and its files aren't on this computer.
    ServerDoesNotOfferNoFiles { model: String },
    /// Nothing transcribes it now: no session with the server is open, and
    /// the model's files aren't on this computer.
    ServerNotConnectedNoFiles,
    /// Nothing transcribes it now: no server is in use, and the files of
    /// the model of this shown name aren't on this computer.
    NoServerNoFiles { model: String },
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
/// `settings` choose behind `link` (`None` in a run without a window);
/// `None` while there is nothing to say (see the module's doc). Cheap, and
/// it starts nothing.
pub fn of(
    settings: &AppSettings,
    link: Option<&dyn ServerLink>,
    model: &SelectedModel,
) -> Option<DictationPlace> {
    let named = || model.name.to_string();
    let chosen = !model.id.is_empty();
    // No server is in use: this computer, where it has the files.
    let Some(link) = link.filter(|link| link.wanted()) else {
        return chosen.then(|| {
            if model.files_here {
                DictationPlace::Local { model: named() }
            } else {
                DictationPlace::NoServerNoFiles { model: named() }
            }
        });
    };
    // Why no session is open, once the link knows; `None` while one is
    // open and while the first connection is still being made.
    let down = link.down().is_some();
    if !chosen {
        // On the server's way the server chooses the model once it lets
        // the person in (`server_model_choice`); until then it is what is
        // missing.
        return down.then_some(DictationPlace::ServerNotConnectedNoFiles);
    }
    match place_of(link, model.id)? {
        ServerModelPlace::Server => Some(if own_service(settings) {
            DictationPlace::DanywhereServer
        } else {
            DictationPlace::Server {
                name: link.name().unwrap_or_default(),
            }
        }),
        // The server doesn't offer the model, or it is a file of the
        // user's, which no server is asked for, with or without a session.
        ServerModelPlace::NotOffered | ServerModelPlace::NotAsked => {
            Some(match (model.files_here, down) {
                (true, false) => DictationPlace::Local { model: named() },
                (true, true) => DictationPlace::LocalServerNotConnected { model: named() },
                (false, _) => DictationPlace::ServerDoesNotOfferNoFiles { model: named() },
            })
        }
        // No session: the first connection is still being made, or the
        // link knows why there is none.
        ServerModelPlace::NoSession => down.then(|| {
            if model.files_here {
                DictationPlace::LocalServerNotConnected { model: named() }
            } else {
                DictationPlace::ServerNotConnectedNoFiles
            }
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sharplight_server::ServerKind;
    use crate::speech_server::testing::{offered, FakeLink, SERVER_NAME};
    use crate::speech_server::ServerDown;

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
            assert_eq!(
                of(&settings, Some(&link), &model(app_id(TEXT), true)),
                Some(DictationPlace::LocalServerNotConnected {
                    model: NAME.to_string()
                }),
                "{why:?}"
            );
            assert_eq!(
                of(&settings, Some(&link), &model(OWN_FILE, true)),
                Some(DictationPlace::LocalServerNotConnected {
                    model: NAME.to_string()
                }),
                "{why:?}, a file of the user's"
            );
            // Without the files nothing transcribes: never "local".
            assert_eq!(
                of(&settings, Some(&link), &model(app_id(TEXT), false)),
                Some(DictationPlace::ServerNotConnectedNoFiles),
                "{why:?}, no files"
            );
            // No model chosen yet (a tester the server hasn't let in): the
            // server is what is missing.
            assert_eq!(
                of(&settings, Some(&link), &model("", false)),
                Some(DictationPlace::ServerNotConnectedNoFiles),
                "{why:?}, no model"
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
            DictationPlace::LocalServerNotConnected { model: model() },
            DictationPlace::ServerDoesNotOfferNoFiles { model: model() },
            DictationPlace::ServerNotConnectedNoFiles,
            DictationPlace::NoServerNoFiles { model: model() },
        ] {
            assert!(place.warns(), "{place:?}");
        }
    }
}
