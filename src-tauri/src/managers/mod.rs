// The recorder lives in the audio adapter (danywhere-audio); it keeps its
// old path here (bridge until phase 4).
pub use danywhere_audio::recorder as audio;
pub mod gguf_meta;
// The History lives in danywhere-storage (strand A1); these keep its
// old paths until phase 4 removes the bridges.
pub use danywhere_storage::{history, history_context, history_query};
pub mod model;
pub mod model_capabilities;
pub mod transcription;
pub mod transcription_jobs;
