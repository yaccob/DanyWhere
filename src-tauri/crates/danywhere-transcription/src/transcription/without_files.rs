//! DanyWhere: the manager's side of a dictation whose model has no files on
//! this computer (`danywhere_core::server_dictation`): the server in use
//! alone holds the model, a load that can go nowhere doesn't start, and a
//! transcription that can't run fails with `ServerNeededForModel`, which the
//! dictation's end says.

use std::path::PathBuf;

use danywhere_core::model_spec::ModelInfo;
use danywhere_core::server_dictation::{takes_without_files, Blocked, ServerNeededForModel};
use danywhere_core::speech_server::{ServerLink, ServerRecognition};
use log::info;

use super::TranscriptionManager;
use crate::engine_supervisor::EngineError;

/// `e` with what its kind says kept for whoever downcasts it: a model
/// without files that the server didn't take as [`ServerNeededForModel`],
/// which the dictation's end reads; any other as its text.
pub(super) fn engine_error_as_is(e: EngineError) -> anyhow::Error {
    match e {
        EngineError::ServerNeeded { model } => anyhow::Error::new(ServerNeededForModel { model }),
        e => anyhow::anyhow!(e.to_string()),
    }
}

impl TranscriptionManager {
    /// What the app knows of the server in use, for the rules that ask it;
    /// `None` in a manager without a server's recognition.
    pub fn server_link(&self) -> Option<&dyn ServerLink> {
        self.host.server.as_deref().map(ServerRecognition::link)
    }

    /// Whether the files of the model the app knows as `model_id` are on
    /// this computer.
    pub(super) fn files_here(&self, model_id: &str) -> bool {
        self.model_manager
            .get_model_info(model_id)
            .is_some_and(|model| model.is_downloaded)
    }

    /// Whether the server in use takes `model_id`, whose files aren't here
    /// (`server_dictation::takes_without_files`); `None` for a model no
    /// server knows.
    pub(super) fn server_takes_without_files(&self, model_id: &str) -> Option<Result<(), Blocked>> {
        takes_without_files(self.server_link(), model_id)
    }

    /// Whether loading `model_id` can go nowhere: it has no files here, it
    /// is a model a server could hold, and the server in use doesn't take it
    /// now. Such a load isn't started; the start says why instead.
    pub(super) fn load_goes_nowhere(&self, model_id: &str) -> bool {
        !self.files_here(model_id)
            && matches!(self.server_takes_without_files(model_id), Some(Err(_)))
    }

    /// The file a load of `model_id` (`model`) hands its engine: the
    /// model's file here, or, without files here, a path for the server in
    /// use where it takes the model now or its session isn't open yet. A
    /// load that can go nowhere fails, with [`ServerNeededForModel`] for a
    /// model a server could hold.
    pub(super) fn path_to_load(
        &self,
        model_id: &str,
        model: &ModelInfo,
    ) -> anyhow::Result<PathBuf> {
        if model.is_downloaded {
            return self.model_manager.get_model_path(model_id);
        }
        let not_downloaded = || anyhow::anyhow!("Model not downloaded");
        match self.server_takes_without_files(model_id) {
            Some(Ok(())) => self.path_for_server(model_id).ok_or_else(not_downloaded),
            Some(Err(blocked)) => {
                info!("The model '{model_id}' has no files here, and the server can't take it ({blocked:?})");
                Err(anyhow::Error::new(ServerNeededForModel {
                    model: model_id.to_string(),
                }))
            }
            None => Err(not_downloaded()),
        }
    }

    /// Where the server is told the model's file is: in the models folder
    /// under the catalog's file name, which is all a server reads of it
    /// (`server_client::runs`, `sharplight_client`). Nothing lies there.
    pub(super) fn path_for_server(&self, model_id: &str) -> Option<PathBuf> {
        let model = self.model_manager.get_model_info(model_id)?;
        Some(self.model_manager.models_dir().join(model.filename))
    }

    /// The error of a transcription with `model_id` that can't run: a model
    /// without files here that a server could hold says that the server is
    /// needed (`ServerNeededForModel`); any other says that no model is
    /// loaded, as before.
    pub(super) fn not_loaded_error(&self, model_id: &str) -> anyhow::Error {
        // DanyWhere: no model chosen on the server's way: the server is
        // needed too, and the dictation's end says why
        // (`server_dictation::without_model`).
        let no_model_on_the_server_s_way =
            model_id.is_empty() && self.server_link().is_some_and(|link| link.wanted());
        if no_model_on_the_server_s_way
            || (!model_id.is_empty()
                && !self.files_here(model_id)
                && self.server_takes_without_files(model_id).is_some())
        {
            return anyhow::Error::new(ServerNeededForModel {
                model: model_id.to_string(),
            });
        }
        anyhow::anyhow!("Model is not loaded for transcription.")
    }

    /// The model loaded now as the start of a dictation counts it: one the
    /// server alone holds, without its files here, counts only while the
    /// server takes it, which the start asks itself
    /// (`dictation_start::check_model`).
    pub fn loaded_for_start(&self) -> Option<String> {
        let model = self
            .is_model_loaded()
            .then(|| self.get_current_model())
            .flatten()?;
        (!self.held_by_server_alone()).then_some(model)
    }
}
