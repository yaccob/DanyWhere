//! DanyWhere: `danywhere-speech-worker`, a speech model in a process of its
//! own, on Sharplight's C API through Sharplight's Rust bindings.
//!
//! It speaks the protocol of the helper `danywhere-live-host`
//! (`src-live-host/Program.cs`): requests as binary frames on its standard
//! input, events as JSON lines on its standard output. So what starts that
//! helper, the app (`danywhere_transcription::speech_host`) and the
//! DanyWhere server, can start this program in its place, for the live
//! preview and for whole recordings. The app does where its setting
//! `speech_worker_in_rust` asks for it (`danywhere_core::speech_program`);
//! the worker is a trial, and no package holds it.
//!
//! - [`protocol`] reads the frames and writes the events; [`serve`] is what
//!   the worker does with them, against the port [`engine`]. Neither names
//!   Sharplight, so their tests need no library and no model.
//! - [`sharplight_engine`] is the port's one implementation, and the only
//!   module that names Sharplight; [`system`] is what the worker asks of
//!   the computer it runs on.
//! - [`pin`] reads `sharplight.lock`, the one place that says which
//!   Sharplight commit the bindings and the native library come from.

pub mod args;
pub mod device_choice;
pub mod engine;
pub mod pin;
pub mod protocol;
pub mod serve;
pub mod sharplight_engine;
pub mod system;
