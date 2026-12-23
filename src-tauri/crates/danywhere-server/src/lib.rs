//! DanyWhere Server: speech recognition and post-processing for the app,
//! without a window.
//!
//! The app keeps the microphone, the shortcuts, the overlay and the pasting;
//! a server holds speech models and recognizes what the app sends it, over
//! one session per dictation (`danywhere_core::server_protocol`). Where its
//! configuration says so it post-processes a dictation's text as well: with
//! a language model it holds itself, or with a provider's, to whom it hands
//! the job on with the key that came with it.
//!
//! The server keeps nothing: what a dictation needs comes with its
//! messages, and no audio, text, prompt or key reaches a file or the log. A
//! log line says who did what, with which model, how much audio and how
//! long it took, never what was said, and never what a provider answered.
//! On Linux and macOS, serving disables core dumps before starting the first
//! helper, so a crash leaves no memory image on disk: `RLIMIT_CORE` for the
//! server and its helpers (0 on macOS, 1 on Linux, where the kernel then
//! starts no piped `core_pattern` handler such as `apport` either), plus
//! `PR_SET_DUMPABLE` 0 for the server on Linux. `core_dumps.rs` names what
//! stays uncovered.
//!
//! - [`session`]: one session as logic without a network: messages in, calls
//!   to the engines, messages out.
//! - [`engines`]: the speech engines as a session sees them.
//! - [`pool`]: the engines the server holds: a place per live stream and a
//!   queue per model that writes text.
//! - [`post_process`]: post-processing as a session sees it, and the ports
//!   of what computes: a model of the server's own, and what hands a job on
//!   to a provider.
//! - [`post_process_queue`]: the post-processing the server holds: a queue
//!   per model of its own, and a thread per job handed on.
//! - [`llm_host`]: a model of the server's own that post-processes, in a
//!   process of the helper `danywhere-llm-host`; [`forward`]: a job handed
//!   on to its provider, reached where the core's factory list says and
//!   nowhere else; [`job_run`]: one job against whoever holds its model, on
//!   the program's runtime.
//! - [`access`]: who may open a session, and how many at once.
//! - [`transport`]: a session over a connection (a WebSocket over any
//!   stream of bytes).
//! - [`config`]: the configuration file; [`core_dumps`]: disables core
//!   dumps on Linux and macOS when serving starts, before the first helper;
//!   [`host`]: its pool, in processes of the helper `danywhere-live-host`;
//!   [`program`]: the program itself, which builds the pool and the
//!   post-processing of a configuration.
//!
//! This crate may depend on the core, on the transcription adapter (the
//! helper process that holds a speech model) and on `danywhere-llm` (the
//! flow of a post-processing, the providers' client and the helper process
//! that holds a language model), never on Tauri.

pub mod access;
pub mod config;
pub mod core_dumps;
pub mod engines;
pub mod forward;
pub mod host;
pub mod job_run;
pub mod llm_host;
/// The log of this crate's tests, kept (`log_capture.rs`).
#[cfg(test)]
mod log_capture;
pub mod pool;
pub mod post_process;
pub mod post_process_queue;
pub mod program;
pub mod session;
pub mod transport;
