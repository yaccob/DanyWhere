//! DanyWhere's post-processing with a language model, without Tauri.
//!
//! A post-processing is a job of resolved values
//! (`danywhere_core::post_process_job`): whoever holds a model runs it, the
//! app on this computer or the program `danywhere-server`. What both need
//! for that lives here, so that neither builds a request its own way.
//!
//! - [`flow`]: one post-processing from its values to its checked text,
//!   against a [`flow::Model`], which is whoever holds the model.
//! - [`client`]: the providers' HTTP client, for a provider whose address,
//!   format, key and model are resolved
//! - [`helper`]: the helper process `danywhere-llm-host`, which holds a
//!   model on this computer: how it is started and when it is ready
//! - [`http_route`]: which way a request takes, past a proxy or through it
//! - [`openrouter`]: what OpenRouter says about a key, and what that makes
//!   of a 429 on the way to its free models
//! - [`update_notes`]: the request for what is new before an update
//!   (`release-notes.json` of the newest release), as the core's port
//!   `update_notes::NotesSource`
//!
//! This crate may depend on the core only: never on Tauri, on the platform
//! adapter or on another adapter crate. The app and `danywhere-server`
//! depend on it.

pub mod client;
pub mod flow;
pub mod helper;
pub mod http_route;
/// A local HTTP server for tests (`http_stub.rs`).
#[cfg(any(test, feature = "test-support"))]
pub mod http_stub;
pub mod openrouter;
pub mod update_notes;
