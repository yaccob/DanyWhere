//! DanyWhere's core: the domain model and the logic of the app, without Tauri,
//! the operating system, the network or a speech engine.
//!
//! The backend has three layers. The core (this crate) depends on nothing of
//! the others; the adapters (platform, audio, models, LLMs, storage) depend on
//! the core; the app (commands, windows, tray, wiring) depends on everything
//! below it. The core reaches the outside world only through ports (traits)
//! that the layers above implement.
//!
//! The app crate re-exports each module at its old path (`crate::<module>`),
//! so code that has not moved yet keeps its paths.
//!
//! Test helpers of this crate (fakes, `testing` modules) are compiled with
//! `cfg(any(test, feature = "test-support"))`; other crates' tests turn the
//! feature on through their dev-dependency.

pub mod app_paths;
pub mod audio_stream;
pub mod cancellation;
pub mod catalog;
pub mod decode_policy;
pub mod env_vars;
pub mod key_combo;
pub mod language_decision;
pub mod languages;
#[cfg(any(test, feature = "test-support"))]
pub mod llm_test_server;
pub mod model_selection;
pub mod model_spec;
pub mod post_process_stored;
pub mod profile_export;
pub mod redaction;
pub mod runtime;
pub mod sound_queue;
pub mod transcript_text;
pub mod transcription_hook;
pub mod tray_state;
pub mod variant;
