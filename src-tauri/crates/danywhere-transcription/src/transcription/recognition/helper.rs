//! The speech helper on Sharplight as the engine that holds the dictation's
//! model: its loads with their limit, letting it go, and what a model reads
//! as while the helper holds it. The rules are told in `recognition`.

use std::path::Path;
use std::sync::atomic::Ordering;
use std::sync::{Arc, TryLockError};
use std::thread;
use std::time::Duration;

use log::info;

use super::{lock, Held, LOAD_LIMIT};
use crate::engine_types::{Capabilities, EngineError, LoadSpec, LoadedInfo, RunOptions, Task};
use crate::model_capabilities::{CapabilityProber, GgufHeaderProber};
use crate::speech_devices::{gpu_disabled_for_host, helper_on_cpu};
use crate::speech_prepare::refusal;
use crate::transcription::TranscriptionManager;
use danywhere_core::helper_rescue::Failure;
use danywhere_core::model_spec::ModelInfo;
use danywhere_core::recognition::{
    LoadRequest, Loaded, Preparation, RunRequest, SharplightRecognition, Unavailable,
};
use danywhere_core::speech_failure::{SpeechFailed, SpeechFailure};

/// How long the helper may take to load a model it is prepared for, so that
/// the load compiles nothing. A helper that hangs keeps a dictation waiting this long
/// and no longer before the model is loaded another way (`rescue`), each try
/// given the same, and a run that has to start the helper again gives the
/// model the same (`speech_host::whole`).
///
/// Measured on an M1 Pro: a prepared model loads in 0.4 s (Parakeet Ultra)
/// to 2.8 s (Whisper Large v3 Turbo, the computer busy), one the helper
/// isn't prepared for in 8 to 10 s. The limit is seven times the longest of
/// the first and twice the longest of the second, so that a load which has
/// to compile once more still counts as one that worked.
pub(super) const PREPARED_LOAD_LIMIT: Duration = Duration::from_secs(20);

/// How long the helper may take to load a model on the CPU, prepared for or
/// not: nothing is compiled there, but a slow processor reads and converts a
/// big model for long. Whisper Large v3 Turbo took 10 s on an older PC and
/// 15.6 s on one of GitHub's x64 machines (2026-12-15), and after a CPU that
/// missed its limit nothing else runs the model.
pub(super) const CPU_LOAD_LIMIT: Duration = Duration::from_secs(60);

/// The longest piece the helper is asked to run: nine minutes of 16 kHz
/// audio. It ends its process on a frame of ten minutes or more, header
/// included. No recording comes as a longer piece: every one is cut
/// (`danywhere_core::decode_policy::PieceLimits::SHARPLIGHT_LONGEST`).
pub(super) const MAX_RUN_SAMPLES: usize = 16_000 * 60 * 9;

/// The catalog's family of the models Sharplight decodes with a prompt (the
/// word lists) and, as whisper.cpp does out of the box, with a second try
/// at what looks failed.
const WHISPER: &str = "whisper";

impl TranscriptionManager {
    /// How long the helper may take to load the file `model`: on the CPU
    /// (`cpu_only`, or a computer without a GPU), or on the GPU one it is
    /// prepared for, or one whose load may compile first.
    pub(super) fn helper_load_limit(&self, model: &Path, cpu_only: bool) -> Duration {
        if cpu_only {
            return CPU_LOAD_LIMIT;
        }
        let recognition = self.host.recognition.as_ref();
        match recognition.map(|recognition| recognition.preparation(model)) {
            Some(Preparation::Done) => PREPARED_LOAD_LIMIT,
            Some(Preparation::NoGpu) => CPU_LOAD_LIMIT,
            Some(Preparation::Pending | Preparation::AtLoad) | None => LOAD_LIMIT,
        }
    }

    /// Whether the settings have the helper run on the CPU
    /// (`speech_devices::helper_on_cpu`).
    pub(in crate::transcription) fn helper_on_cpu(&self) -> bool {
        helper_on_cpu(
            self.stored_settings().transcribe_accelerator,
            gpu_disabled_for_host(),
        )
    }

    /// The helper's load of `spec`, in its turn: on the device the settings
    /// want, and on the CPU while the helper rests on the GPU or the app
    /// still prepares it for the model there. The CPU compiles nothing, so a
    /// dictation after a download or an update has its text at once, where
    /// the GPU's first load takes a quarter of a minute and more. While the
    /// helper rests on the CPU too it is asked all the same, since nothing
    /// else would run the model.
    pub(super) fn load_in_helper(
        &self,
        model_id: &str,
        model: &ModelInfo,
        spec: &LoadSpec,
    ) -> Result<LoadedInfo, EngineError> {
        let Some(recognition) = self.host.recognition.as_ref() else {
            return Err(unavailable(model_id, Unavailable::NoHelper));
        };
        recognition
            .check(&spec.path)
            .map_err(|why| unavailable(model_id, why))?;
        let engine = recognition.engine();
        let not_on_the_gpu = if spec.cpu_only {
            None
        } else if engine.rests(false) {
            Some("failed on the GPU a moment ago and rests there")
        } else if recognition.preparation(&spec.path) == Preparation::Pending {
            Some("is still being prepared for it on the GPU")
        } else {
            None
        };
        if let Some(why) = not_on_the_gpu {
            info!("Sharplight {why}; it loads the model '{model_id}' on the CPU");
            self.sharplight.fell_back.store(true, Ordering::SeqCst);
        }
        let cpu_only = spec.cpu_only || not_on_the_gpu.is_some();
        // DanyWhere: the model this file is, also in another quantization or
        // under another name: what was measured of it holds for this file.
        let catalog_id = danywhere_core::catalog::catalog_id(model_id)
            .or_else(|| crate::speech_prepare::own_files::model_of(&spec.path));
        let request = LoadRequest {
            model: spec.path.clone(),
            cpu_only,
            // DanyWhere: a model whose own stream writes the text streams
            // here too, so its live path is warmed up with it.
            live: danywhere_core::recognition::streams_in_helper(catalog_id),
        };
        let limit = self.helper_load_limit(&request.model, request.cpu_only);
        let loaded = match engine.load(&request, limit) {
            Ok(loaded) => Ok((loaded, request)),
            Err(failed) => self.load_another_way(recognition, request, failed),
        };
        match loaded {
            Ok((loaded, request)) => {
                let info = sharplight_info(catalog_id, &spec.path, model, &loaded);
                *lock(&self.sharplight.held) = Some(Held {
                    model_id: model_id.to_string(),
                    info: info.clone(),
                    spec: spec.clone(),
                    request,
                });
                Ok(info)
            }
            Err(failed) => {
                // DanyWhere: a file it refuses, on the CPU too, isn't asked
                // of it again until the file or the helper is another one,
                // unless it was the computer's state that refused it.
                let lasts = refusal::lasts(&failed.reason);
                if failed.how == Failure::Refused && lasts {
                    recognition.file_refused(&spec.path, &failed.reason);
                }
                *lock(&self.sharplight.held) = None;
                engine.unload();
                Err(EngineError::Speech(SpeechFailed::new(
                    SpeechFailure::of(failed.how, &failed.reason, lasts),
                    format!("the model '{model_id}' wasn't loaded: {failed}"),
                )))
            }
        }
    }

    /// Lets the helper go of its model now, or, while a load or run of it is
    /// under way, once that is done (`held`: it held the model when the
    /// unload was asked for).
    pub(super) fn let_helper_go(
        &self,
        recognition: &Arc<SharplightRecognition>,
        held: bool,
    ) -> Option<thread::JoinHandle<()>> {
        let turn = match self.sharplight.turn.try_lock() {
            Ok(turn) => Some(turn),
            Err(TryLockError::Poisoned(poisoned)) => Some(poisoned.into_inner()),
            Err(TryLockError::WouldBlock) => None,
        };
        let Some(_turn) = turn else {
            let recognition = Arc::clone(recognition);
            let side = Arc::clone(&self.sharplight);
            let asked_at = side.loads.load(Ordering::SeqCst);
            return Some(thread::spawn(move || {
                let _turn = lock(&side.turn);
                // A load asked for after this unload brought its own model;
                // one that was under way has its model let go.
                if side.loads.load(Ordering::SeqCst) == asked_at {
                    *lock(&side.held) = None;
                    recognition.engine().unload();
                }
            }));
        };
        // Nothing of the helper's is under way.
        if held {
            recognition.engine().unload();
        }
        None
    }
}

/// The error of a load the helper can't even be asked for.
fn unavailable(model_id: &str, why: Unavailable) -> EngineError {
    let reason = match why {
        Unavailable::NotThisComputer => "this computer runs no speech models",
        Unavailable::NoHelper => "this installation has no speech helper",
        Unavailable::OtherFamily => "the speech helper doesn't run models of its family",
        Unavailable::FileRefused => "the speech helper refused its file before",
    };
    EngineError::Speech(SpeechFailed::new(
        why.into(),
        format!("the model '{model_id}' wasn't loaded: {reason}"),
    ))
}

/// The family of the model in `file`: the catalog's for a model of the
/// catalog's, else what the file's header names (the person's own file,
/// another quantization); empty where neither says.
fn family_of(catalog_id: Option<&str>, file: &Path) -> String {
    catalog_id
        .and_then(danywhere_core::catalog::architecture)
        .map(str::to_string)
        .or_else(|| GgufHeaderProber.probe_file(file).architecture)
        .unwrap_or_default()
}

/// What a model reads as while the helper holds it: what the models'
/// registry says of it (`model`), on what the helper loaded it (`loaded`).
///
/// As streaming only where the registry says the model streams and its own
/// stream runs in the helper too
/// (`danywhere_core::recognition::streams_in_helper`): the dictation's stream
/// then goes to the helper (`live.rs`). As taking the word lists only where the
/// helper says it passes them on and the model is one that decodes with a
/// prompt ([`WHISPER`]); as translating only where the registry says the
/// model translates and the helper says so too. The registry and the helper
/// have to agree: a helper from before it said either gets neither, and one
/// that says too much gives a model nothing the app doesn't know of it.
pub(super) fn sharplight_info(
    catalog_id: Option<&str>,
    file: &Path,
    model: &ModelInfo,
    loaded: &Loaded,
) -> LoadedInfo {
    // Its family as the architecture ([`family_of`]), and the catalog's id
    // as the variant, which only a log line shows.
    let arch = family_of(catalog_id, file);
    let supports_vocabulary = loaded.takes_vocabulary && arch == WHISPER;
    LoadedInfo {
        arch,
        variant: catalog_id.unwrap_or_default().to_string(),
        backend: format!("sharplight-{}", loaded.provider),
        device: loaded.device.clone(),
        on_gpu: loaded.provider != "cpu",
        capabilities: Capabilities {
            languages: model.supported_languages.clone(),
            supports_language_detect: model.supports_language_detection,
            supports_translate: model.supports_translation && loaded.translates,
            supports_streaming: model.supports_streaming
                && danywhere_core::recognition::streams_in_helper(catalog_id),
        },
        supports_vocabulary,
    }
}

/// What the helper is asked to do with a run of the model that reads as
/// `info`: the word lists are empty unless the model reads as taking them,
/// and translating is asked for only where it reads as doing that
/// ([`sharplight_info`]), since the run was set up from what it reads as.
pub(super) fn request_of(info: &LoadedInfo, run: &RunOptions) -> RunRequest {
    RunRequest {
        language: run.language.clone(),
        vocabulary: run.vocabulary.clone(),
        translate: matches!(run.task, Task::Translate),
        // Whisper answers audio without speech with a loop of one word now
        // and then; Sharplight decodes such a window again only when asked.
        retry_failed: info.arch == WHISPER,
        only_there: false,
    }
}

/// `info` on what the helper loaded the model on now (`loaded`): another
/// device after a failure, the same model otherwise.
pub(super) fn placed(info: &LoadedInfo, loaded: &Loaded) -> LoadedInfo {
    LoadedInfo {
        backend: format!("sharplight-{}", loaded.provider),
        device: loaded.device.clone(),
        on_gpu: loaded.provider != "cpu",
        ..info.clone()
    }
}
