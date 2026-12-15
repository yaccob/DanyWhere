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
//! never on Tauri or the platform adapter.
//!
//! The local post-processing model's download stays in the app
//! (`managers/model/local_model.rs`) until it gets a crate of its own; it
//! uses the model manager's public download
//! ([`model::ModelManager::download_http_resumable_with_events`],
//! `download_tokens`, `event_sink`).

// DanyWhere: the person's cancels, for every engine that runs something.
pub mod cancels;
pub mod engine_supervisor;
// DanyWhere: the speech engine's data in DanyWhere's own types, which only
// the worker process turns into transcribe.cpp's.
pub mod engine_types;
pub mod gguf_meta;
pub mod language_detection;
pub mod memory;
pub mod model;
pub mod model_capabilities;
// DanyWhere: the app's session with a DanyWhere server, as a speech engine.
pub mod server_client;
// DanyWhere: the app's link to a Sharplight server, the second kind of
// server beside a DanyWhere server.
pub mod sharplight_client;
// DanyWhere: the compute devices the speech helper sees.
pub mod speech_devices;
// DanyWhere: the helper process `danywhere-live-host` as a speech engine.
pub mod speech_host;
pub mod speech_prepare;
pub mod transcription;
pub mod transcription_jobs;

// DanyWhere: how a test writes a program that it starts right after.
#[cfg(all(test, unix))]
mod test_program;
