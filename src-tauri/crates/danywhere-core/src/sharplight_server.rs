//! DanyWhere: a Sharplight server as the app uses it, the second kind of
//! server beside a DanyWhere server (`speech_server`). With the application's
//! setting `server_kind` at `sharplight`, an address in `sharplight_address`
//! (`https://api.danywhere.net/v1` as it comes) and the switch
//! `server_enabled` on ([`sharplight_in_use`]), the app asks that server
//! instead of a DanyWhere server; with `server_kind` at `danywhere`, as it
//! comes, nothing changes.
//!
//! Sharplight speaks OpenAI's endpoints under a base address that ends in
//! `/v1` ([`Endpoint`]): `GET /models`, `POST /audio/transcriptions` and
//! `/audio/translations` for whole pieces, and a WebSocket on
//! `/audio/transcriptions` for the live words. There is no session and no
//! hello: what the server offers is what its model list names, read through
//! the app's own table ([`SHARPLIGHT_MODELS`]), since the list doesn't say
//! which model recognizes speech or shows words live. A model the table
//! doesn't name is no model the app asks for, and a model the list doesn't
//! name is not offered: the app never asks for a name the server might
//! answer with another model (a server with a single model takes any name).
//!
//! What the app asks with is not the settings' business: a sign-in from
//! the app, or the key the user pasted, both kept in the app's sign-in
//! file, not in the settings (user, 2026-12-11, 212 a). The settings' field
//! `sharplight_access_key` stays only so that settings of an earlier build
//! still read; the app moves a key found there into that file at its start.

use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::server_protocol::OfferedModel;
use crate::settings::AppSettings;

/// The base address the app knows as it comes: DanyWhere's own Sharplight
/// server (user, 2026-12-10: "api.danywhere.net/v1"), whose front maps
/// `/v1/…` onto Sharplight's inner path.
pub const FACTORY_ADDRESS: &str = "https://api.danywhere.net/v1";

/// Which kind of server the address on the page Server is.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum ServerKind {
    /// A DanyWhere server (`server_protocol`), as it comes.
    #[default]
    Danywhere,
    /// A Sharplight server, through its OpenAI endpoints.
    Sharplight,
}

/// A model of the catalog as a Sharplight server serves it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SharplightModel {
    /// Its id in the catalog.
    pub catalog_id: &'static str,
    /// The name the server lists it under and is asked for it by.
    pub name: &'static str,
    /// It shows words while a recording runs (the live WebSocket).
    pub live: bool,
    /// It writes the text of a piece (`POST /audio/transcriptions`).
    pub whole: bool,
    /// It reads a run's `prompt` (the word lists' terms).
    pub takes_prompt: bool,
    /// It translates into English (`POST /audio/translations`).
    pub translates: bool,
}

/// The models the app asks a Sharplight server for, and what each does
/// there. Sharplight's model list says none of it (sidecar note
/// `qa/2026-12-09_2052_auftrag-umstellung-auf-sharplight-protokoll.md`,
/// "Lücken"): Parakeet and Nemotron read no prompt, Whisper reads it and
/// translates.
pub const SHARPLIGHT_MODELS: [SharplightModel; 3] = [
    SharplightModel {
        catalog_id: "nemotron-3.5-asr-streaming-0.6b",
        name: "nemotron-3.5-asr-streaming-0.6b",
        live: true,
        whole: false,
        takes_prompt: false,
        translates: false,
    },
    SharplightModel {
        catalog_id: "parakeet-ultra",
        name: "parakeet-ultra",
        live: false,
        whole: true,
        takes_prompt: false,
        translates: false,
    },
    SharplightModel {
        catalog_id: "whisper-large-v3-turbo",
        name: "whisper-large-v3-turbo",
        live: false,
        whole: true,
        takes_prompt: true,
        translates: true,
    },
];

/// The table's row for the catalog's model `catalog_id`.
pub fn model_of(catalog_id: &str) -> Option<&'static SharplightModel> {
    SHARPLIGHT_MODELS
        .iter()
        .find(|model| model.catalog_id == catalog_id)
}

/// What a server offers whose model list names `listed`: each model of the
/// table whose name is listed, by its catalog id, in the table's order.
pub fn offer_of(listed: &[String]) -> Vec<OfferedModel> {
    SHARPLIGHT_MODELS
        .iter()
        .filter(|model| listed.iter().any(|name| name == model.name))
        .map(|model| OfferedModel {
            id: model.catalog_id.to_string(),
            live: model.live,
            whole: model.whole,
        })
        .collect()
}

/// Why an address is no Sharplight server's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AddressError {
    /// Nothing is entered.
    Empty,
    /// It isn't `http://` or `https://`.
    NotHttp,
    /// It names no host.
    NoHost,
}

/// A Sharplight server's base address, checked: `http://` or `https://`,
/// a host, a path such as `/v1`, no `/` at its end.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Endpoint {
    base: String,
    host: String,
}

impl Endpoint {
    /// The endpoint of the base address `address`, without the spaces
    /// around it.
    pub fn parse(address: &str) -> Result<Self, AddressError> {
        let base = address.trim().trim_end_matches('/');
        if base.is_empty() {
            return Err(AddressError::Empty);
        }
        let rest = base
            .strip_prefix("https://")
            .or_else(|| base.strip_prefix("http://"))
            .ok_or(AddressError::NotHttp)?;
        let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
        // The host without a port and without the brackets of an IPv6
        // address.
        let host = match authority.strip_prefix('[') {
            Some(inner) => inner.split(']').next().unwrap_or_default(),
            None => authority.split(':').next().unwrap_or_default(),
        };
        if host.is_empty() {
            return Err(AddressError::NoHost);
        }
        Ok(Self {
            base: base.to_string(),
            host: host.to_string(),
        })
    }

    /// The server's host, as History and the page Server name it.
    pub fn host(&self) -> &str {
        &self.host
    }

    /// The model list.
    pub fn models(&self) -> String {
        format!("{}/models", self.base)
    }

    /// The text of a piece.
    pub fn transcriptions(&self) -> String {
        format!("{}/audio/transcriptions", self.base)
    }

    /// A piece translated into English.
    pub fn translations(&self) -> String {
        format!("{}/audio/translations", self.base)
    }

    /// A recording's live words with the model the server names `name`: a
    /// WebSocket on the pieces' path, `wss://` under an `https://` base and
    /// `ws://` under an `http://` one, with the model, the `language` where
    /// one is set, the audio's format (16-bit samples at 16 kHz, as the app
    /// sends them) and [`LIVE_UPDATE_INTERVAL`] as the query.
    pub fn live(&self, name: &str, language: Option<&str>) -> String {
        let socket = match self.base.strip_prefix("https://") {
            Some(rest) => format!("wss://{rest}"),
            None => format!(
                "ws://{}",
                self.base.strip_prefix("http://").unwrap_or(&self.base)
            ),
        };
        let mut query = vec![("model", name)];
        if let Some(language) = language.map(str::trim).filter(|value| !value.is_empty()) {
            query.push(("language", language));
        }
        query.push(("input_audio_format", "pcm16"));
        query.push(("input_sample_rate", "16000"));
        let interval = LIVE_UPDATE_INTERVAL.as_secs_f64().to_string();
        query.push(("update_interval", &interval));
        let query: Vec<String> = query
            .into_iter()
            .map(|(name, value)| format!("{name}={}", query_value(value)))
            .collect();
        format!("{socket}/audio/transcriptions?{}", query.join("&"))
    }
}

/// How much new audio a Sharplight server takes before it sends the live
/// words again (its query parameter `update_interval`, 0.1 to 30 s). Its own
/// is 1 s, which Nemotron takes as its 1.12 s chunks, and the first word
/// showed only after ~2 s; at 0.32 s, Nemotron's 320 ms chunks, it showed
/// after 0.71 to 0.77 s over `api.danywhere.net` (sidecar note
/// `qa/2026-12-11_1252_auftrag-zweiter-durchlauf-anmeldung-in-dev.md`). The
/// longer chunks are the more accurate ones and keep the last word of a
/// recording that ends right after the speech; the preview loses little by
/// that, since the inserted text comes from the dictation's model. The one
/// place to change it, or to drop the parameter.
pub const LIVE_UPDATE_INTERVAL: Duration = Duration::from_millis(320);

/// `value` as it stands in a query: every byte but a letter, a digit and
/// `-._~` percent-encoded, so that it can neither add to the query nor end
/// it.
fn query_value(value: &str) -> String {
    let mut written = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            written.push(char::from(byte));
        } else {
            written.push_str(&format!("%{byte:02X}"));
        }
    }
    written
}

/// The Sharplight server the settings want used: its base address, without
/// the spaces around it. `None` while there is none: the setting
/// `server_kind` names a DanyWhere server, no address is set, or the switch
/// "Use Server" (`server_enabled`) is off. What the app asks with comes from
/// its sign-in file, not from here.
pub fn sharplight_in_use(settings: &AppSettings) -> Option<&str> {
    let address = settings.sharplight_address.trim();
    (settings.server_kind == ServerKind::Sharplight
        && settings.server_enabled
        && !address.is_empty())
    .then_some(address)
}

/// The most a prompt of word lists may hold, in characters. Whisper keeps
/// 223 tokens of a prompt, and Sharplight drops a longer prompt's front
/// (`src-live-host/VocabularyPrompt.cs`); a token of the word lists'
/// languages holds two characters at least, so a prompt within this many
/// characters keeps every term the app sends.
pub const PROMPT_CHARS: usize = 440;

/// The prompt for a run with the word lists' `terms`, the most important
/// first: the terms joined with ", ", as many from the front as fit
/// [`PROMPT_CHARS`]; `None` without a term. The first term that doesn't fit
/// ends the list, as in the helper.
pub fn vocabulary_prompt(terms: &[String]) -> Option<String> {
    let mut prompt: Option<String> = None;
    for term in terms
        .iter()
        .map(|term| term.trim())
        .filter(|term| !term.is_empty())
    {
        let longer = match &prompt {
            Some(prompt) => format!("{prompt}, {term}"),
            None => term.to_string(),
        };
        if longer.chars().count() > PROMPT_CHARS {
            break;
        }
        prompt = Some(longer);
    }
    prompt
}

/// The longest a run waits after a server said that its model is busy
/// (`429`), before it asks once more: a dictation's piece must not wait for
/// long, and this computer runs it otherwise.
pub const MAX_BUSY_WAIT: Duration = Duration::from_secs(2);

/// How long a run waits after a `429` whose `Retry-After` said `seconds`
/// (`None`: it said nothing, or nothing readable): that long, at most
/// [`MAX_BUSY_WAIT`]; half a second without a word.
pub fn wait_after_busy(seconds: Option<u64>) -> Duration {
    match seconds {
        Some(seconds) => Duration::from_secs(seconds).min(MAX_BUSY_WAIT),
        None => Duration::from_millis(500),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::get_default_settings;

    fn names(listed: &[&str]) -> Vec<String> {
        listed.iter().map(|name| name.to_string()).collect()
    }

    #[test]
    fn the_table_names_each_catalog_model_once_and_each_is_the_catalogs() {
        for (index, model) in SHARPLIGHT_MODELS.iter().enumerate() {
            assert!(
                crate::catalog::app_model_id(model.catalog_id).is_some(),
                "{} is no model of the catalog",
                model.catalog_id
            );
            assert!(
                SHARPLIGHT_MODELS[index + 1..]
                    .iter()
                    .all(|other| other.catalog_id != model.catalog_id),
                "{} twice",
                model.catalog_id
            );
            assert_eq!(model_of(model.catalog_id), Some(model));
        }
        assert_eq!(model_of("whisper-small"), None);
    }

    #[test]
    fn the_previews_model_shows_words_and_parakeet_and_whisper_write_text() {
        let preview = crate::speech_server::preview_model().unwrap();
        let nemotron = model_of(preview).unwrap();
        assert!(nemotron.live && !nemotron.whole);
        let parakeet = model_of("parakeet-ultra").unwrap();
        assert!(parakeet.whole && !parakeet.live && !parakeet.takes_prompt);
        let whisper = model_of("whisper-large-v3-turbo").unwrap();
        assert!(whisper.whole && whisper.takes_prompt && whisper.translates);
    }

    #[test]
    fn a_server_offers_the_tables_models_its_list_names_and_nothing_else() {
        let offer = offer_of(&names(&[
            "parakeet-ultra",
            "gemma-4-12b",
            "nemotron-3.5-asr-streaming-0.6b",
        ]));
        assert_eq!(
            offer,
            vec![
                OfferedModel {
                    id: "nemotron-3.5-asr-streaming-0.6b".to_string(),
                    live: true,
                    whole: false,
                },
                OfferedModel {
                    id: "parakeet-ultra".to_string(),
                    live: false,
                    whole: true,
                },
            ]
        );
        // A chat model alone is no speech model's offer.
        assert!(offer_of(&names(&["gemma-4-12b"])).is_empty());
        assert!(offer_of(&[]).is_empty());
    }

    #[test]
    fn an_address_is_a_base_under_http_or_https_without_a_slash_at_its_end() {
        let endpoint = Endpoint::parse("  https://api.danywhere.net/v1/ ").unwrap();
        assert_eq!(endpoint.host(), "api.danywhere.net");
        assert_eq!(endpoint.models(), "https://api.danywhere.net/v1/models");
        assert_eq!(
            endpoint.transcriptions(),
            "https://api.danywhere.net/v1/audio/transcriptions"
        );
        assert_eq!(
            endpoint.translations(),
            "https://api.danywhere.net/v1/audio/translations"
        );

        let tunnel = Endpoint::parse("http://127.0.0.1:18600/v1").unwrap();
        assert_eq!(tunnel.host(), "127.0.0.1");
        assert_eq!(tunnel.models(), "http://127.0.0.1:18600/v1/models");

        let factory = Endpoint::parse(FACTORY_ADDRESS).unwrap();
        assert_eq!(factory.host(), "api.danywhere.net");

        assert_eq!(Endpoint::parse("  "), Err(AddressError::Empty));
        assert_eq!(
            Endpoint::parse("wss://server.example:8443"),
            Err(AddressError::NotHttp)
        );
        assert_eq!(
            Endpoint::parse("api.danywhere.net/v1"),
            Err(AddressError::NotHttp)
        );
        assert_eq!(Endpoint::parse("https:///v1"), Err(AddressError::NoHost));
    }

    #[test]
    fn the_live_words_come_over_a_websocket_under_the_same_base() {
        let factory = Endpoint::parse(FACTORY_ADDRESS).unwrap();
        assert_eq!(
            factory.live("nemotron-3.5-asr-streaming-0.6b", Some("de")),
            "wss://api.danywhere.net/v1/audio/transcriptions\
             ?model=nemotron-3.5-asr-streaming-0.6b&language=de\
             &input_audio_format=pcm16&input_sample_rate=16000\
             &update_interval=0.32"
        );
        let tunnel = Endpoint::parse("http://127.0.0.1:18600/v1").unwrap();
        // Without a language the model detects it.
        assert_eq!(
            tunnel.live("nemotron-3.5-asr-streaming-0.6b", None),
            "ws://127.0.0.1:18600/v1/audio/transcriptions\
             ?model=nemotron-3.5-asr-streaming-0.6b\
             &input_audio_format=pcm16&input_sample_rate=16000\
             &update_interval=0.32"
        );
        assert_eq!(
            tunnel.live("nemotron-3.5-asr-streaming-0.6b", Some("  ")),
            tunnel.live("nemotron-3.5-asr-streaming-0.6b", None)
        );
        // A value can't add to the query or end it.
        assert_eq!(
            tunnel.live("a b&c=d", Some("de#x")),
            "ws://127.0.0.1:18600/v1/audio/transcriptions\
             ?model=a%20b%26c%3Dd&language=de%23x\
             &input_audio_format=pcm16&input_sample_rate=16000\
             &update_interval=0.32"
        );
    }

    /// The value of `name` in the query of `address`, as it stands there.
    fn query_value_of<'a>(address: &'a str, name: &str) -> Option<&'a str> {
        let (_, query) = address.split_once('?')?;
        query.split('&').find_map(|pair| {
            let (key, value) = pair.split_once('=')?;
            (key == name).then_some(value)
        })
    }

    #[test]
    fn the_live_socket_asks_for_an_update_every_0_32_s_and_nothing_else_does() {
        let factory = Endpoint::parse(FACTORY_ADDRESS).unwrap();
        let live = factory.live("nemotron-3.5-asr-streaming-0.6b", Some("de"));
        // Sharplight's own interval is 1 s, which Nemotron takes as its
        // 1.12 s chunks: the first word showed after ~2 s. With 0.32 s it
        // showed after 0.71 to 0.77 s over api.danywhere.net (sidecar note
        // `qa/2026-12-11_1252_auftrag-zweiter-durchlauf-anmeldung-in-dev.md`).
        let interval: f64 = query_value_of(&live, "update_interval")
            .expect("the live socket names an update interval")
            .parse()
            .expect("a number of seconds");
        assert!((interval - 0.32).abs() < 1e-9, "{interval}");
        // Sharplight refuses an interval outside 0.1 to 30 s with a 400,
        // which would show no words at all
        // (`src/Sharplight.AspNetCore/LiveTranscriptionApi.cs`).
        assert!((0.1..=30.0).contains(&interval), "{interval}");
        // Once only, whatever else the query holds.
        assert_eq!(live.matches("update_interval=").count(), 1);

        // Only the live words are asked for in steps: a piece, its
        // translation and the model list are no stream.
        for address in [
            factory.models(),
            factory.transcriptions(),
            factory.translations(),
        ] {
            assert!(!address.contains("update_interval"), "{address}");
        }
    }

    #[test]
    fn a_sharplight_server_is_used_only_when_the_kind_says_so_and_the_switch_is_on() {
        let mut settings = get_default_settings();
        // As it comes: a DanyWhere server's kind, the factory's address.
        assert_eq!(settings.server_kind, ServerKind::Danywhere);
        assert_eq!(settings.sharplight_address, FACTORY_ADDRESS);
        assert!(settings.sharplight_access_key.is_empty());
        assert_eq!(sharplight_in_use(&settings), None);

        settings.server_kind = ServerKind::Sharplight;
        assert_eq!(sharplight_in_use(&settings), Some(FACTORY_ADDRESS));
        // A key left in the settings by an earlier build changes nothing
        // here: the app asks with what its sign-in file holds.
        settings.sharplight_access_key = crate::settings::Secret::new("sl_key ");
        assert_eq!(sharplight_in_use(&settings), Some(FACTORY_ADDRESS));

        settings.server_enabled = false;
        assert_eq!(sharplight_in_use(&settings), None);

        settings.server_enabled = true;
        settings.sharplight_address = "  ".to_string();
        assert_eq!(sharplight_in_use(&settings), None);
    }

    #[test]
    fn with_a_sharplight_server_in_use_no_danywhere_server_is() {
        let mut settings = get_default_settings();
        settings.server_address = "wss://server.example:8443".to_string();
        assert!(crate::speech_server::server_in_use(&settings).is_some());

        settings.server_kind = ServerKind::Sharplight;
        assert_eq!(crate::speech_server::server_in_use(&settings), None);
        assert!(sharplight_in_use(&settings).is_some());
    }

    #[test]
    fn settings_from_before_the_kind_keep_their_danywhere_server() {
        let settings = get_default_settings();
        let mut stored = serde_json::to_value(&settings).unwrap();
        let fields = stored.as_object_mut().unwrap();
        assert!(fields.remove("server_kind").is_some());
        assert!(fields.remove("sharplight_address").is_some());
        assert!(fields.remove("sharplight_access_key").is_some());
        fields.insert("server_address".into(), "ws://127.0.0.1:18443".into());
        let older: AppSettings = serde_json::from_value(stored).unwrap();
        assert_eq!(older.server_kind, ServerKind::Danywhere);
        assert_eq!(older.sharplight_address, FACTORY_ADDRESS);
        assert!(crate::speech_server::server_in_use(&older).is_some());

        let kind: ServerKind = serde_json::from_str("\"sharplight\"").unwrap();
        assert_eq!(kind, ServerKind::Sharplight);
    }

    #[test]
    fn the_prompt_holds_the_terms_from_the_front_as_far_as_they_fit() {
        assert_eq!(vocabulary_prompt(&[]), None);
        assert_eq!(vocabulary_prompt(&names(&["  ", ""])), None);
        assert_eq!(
            vocabulary_prompt(&names(&["Sharplight", " DanyWhere ", "", "Bernhard"])),
            Some("Sharplight, DanyWhere, Bernhard".to_string())
        );

        let long: Vec<String> = (0..200).map(|n| format!("Begriff{n:03}")).collect();
        let prompt = vocabulary_prompt(&long).unwrap();
        assert!(prompt.chars().count() <= PROMPT_CHARS, "{}", prompt.len());
        assert!(prompt.starts_with("Begriff000, Begriff001"));
        assert!(!prompt.contains("Begriff199"));

        // The first term that doesn't fit ends the list; none after it
        // takes its place.
        let mut wide = names(&["kurz"]);
        wide.push("x".repeat(PROMPT_CHARS));
        wide.push("auch".to_string());
        assert_eq!(vocabulary_prompt(&wide), Some("kurz".to_string()));
    }

    #[test]
    fn a_busy_model_is_waited_for_as_its_server_says_and_never_long() {
        assert_eq!(wait_after_busy(None), Duration::from_millis(500));
        assert_eq!(wait_after_busy(Some(1)), Duration::from_secs(1));
        assert_eq!(wait_after_busy(Some(0)), Duration::ZERO);
        assert_eq!(wait_after_busy(Some(30)), MAX_BUSY_WAIT);
    }
}
