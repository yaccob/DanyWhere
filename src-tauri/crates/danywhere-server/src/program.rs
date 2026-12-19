//! DanyWhere Server: the program `danywhere-server`.
//!
//! ```text
//! danywhere-server --config <file> [--listen <address:port>]
//!     serves until it is stopped; --listen goes before the file's address
//! danywhere-server access new <name>
//!     prints a new access key, once, and the entry for the configuration
//!     file, which holds only the key's checksum
//! danywhere-server --version | --help
//! ```
//!
//! The log goes to standard error, from the level Info up. There is no
//! switch for more: lines below it may name what a dictation said.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use log::{info, Level, LevelFilter, Metadata, Record};
use tokio::net::TcpListener;
use tokio::runtime::Handle;

use crate::access::{key_sha256, Access};
use crate::config::Config;
use crate::forward::ProviderForwarder;
use crate::host::host_pool;
use crate::llm_host::{llm_hosts, LlmHost};
use crate::post_process::{NoPostProcessing, OwnModel, PostProcessing};
use crate::post_process_queue::{Forwarding, OwnLlm, PostProcessQueue, QueueLimits};
use crate::transport::{Server, ServerSetup};

/// How the program is called.
pub const USAGE: &str = "usage:
  danywhere-server --config <file> [--listen <address:port>]
  danywhere-server access new <name>
  danywhere-server --version | --help";

/// How long one model may take to load: a first start with a new Sharplight
/// compiles for a quarter of a minute.
const LOAD_LIMIT: Duration = Duration::from_secs(180);

/// What a call of the program asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    /// Serve with the configuration `config`, listening on `listen` instead
    /// of the file's address when it is given.
    Serve {
        config: PathBuf,
        listen: Option<String>,
    },
    /// Print a new access key for `name`.
    NewKey {
        name: String,
    },
    Version,
    Help,
}

/// A call that failed: what to say and the program's exit code (2 for a
/// call it didn't understand, 1 for everything else).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failed {
    pub code: u8,
    pub message: String,
}

impl Failed {
    fn usage(message: impl Into<String>) -> Self {
        Self {
            code: 2,
            message: format!("{}\n\n{USAGE}", message.into()),
        }
    }

    fn other(message: impl Into<String>) -> Self {
        Self {
            code: 1,
            message: message.into(),
        }
    }
}

/// What the arguments `args` (without the program's name) ask for.
pub fn parse_args(args: &[String]) -> Result<Command, String> {
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    match words.as_slice() {
        [] | ["--help"] | ["-h"] => return Ok(Command::Help),
        ["--version"] => return Ok(Command::Version),
        ["access", "new", name] => {
            return Ok(Command::NewKey {
                name: (*name).to_string(),
            })
        }
        ["access", "new", ..] => return Err("access new needs one name".to_string()),
        ["access", other, ..] => return Err(format!("access {other} is no command")),
        ["access"] => return Err("access needs a command: new <name>".to_string()),
        _ => {}
    }
    let mut config = None;
    let mut listen = None;
    let mut rest = words.iter();
    while let Some(word) = rest.next() {
        match *word {
            "--config" => {
                if config.is_some() {
                    return Err("--config is there twice".to_string());
                }
                let file = rest.next().ok_or("--config needs a file")?;
                config = Some(PathBuf::from(file));
            }
            "--listen" => {
                if listen.is_some() {
                    return Err("--listen is there twice".to_string());
                }
                let address = rest.next().ok_or("--listen needs an address and a port")?;
                listen = Some((*address).to_string());
            }
            other => return Err(format!("{other} is no option")),
        }
    }
    let config = config.ok_or("serving needs a configuration: --config <file>")?;
    Ok(Command::Serve { config, listen })
}

/// A new access key: 32 random bytes as 43 characters that need no quoting
/// anywhere (letters, digits, `-` and `_`).
pub fn new_key() -> Result<String, String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|error| format!("no random bytes: {error}"))?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

/// The entry of the configuration file for `name` with `key`: the key's
/// checksum, never the key.
pub fn access_entry(name: &str, key: &str) -> String {
    format!(
        "[[access]]\nname = {name:?}\nkey_sha256 = \"{}\"\n",
        key_sha256(key)
    )
}

/// The log on standard error, from Info up.
struct StderrLog;

impl log::Log for StderrLog {
    fn enabled(&self, metadata: &Metadata) -> bool {
        metadata.level() <= Level::Info
    }

    fn log(&self, record: &Record) {
        if self.enabled(record.metadata()) {
            eprintln!(
                "{} {:<5} {}",
                chrono::Utc::now().format("%Y-%m-%dT%H:%M:%S%.3fZ"),
                record.level(),
                record.args()
            );
        }
    }

    fn flush(&self) {}
}

static LOG: StderrLog = StderrLog;

/// Runs the program with `args` (without its name) until it is done or
/// stopped.
pub fn run(args: &[String]) -> Result<(), Failed> {
    match parse_args(args).map_err(Failed::usage)? {
        Command::Help => {
            println!("{USAGE}");
            Ok(())
        }
        Command::Version => {
            println!("danywhere-server {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        Command::NewKey { name } => {
            let key = new_key().map_err(Failed::other)?;
            println!("The access key for {name}, shown only now:\n\n  {key}\n");
            println!(
                "For the configuration file:\n\n{}",
                access_entry(&name, &key)
            );
            Ok(())
        }
        Command::Serve { config, listen } => serve(&config, listen).map_err(Failed::other),
    }
}

/// Serves with the configuration at `path` until the program is stopped.
fn serve(path: &Path, listen: Option<String>) -> Result<(), String> {
    let text = std::fs::read_to_string(path)
        .map_err(|error| format!("can't read {}: {error}", path.display()))?;
    let config = Config::parse(&text)
        .and_then(|config| config.with_listen(listen))
        .map_err(|reason| format!("{}: {reason}", path.display()))?;
    let Some(address) = config.listen.address.clone() else {
        return Err(
            "no address to listen on: name one with --listen, or as address under [listen]"
                .to_string(),
        );
    };

    // Set once and never lowered: there is no switch for more.
    let _ = log::set_logger(&LOG);
    log::set_max_level(LevelFilter::Info);
    info!(
        "DanyWhere Server {} ({}) starts",
        env!("CARGO_PKG_VERSION"),
        config.name
    );

    // The lists of common words the choice of the collected context's names
    // reads, handed over before any job runs; a folder that is missing or
    // a list that can't be read leaves its language without one, said in
    // the log at the first job with a name of the context.
    let common_words = std::env::current_exe()
        .map(|program| config.common_words_for(&program))
        .or_else(|error| config.common_words.clone().ok_or(error));
    match common_words {
        Ok(dir) => danywhere_core::known_terms_choice::set_common_words(Box::new(
            danywhere_storage::common_words::Folder::new(dir),
        )),
        Err(error) => log::warn!(
            "No folder of common words ({error}): the collected context's names are chosen without them"
        ),
    }

    // The runtime before anything that post-processes: a job runs on it
    // from a thread of the queue, which holds only its handle. (A runtime
    // of the queue's own would be dropped with the server inside
    // `block_on` below, and a runtime dropped there panics.)
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(|error| format!("no runtime: {error}"))?;

    // Everything is looked for on disk before anything loads: what is
    // missing is said at once, not after the minutes a model takes.
    let pool = host_pool(&config)?;
    let hosts = llm_hosts(&config, runtime.handle(), LOAD_LIMIT)?;
    let queue = post_processing(&config, &hosts, runtime.handle())?;
    pool.load(LOAD_LIMIT)?;
    for host in &hosts {
        host.load()?;
    }
    let access = Access::new(config.access_keys(), config.limits.sessions_per_key);
    let setup = setup(&config, queue.is_some());
    let post_processing: Arc<dyn PostProcessing> = match queue {
        Some(queue) => {
            let offer = queue.offer();
            info!(
                "Post-processing: {} model(s) of its own, jobs handed on to {} provider(s)",
                offer.models.len(),
                offer.forwards.len()
            );
            Arc::new(queue)
        }
        // A configuration that names none: the server of before.
        None => Arc::new(NoPostProcessing),
    };
    let server = Arc::new(Server::new(Arc::new(pool), post_processing, access, setup));

    runtime.block_on(async move {
        let listener = TcpListener::bind(&address)
            .await
            .map_err(|error| format!("can't listen on {address}: {error}"))?;
        let bound = listener
            .local_addr()
            .map_or(address, |bound| bound.to_string());
        info!("Listening on {bound}");
        tokio::select! {
            () = server.listen(listener) => {}
            _ = tokio::signal::ctrl_c() => info!("Stopping"),
        }
        Ok(())
    })
}

/// The limits the post-processing's offer names (`[limits]`).
pub(crate) fn queue_limits(config: &Config) -> QueueLimits {
    QueueLimits {
        waiting: config.limits.post_process_queue,
        // The value a session is held to, too ([`setup`]).
        request_bytes: config.post_process_request_bytes(),
    }
}

/// What the server hands on to providers, as `config` allows it: nothing
/// unless `with_client_key` turns it on.
pub(crate) fn forwarding(config: &Config, runtime: &Handle) -> Result<Option<Forwarding>, String> {
    if !config.forward.with_client_key {
        return Ok(None);
    }
    // The configuration's check refuses what can't be handed on to; said
    // again, without the value, for a configuration built past it.
    let forwarder =
        ProviderForwarder::new(&config.forward.providers, runtime.clone()).map_err(|(at, _)| {
            format!(
                "entry {} of providers under [forward] can't be handed a job on to",
                at + 1
            )
        })?;
    let providers = forwarder.providers();
    Ok(Some(Forwarding {
        forwarder: Arc::new(forwarder),
        providers,
    }))
}

/// The post-processing `config` asks for, with `hosts` as the models of the
/// server's own (`llm_host::llm_hosts`), on the program's `runtime`. `None`
/// for a configuration that asks for none: such a server is what it was
/// before it could post-process.
pub(crate) fn post_processing(
    config: &Config,
    hosts: &[Arc<LlmHost>],
    runtime: &Handle,
) -> Result<Option<PostProcessQueue>, String> {
    let forwarding = forwarding(config, runtime)?;
    if hosts.is_empty() && forwarding.is_none() {
        return Ok(None);
    }
    let models = hosts
        .iter()
        .map(|host| OwnLlm {
            id: host.id().to_string(),
            model: Arc::clone(host) as Arc<dyn OwnModel>,
        })
        .collect();
    Ok(Some(PostProcessQueue::new(
        models,
        forwarding,
        queue_limits(config),
    )))
}

/// What the server tells of itself and holds its sessions to.
/// `post_processes`: it does ([`post_processing`]); a server that doesn't
/// keeps a post-processing's message to no size, as before.
pub(crate) fn setup(config: &Config, post_processes: bool) -> ServerSetup {
    ServerSetup {
        name: config.name.clone(),
        version: env!("CARGO_PKG_VERSION").to_string(),
        limits: config.limits(),
        max_operations: config.limits.operations,
        // The value the offer names, too ([`queue_limits`]).
        post_process_request_bytes: if post_processes {
            config.post_process_request_bytes()
        } else {
            0
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use danywhere_core::post_process_job::{Job, JobModel, JobPrompt};
    use danywhere_core::server_protocol::{
        ClientMessage, ErrorCode, OfferedLlm, PostProcessOffer, ServerMessage,
    };
    use danywhere_llm::helper::testing::{Behaviour, FakeLauncher};
    use danywhere_llm::helper::Launcher;
    use danywhere_llm::http_stub::Reply;
    use futures_util::{SinkExt, StreamExt};
    use tokio::io::DuplexStream;
    use tokio_tungstenite::tungstenite::client::IntoClientRequest;
    use tokio_tungstenite::tungstenite::Message;
    use tokio_tungstenite::{client_async, WebSocketStream};

    use crate::llm_host::llm_hosts_on;

    fn args(words: &[&str]) -> Vec<String> {
        words.iter().map(|word| word.to_string()).collect()
    }

    #[test]
    fn the_command_line_says_what_to_do() {
        assert_eq!(
            parse_args(&args(&["--config", "/etc/danywhere-server/config.toml"])),
            Ok(Command::Serve {
                config: PathBuf::from("/etc/danywhere-server/config.toml"),
                listen: None
            })
        );
        // In either order.
        assert_eq!(
            parse_args(&args(&["--listen", "127.0.0.1:9000", "--config", "c.toml"])),
            Ok(Command::Serve {
                config: PathBuf::from("c.toml"),
                listen: Some("127.0.0.1:9000".to_string())
            })
        );
        assert_eq!(
            parse_args(&args(&["access", "new", "anna"])),
            Ok(Command::NewKey {
                name: "anna".to_string()
            })
        );
        assert_eq!(parse_args(&args(&["--version"])), Ok(Command::Version));
        assert_eq!(parse_args(&args(&["--help"])), Ok(Command::Help));
        assert_eq!(parse_args(&args(&[])), Ok(Command::Help));
    }

    #[test]
    fn a_call_it_does_not_understand_is_said_so() {
        let failed = |words: &[&str]| parse_args(&args(words)).expect_err("no command");
        assert!(failed(&["--listen", "127.0.0.1:9000"]).contains("--config"));
        assert!(failed(&["--config"]).contains("--config"));
        assert!(failed(&["--config", "c.toml", "--listen"]).contains("--listen"));
        assert!(failed(&["--config", "c.toml", "--verbose"]).contains("--verbose"));
        assert!(failed(&["access", "new"]).contains("name"));
        assert!(failed(&["access", "list"]).contains("list"));
        assert!(failed(&["--config", "a.toml", "--config", "b.toml"]).contains("--config"));
    }

    /// The program called with `words`, which must end with a failure.
    fn refused(words: &[&str]) -> Failed {
        run(&args(words)).expect_err("the program went on to serve")
    }

    /// From the command line to the refusal, as `main` goes: the program
    /// called with an address other computers reach ends with exit code 1
    /// and the reason, before it looks for a helper or a model, which this
    /// configuration's paths don't lead to. Not the built program started
    /// from a package: this calls `run`.
    ///
    /// Were the rule gone, the calls would get past it and set the process's
    /// logger on their way to the missing helper; other tests of this crate
    /// could then fail for that.
    #[test]
    fn the_program_refuses_to_listen_beyond_this_computer_before_it_does_anything() {
        let dir = tempfile::tempdir().expect("a folder");
        let base = format!(
            "[[access]]\nname = \"anna\"\nkey_sha256 = \"{}\"\n[helper]\nprogram = \"/h\"\n\
             [models]\ndir = \"/m\"\n[[speech]]\nmodel = \"parakeet-ultra\"\n",
            key_sha256(ANNAS_KEY)
        );
        let file = dir.path().join("config.toml");
        std::fs::write(&file, &base).expect("a file");
        let path = file.to_str().expect("a path in UTF-8");

        // The command line's address.
        let failed = refused(&["--config", path, "--listen", "0.0.0.0:0"]);
        assert_eq!(failed.code, 1, "{}", failed.message);
        assert!(
            failed.message.contains("allow_unencrypted_network"),
            "{}",
            failed.message
        );
        // It says which file would have to allow it.
        assert!(failed.message.contains(path), "{}", failed.message);

        // A name on the command line.
        let failed = refused(&["--config", path, "--listen", "localhost:0"]);
        assert_eq!(failed.code, 1, "{}", failed.message);
        assert!(failed.message.contains("IP address"), "{}", failed.message);

        // The file's own address.
        let listening = dir.path().join("listening.toml");
        std::fs::write(
            &listening,
            format!("{base}[listen]\naddress = \"0.0.0.0:0\"\n"),
        )
        .expect("a file");
        let failed = refused(&["--config", listening.to_str().expect("a path in UTF-8")]);
        assert_eq!(failed.code, 1, "{}", failed.message);
        assert!(
            failed.message.contains("allow_unencrypted_network"),
            "{}",
            failed.message
        );
    }

    #[test]
    fn a_new_key_is_random_and_its_entry_holds_only_its_checksum() {
        let key = new_key().expect("random bytes");
        assert_eq!(key.len(), 43, "{key}");
        assert!(
            key.chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'),
            "{key}"
        );
        assert_ne!(key, new_key().expect("random bytes"));

        let entry = access_entry("anna", &key);
        assert!(entry.contains("[[access]]"), "{entry}");
        assert!(entry.contains("name = \"anna\""), "{entry}");
        assert!(entry.contains(&key_sha256(&key)), "{entry}");
        assert!(!entry.contains(&key), "{entry}");
        // It reads as the configuration reads it.
        let config = Config::parse(&format!(
            "{entry}\n[helper]\nprogram = \"/h\"\n[models]\ndir = \"/m\"\n\
             [[speech]]\nmodel = \"parakeet-ultra\"\n"
        ))
        .expect("a valid configuration");
        assert_eq!(config.access_keys()[0].name, "anna");
        assert_eq!(config.access_keys()[0].key_sha256, key_sha256(&key));
    }

    // ---- post-processing -------------------------------------------------

    const ANNAS_KEY: &str = "annas-key";
    const GEMMA: &str = "gemma-4-12b";
    /// How long a test waits before it gives up.
    const WAIT: Duration = Duration::from_secs(10);

    fn runtime() -> tokio::runtime::Runtime {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .expect("a runtime")
    }

    /// A configuration whose speech model's and post-processing model's
    /// files are in `dir`, with "anna" as its one access and `more` after
    /// it. A file that exists stands for both helper programs; the paths as
    /// literal strings, for a Windows path's backslashes.
    fn configured(dir: &Path, more: &str) -> Config {
        std::fs::write(dir.join("parakeet-ultra-Q8_0.gguf"), b"").expect("a file");
        std::fs::write(dir.join("gemma.gguf"), b"").expect("a file");
        let program = std::env::current_exe().expect("this test's own program");
        Config::parse(&format!(
            r#"
            [[access]]
            name = "anna"
            key_sha256 = "{}"

            [helper]
            program = '{}'

            [models]
            dir = '{}'

            [[speech]]
            model = "parakeet-ultra"

            {more}
            "#,
            key_sha256(ANNAS_KEY),
            program.display(),
            dir.display()
        ))
        .expect("a valid configuration")
    }

    /// The entries of a model of the server's own, with its helper.
    fn with_gemma() -> String {
        let program = std::env::current_exe().expect("this test's own program");
        format!(
            "[llm_helper]\nprogram = '{}'\n\n[[llm]]\nmodel = \"{GEMMA}\"\nfile = \"gemma.gguf\"\n",
            program.display()
        )
    }

    const HANDS_ON: &str =
        "[forward]\nwith_client_key = true\nproviders = [\"openai\", \"anthropic\"]\n";

    #[test]
    fn a_configuration_of_before_serves_as_it_did() {
        let runtime = runtime();
        let dir = tempfile::tempdir().expect("a folder");
        let config = configured(dir.path(), "");
        let hosts = llm_hosts(&config, runtime.handle(), LOAD_LIMIT).expect("none is asked for");
        assert!(hosts.is_empty());
        // No post-processing at all: the server offers nothing, as before …
        let built = post_processing(&config, &hosts, runtime.handle()).expect("it is valid");
        assert!(built.is_none());
        assert!(NoPostProcessing.offer().is_empty());
        // … and holds its sessions to what it held them to.
        let setup = setup(&config, false);
        assert_eq!(setup.name, "danywhere-server");
        assert_eq!(setup.version, env!("CARGO_PKG_VERSION"));
        assert_eq!(setup.limits, config.limits());
        assert_eq!(setup.max_operations, 8);
        assert_eq!(setup.post_process_request_bytes, 0);
    }

    #[test]
    fn jobs_are_handed_on_only_when_the_configuration_turns_it_on() {
        let runtime = runtime();
        let dir = tempfile::tempdir().expect("a folder");
        // Providers named, and nothing turned on.
        let config = configured(
            dir.path(),
            "[forward]\nproviders = [\"openai\", \"anthropic\"]\n",
        );
        assert!(forwarding(&config, runtime.handle())
            .expect("it is valid")
            .is_none());
        assert!(post_processing(&config, &[], runtime.handle())
            .expect("it is valid")
            .is_none());
        // Turned on, the offer names them, in the file's order.
        let config = configured(dir.path(), HANDS_ON);
        let queue = post_processing(&config, &[], runtime.handle())
            .expect("it is valid")
            .expect("it hands jobs on");
        assert_eq!(
            queue.offer(),
            PostProcessOffer {
                models: Vec::new(),
                forwards: vec!["openai".to_string(), "anthropic".to_string()],
                queue: 8,
                request_bytes: 262_144,
                knows: PostProcessOffer::known_requirements(),
            }
        );
    }

    // The limit has two places: the offer names it, and a session refuses a
    // larger message. Both are the configuration's one value.
    #[test]
    fn the_request_limit_of_the_offer_is_the_one_a_session_is_held_to() {
        let runtime = runtime();
        let dir = tempfile::tempdir().expect("a folder");
        for (limits, bytes) in [
            ("", 262_144),
            ("[limits]\npost_process_request_kb = 64\n", 65_536),
            ("[limits]\npost_process_request_kb = 0\n", 0),
        ] {
            let config = configured(dir.path(), &format!("{HANDS_ON}\n{limits}"));
            let queue = post_processing(&config, &[], runtime.handle())
                .expect("it is valid")
                .expect("it hands jobs on");
            assert_eq!(queue.offer().request_bytes, bytes, "{limits}");
            assert_eq!(queue_limits(&config).request_bytes, bytes, "{limits}");
            assert_eq!(
                setup(&config, true).post_process_request_bytes,
                bytes,
                "{limits}"
            );
        }
        let config = configured(
            dir.path(),
            &format!("{HANDS_ON}\n[limits]\npost_process_queue = 3\n"),
        );
        assert_eq!(queue_limits(&config).waiting, 3);
    }

    type Socket = WebSocketStream<DuplexStream>;

    /// The next message of the server.
    async fn next(socket: &mut Socket) -> ServerMessage {
        loop {
            let message = tokio::time::timeout(WAIT, socket.next())
                .await
                .expect("a message in time")
                .expect("the connection is open")
                .expect("no error");
            if let Message::Text(text) = message {
                return ServerMessage::parse(text.as_str()).expect("a message of the protocol");
            }
        }
    }

    /// A post-processing of `text` with the server's own model.
    fn job_for_gemma(id: u32, text: &str) -> String {
        ClientMessage::PostProcess {
            id,
            model: JobModel::Own {
                id: GEMMA.to_string(),
            },
            requires: Vec::new(),
            job: Job {
                text: text.to_string(),
                prompts: vec![JobPrompt {
                    name: "Clean Up".to_string(),
                    text: "Correct the punctuation.".to_string(),
                }],
                time_limit_ms: 30_000,
                ..Job::default()
            },
        }
        .to_json()
    }

    // What `serve` builds of a configuration, with a stand-in in the
    // helper's place and two pipes in the place of a socket.
    #[test]
    fn the_server_of_a_configuration_says_what_it_post_processes_with_and_runs_a_job() {
        let runtime = runtime();
        let dir = tempfile::tempdir().expect("a folder");
        let config = configured(
            dir.path(),
            &format!(
                "{}\n{HANDS_ON}\n[limits]\npost_process_queue = 3\npost_process_request_kb = 2\n",
                with_gemma()
            ),
        );
        let launcher = Arc::new(FakeLauncher::new(Behaviour::LoadsAfter(0)));
        let hosts = llm_hosts_on(
            &config,
            runtime.handle(),
            Duration::from_secs(10),
            |_, _| Arc::clone(&launcher) as Arc<dyn Launcher>,
        )
        .expect("everything is there");
        for host in &hosts {
            host.load().expect("the model loads");
        }
        assert_eq!(launcher.launches(), 1);
        let queue = post_processing(&config, &hosts, runtime.handle())
            .expect("it is valid")
            .expect("it post-processes");
        let offer = PostProcessOffer {
            models: vec![OfferedLlm {
                id: GEMMA.to_string(),
            }],
            forwards: vec!["openai".to_string(), "anthropic".to_string()],
            queue: 3,
            request_bytes: 2048,
            knows: PostProcessOffer::known_requirements(),
        };
        assert_eq!(queue.offer(), offer);
        let pool = host_pool(&config).expect("the speech model's file is there");
        let server = Arc::new(Server::new(
            Arc::new(pool),
            Arc::new(queue),
            Access::new(config.access_keys(), config.limits.sessions_per_key),
            setup(&config, true),
        ));
        launcher
            .exchange()
            .reply(Reply::transcription("Heute ist ein schöner Tag."));

        let (hello, done, too_large) = runtime.block_on(async {
            let (ours, theirs) = tokio::io::duplex(1 << 16);
            let serving = Arc::clone(&server);
            tokio::spawn(async move { serving.serve(theirs).await });
            let mut request = "ws://server.test/"
                .into_client_request()
                .expect("a request");
            let key = format!("Bearer {ANNAS_KEY}").parse().expect("a header");
            request.headers_mut().insert("authorization", key);
            let version = "danywhere.v1".parse().expect("a header");
            request
                .headers_mut()
                .insert("sec-websocket-protocol", version);
            let (mut socket, _) = client_async(request, ours).await.expect("a session");
            let hello = next(&mut socket).await;
            let small = job_for_gemma(1, "heute ist ein schöner tag");
            assert!(small.len() < 2048, "{} bytes", small.len());
            socket.send(Message::text(small)).await.expect("sent");
            let done = next(&mut socket).await;
            // One byte more than the configuration's 2 kB would do; this
            // is twice that.
            let large = job_for_gemma(2, &"wort ".repeat(800));
            assert!(large.len() > 2048, "{} bytes", large.len());
            socket.send(Message::text(large)).await.expect("sent");
            let too_large = next(&mut socket).await;
            (hello, done, too_large)
        });

        // `hello` names what the configuration asked for …
        match hello {
            ServerMessage::Hello { post_process, .. } => assert_eq!(post_process, offer),
            other => panic!("no hello: {other:?}"),
        }
        // … a job for the server's model is run by its helper …
        match done {
            ServerMessage::PostProcessDone { id, result } => {
                assert_eq!(id, 1);
                assert_eq!(result.text, "Heute ist ein schöner Tag.");
            }
            other => panic!("the job gave no text: {other:?}"),
        }
        // … and a message larger than the offer's limit is refused by the
        // session, before anyone is asked.
        assert_eq!(
            too_large,
            ServerMessage::PostProcessFailed {
                id: 2,
                code: ErrorCode::RequestTooLarge,
                reason: None,
                status: None,
                answer: None,
            }
        );
        assert_eq!(launcher.exchange().asked().len(), 1);
        assert_eq!(launcher.launches(), 1);
    }
}
