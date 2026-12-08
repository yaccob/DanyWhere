//! DanyWhere's post-processing with a language model, without Tauri.
//!
//! A post-processing is a job of resolved values
//! (`danywhere_core::post_process_job`): whoever holds a model runs it, the
//! app on this computer or the program `danywhere-server`. What both need
//! for that lives here, so that neither builds a request its own way.
//!
//! This crate may depend on the core only: never on Tauri, on the platform
//! adapter or on another adapter crate. The app and `danywhere-server`
//! depend on it.
//!
//! - [`client`]: the providers' HTTP client, for a provider whose address,
//!   format, key and model are resolved
//! - [`http_route`]: which way a request takes, past a proxy or through it

pub mod client;
pub mod http_route;
