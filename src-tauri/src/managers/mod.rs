// The recorder lives in the audio adapter (danywhere-audio); it keeps its
// old path here (bridge until phase 4).
pub use danywhere_audio::recorder as audio;
pub mod gguf_meta;
pub mod history;
pub mod history_context;
pub mod history_query;
pub mod history_stack;
pub mod model;
pub mod model_capabilities;
pub mod transcription;
pub mod transcription_jobs;
