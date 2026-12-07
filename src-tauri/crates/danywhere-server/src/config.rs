//! DanyWhere Server: its configuration file.
//!
//! One TOML file says where the server listens, who may open a session,
//! where the speech models are, which of them it holds and for what, and its
//! limits:
//!
//! ```toml
//! name = "wohnzimmer"
//!
//! [listen]
//! address = "127.0.0.1:8443"
//!
//! [[access]]                    # one entry per person
//! name = "anna"
//! key_sha256 = "…"              # from `danywhere-server access new anna`
//!
//! [helper]
//! program = "/opt/danywhere/danywhere-live-host"
//! sharplight_home = "/var/lib/danywhere-server/sharplight"
//!
//! [models]
//! dir = "/var/lib/danywhere-server/models"
//!
//! [[speech]]                    # writes the text of pieces and recordings
//! model = "parakeet-ultra"
//!
//! [[speech]]                    # shows words while a recording runs
//! model = "nemotron-3.5-asr-streaming-0.6b"
//! live_streams = 2              # so many live dictations at once
//!
//! [limits]
//! stream_seconds = 600
//! piece_seconds = 60
//! idle_seconds = 60
//! sessions_per_key = 2
//! operations = 8
//! ```
//!
//! A key the file doesn't know is an error, not a setting left out: a typo
//! must not start a server other than the one its operator meant. A server
//! that listens needs an access key, on `127.0.0.1` too: whatever can reach
//! the address could use it otherwise.
//!
//! A Windows path goes into single quotes (`dir = 'C:\models'`): between
//! double quotes TOML reads its backslashes as escapes.

use std::path::{Path, PathBuf};

use danywhere_core::server_protocol::Limits;
use serde::Deserialize;

use crate::access::AccessKey;

/// The only engine a model is held in, in this build.
pub const SHARPLIGHT: &str = "sharplight";

/// The most places for live streams one model may have.
pub const MAX_LIVE_STREAMS: u32 = 16;

fn default_name() -> String {
    "danywhere-server".to_string()
}

/// The configuration file.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    /// The server's name, which `hello` tells the app.
    #[serde(default = "default_name")]
    pub name: String,
    #[serde(default)]
    pub listen: Listen,
    /// Who may open a session.
    #[serde(default)]
    pub access: Vec<AccessEntry>,
    pub helper: Helper,
    pub models: Models,
    /// The speech models the server holds.
    #[serde(default)]
    pub speech: Vec<Speech>,
    #[serde(default)]
    pub limits: LimitsConfig,
}

/// Where the server listens.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Listen {
    /// The address and port (`0.0.0.0:8443`); the command line's `--listen`
    /// goes before it.
    #[serde(default)]
    pub address: Option<String>,
}

/// One person's access.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AccessEntry {
    /// The person's name, for the log.
    pub name: String,
    /// The SHA-256 of the person's key, as 64 hexadecimal digits.
    pub key_sha256: String,
}

/// The helper program that holds a model (`danywhere-live-host`).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Helper {
    pub program: PathBuf,
    /// Where its Sharplight keeps what it compiled; without it Sharplight
    /// chooses.
    #[serde(default)]
    pub sharplight_home: Option<PathBuf>,
}

/// Where the models' files are.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Models {
    pub dir: PathBuf,
}

/// One speech model the server holds.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Speech {
    /// The model's id in the catalog, as the offer names it.
    pub model: String,
    /// Its file in [`Models::dir`]; without it the catalog's file of the
    /// model.
    #[serde(default)]
    pub file: Option<String>,
    /// How many live streams of it run at once, each in a process of its
    /// own; 0: it shows no words while a recording runs.
    #[serde(default)]
    pub live_streams: u32,
    /// Whether it writes the text of pieces and whole recordings, in one
    /// more process; without it: yes, unless it is held for live streams.
    #[serde(default)]
    pub whole: Option<bool>,
    /// The engine it is held in; only [`SHARPLIGHT`] in this build.
    #[serde(default)]
    pub engine: Option<String>,
}

/// The server's limits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LimitsConfig {
    /// The longest stream, in seconds of audio.
    pub stream_seconds: u32,
    /// The longest piece or whole recording, in seconds of audio.
    pub piece_seconds: u32,
    /// How long a session may be without a message and an operation.
    pub idle_seconds: u32,
    /// How many sessions one access key may have at once.
    pub sessions_per_key: u32,
    /// How many operations one session may have open at once.
    pub operations: usize,
}

impl Default for LimitsConfig {
    fn default() -> Self {
        Self {
            stream_seconds: 600,
            piece_seconds: 60,
            idle_seconds: 60,
            sessions_per_key: 2,
            operations: 8,
        }
    }
}

impl Speech {
    /// Whether the model writes the text of pieces and whole recordings.
    pub fn holds_whole(&self) -> bool {
        self.whole.unwrap_or(self.live_streams == 0)
    }

    /// The model's file in `dir`: the one the entry names, else the
    /// catalog's file of the model. `Err` for a model the catalog doesn't
    /// know and the entry names no file of.
    pub fn path(&self, dir: &Path) -> Result<PathBuf, String> {
        if let Some(file) = &self.file {
            return Ok(dir.join(file));
        }
        let file = danywhere_core::catalog::app_model_id(&self.model)
            .and_then(|id| id.rsplit('/').next())
            .ok_or_else(|| {
                format!(
                    "the model {} isn't in the catalog: name its file (file = \"…\")",
                    self.model
                )
            })?;
        Ok(dir.join(file))
    }
}

impl Config {
    /// Reads the file's `text` and checks it ([`Config::check`]).
    pub fn parse(text: &str) -> Result<Self, String> {
        let config: Self = toml::from_str(text).map_err(|error| {
            // The message alone, with its line: the line itself is not
            // repeated, whatever it holds.
            let line = error
                .span()
                .and_then(|span| text.get(..span.start))
                .map(|before| before.matches('\n').count() + 1);
            match line {
                Some(line) => format!("line {line}: {}", error.message()),
                None => error.message().to_string(),
            }
        })?;
        config.check()?;
        Ok(config)
    }

    /// Whether the server can start with this configuration; `Err` says what
    /// stands against it.
    pub fn check(&self) -> Result<(), String> {
        if self.listen.address.is_some() && self.access.is_empty() {
            return Err(
                "a server that listens needs an access key: add an [[access]] entry \
                 (danywhere-server access new <name>)"
                    .to_string(),
            );
        }
        let mut names: Vec<&str> = Vec::new();
        for entry in &self.access {
            if entry.name.trim().is_empty() {
                return Err("an [[access]] entry has no name".to_string());
            }
            if names.contains(&entry.name.as_str()) {
                return Err(format!("the access name {} is there twice", entry.name));
            }
            names.push(&entry.name);
            let checksum = entry.key_sha256.trim();
            if checksum.len() != 64 || !checksum.chars().all(|c| c.is_ascii_hexdigit()) {
                // Never repeated: it may be the key itself.
                return Err(format!(
                    "key_sha256 of the access {} is no SHA-256 checksum (64 hexadecimal digits)",
                    entry.name
                ));
            }
        }
        if self.speech.is_empty() {
            return Err("no model to offer: add a [[speech]] entry".to_string());
        }
        let mut models: Vec<&str> = Vec::new();
        for speech in &self.speech {
            if models.contains(&speech.model.as_str()) {
                return Err(format!("the model {} is there twice", speech.model));
            }
            models.push(&speech.model);
            if let Some(engine) = speech
                .engine
                .as_deref()
                .filter(|engine| *engine != SHARPLIGHT)
            {
                return Err(format!(
                    "the model {} names the engine {engine}; this build holds models only in \
                     {SHARPLIGHT}",
                    speech.model
                ));
            }
            if speech.live_streams > MAX_LIVE_STREAMS {
                return Err(format!(
                    "the model {} asks for {} live_streams; at most {MAX_LIVE_STREAMS}",
                    speech.model, speech.live_streams
                ));
            }
            if speech.live_streams == 0 && !speech.holds_whole() {
                return Err(format!(
                    "the model {} is held for nothing: neither live_streams nor whole",
                    speech.model
                ));
            }
        }
        Ok(())
    }

    /// The limits as `hello` names them.
    pub fn limits(&self) -> Limits {
        Limits {
            stream_seconds: self.limits.stream_seconds,
            piece_seconds: self.limits.piece_seconds,
            idle_seconds: self.limits.idle_seconds,
            sessions_per_key: self.limits.sessions_per_key,
        }
    }

    /// The access keys.
    pub fn access_keys(&self) -> Vec<AccessKey> {
        self.access
            .iter()
            .map(|entry| AccessKey {
                name: entry.name.clone(),
                key_sha256: entry.key_sha256.trim().to_string(),
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CHECKSUM: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

    /// What every configuration of these tests has.
    const BASE: &str = r#"
        [helper]
        program = "/opt/danywhere/danywhere-live-host"

        [models]
        dir = "/models"
    "#;

    /// `BASE` with `more` before it (top-level keys) and `tables` after it.
    fn parsed(more: &str, tables: &str) -> Result<Config, String> {
        Config::parse(&format!("{more}\n{BASE}\n{tables}"))
    }

    const ONE_MODEL: &str = r#"
        [[speech]]
        model = "parakeet-ultra"
    "#;

    fn access(name: &str) -> String {
        format!("[[access]]\nname = \"{name}\"\nkey_sha256 = \"{CHECKSUM}\"\n")
    }

    #[test]
    fn a_whole_configuration_reads_as_written() {
        let config = Config::parse(&format!(
            r#"
            name = "wohnzimmer"

            [listen]
            address = "127.0.0.1:8443"

            [[access]]
            name = "anna"
            key_sha256 = "{CHECKSUM}"

            [helper]
            program = "/opt/danywhere/danywhere-live-host"
            sharplight_home = "/var/lib/danywhere-server/sharplight"

            [models]
            dir = "/var/lib/danywhere-server/models"

            [[speech]]
            model = "parakeet-ultra"

            [[speech]]
            model = "nemotron-3.5-asr-streaming-0.6b"
            live_streams = 2

            [limits]
            stream_seconds = 300
            piece_seconds = 45
            idle_seconds = 30
            sessions_per_key = 3
            operations = 6
            "#
        ))
        .expect("a valid configuration");
        assert_eq!(config.name, "wohnzimmer");
        assert_eq!(config.listen.address.as_deref(), Some("127.0.0.1:8443"));
        assert_eq!(
            config.access_keys(),
            vec![AccessKey {
                name: "anna".to_string(),
                key_sha256: CHECKSUM.to_string()
            }]
        );
        assert_eq!(
            config.helper,
            Helper {
                program: PathBuf::from("/opt/danywhere/danywhere-live-host"),
                sharplight_home: Some(PathBuf::from("/var/lib/danywhere-server/sharplight")),
            }
        );
        assert_eq!(
            config.models.dir,
            PathBuf::from("/var/lib/danywhere-server/models")
        );
        assert_eq!(config.speech.len(), 2);
        assert_eq!(config.speech[1].live_streams, 2);
        assert_eq!(
            config.limits(),
            Limits {
                stream_seconds: 300,
                piece_seconds: 45,
                idle_seconds: 30,
                sessions_per_key: 3,
            }
        );
        assert_eq!(config.limits.operations, 6);
    }

    #[test]
    fn what_is_left_out_has_its_default() {
        let config = parsed("", ONE_MODEL).expect("a valid configuration");
        assert_eq!(config.name, "danywhere-server");
        assert_eq!(config.listen.address, None);
        assert_eq!(config.helper.sharplight_home, None);
        assert_eq!(
            config.limits(),
            Limits {
                stream_seconds: 600,
                piece_seconds: 60,
                idle_seconds: 60,
                sessions_per_key: 2,
            }
        );
        assert_eq!(config.limits.operations, 8);
        // A limit named alone leaves the others as they are.
        let config =
            parsed("", &format!("{ONE_MODEL}\n[limits]\npiece_seconds = 30")).expect("valid");
        assert_eq!(config.limits.piece_seconds, 30);
        assert_eq!(config.limits.stream_seconds, 600);
    }

    #[test]
    fn a_server_that_listens_needs_an_access_key() {
        let listening = "[listen]\naddress = \"127.0.0.1:8443\"\n";
        let failed =
            parsed("", &format!("{ONE_MODEL}\n{listening}")).expect_err("it listens without a key");
        assert!(failed.contains("access"), "{failed}");
        assert!(parsed("", &format!("{ONE_MODEL}\n{listening}\n{}", access("anna"))).is_ok());
        // Without an address nothing can reach it over a network.
        assert!(parsed("", ONE_MODEL).is_ok());
    }

    #[test]
    fn a_key_the_file_does_not_know_is_an_error_that_names_it() {
        let failed = parsed("nmae = \"wohnzimmer\"", ONE_MODEL).expect_err("a typo");
        assert!(failed.contains("nmae"), "{failed}");
        let failed = parsed(
            "",
            "[[speech]]\nmodel = \"parakeet-ultra\"\nlive_stream = 2",
        )
        .expect_err("a typo");
        assert!(failed.contains("live_stream"), "{failed}");
        let failed =
            parsed("", &format!("{ONE_MODEL}\n[limits]\nqueue = 8")).expect_err("not a limit");
        assert!(failed.contains("queue"), "{failed}");
        assert!(Config::parse("not toml at all [").is_err());
    }

    #[test]
    fn a_models_file_is_the_catalogs_unless_the_entry_names_one() {
        let dir = Path::new("/models");
        let speech = |model: &str, file: Option<&str>| Speech {
            model: model.to_string(),
            file: file.map(str::to_string),
            live_streams: 0,
            whole: None,
            engine: None,
        };
        assert_eq!(
            speech("parakeet-ultra", None).path(dir),
            Ok(PathBuf::from("/models/parakeet-ultra-Q8_0.gguf"))
        );
        assert_eq!(
            speech("parakeet-ultra", Some("ultra-f16.gguf")).path(dir),
            Ok(PathBuf::from("/models/ultra-f16.gguf"))
        );
        assert_eq!(
            speech("my-own-model", Some("mine.gguf")).path(dir),
            Ok(PathBuf::from("/models/mine.gguf"))
        );
        let failed = speech("my-own-model", None)
            .path(dir)
            .expect_err("the catalog doesn't know it");
        assert!(failed.contains("my-own-model"), "{failed}");
    }

    #[test]
    fn a_model_is_held_for_text_unless_it_is_held_for_live_streams() {
        let config = parsed(
            "",
            r#"
            [[speech]]
            model = "parakeet-ultra"

            [[speech]]
            model = "nemotron-3.5-asr-streaming-0.6b"
            live_streams = 2

            [[speech]]
            model = "parakeet-unified-en-0.6b"
            live_streams = 1
            whole = true
            "#,
        )
        .expect("a valid configuration");
        let held: Vec<(u32, bool)> = config
            .speech
            .iter()
            .map(|speech| (speech.live_streams, speech.holds_whole()))
            .collect();
        assert_eq!(held, vec![(0, true), (2, false), (1, true)]);

        let failed = parsed("", "[[speech]]\nmodel = \"parakeet-ultra\"\nwhole = false")
            .expect_err("held for nothing");
        assert!(failed.contains("parakeet-ultra"), "{failed}");
    }

    #[test]
    fn a_configuration_the_server_could_not_stand_by_is_refused() {
        // No model at all.
        let failed = parsed("", "").expect_err("nothing to offer");
        assert!(failed.contains("speech"), "{failed}");
        // A model twice.
        let failed = parsed("", &format!("{ONE_MODEL}\n{ONE_MODEL}")).expect_err("twice");
        assert!(failed.contains("parakeet-ultra"), "{failed}");
        // A name twice, and a checksum that is none.
        let failed = parsed(
            "",
            &format!("{ONE_MODEL}\n{}\n{}", access("anna"), access("anna")),
        )
        .expect_err("twice");
        assert!(failed.contains("anna"), "{failed}");
        let failed = parsed(
            "",
            &format!("{ONE_MODEL}\n[[access]]\nname = \"ben\"\nkey_sha256 = \"bens-key\""),
        )
        .expect_err("a key, not its checksum");
        assert!(failed.contains("ben"), "{failed}");
        assert!(
            !failed.contains("bens-key"),
            "what may be a key is not repeated: {failed}"
        );
        // An engine this build doesn't have, and more places than it gives.
        let failed = parsed(
            "",
            "[[speech]]\nmodel = \"whisper-large-v3-turbo\"\nengine = \"worker\"",
        )
        .expect_err("no worker in this build");
        assert!(failed.contains("worker"), "{failed}");
        assert!(parsed(
            "",
            "[[speech]]\nmodel = \"parakeet-ultra\"\nengine = \"sharplight\""
        )
        .is_ok());
        let failed = parsed(
            "",
            "[[speech]]\nmodel = \"nemotron-3.5-asr-streaming-0.6b\"\nlive_streams = 17",
        )
        .expect_err("too many places");
        assert!(failed.contains("live_streams"), "{failed}");
    }
}
