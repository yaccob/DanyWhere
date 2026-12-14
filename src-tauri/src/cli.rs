use clap::Parser;
use std::path::PathBuf;

/// DanyWhere: the engine `--engine` names
/// (`danywhere_core::recognition::Engine`).
#[derive(clap::ValueEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum CliEngine {
    /// The transcription worker (transcribe.cpp).
    Worker,
    /// The helper `danywhere-live-host` on Sharplight.
    Sharplight,
}

#[derive(Parser, Debug, Clone, Default)]
#[command(
    name = "danywhere",
    about = "DanyWhere - Speech to Text",
    version = crate::build_info::VERSION_WITH_COMMIT.as_str(),
    // DanyWhere: one file per run, transcribed or streamed.
    group(clap::ArgGroup::new("file").args(["transcribe_file", "stream_file"]))
)]
pub struct CliArgs {
    /// Start with the main window hidden
    #[arg(long)]
    pub start_hidden: bool,

    /// Disable the system tray icon
    #[arg(long)]
    pub no_tray: bool,

    /// Toggle transcription on/off (sent to running instance)
    #[arg(long)]
    pub toggle_transcription: bool,

    /// Toggle transcription with post-processing on/off (sent to running instance)
    #[arg(long)]
    pub toggle_post_process: bool,

    /// Cancel the current operation (sent to running instance)
    #[arg(long)]
    pub cancel: bool,

    /// Enable debug mode with verbose logging
    #[arg(long)]
    pub debug: bool,

    /// Transcribe this WAV (16 kHz mono) headlessly and exit. Runs the same
    /// batch transcription path as the app — no mic, no silence removal, no
    /// download (the model must already be installed). Long audio is still
    /// chunked at pauses, as in the app.
    #[arg(short = 'f', long, value_name = "WAV")]
    pub transcribe_file: Option<PathBuf>,

    /// Model id to load for --transcribe-file (default: the selected model).
    #[arg(long)]
    pub model: Option<String>,

    /// Hard-select the compute device for --transcribe-file by its registry
    /// index (see --list-devices). Omit to use the persisted accelerator
    /// setting. transcribe-cpp (whisper-family) models only.
    #[arg(long, value_name = "N")]
    pub device_index: Option<usize>,

    /// List the transcribe-cpp compute devices (with indices) and exit.
    #[arg(long)]
    pub list_devices: bool,

    /// List the available models (with ids) and exit. Pass an id to --model.
    /// Honors --json for machine-readable output.
    #[arg(long)]
    pub list_models: bool,

    /// Repeat the transcription N times (best_ms reports the fastest run).
    #[arg(long, value_name = "N")]
    pub repeat: Option<usize>,

    /// Emit --transcribe-file results as JSON.
    #[arg(long)]
    pub json: bool,

    /// DanyWhere: the engine that recognizes the speech of --transcribe-file
    /// or --stream-file, whatever the setting and the rule for it say: the
    /// transcription worker (transcribe.cpp) or the helper on Sharplight. For
    /// measuring one against the other; the result names the engine that
    /// held the model in the end, which is the worker's after a run
    /// Sharplight failed.
    #[arg(long, value_enum, value_name = "ENGINE", requires = "file")]
    pub engine: Option<CliEngine>,

    /// DanyWhere: stream this WAV (16 kHz mono) headlessly through a
    /// dictation's live path and exit: in the recorder's 32 ms frames at
    /// the pace of a recording, then ended as a dictation ends. For a model
    /// whose own stream writes the text; prints the text, the engine whose
    /// stream wrote it and the time from the last frame to the text. Takes
    /// --model, --engine, --repeat and --json as --transcribe-file does.
    #[arg(long, value_name = "WAV")]
    pub stream_file: Option<PathBuf>,

    /// DanyWhere: the language of --transcribe-file or --stream-file, as the
    /// settings name it (`de`, `en`, `auto`), over the stored one; nothing
    /// is stored.
    #[arg(long, value_name = "CODE", requires = "file")]
    pub language: Option<String>,
}

impl CliArgs {
    /// Whether this run is one of the windowless one-shots, which runs as
    /// an instance of its own even while the app is open.
    pub fn runs_headless(&self) -> bool {
        self.transcribe_file.is_some()
            || self.stream_file.is_some()
            || self.list_devices
            || self.list_models
    }

    /// The engine `--engine` names for this run; `None` leaves it to the
    /// setting and the rule (`danywhere_core::recognition`).
    pub fn engine(&self) -> Option<danywhere_core::recognition::Engine> {
        use danywhere_core::recognition::Engine;
        self.engine.map(|engine| match engine {
            CliEngine::Worker => Engine::Worker,
            CliEngine::Sharplight => Engine::Sharplight,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    /// The executable name the bundles ship: `mainBinaryName` from
    /// tauri.conf.json, or the crate's binary name when it is not set.
    fn shipped_binary_name() -> String {
        let conf: serde_json::Value = serde_json::from_str(include_str!("../tauri.conf.json"))
            .expect("tauri.conf.json is valid JSON");
        conf.get("mainBinaryName")
            .and_then(|name| name.as_str())
            .unwrap_or(env!("CARGO_PKG_NAME"))
            .to_string()
    }

    #[test]
    fn shipped_binary_has_danywheres_own_name() {
        // The process carries this name in Activity Monitor, pkill and UI
        // scripting; Handy's is "handy", so the two must differ.
        assert_eq!(shipped_binary_name(), "danywhere");
    }

    #[test]
    fn cli_names_the_shipped_binary() {
        assert_eq!(CliArgs::command().get_name(), shipped_binary_name());
    }

    /// DanyWhere: context follows the profile's switch "Send Context" since
    /// 2026-11-15, so the flag of the context shortcut is gone.
    #[test]
    fn the_context_flag_is_gone() {
        assert!(
            CliArgs::try_parse_from(["danywhere", "--toggle-post-process-with-context"]).is_err()
        );
        assert!(CliArgs::try_parse_from(["danywhere", "--toggle-post-process"]).is_ok());
    }

    /// DanyWhere: `--engine` names who recognizes a file's speech, to
    /// measure the worker against Sharplight (`recognition`).
    #[test]
    fn the_engine_flag_names_the_worker_or_sharplight_for_a_file() {
        use danywhere_core::recognition::Engine;
        let with = |engine: &str| {
            CliArgs::try_parse_from([
                "danywhere",
                "--transcribe-file",
                "a.wav",
                "--engine",
                engine,
            ])
        };
        assert_eq!(with("worker").unwrap().engine(), Some(Engine::Worker));
        assert_eq!(
            with("sharplight").unwrap().engine(),
            Some(Engine::Sharplight)
        );
        let without = CliArgs::try_parse_from(["danywhere", "--transcribe-file", "a.wav"]);
        assert_eq!(without.unwrap().engine(), None);
    }

    /// Bad input ends with 2, as for a file that is no WAV.
    #[test]
    fn another_engine_or_the_flag_without_a_file_is_bad_input() {
        for bad in [
            vec![
                "danywhere",
                "--transcribe-file",
                "a.wav",
                "--engine",
                "whisper",
            ],
            vec!["danywhere", "--engine", "worker"],
            vec!["danywhere", "--list-models", "--engine", "sharplight"],
        ] {
            match CliArgs::try_parse_from(bad.clone()) {
                Ok(_) => panic!("{bad:?} was taken"),
                Err(error) => assert_eq!(error.exit_code(), 2, "{bad:?}"),
            }
        }
    }

    /// DanyWhere: `--stream-file` streams a file through the live path, to
    /// measure a model's own stream in one engine against the other.
    #[test]
    fn a_file_to_stream_takes_the_flags_of_a_measurement_and_runs_without_a_window() {
        use danywhere_core::recognition::Engine;
        let args = CliArgs::try_parse_from([
            "danywhere",
            "--stream-file",
            "a.wav",
            "--model",
            "parakeet-unified-en-0.6b",
            "--engine",
            "sharplight",
            "--repeat",
            "3",
            "--json",
        ])
        .expect("a measurement's flags");
        assert_eq!(args.stream_file, Some(PathBuf::from("a.wav")));
        assert_eq!(args.transcribe_file, None);
        assert_eq!(args.model.as_deref(), Some("parakeet-unified-en-0.6b"));
        assert_eq!(args.engine(), Some(Engine::Sharplight));
        assert_eq!(args.repeat, Some(3));
        assert!(args.json);
        assert!(args.runs_headless());

        let worker =
            CliArgs::try_parse_from(["danywhere", "--stream-file", "a.wav", "--engine", "worker"]);
        assert_eq!(worker.unwrap().engine(), Some(Engine::Worker));
        // Without a file nothing runs headless.
        assert!(!CliArgs::try_parse_from(["danywhere"])
            .unwrap()
            .runs_headless());
    }

    /// The language of a file's runs, over the stored one; only with a
    /// file.
    #[test]
    fn the_language_flag_names_the_language_of_a_files_runs() {
        for file in ["--stream-file", "--transcribe-file"] {
            let args = CliArgs::try_parse_from(["danywhere", file, "a.wav", "--language", "de"])
                .expect("a file in German");
            assert_eq!(args.language.as_deref(), Some("de"), "{file}");
        }
        match CliArgs::try_parse_from(["danywhere", "--language", "de"]) {
            Ok(_) => panic!("a language without a file was taken"),
            Err(error) => assert_eq!(error.exit_code(), 2),
        }
    }

    /// One file per run: streamed or transcribed, not both.
    #[test]
    fn a_file_is_streamed_or_transcribed_not_both() {
        let both = [
            "danywhere",
            "--stream-file",
            "a.wav",
            "--transcribe-file",
            "b.wav",
        ];
        match CliArgs::try_parse_from(both) {
            Ok(_) => panic!("both files were taken"),
            Err(error) => assert_eq!(error.exit_code(), 2),
        }
    }

    /// `danywhere --version` names the commit the package was built from;
    /// the CI's package checks compare it with the commit they built.
    #[test]
    fn the_version_flag_names_the_commit() {
        assert_eq!(
            CliArgs::command().get_version(),
            Some(crate::build_info::VERSION_WITH_COMMIT.as_str())
        );
        let err = CliArgs::try_parse_from(["danywhere", "--version"]).unwrap_err();
        assert_eq!(err.kind(), clap::error::ErrorKind::DisplayVersion);
        assert!(err.to_string().contains(crate::build_info::COMMIT), "{err}");
    }
}

#[cfg(test)]
mod package_metadata_tests {
    /// The Linux .deb takes its `Maintainer` field from the crate's authors,
    /// so whoever is named there gets the questions about DanyWhere's
    /// packages; Handy's developers must not.
    #[test]
    fn the_packages_name_only_danywheres_maintainer() {
        assert_eq!(env!("CARGO_PKG_AUTHORS"), "yaccob");
    }
}
