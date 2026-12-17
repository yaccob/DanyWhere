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

use crate::post_process_place::ServerJobError;
use crate::server_protocol::{ErrorCode, OfferedLlm, OfferedModel, PostProcessOffer};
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

    /// The base address itself, under which the providers' client finds
    /// `/chat/completions`.
    pub fn base(&self) -> &str {
        &self.base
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

    /// The map of which model writes and shows which language
    /// (`crate::speech_model_map`), beside the API rather than in it: the
    /// base without a `/v1` at its end, then `/danywhere/speech-models.json`.
    pub fn speech_models(&self) -> String {
        let beside = self.base.strip_suffix("/v1").unwrap_or(&self.base);
        format!("{beside}/danywhere/speech-models.json")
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

/// A model as a Sharplight server's list names it: the name it is asked
/// for by, and the kind Sharplight gives it (`sharplight.kind`: `chat` for
/// a language model, `task` for a speech model), where the list says one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListedModel {
    pub name: String,
    pub kind: Option<String>,
}

/// The id the providers' client and the post-processing flow know a
/// Sharplight server's chat models by: no provider of the factory's, so no
/// provider's rules apply to it; one of DanyWhere's own models for the
/// limits (`post_process_place::asks_own_model`).
pub const POST_PROCESS_PROVIDER_ID: &str = "sharplight";

/// The kind Sharplight's list gives a language model.
pub const CHAT_KIND: &str = "chat";

/// The front of the name under which Sharplight lists a catalog model by
/// its file, beside the short name its operator gave it
/// (`catalog.gemma-4-12b-it-qat.q4-0-gguf` beside `gemma-4-12b`).
pub const CATALOG_PREFIX: &str = "catalog.";

/// What a server whose model list names `listed` post-processes with
/// (user, 2026-12-11, 225 b: post-processing through the signed-in
/// server). Its language models (kind [`CHAT_KIND`]) are its own models,
/// by the short names its operator gave them; a server that gave none
/// offers them by the names it lists. It hands nothing on to a provider,
/// and sets no limit of its own.
pub fn post_process_offer_of(listed: &[ListedModel]) -> PostProcessOffer {
    let chat: Vec<&str> = listed
        .iter()
        .filter(|model| model.kind.as_deref() == Some(CHAT_KIND))
        .map(|model| model.name.as_str())
        .collect();
    let short: Vec<&str> = chat
        .iter()
        .copied()
        .filter(|name| !name.starts_with(CATALOG_PREFIX))
        .collect();
    let offered = if short.is_empty() { chat } else { short };
    PostProcessOffer {
        models: offered
            .into_iter()
            .map(|name| OfferedLlm {
                id: name.to_string(),
            })
            .collect(),
        // The app itself builds every request to a Sharplight server
        // (`sharplight_post_process`): it knows whatever a job requires.
        knows: PostProcessOffer::known_requirements(),
        ..PostProcessOffer::default()
    }
}

/// What a request to a Sharplight server's chat endpoint that failed with
/// `error` (the providers' client's error text) was, where it was the
/// server's doing rather than the post-processing's: refused (`401`, `403`:
/// not signed in or not unlocked; `404`: no such model; `429`: busy; a
/// `5xx`), or lost on the way. `None`: the server answered, and the
/// post-processing failed as it would at any provider.
pub fn server_fault(error: &str) -> Option<ServerJobError> {
    match crate::post_process_failure::error_status(error) {
        Some(401 | 403) => Some(ServerJobError::Refused(ErrorCode::Unknown)),
        Some(404) => Some(ServerJobError::Refused(ErrorCode::UnknownModel)),
        Some(429) => Some(ServerJobError::Refused(ErrorCode::QueueFull)),
        Some(500..=599) => Some(ServerJobError::Refused(ErrorCode::EngineFailed)),
        Some(_) => None,
        // No answer: a connection that was never made sent nothing; one
        // that broke off may have sent the dictation.
        None if TRANSPORT_ERROR_PREFIXES
            .iter()
            .any(|prefix| error.starts_with(prefix)) =>
        {
            Some(ServerJobError::Lost {
                sent: crate::post_process_failure::classify_llm_error(error, true)
                    != crate::post_process_failure::FailureReason::Unreachable,
            })
        }
        None => None,
    }
}

/// Whether `error`, a chat request's failure as the providers' client
/// writes it (`STATUS_ERROR_PREFIX`, the status, the answer's text), is the
/// server's 401 to the request's token or key, which a sign-in renews once.
/// A page in HTML is something in between that answers in the server's
/// place (a hotel's or a company's sign-in page), never the server, which
/// answers its API in JSON, and renews nothing. The client's text keeps the
/// answer's body but not its headers, so the body tells.
pub fn refused_token(error: &str) -> bool {
    if crate::post_process_failure::error_status(error) != Some(401) {
        return false;
    }
    let body = error
        .strip_prefix(crate::post_process_failure::STATUS_ERROR_PREFIX)
        .and_then(|answer| answer.split_once(": "))
        .map_or("", |(_, body)| body);
    !body.trim_start().starts_with('<')
}

/// How the providers' client begins the text of a request that got no
/// answer, the first and a retry (`danywhere_llm::client::attempts`).
const TRANSPORT_ERROR_PREFIXES: [&str; 2] = ["HTTP request failed", "HTTP retry failed"];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::get_default_settings;

    #[test]
    fn only_the_servers_401_is_a_refused_token() {
        let prefix = crate::post_process_failure::STATUS_ERROR_PREFIX;
        for (error, refused) in [
            (
                format!("{prefix}401 Unauthorized: {{\"error\":{{\"code\":\"invalid_api_key\"}}}}"),
                true,
            ),
            (format!("{prefix}401 Unauthorized: "), true),
            (format!("{prefix}401 Unauthorized"), true),
            (
                format!("{prefix}401 Unauthorized: \n <!DOCTYPE html><html>Sign in</html>"),
                false,
            ),
            (
                format!("{prefix}401 Unauthorized: <html><body/></html>"),
                false,
            ),
            (format!("{prefix}403 Forbidden: {{}}"), false),
            (
                format!("{prefix}511 Network Authentication Required: {{}}"),
                false,
            ),
            ("HTTP request failed: timed out".to_string(), false),
        ] {
            assert_eq!(refused_token(&error), refused, "{error}");
        }
    }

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

    /// Sharplight lists every installation in every room's model list,
    /// under a catalog name such as `catalog.whisper-large-v3-turbo.Q8_0`
    /// (2026-12-11). Only the table's own names count: Whisper listed that
    /// way is not offered, so the onboarding never picks it while it loses
    /// text (sidecar qa/2026-12-11_1340, the user's word of ~14:11).
    #[test]
    fn a_model_listed_under_a_catalog_name_is_not_offered() {
        let offer = offer_of(&names(&[
            "catalog.whisper-large-v3-turbo.Q8_0",
            "parakeet-ultra",
            "nemotron-3.5-asr-streaming-0.6b",
        ]));
        let ids: Vec<&str> = offer.iter().map(|model| model.id.as_str()).collect();
        assert_eq!(
            ids,
            vec!["nemotron-3.5-asr-streaming-0.6b", "parakeet-ultra"]
        );
        let text: Vec<&str> = offer
            .iter()
            .filter(|model| model.whole)
            .map(|model| model.id.as_str())
            .collect();
        assert_eq!(text, vec!["parakeet-ultra"]);
        assert!(offer_of(&names(&["catalog.whisper-large-v3-turbo.Q8_0"])).is_empty());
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
    fn the_map_of_models_lies_beside_the_api_under_the_same_server() {
        let factory = Endpoint::parse(FACTORY_ADDRESS).unwrap();
        assert_eq!(
            factory.speech_models(),
            "https://api.danywhere.net/danywhere/speech-models.json"
        );
        let tunnel = Endpoint::parse("http://127.0.0.1:18600/v1/").unwrap();
        assert_eq!(
            tunnel.speech_models(),
            "http://127.0.0.1:18600/danywhere/speech-models.json"
        );
        // A base under a path of its own keeps it; one without /v1 gets the
        // file beneath it.
        let prefixed = Endpoint::parse("https://example.org/sharplight/v1").unwrap();
        assert_eq!(
            prefixed.speech_models(),
            "https://example.org/sharplight/danywhere/speech-models.json"
        );
        let bare = Endpoint::parse("http://10.0.0.5:8080").unwrap();
        assert_eq!(
            bare.speech_models(),
            "http://10.0.0.5:8080/danywhere/speech-models.json"
        );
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

    fn listed(models: &[(&str, Option<&str>)]) -> Vec<ListedModel> {
        models
            .iter()
            .map(|(name, kind)| ListedModel {
                name: name.to_string(),
                kind: kind.map(str::to_string),
            })
            .collect()
    }

    fn own_models(offer: &PostProcessOffer) -> Vec<&str> {
        offer.models.iter().map(|model| model.id.as_str()).collect()
    }

    #[test]
    fn the_server_post_processes_with_its_chat_models_by_their_short_names() {
        // As DanyWhere's own server lists them (2026-12-11).
        let offer = post_process_offer_of(&listed(&[
            ("catalog.gemma-4-12b-it-qat.q4-0-gguf", Some("chat")),
            (
                "catalog.nemotron-3.5-asr-streaming-0.6b.f32-safetensors",
                Some("task"),
            ),
            ("catalog.parakeet-ultra.f16-safetensors", Some("task")),
            ("gemma-4-12b", Some("chat")),
            ("nemotron-3.5-asr-streaming-0.6b", Some("task")),
            ("parakeet-ultra", Some("task")),
        ]));
        assert_eq!(own_models(&offer), vec!["gemma-4-12b"]);
        // It hands nothing on and sets no limit of its own.
        assert!(offer.forwards.is_empty());
        assert_eq!((offer.queue, offer.request_bytes), (0, 0));
        assert!(offer.takes(&crate::post_process_job::JobModel::Own {
            id: "gemma-4-12b".to_string()
        }));
    }

    #[test]
    fn a_server_without_short_names_offers_its_chat_models_as_it_lists_them() {
        let offer = post_process_offer_of(&listed(&[
            ("catalog.gemma-4-12b-it-qat.q4-0-gguf", Some("chat")),
            ("catalog.ministral-3-14b.q8-0-gguf", Some("chat")),
            ("catalog.parakeet-ultra.f16-safetensors", Some("task")),
        ]));
        assert_eq!(
            own_models(&offer),
            vec![
                "catalog.gemma-4-12b-it-qat.q4-0-gguf",
                "catalog.ministral-3-14b.q8-0-gguf"
            ]
        );
    }

    #[test]
    fn a_model_whose_kind_is_unknown_or_no_chat_is_no_post_processing_model() {
        let offer = post_process_offer_of(&listed(&[
            ("parakeet-ultra", Some("task")),
            ("something", None),
            ("embedder", Some("embedding")),
        ]));
        assert!(offer.is_empty());
        assert!(post_process_offer_of(&[]).is_empty());
    }

    #[test]
    fn the_endpoint_gives_its_base_for_the_chat_completions() {
        let endpoint = Endpoint::parse("  https://api.danywhere.net/v1/ ").unwrap();
        assert_eq!(endpoint.base(), "https://api.danywhere.net/v1");
        let tunnel = Endpoint::parse("http://127.0.0.1:18600/v1").unwrap();
        assert_eq!(tunnel.base(), "http://127.0.0.1:18600/v1");
    }

    /// An error answer in the providers' client's form.
    fn status(code: u16) -> String {
        format!(
            "{}{code} Some Reason: {{\"error\":{{\"message\":\"…\"}}}}",
            crate::post_process_failure::STATUS_ERROR_PREFIX
        )
    }

    #[test]
    fn a_refusing_or_failing_server_is_the_servers_doing() {
        use crate::server_protocol::ErrorCode;
        for code in [401, 403] {
            assert_eq!(
                server_fault(&status(code)),
                Some(ServerJobError::Refused(ErrorCode::Unknown)),
                "{code}"
            );
        }
        assert_eq!(
            server_fault(&status(404)),
            Some(ServerJobError::Refused(ErrorCode::UnknownModel))
        );
        assert_eq!(
            server_fault(&status(429)),
            Some(ServerJobError::Refused(ErrorCode::QueueFull))
        );
        for code in [500, 502, 503, 504] {
            assert_eq!(
                server_fault(&status(code)),
                Some(ServerJobError::Refused(ErrorCode::EngineFailed)),
                "{code}"
            );
        }
        for fault in [
            server_fault(&status(401)),
            server_fault(&status(429)),
            server_fault(&status(503)),
        ] {
            assert!(fault.unwrap().is_the_servers());
        }
    }

    #[test]
    fn a_request_that_never_reached_the_server_was_not_sent_and_one_cut_off_may_have_been() {
        let refused = "HTTP request failed (kind: request, connect, url: https://api.danywhere.net/v1/chat/completions): caused by: error sending request -> client error (Connect) -> tcp connect error -> Connection refused (os error 61)";
        assert_eq!(
            server_fault(refused),
            Some(ServerJobError::Lost { sent: false })
        );
        let cut_off = "HTTP request failed (kind: request, body, url: https://api.danywhere.net/v1/chat/completions): caused by: error decoding response body -> connection closed before message completed";
        assert_eq!(
            server_fault(cut_off),
            Some(ServerJobError::Lost { sent: true })
        );
    }

    #[test]
    fn an_answer_of_the_model_that_fails_is_a_failed_post_processing() {
        // The request was too long for the model, or its answer was cut
        // off: the post-processing failed, as it would at any provider.
        assert_eq!(server_fault(&status(400)), None);
        assert_eq!(
            server_fault("Response was truncated at the provider's output token limit"),
            None
        );
        assert_eq!(server_fault("Empty response from API"), None);
    }

    #[test]
    fn a_busy_model_is_waited_for_as_its_server_says_and_never_long() {
        assert_eq!(wait_after_busy(None), Duration::from_millis(500));
        assert_eq!(wait_after_busy(Some(1)), Duration::from_secs(1));
        assert_eq!(wait_after_busy(Some(0)), Duration::ZERO);
        assert_eq!(wait_after_busy(Some(30)), MAX_BUSY_WAIT);
    }
}
