//! DanyWhere Server: speech recognition for the app, without a window.
//!
//! The app keeps the microphone, the shortcuts, the overlay and the pasting;
//! a server holds speech models and recognizes what the app sends it, over
//! one session per dictation (`danywhere_core::server_protocol`).
//!
//! The server keeps nothing: what a dictation needs comes with its
//! messages, and no audio, text or key reaches a file or the log. A log
//! line says who did what, with which model, how much audio and how long it
//! took, never what was said.
//!
//! - [`session`]: one session as logic without a network: messages in, calls
//!   to the engines, messages out.
//! - [`engines`]: the speech engines as a session sees them.
//! - [`pool`]: the engines the server holds: a place per live stream and a
//!   queue per model that writes text.
//! - [`access`]: who may open a session, and how many at once.
//!
//! This crate may depend on the core and on the transcription adapter (the
//! helper process that holds a model), never on Tauri.

pub mod access;
pub mod engines;
pub mod pool;
pub mod session;
