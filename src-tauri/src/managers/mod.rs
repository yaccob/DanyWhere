// The recorder lives in the audio adapter (danywhere-audio); it keeps its
// old path here (bridge until phase 4).
pub use danywhere_audio::recorder as audio;
// The History lives in danywhere-storage (strand A1); these keep its
// old paths until phase 4 removes the bridges.
pub use danywhere_storage::{history, history_context, history_query};
// The transcription and its background jobs live in danywhere-transcription
// (strand A3); bridges until phase 4.
pub use danywhere_transcription::{transcription, transcription_jobs};

/// The model manager of danywhere-transcription under its old path, with the
/// local post-processing model's download, which stays in the app
/// (`model/local_model.rs`) until that model gets a crate of its own.
pub mod model {
    pub use danywhere_transcription::model::*;

    mod local_model;

    pub use local_model::download_id as local_model_download_id;
    pub(crate) use local_model::LocalModelDownloads;
}
