//! DanyWhere's transcription adapter: the speech models (their files,
//! downloads and the capabilities read from a GGUF header), the engine that
//! runs them in a supervised worker process, language detection, the
//! transcription of a dictation or a file, and the background jobs that
//! transcribe and post-process History entries again.
//!
//! An adapter of the backend's layers (core < adapters < app): it depends on
//! the core (`danywhere-core`), on the audio adapter (`danywhere-audio`:
//! voice detection, decoding, the recorder's detector) and on the storage
//! adapter (`danywhere-storage`: the History the background jobs write),
//! never on Tauri or the platform adapter. The app reaches its modules
//! through bridges under their old paths (`crate::managers::{model,
//! transcription, ...}`, `crate::engine_supervisor`,
//! `crate::language_detection`, `crate::memory`).
//!
//! The local post-processing model's download stays in the app
//! (`managers/model/local_model.rs`) until it gets a crate of its own; it
//! uses the model manager's public download
//! ([`model::ModelManager::download_http_resumable_with_events`],
//! `download_tokens`, `event_sink`).

// The core's modules under the paths the code had in the app
// (`crate::<module>`).
use danywhere_core::{
    app_paths, catalog, chinese_script, decode_policy, dictation_context, env_vars, events,
    history_entry, history_versions, language_decision, model_spec, notice_board, notices,
    post_process_failure, post_processing, prompt_frame, redaction, runtime, settings, surface,
    transcription_result, word_lists,
};

pub mod engine_supervisor;
pub mod gguf_meta;
pub mod language_detection;
pub mod memory;
pub mod model;
pub mod model_capabilities;
pub mod transcription;
pub mod transcription_jobs;
