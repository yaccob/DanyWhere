//! DanyWhere: the manager's side of a dictation whose model doesn't run on
//! this computer, because its files aren't here or the computer runs no
//! speech models (`danywhere_core::server_dictation`, `speech_here`): the server in use
//! alone holds the model, a load that can go nowhere doesn't start, and a
//! transcription that can't run fails with `ServerNeededForModel`, which the
//! dictation's end says.

use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, PoisonError};

use danywhere_core::model_spec::ModelInfo;
use danywhere_core::server_dictation::{
    takes_without_files, Blocked, ServerCredential, ServerNeeded, ServerNeededForModel,
};
use danywhere_core::speech_failure::{SpeechFailed, SpeechFailure};
use danywhere_core::speech_server::{ServerLink, ServerRecognition};
use log::info;

use super::TranscriptionManager;
use crate::engine_types::EngineError;

/// `e` with what its kind says kept for whoever downcasts it: a model
/// the server didn't take and that doesn't run here as
/// [`ServerNeededForModel`], one this computer failed as [`SpeechFailed`],
/// both of which the dictation's end reads; any other as its text.
pub(super) fn engine_error_as_is(e: EngineError) -> anyhow::Error {
    match e {
        EngineError::ServerNeeded { model } => anyhow::Error::new(ServerNeededForModel { model }),
        EngineError::Speech(failed) => anyhow::Error::new(failed),
        e => anyhow::anyhow!(e.to_string()),
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl TranscriptionManager {
    /// Keeps why a load failed, for the transcription that then finds no
    /// model loaded; `None` at the start of a load.
    pub(super) fn note_load_failure(&self, failed: Option<SpeechFailed>) {
        *lock(&self.load_failed) = failed;
    }

    /// What the app knows of the server in use, for the rules that ask it;
    /// `None` in a manager without a server's recognition.
    pub fn server_link(&self) -> Option<&dyn ServerLink> {
        self.host.server.as_deref().map(ServerRecognition::link)
    }

    /// Why the server in use wrote nothing for a transcription with
    /// `model_id`, whose files aren't here, said now
    /// (`server_dictation::why_not_written`); History keeps it with an
    /// entry left without text.
    pub fn why_not_written(&self, model_id: &str) -> ServerNeeded {
        danywhere_core::server_dictation::why_not_written(
            self.server_link(),
            self.host
                .server
                .as_deref()
                .map_or(ServerCredential::Nothing, ServerRecognition::credential),
            model_id,
        )
    }

    /// Whether this computer runs speech models at all
    /// (`danywhere_core::speech_here`).
    pub fn speech_runs_here(&self) -> bool {
        self.host
            .recognition
            .as_ref()
            .is_none_or(|recognition| recognition.runs_here())
    }

    /// Whether this computer can run the model the app knows as `model_id`:
    /// its files are here, and the computer runs speech models.
    pub fn runs_here(&self, model_id: &str) -> bool {
        self.model_manager
            .get_model_info(model_id)
            .is_some_and(|model| self.model_runs_here(&model))
    }

    /// [`Self::runs_here`] of `model`.
    pub(super) fn model_runs_here(&self, model: &ModelInfo) -> bool {
        model.is_downloaded && self.speech_runs_here()
    }

    /// Whether the server in use takes `model_id`, whose files aren't here
    /// (`server_dictation::takes_without_files`); `None` for a model no
    /// server knows.
    pub(super) fn server_takes_without_files(&self, model_id: &str) -> Option<Result<(), Blocked>> {
        takes_without_files(self.server_link(), model_id)
    }

    /// Whether loading `model_id` can go nowhere: it doesn't run here, it
    /// is a model a server could hold, and the server in use doesn't take it
    /// now. Such a load isn't started; the start says why instead.
    pub(super) fn load_goes_nowhere(&self, model_id: &str) -> bool {
        !self.runs_here(model_id)
            && matches!(self.server_takes_without_files(model_id), Some(Err(_)))
    }

    /// The file a load of `model_id` (`model`) hands its engine: the
    /// model's file where it runs here, or else a path for the server in
    /// use where it takes the model now or its session isn't open yet. A
    /// load that can go nowhere fails, with [`ServerNeededForModel`] for a
    /// model a server could hold.
    pub(super) fn path_to_load(
        &self,
        model_id: &str,
        model: &ModelInfo,
    ) -> anyhow::Result<PathBuf> {
        if self.model_runs_here(model) {
            return self.model_manager.get_model_path(model_id);
        }
        let not_here = || {
            if model.is_downloaded {
                // A file of the person's own, which no server knows.
                anyhow::Error::new(SpeechFailed::new(
                    SpeechFailure::NotThisComputer,
                    "this computer runs no speech models",
                ))
            } else {
                danywhere_core::speech_failure::ModelMissing::error("Model not downloaded")
            }
        };
        match self.server_takes_without_files(model_id) {
            Some(Ok(())) => self.path_for_server(model_id).ok_or_else(not_here),
            // Its file is here, and no server is asked: what is missing is
            // a computer that runs it.
            Some(Err(Blocked::ChosenHere)) if model.is_downloaded => Err(not_here()),
            Some(Err(blocked)) => {
                let named = danywhere_core::model_choice::for_log(model_id);
                info!("The model '{named}' doesn't run here, and the server can't take it ({blocked:?})");
                Err(anyhow::Error::new(ServerNeededForModel {
                    model: model_id.to_string(),
                }))
            }
            None => Err(not_here()),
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
    /// that doesn't run here and that a server could hold says that the
    /// server is needed (`ServerNeededForModel`); one this computer failed to
    /// load says why (`SpeechFailed`); any other says that no model is
    /// loaded.
    pub(super) fn not_loaded_error(&self, model_id: &str) -> anyhow::Error {
        // DanyWhere: no model chosen on the server's way: the server is
        // needed too, and the dictation's end says why
        // (`server_dictation::without_model`).
        let no_model_on_the_server_s_way =
            model_id.is_empty() && self.server_link().is_some_and(|link| link.wanted());
        if no_model_on_the_server_s_way
            || (!model_id.is_empty()
                && !self.runs_here(model_id)
                && self.server_takes_without_files(model_id).is_some())
        {
            return anyhow::Error::new(ServerNeededForModel {
                model: model_id.to_string(),
            });
        }
        match lock(&self.load_failed).clone() {
            Some(failed) => anyhow::Error::new(failed),
            None => anyhow::anyhow!("Model is not loaded for transcription."),
        }
    }

    /// The model loaded now as the start of a dictation counts it: one the
    /// server alone holds, which doesn't run here, counts only while the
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
