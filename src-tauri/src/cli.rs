use clap::Parser;
use std::path::PathBuf;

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

    /// Start with the main window shown, whatever the setting to start
    /// hidden says (a restart the person asked for in the window)
    #[arg(long)]
    pub show_window: bool,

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

    /// List the speech helper's compute devices and exit.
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

    /// DanyWhere: stream this WAV (16 kHz mono) headlessly through a
    /// dictation's live path and exit: in the recorder's 32 ms frames at
    /// the pace of a recording, then ended as a dictation ends. For a model
    /// whose own stream writes the text; prints the text, the engine whose
    /// stream wrote it and the time from the last frame to the text. Takes
    /// --model, --repeat and --json as --transcribe-file does.
    #[arg(long, value_name = "WAV")]
    pub stream_file: Option<PathBuf>,

    /// DanyWhere: the language of --transcribe-file or --stream-file, as the
    /// settings name it (`de`, `en`, `auto`), over the stored one; nothing
    /// is stored.
    #[arg(long, value_name = "CODE", requires = "file")]
    pub language: Option<String>,
}

impl CliArgs {
    /// DanyWhere: whether the app starts with its main window hidden, the
    /// setting to start hidden being `setting`: `--show-window` shows it
    /// whatever that and `--start-hidden` say.
    pub fn starts_hidden(&self, setting: bool) -> bool {
        !self.show_window && (setting || self.start_hidden)
    }

    /// Whether this run is one of the windowless one-shots, which runs as
    /// an instance of its own even while the app is open.
    pub fn runs_headless(&self) -> bool {
        self.transcribe_file.is_some()
            || self.stream_file.is_some()
            || self.list_devices
            || self.list_models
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

    /// DanyWhere: the restart the person asked for ("Restart Now") starts
    /// the new version with its window shown, also where the setting or an
    /// argument of the start before says hidden.
    #[test]
    fn show_window_shows_it_whatever_says_hidden() {
        let parse = |args: &[&str]| CliArgs::try_parse_from(args).expect("taken");
        assert!(!parse(&["danywhere"]).starts_hidden(false));
        assert!(parse(&["danywhere"]).starts_hidden(true));
        assert!(parse(&["danywhere", "--start-hidden"]).starts_hidden(false));
        assert!(!parse(&["danywhere", "--show-window"]).starts_hidden(true));
        assert!(!parse(&["danywhere", "--show-window", "--start-hidden"]).starts_hidden(true));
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

    /// DanyWhere: only the speech helper recognizes a file's speech, on the
    /// device the settings choose: the flags that chose between it and
    /// transcribe.cpp, and one of transcribe.cpp's devices, are gone. They
    /// end with 2, as bad input does.
    #[test]
    fn the_flags_for_transcribe_cpp_are_gone() {
        for gone in [["--engine", "worker"], ["--device-index", "0"]] {
            let args = ["danywhere", "--transcribe-file", "a.wav", gone[0], gone[1]];
            match CliArgs::try_parse_from(args) {
                Ok(_) => panic!("{gone:?} was taken"),
                Err(error) => assert_eq!(error.exit_code(), 2, "{gone:?}"),
            }
        }
    }

    /// DanyWhere: `--stream-file` streams a file through the live path, to
    /// measure a model's own stream.
    #[test]
    fn a_file_to_stream_takes_the_flags_of_a_measurement_and_runs_without_a_window() {
        let args = CliArgs::try_parse_from([
            "danywhere",
            "--stream-file",
            "a.wav",
            "--model",
            "parakeet-unified-en-0.6b",
            "--repeat",
            "3",
            "--json",
        ])
        .expect("a measurement's flags");
        assert_eq!(args.stream_file, Some(PathBuf::from("a.wav")));
        assert_eq!(args.transcribe_file, None);
        assert_eq!(args.model.as_deref(), Some("parakeet-unified-en-0.6b"));
        assert_eq!(args.repeat, Some(3));
        assert!(args.json);
        assert!(args.runs_headless());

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
