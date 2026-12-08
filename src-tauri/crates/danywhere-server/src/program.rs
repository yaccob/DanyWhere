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

use crate::access::{key_sha256, Access};
use crate::config::Config;
use crate::host::host_pool;
use crate::post_process::NoPostProcessing;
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
    let mut config =
        Config::parse(&text).map_err(|reason| format!("{}: {reason}", path.display()))?;
    if listen.is_some() {
        config.listen.address = listen;
        // An address on the command line needs an access key too.
        config
            .check()
            .map_err(|reason| format!("{}: {reason}", path.display()))?;
    }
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

    let pool = host_pool(&config)?;
    pool.load(LOAD_LIMIT)?;
    let access = Access::new(config.access_keys(), config.limits.sessions_per_key);
    let setup = ServerSetup {
        name: config.name.clone(),
        version: env!("CARGO_PKG_VERSION").to_string(),
        limits: config.limits(),
        max_operations: config.limits.operations,
        post_process_request_bytes: 0,
    };
    // No post-processing yet: the configuration names none.
    let server = Arc::new(Server::new(
        Arc::new(pool),
        Arc::new(NoPostProcessing),
        access,
        setup,
    ));

    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(|error| format!("no runtime: {error}"))?;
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

#[cfg(test)]
mod tests {
    use super::*;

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
}
