//! DanyWhere: post-processing with a language model on this computer
//! (sidecar note `qa/2026-11-28_1346_auftrag-lokales-modell.md`).
//!
//! The model runs in llama.cpp's llama-server, shipped in the app's
//! `Contents/Helpers` (`src-tauri/macos/llama-server/build.sh`) and started
//! by DanyWhere ([`server`]). Its file is downloaded like a speech model.

pub mod catalog;
pub mod server;
