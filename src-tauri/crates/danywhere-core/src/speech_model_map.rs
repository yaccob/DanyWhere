//! DanyWhere: which of a Sharplight server's models writes or shows each
//! dictation language, from a small file beside the server's API
//! (`speech-models.json`, the user's 242 a of 2026-12-11), so that the
//! choice changes without an update of the app.
//!
//! The file names the server's models by the names its model list gives
//! (`GET /v1/models`), each with the catalog's model it is, what it does
//! (`whole`, `live`) and what it reads (`takes_prompt`, `translates`); then,
//! for the languages, which models in which order: `default` for every
//! language the model speaks by the app's catalog, and `languages.<code>`
//! for one language, where the file's word counts and the catalog's list of
//! languages isn't asked. Either way only a model the server lists right now
//! is taken ([`SpeechModelMap::offered`]). A model marked `needs_language`
//! is told the dictation's language wherever the app can tell it, although
//! the catalog says it finds the language itself ([`MapModel::needs_language`]).
//!
//! The app reads it at `<base address without /v1>/danywhere/speech-models.json`
//! ([`crate::sharplight_server::Endpoint::speech_models`]). Without a file,
//! with one it can't read or of another format version, the built-in map
//! applies ([`SpeechModelMap::built_in`]): the table
//! [`crate::sharplight_server::SHARPLIGHT_MODELS`], with Parakeet Ultra
//! writing and Nemotron showing the words (Whisper isn't taken while it
//! loses text, the user's word of ~14:11).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::server_protocol::OfferedModel;
use crate::sharplight_server::SHARPLIGHT_MODELS;

/// The version of the file's format the app reads.
pub const MAP_FORMAT: u64 = 1;

/// The most the file may hold, in bytes; a longer one is no map.
pub const MAP_MAX_BYTES: usize = 64 * 1024;

/// A model of the server as the map knows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, specta::Type)]
pub struct MapModel {
    /// The name the server lists it under and is asked for it by.
    pub name: String,
    /// Its id in the app's catalog.
    pub catalog_id: String,
    /// It writes the text of a piece (`POST /audio/transcriptions`).
    pub whole: bool,
    /// It shows words while a recording runs (the live WebSocket).
    pub live: bool,
    /// It reads a run's `prompt` (the word lists' terms).
    pub takes_prompt: bool,
    /// It translates into English (`POST /audio/translations`).
    pub translates: bool,
    /// It is to be told a dictation's language wherever the app can tell
    /// it, although the catalog says it finds the language itself: its own
    /// finding gets languages wrong (Qwen3-ASR took Chinese for English, the
    /// coordinator's probe of 2026-12-11). The app then plans the language
    /// as for a model that doesn't find it
    /// (`danywhere_transcription::language_detection`). Not for the
    /// frontend, which chooses no language by it.
    #[serde(skip)]
    pub needs_language: bool,
}

/// The models for a language, by their names, the one to take first first.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ModelChoice {
    /// The models that write a dictation's text.
    #[serde(default)]
    pub whole: Vec<String>,
    /// The models that show its words while it is recorded.
    #[serde(default)]
    pub live: Vec<String>,
}

/// Which model writes and shows which language on a Sharplight server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, specta::Type)]
pub struct SpeechModelMap {
    /// The models, each catalog model once.
    pub models: Vec<MapModel>,
    /// The order for every language without an entry of its own, among the
    /// models that speak it by the app's catalog.
    pub default: ModelChoice,
    /// A language's own order, by the app's code for it (`nb`, `fil`, `he`),
    /// whatever the catalog says it speaks; an empty list is none.
    pub languages: BTreeMap<String, ModelChoice>,
    /// It came from the server's file, not from the app's own table.
    pub from_server: bool,
}

/// Why a file is no map the app takes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MapError {
    /// It holds more than [`MAP_MAX_BYTES`].
    TooLarge,
    /// It isn't the JSON of a map.
    Unreadable,
    /// Its format version isn't [`MAP_FORMAT`].
    OtherFormat(u64),
}

impl std::fmt::Display for MapError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TooLarge => write!(f, "it holds more than {MAP_MAX_BYTES} bytes"),
            Self::Unreadable => write!(f, "it isn't the JSON of a map"),
            Self::OtherFormat(format) => {
                write!(f, "its format is {format}, the app reads {MAP_FORMAT}")
            }
        }
    }
}

/// The file's version alone, read before the rest.
#[derive(Deserialize)]
struct FileVersion {
    format: u64,
}

/// The file as it is written; fields the app doesn't know are skipped.
#[derive(Deserialize)]
struct MapFile {
    #[serde(default)]
    models: BTreeMap<String, FileModel>,
    #[serde(default)]
    default: ModelChoice,
    #[serde(default)]
    languages: BTreeMap<String, ModelChoice>,
}

#[derive(Deserialize)]
struct FileModel {
    catalog_id: String,
    #[serde(default)]
    whole: bool,
    #[serde(default)]
    live: bool,
    #[serde(default)]
    takes_prompt: bool,
    #[serde(default)]
    translates: bool,
    #[serde(default)]
    needs_language: bool,
}

impl SpeechModelMap {
    /// The app's own map, for a server without a file it can read.
    pub fn built_in() -> Self {
        Self {
            models: SHARPLIGHT_MODELS
                .iter()
                .map(|model| MapModel {
                    name: model.name.to_string(),
                    catalog_id: model.catalog_id.to_string(),
                    whole: model.whole,
                    live: model.live,
                    takes_prompt: model.takes_prompt,
                    translates: model.translates,
                    // No model of the app's own table needs it.
                    needs_language: false,
                })
                .collect(),
            default: ModelChoice {
                whole: vec!["parakeet-ultra".to_string()],
                live: vec!["nemotron-3.5-asr-streaming-0.6b".to_string()],
            },
            languages: BTreeMap::new(),
            from_server: false,
        }
    }

    /// The map a server's file `bytes` gives. A model whose catalog id the
    /// app doesn't know is left out, and so is a second name for a catalog
    /// model the map has already.
    pub fn parse(bytes: &[u8]) -> Result<Self, MapError> {
        if bytes.len() > MAP_MAX_BYTES {
            return Err(MapError::TooLarge);
        }
        let version: FileVersion =
            serde_json::from_slice(bytes).map_err(|_| MapError::Unreadable)?;
        if version.format != MAP_FORMAT {
            return Err(MapError::OtherFormat(version.format));
        }
        let file: MapFile = serde_json::from_slice(bytes).map_err(|_| MapError::Unreadable)?;
        let mut models: Vec<MapModel> = Vec::new();
        for (name, model) in file.models {
            if crate::catalog::app_model_id(&model.catalog_id).is_none()
                || models
                    .iter()
                    .any(|known| known.catalog_id == model.catalog_id)
            {
                continue;
            }
            models.push(MapModel {
                name,
                catalog_id: model.catalog_id,
                whole: model.whole,
                live: model.live,
                takes_prompt: model.takes_prompt,
                translates: model.translates,
                needs_language: model.needs_language,
            });
        }
        Ok(Self {
            models,
            default: file.default,
            languages: file.languages,
            from_server: true,
        })
    }

    /// The map as far as a server whose model list names `listed` serves
    /// it: only its models that the list names.
    pub fn offered(&self, listed: &[String]) -> Self {
        Self {
            models: self
                .models
                .iter()
                .filter(|model| listed.contains(&model.name))
                .cloned()
                .collect(),
            ..self.clone()
        }
    }

    /// The models as the server's offer, by their catalog ids.
    pub fn offer(&self) -> Vec<OfferedModel> {
        self.models
            .iter()
            .map(|model| OfferedModel {
                id: model.catalog_id.clone(),
                live: model.live,
                whole: model.whole,
            })
            .collect()
    }

    /// The map's model that is the catalog's `catalog_id`.
    pub fn model_of(&self, catalog_id: &str) -> Option<&MapModel> {
        self.models
            .iter()
            .find(|model| model.catalog_id == catalog_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(listed: &[&str]) -> Vec<String> {
        listed.iter().map(|name| name.to_string()).collect()
    }

    fn ids(map: &SpeechModelMap) -> Vec<&str> {
        map.models
            .iter()
            .map(|model| model.catalog_id.as_str())
            .collect()
    }

    const TODAY: &str = r#"{
      "format": 1,
      "models": {
        "parakeet-ultra": {"catalog_id": "parakeet-ultra", "whole": true},
        "nemotron-3.5-asr-streaming-0.6b": {"catalog_id": "nemotron-3.5-asr-streaming-0.6b", "live": true},
        "qwen3-asr-1.7b": {"catalog_id": "Qwen3-ASR-1.7B", "whole": true, "takes_prompt": true}
      },
      "default": {"whole": ["parakeet-ultra"], "live": ["nemotron-3.5-asr-streaming-0.6b"]},
      "languages": {"ja": {"whole": ["qwen3-asr-1.7b"], "live": ["nemotron-3.5-asr-streaming-0.6b"]}}
    }"#;

    #[test]
    fn the_built_in_map_writes_with_parakeet_alone_and_shows_with_nemotron() {
        let map = SpeechModelMap::built_in();
        assert_eq!(map.default.whole, names(&["parakeet-ultra"]));
        assert_eq!(
            map.default.live,
            names(&["nemotron-3.5-asr-streaming-0.6b"])
        );
        assert!(map.languages.is_empty());
        assert!(!map.from_server);
        // Whisper stays known with what it reads, but no order names it.
        let whisper = map.model_of("whisper-large-v3-turbo").expect("whisper");
        assert!(whisper.takes_prompt && whisper.translates && whisper.whole);
        assert_eq!(
            ids(&map),
            vec![
                "nemotron-3.5-asr-streaming-0.6b",
                "parakeet-ultra",
                "whisper-large-v3-turbo"
            ]
        );
    }

    #[test]
    fn a_file_gives_its_models_orders_and_languages() {
        let map = SpeechModelMap::parse(TODAY.as_bytes()).expect("a map");
        assert!(map.from_server);
        let qwen = map.model_of("Qwen3-ASR-1.7B").expect("qwen");
        assert_eq!(qwen.name, "qwen3-asr-1.7b");
        assert!(qwen.whole && qwen.takes_prompt && !qwen.live && !qwen.translates);
        assert_eq!(map.default.whole, names(&["parakeet-ultra"]));
        assert_eq!(
            map.languages.get("ja").map(|choice| choice.whole.clone()),
            Some(names(&["qwen3-asr-1.7b"]))
        );
    }

    /// The file as it stands beside api.danywhere.net (read 2026-12-11
    /// 19:18): Qwen3-ASR is marked as needing its language told.
    const WITH_NEEDS_LANGUAGE: &str = r#"{
      "format": 1,
      "models": {
        "parakeet-ultra": {"catalog_id": "parakeet-ultra", "whole": true, "live": false,
          "takes_prompt": false, "translates": false},
        "qwen3-asr-1.7b": {"catalog_id": "Qwen3-ASR-1.7B", "whole": true, "live": false,
          "takes_prompt": false, "translates": false, "needs_language": true}
      },
      "default": {"whole": ["parakeet-ultra"]},
      "languages": {"ja": {"whole": ["qwen3-asr-1.7b"]}}
    }"#;

    #[test]
    fn a_model_marked_as_needing_its_language_says_so_and_no_other_does() {
        let map = SpeechModelMap::parse(WITH_NEEDS_LANGUAGE.as_bytes()).expect("a map");
        let qwen = map.model_of("Qwen3-ASR-1.7B").expect("qwen");
        assert!(qwen.needs_language, "the file marks Qwen");
        let parakeet = map.model_of("parakeet-ultra").expect("parakeet");
        assert!(!parakeet.needs_language, "unmarked is false");
        // The mark survives the offer's filter.
        let offered = map.offered(&names(&["qwen3-asr-1.7b"]));
        assert!(
            offered
                .model_of("Qwen3-ASR-1.7B")
                .expect("offered")
                .needs_language
        );
        // A file without the field, and the app's own map, mark none.
        let today = SpeechModelMap::parse(TODAY.as_bytes()).expect("a map");
        assert!(today.models.iter().all(|model| !model.needs_language));
        assert!(SpeechModelMap::built_in()
            .models
            .iter()
            .all(|model| !model.needs_language));
    }

    #[test]
    fn the_mark_stays_out_of_what_the_frontend_reads() {
        let map = SpeechModelMap::parse(WITH_NEEDS_LANGUAGE.as_bytes()).expect("a map");
        let json = serde_json::to_string(&map).expect("serializes");
        assert!(!json.contains("needs_language"), "{json}");
    }

    #[test]
    fn fields_the_app_doesnt_know_are_skipped() {
        let map = SpeechModelMap::parse(
            br#"{"format": 1, "note": "x",
                "models": {"parakeet-ultra": {"catalog_id": "parakeet-ultra", "whole": true, "speed": 3}},
                "default": {"whole": ["parakeet-ultra"], "later": []}}"#,
        )
        .expect("a map");
        assert_eq!(ids(&map), vec!["parakeet-ultra"]);
        assert!(map.default.live.is_empty());
    }

    #[test]
    fn a_model_the_catalog_doesnt_know_and_a_second_name_are_left_out() {
        let map = SpeechModelMap::parse(
            br#"{"format": 1, "models": {
                "a-new-one": {"catalog_id": "not-in-the-catalog", "whole": true},
                "parakeet-ultra": {"catalog_id": "parakeet-ultra", "whole": true},
                "catalog.parakeet-ultra.int8": {"catalog_id": "parakeet-ultra", "whole": true}}}"#,
        )
        .expect("a map");
        assert_eq!(ids(&map), vec!["parakeet-ultra"]);
        // The names are read in the order of the names; the first for a
        // model stays.
        assert_eq!(map.models[0].name, "catalog.parakeet-ultra.int8");
    }

    #[test]
    fn a_file_of_another_format_or_none_at_all_is_no_map() {
        assert_eq!(
            SpeechModelMap::parse(br#"{"format": 2, "models": {}}"#),
            Err(MapError::OtherFormat(2))
        );
        assert_eq!(
            SpeechModelMap::parse(br#"{"models": {}}"#),
            Err(MapError::Unreadable)
        );
        assert_eq!(
            SpeechModelMap::parse(b"<html>404</html>"),
            Err(MapError::Unreadable)
        );
        assert_eq!(
            SpeechModelMap::parse(br#"{"format": 1, "models": []}"#),
            Err(MapError::Unreadable)
        );
        let mut long = br#"{"format": 1, "note": ""#.to_vec();
        long.resize(MAP_MAX_BYTES + 1, b'x');
        assert_eq!(SpeechModelMap::parse(&long), Err(MapError::TooLarge));
    }

    #[test]
    fn only_the_models_the_server_lists_are_offered_for_a_language_of_its_own_too() {
        let map = SpeechModelMap::parse(TODAY.as_bytes()).expect("a map");
        // The room lists Parakeet and Nemotron, not Qwen: Japanese's own
        // entry names Qwen, and still no model of the offer is Qwen.
        let offered = map.offered(&names(&[
            "parakeet-ultra",
            "nemotron-3.5-asr-streaming-0.6b",
            "gemma-4-12b",
        ]));
        assert_eq!(
            ids(&offered),
            vec!["nemotron-3.5-asr-streaming-0.6b", "parakeet-ultra"]
        );
        assert!(offered.model_of("Qwen3-ASR-1.7B").is_none());
        // The orders stay as the file has them; whoever chooses meets only
        // the offered models.
        assert_eq!(offered.languages, map.languages);
        // Listed under its name, Qwen is offered.
        let with_qwen = map.offered(&names(&["qwen3-asr-1.7b"]));
        assert_eq!(ids(&with_qwen), vec!["Qwen3-ASR-1.7B"]);
        // A catalog name the map doesn't give is no model.
        assert!(map
            .offered(&names(&["catalog.Qwen3-ASR-1.7B.Q8_0"]))
            .models
            .is_empty());
    }

    #[test]
    fn the_offer_names_each_model_by_its_catalog_id_with_what_it_does() {
        let map = SpeechModelMap::parse(TODAY.as_bytes()).expect("a map");
        let offer = map
            .offered(&names(&[
                "qwen3-asr-1.7b",
                "nemotron-3.5-asr-streaming-0.6b",
            ]))
            .offer();
        assert_eq!(
            offer,
            vec![
                OfferedModel {
                    id: "nemotron-3.5-asr-streaming-0.6b".to_string(),
                    live: true,
                    whole: false,
                },
                OfferedModel {
                    id: "Qwen3-ASR-1.7B".to_string(),
                    live: false,
                    whole: true,
                },
            ]
        );
    }

    #[test]
    fn the_built_in_map_offers_what_the_table_did() {
        for listed in [
            names(&["parakeet-ultra", "nemotron-3.5-asr-streaming-0.6b"]),
            names(&["whisper-large-v3-turbo", "gemma-4-12b"]),
            names(&["catalog.whisper-large-v3-turbo.Q8_0"]),
            Vec::new(),
        ] {
            assert_eq!(
                SpeechModelMap::built_in().offered(&listed).offer(),
                crate::sharplight_server::offer_of(&listed),
                "listed {listed:?}"
            );
        }
    }
}
