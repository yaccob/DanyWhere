/// The local post-processing model's download, which stays in the app
/// (`model/local_model.rs`) until that model gets a crate of its own; it
/// uses the model manager of danywhere-transcription (`model`).
pub mod model {
    mod local_model;

    pub use local_model::download_id as local_model_download_id;
    pub(crate) use local_model::LocalModelDownloads;
}
