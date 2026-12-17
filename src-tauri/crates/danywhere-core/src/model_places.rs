//! DanyWhere: the page Models ordered by the place a speech model runs
//! (the user's choice of 2026-12-16, proposal A of the draft "which model
//! works and where"): on the server in use, on this computer, or only after
//! a download. This is what the page can't know from the settings alone:
//! which models the server offers right now and what it is called
//! ([`server_group`]), and why this computer transcribes a model while a
//! server is in use ([`not_offered_here`]). Which model works now and where
//! is the footer's line (`crate::dictation_place`), which the page shows
//! above its list.
//!
//! The server's models are those its offer says it writes text with
//! (`OfferedModel::whole`): a Sharplight server's from its own file
//! speech-models.json (`crate::speech_model_map`), a DanyWhere server's from
//! its hello; so a model added there appears without an update of the app.

use serde::Serialize;
use specta::Type;

use crate::dictation_place::{own_service, DictationPlace};
use crate::server_dictation::{Blocked, ServerCredential, ServerNeeded};
use crate::settings::AppSettings;
use crate::sharplight_server::{sharplight_in_use, ServerKind};
use crate::speech_server::{place_of, server_in_use, ServerLink, ServerModelPlace};

/// The server in use as the page Models shows it, as the heading of its
/// group.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct ServerGroup {
    /// It is DanyWhere's own service (`dictation_place::own_service`): the
    /// group is "On DanyWhere's server".
    pub own_service: bool,
    /// Its name as the footer's line names another server: the name its
    /// operator set while a session is open, else the host of its address.
    pub name: String,
    /// The models it writes text with, by the ids the app knows them
    /// under, in the order of its offer; `None` while no session is open,
    /// when nobody knows what it offers.
    pub models: Option<Vec<String>>,
    /// Why no session is open, once the link knows, as a dictation's
    /// notice names it (`server_dictation::why`).
    pub down: Option<ServerNeeded>,
}

/// The server group of the page Models for `settings`, with the link to
/// the server they choose (`None` in a run without a window) and what the
/// app asks it with; `None` while no server is in use. Cheap, and it starts
/// nothing.
pub fn server_group(
    settings: &AppSettings,
    link: Option<&dyn ServerLink>,
    credential: ServerCredential,
) -> Option<ServerGroup> {
    let link = link.filter(|link| link.wanted())?;
    let address = match settings.server_kind {
        ServerKind::Sharplight => sharplight_in_use(settings),
        ServerKind::Danywhere => server_in_use(settings).map(|(address, _)| address),
    }?;
    let models = link.offer().map(|offer| {
        let mut ids: Vec<String> = Vec::new();
        for model in offer.iter().filter(|model| model.whole) {
            if let Some(id) = crate::catalog::app_model_id(&model.id) {
                if !ids.iter().any(|known| known == id) {
                    ids.push(id.to_string());
                }
            }
        }
        ids
    });
    let down = match models {
        Some(_) => None,
        None => link
            .last_down()
            .map(|down| crate::server_dictation::why(Blocked::Down(down), credential)),
    };
    Some(ServerGroup {
        own_service: own_service(settings),
        name: link.name().unwrap_or_else(|| host_of(address)),
        models,
        down,
    })
}

/// Whether this computer transcribes the model `model_id` only because the
/// server in use doesn't offer it (or is never asked for it, a file of the
/// person's own): `place` says this computer transcribes, and a session
/// with the server is open. The page's card says so below the line.
pub fn not_offered_here(
    place: Option<&DictationPlace>,
    link: Option<&dyn ServerLink>,
    model_id: &str,
) -> bool {
    matches!(place, Some(DictationPlace::Local { .. }))
        && link.is_some_and(|link| {
            matches!(
                place_of(link, model_id),
                Some(ServerModelPlace::NotOffered | ServerModelPlace::NotAsked)
            )
        })
}

/// The host of a server's `address`, without its scheme, port, path and
/// the brackets of an IPv6 address; the address as it is where it has
/// none.
fn host_of(address: &str) -> String {
    let address = address.trim();
    let rest = address.split_once("://").map_or(address, |(_, rest)| rest);
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let authority = authority.rsplit('@').next().unwrap_or_default();
    let host = match authority.strip_prefix('[') {
        Some(inner) => inner.split(']').next().unwrap_or_default(),
        None => authority.split(':').next().unwrap_or_default(),
    };
    if host.is_empty() {
        address.to_string()
    } else {
        host.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::speech_server::testing::{offered, FakeLink, SERVER_NAME};
    use crate::speech_server::ServerDown;

    fn app_id(catalog_id: &str) -> String {
        crate::catalog::app_model_id(catalog_id)
            .expect("a model of the catalog")
            .to_string()
    }

    fn sharplight_at(address: &str) -> AppSettings {
        let mut settings = crate::settings::get_default_settings();
        settings.server_kind = ServerKind::Sharplight;
        settings.sharplight_address = address.to_string();
        settings
    }

    fn danywhere_server(address: &str) -> AppSettings {
        let mut settings = crate::settings::get_default_settings();
        settings.server_kind = ServerKind::Danywhere;
        settings.server_address = address.to_string();
        settings
    }

    fn group(settings: &AppSettings, link: &FakeLink) -> Option<ServerGroup> {
        server_group(settings, Some(link), ServerCredential::AccessKey)
    }

    #[test]
    fn model_places_the_servers_group_lists_what_it_writes_text_with_in_its_offers_order() {
        let link = FakeLink::default();
        link.connected(vec![
            offered("nemotron-3.5-asr-streaming-0.6b", true, false),
            offered("parakeet-ultra", false, true),
            // A model its file added, which the app's own table doesn't
            // name.
            offered("Qwen3-ASR-1.7B", false, true),
            // One the app's catalog doesn't know: no line to show.
            offered("someone-elses-model", false, true),
            offered("parakeet-ultra", true, true),
        ]);
        let settings = sharplight_at("https://api.danywhere.net/v1");
        assert_eq!(
            group(&settings, &link),
            Some(ServerGroup {
                own_service: true,
                name: SERVER_NAME.to_string(),
                models: Some(vec![app_id("parakeet-ultra"), app_id("Qwen3-ASR-1.7B")]),
                down: None,
            })
        );
    }

    #[test]
    fn model_places_without_a_server_in_use_there_is_no_servers_group() {
        let link = FakeLink::default();
        assert_eq!(
            group(&sharplight_at("https://api.danywhere.net/v1"), &link),
            None
        );
        // The link still knows a server, the settings switched it off.
        link.connected(vec![offered("parakeet-ultra", false, true)]);
        let mut off = sharplight_at("https://api.danywhere.net/v1");
        off.server_enabled = false;
        assert_eq!(group(&off, &link), None);
        assert_eq!(
            server_group(
                &sharplight_at("https://x.example/v1"),
                None,
                ServerCredential::AccessKey
            ),
            None
        );
    }

    #[test]
    fn model_places_a_server_that_isnt_reached_says_why_and_nobody_knows_its_models() {
        let link = FakeLink::default();
        link.down_for(ServerDown::Unreachable);
        assert_eq!(
            group(&sharplight_at("https://api.danywhere.net/v1"), &link),
            Some(ServerGroup {
                own_service: true,
                name: "api.danywhere.net".to_string(),
                models: None,
                down: Some(ServerNeeded::Unreachable),
            })
        );
        // The first connection is still being made: nothing known, no
        // reason yet.
        let connecting = FakeLink::default();
        connecting.set();
        assert_eq!(
            group(
                &danywhere_server("wss://studio.example:8443/path"),
                &connecting
            ),
            Some(ServerGroup {
                own_service: false,
                name: "studio.example".to_string(),
                models: None,
                down: None,
            })
        );
        // Back: its models again.
        link.connected(vec![offered("parakeet-ultra", false, true)]);
        let back = group(&sharplight_at("https://api.danywhere.net/v1"), &link).unwrap();
        assert_eq!(back.models, Some(vec![app_id("parakeet-ultra")]));
        assert_eq!(back.down, None);
    }

    #[test]
    fn model_places_another_server_is_named_by_its_operator_or_its_host() {
        let link = FakeLink::default();
        link.down_for(ServerDown::Busy);
        let named = group(&sharplight_at("http://[::1]:9000/v1"), &link).unwrap();
        assert!(!named.own_service);
        assert_eq!(named.name, "::1");
        assert_eq!(named.down, Some(ServerNeeded::Busy));
        link.connected(vec![]);
        let open = group(&sharplight_at("https://sharplight.example/v1"), &link).unwrap();
        assert_eq!(open.name, SERVER_NAME);
        assert_eq!(open.models, Some(vec![]));
    }

    #[test]
    fn model_places_this_computer_transcribes_because_the_server_doesnt_offer_the_model() {
        let link = FakeLink::default();
        link.connected(vec![offered("parakeet-ultra", false, true)]);
        let local = DictationPlace::Local {
            model: "Whisper Large v3".to_string(),
        };
        let whisper = app_id("whisper-large-v3");
        assert!(not_offered_here(Some(&local), Some(&link), &whisper));
        // A file of the person's own, which no server is asked for.
        assert!(not_offered_here(
            Some(&local),
            Some(&link),
            "my-finetune.gguf"
        ));
        // The server offers it: not this sentence (the place would be the
        // server's anyway).
        assert!(!not_offered_here(
            Some(&local),
            Some(&link),
            &app_id("parakeet-ultra")
        ));
        // No session: the line already says why.
        link.down_for(ServerDown::Unreachable);
        assert!(!not_offered_here(Some(&local), Some(&link), &whisper));
        // No server.
        link.off();
        assert!(!not_offered_here(Some(&local), Some(&link), &whisper));
        assert!(!not_offered_here(Some(&local), None, &whisper));
        // Nothing transcribes it: the line says so itself.
        link.connected(vec![offered("parakeet-ultra", false, true)]);
        let waits = DictationPlace::ServerDoesNotOfferNoFiles {
            model: "Whisper Large v3".to_string(),
        };
        assert!(!not_offered_here(Some(&waits), Some(&link), &whisper));
        assert!(!not_offered_here(None, Some(&link), &whisper));
    }
}
