//! DanyWhere's post-processing with a language model, without Tauri.
//!
//! A post-processing is a job of resolved values
//! (`danywhere_core::post_process_job`): whoever holds a model runs it, the
//! app on this computer or the program `danywhere-server`. What both need
//! for that lives here, so that neither builds a request its own way.
//!
//! - [`flow`]: one post-processing from its values to its checked text,
//!   against a [`flow::Model`], which is whoever holds the model.
//!
//! This crate may depend on the core only: never on Tauri, on the platform
//! adapter or on another adapter crate. The app and `danywhere-server`
//! depend on it.

pub mod flow;
