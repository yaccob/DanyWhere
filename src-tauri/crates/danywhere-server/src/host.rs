//! DanyWhere Server: the pool of a configuration, in processes of the helper
//! `danywhere-live-host` (`danywhere_transcription::speech_host`).
//!
//! Each place for a live stream and each model that writes text gets an
//! engine of its own, and with it a process of its own once it loads: one
//! helper process holds one model for one purpose.

use std::sync::Arc;
use std::time::Duration;

use danywhere_core::recognition::RunEngine;
use danywhere_core::server_protocol::SAMPLE_RATE;
use danywhere_core::speech_engine::SpeechEngine;
use danywhere_transcription::speech_host::HostEngine;

use crate::config::Config;
use crate::pool::{LiveModel, Pool, TextModel};

/// The engine's name in an answer.
pub const ENGINE: &str = "sharplight";

/// How long a run of `samples` of audio may take: twenty seconds and twice
/// the audio's length, far above what a run takes on a GPU or a CPU, and
/// well below a wait nobody would sit through.
pub fn run_limit(samples: usize) -> Duration {
    let audio = Duration::from_secs_f64(samples as f64 / f64::from(SAMPLE_RATE));
    Duration::from_secs(20) + audio * 2
}

/// The pool `config` describes. Nothing is started or loaded yet
/// ([`Pool::load`]); `Err` names what is missing on disk (the helper, a
/// model's file).
pub fn host_pool(config: &Config) -> Result<Pool, String> {
    let program = &config.helper.program;
    if !program.is_file() {
        return Err(format!(
            "the helper program isn't there: {}",
            program.display()
        ));
    }
    let home = &config.helper.sharplight_home;
    let engine = || Arc::new(HostEngine::new(program.clone(), home.clone()));
    let mut live = Vec::new();
    let mut text = Vec::new();
    for speech in &config.speech {
        let model = speech.path(&config.models.dir)?;
        if !model.is_file() {
            return Err(format!(
                "the file of the model {} isn't there: {}",
                speech.model,
                model.display()
            ));
        }
        if speech.live_streams > 0 {
            live.push(LiveModel {
                id: speech.model.clone(),
                model: model.clone(),
                places: (0..speech.live_streams)
                    .map(|_| engine() as Arc<dyn SpeechEngine>)
                    .collect(),
            });
        }
        if speech.holds_whole() {
            text.push(TextModel {
                id: speech.model.clone(),
                model,
                engine: engine() as Arc<dyn RunEngine>,
                engine_name: ENGINE,
                run_limit,
            });
        }
    }
    Ok(Pool::new(live, text))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::{Path, PathBuf};

    use danywhere_core::server_protocol::OfferedModel;

    use crate::engines::Engines;

    /// A configuration with the helper at `program` and the models in `dir`.
    /// The paths as literal strings: a Windows path's backslashes would be
    /// escapes in a basic one.
    fn config(program: &Path, dir: &Path) -> Config {
        Config::parse(&format!(
            r#"
            [helper]
            program = '{}'

            [models]
            dir = '{}'

            [[speech]]
            model = "parakeet-ultra"

            [[speech]]
            model = "nemotron-3.5-asr-streaming-0.6b"
            file = "live.gguf"
            live_streams = 2
            "#,
            program.display(),
            dir.display()
        ))
        .expect("a valid configuration")
    }

    /// A file that exists, to stand for the helper program.
    fn some_program() -> PathBuf {
        std::env::current_exe().expect("this test's own program")
    }

    #[test]
    fn a_run_may_take_twenty_seconds_and_twice_its_audio() {
        assert_eq!(run_limit(0), Duration::from_secs(20));
        assert_eq!(run_limit(16_000 * 30), Duration::from_secs(80));
    }

    #[test]
    fn a_pool_offers_the_models_of_its_configuration_and_starts_nothing() {
        let dir = tempfile::tempdir().expect("a folder");
        std::fs::write(dir.path().join("parakeet-ultra-Q8_0.gguf"), b"").expect("a file");
        std::fs::write(dir.path().join("live.gguf"), b"").expect("a file");
        let pool = host_pool(&config(&some_program(), dir.path())).expect("everything is there");
        assert_eq!(
            pool.offer(),
            vec![
                OfferedModel {
                    id: "nemotron-3.5-asr-streaming-0.6b".to_string(),
                    live: true,
                    whole: false,
                    ..OfferedModel::default()
                },
                OfferedModel {
                    id: "parakeet-ultra".to_string(),
                    live: false,
                    whole: true,
                    ..OfferedModel::default()
                },
            ]
        );
    }

    #[test]
    fn what_is_missing_on_disk_is_named() {
        let dir = tempfile::tempdir().expect("a folder");
        std::fs::write(dir.path().join("parakeet-ultra-Q8_0.gguf"), b"").expect("a file");
        // The second model's file isn't there.
        let failed = host_pool(&config(&some_program(), dir.path()))
            .err()
            .expect("a model's file is missing");
        assert!(
            failed.contains("nemotron-3.5-asr-streaming-0.6b"),
            "{failed}"
        );
        assert!(failed.contains("live.gguf"), "{failed}");

        std::fs::write(dir.path().join("live.gguf"), b"").expect("a file");
        let nowhere = dir.path().join("danywhere-live-host");
        let failed = host_pool(&config(&nowhere, dir.path()))
            .err()
            .expect("the helper is missing");
        assert!(failed.contains("danywhere-live-host"), "{failed}");
    }
}
