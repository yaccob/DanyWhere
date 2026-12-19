//! DanyWhere Server: its configuration file.
//!
//! One TOML file says where the server listens, who may open a session,
//! where the models are, which of them it holds and for what, what it hands
//! on to providers, and its limits:
//!
//! ```toml
//! name = "wohnzimmer"
//! common_words = "/opt/danywhere/resources/common-words"  # optional
//!
//! [listen]
//! address = "127.0.0.1:8443"
//!
//! [[access]]                    # one entry per person
//! name = "anna"
//! key_sha256 = "…"              # from `danywhere-server access new anna`
//!
//! [helper]                      # holds the speech models
//! program = "/opt/danywhere/danywhere-live-host"
//! sharplight_home = "/var/lib/danywhere-server/sharplight"
//!
//! [llm_helper]                  # holds the models that post-process
//! program = "/opt/danywhere/danywhere-llm-host"
//! sharplight_home = "/var/lib/danywhere-server/sharplight-llm"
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
//! [[llm]]                       # post-processes; stays loaded
//! model = "gemma-4-12b"         # its id in the server's offer
//! file = "llm/gemma-4-12b-it-qat-q4_0.gguf"  # in [models] dir
//!
//! [forward]                     # hands a job on to its provider
//! with_client_key = true        # with the key that comes with the job
//! providers = ["openai", "anthropic"]
//!
//! [limits]
//! stream_seconds = 600
//! piece_seconds = 60
//! idle_seconds = 60
//! sessions_per_key = 2
//! operations = 8
//! post_process_queue = 8        # jobs that may wait for one model
//! post_process_request_kb = 256 # the largest message of a post-processing
//! ```
//!
//! `common_words` names the folder with the lists of common words that the
//! choice of the collected context's names reads
//! (`danywhere_core::known_terms_choice::set_common_words`); without it the
//! server reads `resources/common-words` in its own program's folder, where
//! every package that carries it puts them ([`Config::common_words_for`]).
//!
//! Without `[[llm]]` and without `[forward]` the server post-processes
//! nothing, and a file written before they existed reads as it did. A job is
//! only ever handed on to a provider of the app's factory list, at the
//! address that list names: `providers` allows some of them by their ids and
//! can name no other.
//!
//! A key the file doesn't know is an error, not a setting left out: a typo
//! must not start a server other than the one its operator meant. A server
//! that listens needs an access key, on `127.0.0.1` too: whatever can reach
//! the address could use it otherwise.
//!
//! The server does not encrypt. So it listens on this computer alone
//! (`127.0.0.1`, `[::1]`) unless `[listen]` says
//! `allow_unencrypted_network = true`, which is for a network that encrypts
//! by itself, such as a VPN: on any other, audio, text and access keys would
//! cross it as they are. The address is told to be this computer's by being
//! one, not by its name: `localhost` is not taken for it. The rule holds for
//! the command line's `--listen` as for the file's address. It says nothing
//! of what passes a port of this computer on to others, a tunnel or a proxy.
//!
//! A Windows path goes into single quotes (`dir = 'C:\models'`): between
//! double quotes TOML reads its backslashes as escapes.

use std::net::SocketAddr;
use std::path::{Path, PathBuf};

use danywhere_core::server_protocol::Limits;
use serde::Deserialize;

use crate::access::AccessKey;
use crate::forward::{self, NotForwardable};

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
    /// The folder with the lists of common words; without it, where a
    /// package puts them ([`Config::common_words_for`]).
    #[serde(default)]
    pub common_words: Option<PathBuf>,
    #[serde(default)]
    pub listen: Listen,
    /// Who may open a session.
    #[serde(default)]
    pub access: Vec<AccessEntry>,
    pub helper: Helper,
    /// The helper program that holds a post-processing model; needed once
    /// there is an `[[llm]]` entry.
    #[serde(default)]
    pub llm_helper: Option<LlmHelper>,
    pub models: Models,
    /// The speech models the server holds.
    #[serde(default)]
    pub speech: Vec<Speech>,
    /// The post-processing models the server holds.
    #[serde(default)]
    pub llm: Vec<Llm>,
    /// What the server hands on to providers.
    #[serde(default)]
    pub forward: Forward,
    #[serde(default)]
    pub limits: LimitsConfig,
}

/// Where the server listens.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Listen {
    /// The address and port (`127.0.0.1:8443`); the command line's `--listen`
    /// goes before it.
    #[serde(default)]
    pub address: Option<String>,
    /// Whether the server may listen where other computers reach it,
    /// although it does not encrypt: for a network that encrypts by itself.
    #[serde(default)]
    pub allow_unencrypted_network: bool,
}

impl Listen {
    /// Why the server may not listen on `address` as this says; `None` when
    /// it may. Without the allowance only an address that is this computer's
    /// passes: an IP address of the loopback range with a port. A name does
    /// not, whatever it is called, since it may lead anywhere; nor does
    /// anything else that is no IP address with a port, which gets words of
    /// its own, so that a slip of the pen is not answered with the way to
    /// lift the rule.
    ///
    /// What passes here is what the listener binds: both read the text as a
    /// socket address first.
    fn refusal(&self, address: &str) -> Option<String> {
        if self.allow_unencrypted_network {
            return None;
        }
        const ALLOWANCE: &str = "in a network that encrypts by itself (a VPN), set \
                                 allow_unencrypted_network = true under [listen]";
        match address.parse::<SocketAddr>() {
            Ok(socket) if socket.ip().is_loopback() => None,
            Ok(socket) => Some(format!(
                "{address} can be reached from other computers, and this server does not \
                 encrypt: audio, text and access keys would cross the network as they are. \
                 Listen on this computer alone (127.0.0.1:{}), or, {ALLOWANCE}",
                socket.port()
            )),
            Err(_) => Some(format!(
                "{address} is not an IP address with a port, so nothing says that only this \
                 computer reaches it. Name it as one (127.0.0.1:8443), or, {ALLOWANCE}"
            )),
        }
    }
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

/// The helper program that holds a post-processing model
/// (`danywhere-llm-host`): one process of it per `[[llm]]` entry.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LlmHelper {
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

/// The folder in [`Models::dir`] where the app keeps the files of its local
/// post-processing models, and where the server looks for the file of a
/// model its entry names none of.
pub const LLM_SUBDIR: &str = "llm";

/// One post-processing model the server holds, loaded for as long as it
/// runs.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Llm {
    /// The model's id, as the server's offer names it and as a job asks
    /// for it.
    pub model: String,
    /// Its file in [`Models::dir`]; without it the file of the model in the
    /// app's catalog of local models, where the app keeps it
    /// ([`LLM_SUBDIR`]).
    #[serde(default)]
    pub file: Option<String>,
}

/// What the server hands on to providers. A job is handed on to a provider
/// of the app's factory list only, at the address that list names; nothing
/// here names an address.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Forward {
    /// Hand a job on to its provider with the key that comes with the job.
    /// Off unless the file turns it on: the keys of everyone with access
    /// then go through this server.
    #[serde(default)]
    pub with_client_key: bool,
    /// The providers a job may be handed on to, by their ids in the app
    /// (`openai`, `anthropic`, …).
    #[serde(default)]
    pub providers: Vec<String>,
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
    /// How many post-processings may wait for one model of the server's
    /// own, the one under way not counted; 0: as many as come.
    pub post_process_queue: u32,
    /// The largest message of a post-processing, in kB of 1024 bytes; 0:
    /// whatever a connection takes.
    pub post_process_request_kb: u32,
}

impl Default for LimitsConfig {
    fn default() -> Self {
        Self {
            stream_seconds: 600,
            piece_seconds: 60,
            idle_seconds: 60,
            sessions_per_key: 2,
            operations: 8,
            post_process_queue: 8,
            post_process_request_kb: 256,
        }
    }
}

impl Llm {
    /// The model's file in `dir`: the one the entry names, else the file of
    /// the model in the app's catalog of local models, in [`LLM_SUBDIR`].
    /// `Err` for a model the catalog doesn't know and the entry names no
    /// file of.
    pub fn path(&self, dir: &Path) -> Result<PathBuf, String> {
        if let Some(file) = &self.file {
            return Ok(dir.join(file));
        }
        let entry = danywhere_core::local_models::bundled()
            .model(&self.model)
            .ok_or_else(|| {
                format!(
                    "the post-processing model {} isn't in the catalog: name its file \
                     (file = \"…\")",
                    self.model
                )
            })?;
        Ok(dir.join(LLM_SUBDIR).join(&entry.file))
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
    /// The folder of the lists of common words for the server's program at
    /// `program`: the file's `common_words`, else `resources/common-words`
    /// in the program's folder, where the app's packages put them beside it
    /// (Windows and Linux: the program lies in the app's resource folder;
    /// macOS: `Contents/Resources`, which holds the app's `resources` too).
    pub fn common_words_for(&self, program: &Path) -> PathBuf {
        match &self.common_words {
            Some(dir) => dir.clone(),
            None => program
                .parent()
                .unwrap_or(Path::new(""))
                .join("resources")
                .join("common-words"),
        }
    }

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

    /// This configuration listening on `address`, the command line's
    /// `--listen`, instead of the file's, and checked again with it; without
    /// one, as the file has it.
    pub fn with_listen(mut self, address: Option<String>) -> Result<Self, String> {
        if address.is_some() {
            self.listen.address = address;
            // An address on the command line is held to what the file's is.
            self.check()?;
        }
        Ok(self)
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
        if let Some(refusal) = self
            .listen
            .address
            .as_deref()
            .and_then(|address| self.listen.refusal(address))
        {
            return Err(refusal);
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
        self.check_post_processing()
    }

    /// [`Config::check`] for what the file says of post-processing.
    fn check_post_processing(&self) -> Result<(), String> {
        let mut models: Vec<&str> = Vec::new();
        for llm in &self.llm {
            if llm.model.trim().is_empty() {
                return Err(
                    "an [[llm]] entry has no model: give it the id a job asks for it by \
                     (model = \"…\")"
                        .to_string(),
                );
            }
            if models.contains(&llm.model.as_str()) {
                return Err(format!(
                    "the post-processing model {} is there twice: give each [[llm]] entry an id \
                     of its own",
                    llm.model
                ));
            }
            models.push(&llm.model);
        }
        if !self.llm.is_empty() && self.llm_helper.is_none() {
            return Err(format!(
                "an [[llm]] entry needs the helper that holds its model: add [llm_helper] with \
                 program = \"…/{}\"",
                danywhere_llm::helper::SHARPLIGHT_HOST
            ));
        }
        for (at, id) in self.forward.providers.iter().enumerate() {
            match forward::refusal(id) {
                None => {}
                // One of the app's own ids, so it can be named.
                Some(NotForwardable::StaysHere) => {
                    return Err(format!(
                        "providers under [forward] names {id}, which only the app's own \
                         computer can ask: take it out of the list"
                    ));
                }
                // Never repeated: what is no provider's id may be anything,
                // a key included.
                Some(NotForwardable::Unknown) => {
                    let known: Vec<String> = forward::forwardable()
                        .into_iter()
                        .map(|provider| provider.id)
                        .collect();
                    return Err(format!(
                        "entry {} of providers under [forward] is no provider this build hands \
                         a job on to: name one of {}",
                        at + 1,
                        known.join(", ")
                    ));
                }
            }
        }
        if self.forward.with_client_key && self.forward.providers.is_empty() {
            return Err(
                "[forward] with_client_key = true hands nothing on without providers: name \
                 them (providers = [\"openai\", …])"
                    .to_string(),
            );
        }
        Ok(())
    }

    /// The largest message of a post-processing, in bytes; 0: of any size.
    /// The one value behind both places that name it: what the server's
    /// offer says, and what a session holds a message to.
    pub fn post_process_request_bytes(&self) -> u32 {
        self.limits.post_process_request_kb.saturating_mul(1024)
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
    fn the_common_words_lie_beside_the_program_unless_the_file_names_a_folder() {
        let program = Path::new("/opt").join("danywhere").join("danywhere-server");
        let beside = parsed("", ONE_MODEL).expect("it reads");
        assert_eq!(beside.common_words, None);
        assert_eq!(
            beside.common_words_for(&program),
            Path::new("/opt")
                .join("danywhere")
                .join("resources")
                .join("common-words")
        );
        let named = parsed("common_words = '/srv/words'", ONE_MODEL).expect("it reads");
        assert_eq!(
            named.common_words_for(&program),
            PathBuf::from("/srv/words")
        );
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

    /// A configuration that listens on `address` and has an access key;
    /// `allowed` adds `allow_unencrypted_network = true`.
    fn listening_on(address: &str, allowed: bool) -> Result<Config, String> {
        let allowance = if allowed {
            "allow_unencrypted_network = true\n"
        } else {
            ""
        };
        parsed(
            "",
            &format!(
                "{ONE_MODEL}\n[listen]\naddress = \"{address}\"\n{allowance}\n{}",
                access("anna")
            ),
        )
    }

    /// Every interface, in both families; an address of a local network;
    /// and one of the range Tailscale hands out.
    const BEYOND_THIS_COMPUTER: [&str; 4] = [
        "0.0.0.0:8443",
        "[::]:8443",
        "192.168.1.5:8443",
        "100.101.102.103:8443",
    ];

    #[test]
    fn a_server_listens_beyond_this_computer_only_when_told_to() {
        for address in BEYOND_THIS_COMPUTER {
            let failed = match listening_on(address, false) {
                Ok(_) => {
                    panic!("{address}: it listens where others reach it, and nothing allowed it")
                }
                Err(failed) => failed,
            };
            assert!(
                failed.contains("allow_unencrypted_network"),
                "{address}: {failed}"
            );
            let config = listening_on(address, true)
                .unwrap_or_else(|failed| panic!("{address}, allowed: {failed}"));
            assert_eq!(config.listen.address.as_deref(), Some(address));
            assert!(config.listen.allow_unencrypted_network);
        }
    }

    #[test]
    fn a_server_on_this_computer_listens_as_before() {
        // The whole of 127.0.0.0/8 is this computer, and so is ::1.
        for address in ["127.0.0.1:8443", "127.5.6.7:8443", "[::1]:8443"] {
            let config =
                listening_on(address, false).unwrap_or_else(|failed| panic!("{address}: {failed}"));
            assert_eq!(config.listen.address.as_deref(), Some(address));
            assert!(!config.listen.allow_unencrypted_network);
        }
        // Allowed and not needed: no error either.
        assert!(listening_on("127.0.0.1:8443", true).is_ok());
        // A file of before has no such key and reads as it did.
        assert!(
            !parsed("", ONE_MODEL)
                .expect("valid")
                .listen
                .allow_unencrypted_network
        );
    }

    #[test]
    fn an_address_that_is_no_ip_address_is_not_taken_for_this_computer() {
        // A name may lead anywhere, whatever it is called; and an IPv4
        // address written as an IPv6 one is not what `::1` is. Strict on
        // purpose: whoever means this computer writes 127.0.0.1.
        for address in ["localhost:8443", "[::ffff:127.0.0.1]:8443"] {
            assert!(
                listening_on(address, false).is_err(),
                "{address}: taken for this computer"
            );
            assert!(
                listening_on(address, true).is_ok(),
                "{address}: refused although allowed"
            );
        }
        let failed = listening_on("localhost:8443", false).expect_err("a name");
        assert!(failed.contains("IP address"), "{failed}");
        // A slip of the pen is told what an address looks like, not that
        // the network is the trouble: whoever only left out the port must
        // not be led to lift the rule for good.
        let failed = listening_on("127.0.0.1", false).expect_err("no port");
        assert!(failed.contains("IP address"), "{failed}");
        assert!(!failed.contains("can be reached"), "{failed}");
    }

    #[test]
    fn the_refusal_says_what_would_cross_the_network() {
        let failed = listening_on("0.0.0.0:8443", false).expect_err("every interface");
        assert!(failed.contains("0.0.0.0:8443"), "{failed}");
        assert!(failed.contains("encrypt"), "{failed}");
        // The way that needs no allowance comes first, in both refusals.
        for address in ["0.0.0.0:8443", "localhost:8443"] {
            let failed = listening_on(address, false).expect_err("refused");
            let safe = failed.find("127.0.0.1");
            let allowance = failed.find("allow_unencrypted_network");
            assert!(
                safe.is_some() && allowance.is_some() && safe < allowance,
                "{address}: {failed}"
            );
        }
    }

    #[test]
    fn the_command_line_s_address_is_held_to_the_same_rule() {
        let on_this_computer = listening_on("127.0.0.1:8443", false).expect("valid");
        for address in BEYOND_THIS_COMPUTER {
            let failed = match on_this_computer
                .clone()
                .with_listen(Some(address.to_string()))
            {
                Ok(_) => panic!("{address}: --listen went past the rule"),
                Err(failed) => failed,
            };
            assert!(
                failed.contains("allow_unencrypted_network"),
                "{address}: {failed}"
            );
        }
        // What the file allows, it allows for the command line's address.
        let allowed = listening_on("127.0.0.1:8443", true).expect("valid");
        let config = allowed
            .with_listen(Some("0.0.0.0:9000".to_string()))
            .expect("allowed");
        assert_eq!(config.listen.address.as_deref(), Some("0.0.0.0:9000"));
    }

    #[test]
    fn the_command_line_s_address_goes_before_the_file_s() {
        let from_the_file = listening_on("127.0.0.1:8443", false).expect("valid");
        let config = from_the_file
            .clone()
            .with_listen(Some("127.0.0.1:9000".to_string()))
            .expect("on this computer");
        assert_eq!(config.listen.address.as_deref(), Some("127.0.0.1:9000"));
        // Without one, as the file has it.
        let config = from_the_file.with_listen(None).expect("unchanged");
        assert_eq!(config.listen.address.as_deref(), Some("127.0.0.1:8443"));
        // An address on the command line needs an access key too.
        let without_a_key = parsed("", ONE_MODEL).expect("valid: it listens nowhere");
        let failed = without_a_key
            .with_listen(Some("127.0.0.1:9000".to_string()))
            .expect_err("it listens without a key");
        assert!(failed.contains("access"), "{failed}");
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

    // ---- post-processing -------------------------------------------------

    /// A configuration as it was written before the server post-processed:
    /// the one of this file's head, without what came since.
    const OF_BEFORE: &str = r#"
        name = "wohnzimmer"

        [listen]
        address = "127.0.0.1:8443"

        [[access]]
        name = "anna"
        key_sha256 = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"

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
        stream_seconds = 600
        piece_seconds = 60
        idle_seconds = 60
        sessions_per_key = 2
        operations = 8
    "#;

    const LLM_HELPER: &str = "[llm_helper]\nprogram = \"/opt/danywhere/danywhere-llm-host\"\n";

    const ONE_LLM: &str = "[[llm]]\nmodel = \"gemma-4-12b\"\n";

    #[test]
    fn a_configuration_of_before_reads_as_it_did_and_post_processes_nothing() {
        let config = Config::parse(OF_BEFORE).expect("it was valid, and is");
        // What it said, it says.
        assert_eq!(config.name, "wohnzimmer");
        assert_eq!(config.listen.address.as_deref(), Some("127.0.0.1:8443"));
        assert_eq!(config.access_keys().len(), 1);
        assert_eq!(
            config.helper.program,
            PathBuf::from("/opt/danywhere/danywhere-live-host")
        );
        assert_eq!(config.speech.len(), 2);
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
        // And of what came since it says nothing: no model that
        // post-processes, no helper for one, nothing handed on.
        assert_eq!(config.llm_helper, None);
        assert_eq!(config.llm, Vec::new());
        assert_eq!(config.forward, Forward::default());
        assert!(!config.forward.with_client_key);
        assert!(config.forward.providers.is_empty());
    }

    #[test]
    fn every_key_of_the_post_processing_reads_as_written() {
        let config = parsed(
            "",
            r#"
            [llm_helper]
            program = "/opt/danywhere/danywhere-llm-host"
            sharplight_home = "/var/lib/danywhere-server/sharplight-llm"

            [[speech]]
            model = "parakeet-ultra"

            [[llm]]
            model = "gemma-4-12b"

            [[llm]]
            model = "ministral-3b"
            file = "llm/Ministral-3-3B-Instruct-2512-Q4_K_M.gguf"

            [forward]
            with_client_key = true
            providers = ["openai", "anthropic"]

            [limits]
            post_process_queue = 3
            post_process_request_kb = 64
            "#,
        )
        .expect("a valid configuration");
        assert_eq!(
            config.llm_helper,
            Some(LlmHelper {
                program: PathBuf::from("/opt/danywhere/danywhere-llm-host"),
                sharplight_home: Some(PathBuf::from("/var/lib/danywhere-server/sharplight-llm")),
            })
        );
        assert_eq!(
            config.llm,
            vec![
                Llm {
                    model: "gemma-4-12b".to_string(),
                    file: None,
                },
                Llm {
                    model: "ministral-3b".to_string(),
                    file: Some("llm/Ministral-3-3B-Instruct-2512-Q4_K_M.gguf".to_string()),
                },
            ]
        );
        assert_eq!(
            config.forward,
            Forward {
                with_client_key: true,
                providers: vec!["openai".to_string(), "anthropic".to_string()],
            }
        );
        assert_eq!(config.limits.post_process_queue, 3);
        assert_eq!(config.limits.post_process_request_kb, 64);
        assert_eq!(config.post_process_request_bytes(), 64 * 1024);
        // The limits of before are as they were.
        assert_eq!(config.limits.stream_seconds, 600);
        assert_eq!(config.limits.operations, 8);
    }

    #[test]
    fn what_the_post_processing_leaves_out_has_its_default() {
        let config = parsed("", &format!("{ONE_MODEL}\n{LLM_HELPER}\n{ONE_LLM}"))
            .expect("a valid configuration");
        // Eight jobs may wait for a model, and a message has 256 kB.
        assert_eq!(config.limits.post_process_queue, 8);
        assert_eq!(config.limits.post_process_request_kb, 256);
        assert_eq!(config.post_process_request_bytes(), 262_144);
        // The helper's Sharplight chooses its storage, and nothing is
        // handed on.
        let helper = config.llm_helper.expect("the helper is named");
        assert_eq!(helper.sharplight_home, None);
        assert_eq!(config.forward, Forward::default());
        // A provider named alone allows it, and still hands nothing on.
        let config = parsed(
            "",
            &format!("{ONE_MODEL}\n[forward]\nproviders = [\"openai\"]"),
        )
        .expect("a valid configuration");
        assert!(!config.forward.with_client_key);
        assert_eq!(config.forward.providers, vec!["openai".to_string()]);
        // No limit named is none: a message of any size.
        let config = parsed(
            "",
            &format!("{ONE_MODEL}\n[limits]\npost_process_request_kb = 0"),
        )
        .expect("a valid configuration");
        assert_eq!(config.post_process_request_bytes(), 0);
    }

    #[test]
    fn a_post_processing_model_s_file_is_the_catalog_s_unless_the_entry_names_one() {
        let dir = Path::new("/models");
        let llm = |model: &str, file: Option<&str>| Llm {
            model: model.to_string(),
            file: file.map(str::to_string),
        };
        // Where the app keeps it: the catalog's file, in the folder `llm`.
        let catalog = danywhere_core::local_models::bundled();
        let gemma = catalog.model("gemma-4-12b").expect("a model of the app");
        assert_eq!(
            llm("gemma-4-12b", None).path(dir),
            Ok(dir.join("llm").join(&gemma.file))
        );
        // A file the entry names is where the entry says, under the folder
        // of the models.
        assert_eq!(
            llm("gemma-4-12b", Some("gemma-f16.gguf")).path(dir),
            Ok(PathBuf::from("/models/gemma-f16.gguf"))
        );
        assert_eq!(
            llm("my-own-model", Some("llm/mine.gguf")).path(dir),
            Ok(PathBuf::from("/models/llm/mine.gguf"))
        );
        let failed = llm("my-own-model", None)
            .path(dir)
            .expect_err("the catalog doesn't know it");
        assert!(failed.contains("my-own-model"), "{failed}");
        assert!(failed.contains("file"), "{failed}");
    }

    #[test]
    fn a_post_processing_the_server_could_not_stand_by_is_refused() {
        let refused = |tables: &str| {
            parsed("", &format!("{ONE_MODEL}\n{tables}")).expect_err("it is refused")
        };
        // A model twice: a job names its model by this id.
        let failed = refused(&format!("{LLM_HELPER}\n{ONE_LLM}\n{ONE_LLM}"));
        assert!(failed.contains("gemma-4-12b"), "{failed}");
        assert!(failed.contains("twice"), "{failed}");
        // A model, and no helper to hold it.
        let failed = refused(ONE_LLM);
        assert!(failed.contains("[llm_helper]"), "{failed}");
        assert!(failed.contains("danywhere-llm-host"), "{failed}");
        // A model without an id.
        let failed = refused(&format!("{LLM_HELPER}\n[[llm]]\nmodel = \" \""));
        assert!(failed.contains("[[llm]]"), "{failed}");
        // What only the app's own computer can ask is never handed on.
        for id in ["custom", "chatgpt", "local", "apple_intelligence"] {
            let failed = refused(&format!("[forward]\nproviders = [\"openai\", \"{id}\"]"));
            assert!(failed.contains(id), "{failed}");
            assert!(failed.contains("take it out"), "{failed}");
        }
        // What is no provider of the app's can't be named, and isn't
        // repeated: it may be anything, a key included.
        let failed =
            refused("[forward]\nproviders = [\"openai\", \"sk-or-not-a-provider-Vogelbeere\"]");
        assert!(failed.contains("entry 2"), "{failed}");
        assert!(
            failed.contains("openai"),
            "it names what it knows: {failed}"
        );
        assert!(
            !failed.contains("Vogelbeere"),
            "what may be a key is not repeated: {failed}"
        );
        // Handing on with nobody to hand on to.
        let failed = refused("[forward]\nwith_client_key = true");
        assert!(failed.contains("providers"), "{failed}");
        let failed = refused("[forward]\nwith_client_key = true\nproviders = []");
        assert!(failed.contains("providers"), "{failed}");
        // And each is fine once it is put right.
        assert!(parsed(
            "",
            &format!(
                "{ONE_MODEL}\n{LLM_HELPER}\n{ONE_LLM}\n[forward]\nwith_client_key = true\n\
                 providers = [\"openai\"]"
            )
        )
        .is_ok());
    }

    #[test]
    fn a_key_of_the_post_processing_the_file_does_not_know_is_an_error_that_names_it() {
        let failed =
            |tables: &str| parsed("", &format!("{ONE_MODEL}\n{tables}")).expect_err("a typo");
        assert!(failed(&format!("{LLM_HELPER}\nprogramm = \"/x\"")).contains("programm"));
        assert!(
            failed(&format!("{LLM_HELPER}\n{ONE_LLM}\nkeep_loaded = true")).contains("keep_loaded")
        );
        assert!(failed("[forward]\nwith_operator_key = true").contains("with_operator_key"));
        // No address can be named: a provider is reached where the app's
        // factory list says.
        assert!(failed("[forward]\nbase_url = \"http://10.0.0.1/v1\"").contains("base_url"));
        assert!(failed("[limits]\npost_process_request_bytes = 1").contains("post_process_request"));
    }
}
