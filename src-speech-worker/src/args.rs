//! The worker's command line, which is the helper's
//! (`src-live-host/Program.cs`):
//!
//! ```text
//! danywhere-speech-worker [--update-ms 100]      serves requests from standard input until it closes
//! danywhere-speech-worker --prepare --model <gguf> [--provider auto|metal|vulkan|cpu] [--no-live]
//!                                                loads the model, warms it up and exits
//! danywhere-speech-worker --info                 the Sharplight build and each provider's devices
//! ```
//!
//! and one argument of its own: `--library <file or folder>` names
//! Sharplight's native library, which is otherwise looked for in
//! `SHARPLIGHT_LIBRARY`, beside the worker and on the system's search path.

use std::path::PathBuf;

/// The shortest step Sharplight's C API takes: how much new audio makes it
/// look for a stream's next update. The helper in C# takes 32 ms.
pub const DEFAULT_UPDATE_MS: u32 = 100;

/// What the command line asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Args {
    pub info: bool,
    pub prepare: bool,
    pub no_live: bool,
    pub model: Option<PathBuf>,
    pub provider: String,
    pub update_ms: u32,
    pub library: Option<PathBuf>,
}

impl Default for Args {
    fn default() -> Self {
        Self {
            info: false,
            prepare: false,
            no_live: false,
            model: None,
            provider: "auto".to_string(),
            update_ms: DEFAULT_UPDATE_MS,
            library: None,
        }
    }
}

/// Reads the arguments after the program's name. `--info`, `--prepare` and
/// `--no-live` stand alone, every other one is followed by its value; one
/// the worker doesn't know is passed over with its value, as the helper
/// passes it over. `Err` for a value that can't be read.
pub fn parse(args: impl IntoIterator<Item = String>) -> Result<Args, String> {
    let mut parsed = Args::default();
    let mut args = args.into_iter();
    while let Some(name) = args.next() {
        match name.as_str() {
            "--info" => parsed.info = true,
            "--prepare" => parsed.prepare = true,
            "--no-live" => parsed.no_live = true,
            _ => {
                let Some(value) = args.next() else {
                    break;
                };
                match name.as_str() {
                    "--model" => parsed.model = Some(PathBuf::from(value)),
                    "--provider" => parsed.provider = value,
                    "--library" => parsed.library = Some(PathBuf::from(value)),
                    "--update-ms" => {
                        parsed.update_ms = value
                            .parse()
                            .map_err(|_| format!("--update-ms {value} is no whole number"))?;
                    }
                    _ => {}
                }
            }
        }
    }
    Ok(parsed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(args: &[&str]) -> Result<Args, String> {
        parse(args.iter().map(|arg| arg.to_string()))
    }

    #[test]
    fn without_arguments_the_worker_serves_at_the_shortest_step_the_library_takes() {
        assert_eq!(parsed(&[]), Ok(Args::default()));
        assert_eq!(Args::default().update_ms, 100);
        assert_eq!(Args::default().provider, "auto");
    }

    #[test]
    fn preparing_names_a_model_and_maybe_a_provider_and_no_live_path() {
        assert_eq!(
            parsed(&["--prepare", "--model", "/models/p.gguf"]),
            Ok(Args {
                prepare: true,
                model: Some(PathBuf::from("/models/p.gguf")),
                ..Args::default()
            })
        );
        assert_eq!(
            parsed(&[
                "--prepare",
                "--model",
                "/models/p.gguf",
                "--provider",
                "cpu",
                "--no-live"
            ]),
            Ok(Args {
                prepare: true,
                no_live: true,
                model: Some(PathBuf::from("/models/p.gguf")),
                provider: "cpu".to_string(),
                ..Args::default()
            })
        );
    }

    #[test]
    fn info_the_step_and_the_library_are_read() {
        assert!(parsed(&["--info"]).expect("arguments").info);
        assert_eq!(
            parsed(&["--update-ms", "250", "--library", "/opt/sharplight/lib"]),
            Ok(Args {
                update_ms: 250,
                library: Some(PathBuf::from("/opt/sharplight/lib")),
                ..Args::default()
            })
        );
    }

    #[test]
    fn an_argument_the_worker_doesnt_know_is_passed_over_with_its_value() {
        assert_eq!(
            parsed(&["--later", "--info", "--update-ms", "200"]),
            Ok(Args {
                update_ms: 200,
                ..Args::default()
            })
        );
        // The last one's value is missing: nothing is made of it.
        assert_eq!(parsed(&["--model"]), Ok(Args::default()));
    }

    #[test]
    fn a_step_that_is_no_number_is_refused() {
        let refused = parsed(&["--update-ms", "fast"]).expect_err("no number");
        assert!(refused.contains("fast"), "{refused}");
    }
}
