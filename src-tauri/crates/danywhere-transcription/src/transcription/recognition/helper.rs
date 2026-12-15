//! The speech helper on Sharplight as the engine that holds the dictation's
//! model: its loads with their limit, letting it go, and what a model reads
//! as while the helper holds it. The rules are told in `recognition`.

use std::path::Path;
use std::sync::atomic::Ordering;
use std::sync::{Arc, TryLockError};
use std::thread;
use std::time::Duration;

use log::{info, warn};

use super::{lock, Held, LOAD_LIMIT};
use crate::engine_supervisor::{EngineError, LoadSpec, LoadedInfo};
use crate::engine_types::{Accelerator, Capabilities, RunOptions, Task};
use crate::model_capabilities::{CapabilityProber, GgufHeaderProber};
use crate::transcription::acceleration::{transcribe_gpu_disabled_for_host, worker_load_target};
use crate::transcription::TranscriptionManager;
use danywhere_core::helper_rescue::Failure;
use danywhere_core::model_spec::ModelInfo;
use danywhere_core::recognition::{
    Engine, LoadRequest, Loaded, RunRequest, SharplightRecognition, Switches, Wish,
};

/// How long the helper may take to load a model the settings hand it: the
/// rule admits a model only once the helper is prepared for it, so this load
/// compiles nothing. A helper that hangs keeps a dictation waiting this long
/// and no longer before the model is loaded another way (`rescue`), each try
/// given the same, and a run that has to start the helper again gives the
/// model the same (`speech_host::whole`).
///
/// Measured on an M1 Pro: a prepared model loads in 0.4 s (Parakeet Ultra)
/// to 2.8 s (Whisper Large v3 Turbo, the computer busy), one the helper
/// isn't prepared for in 8 to 10 s. The limit is seven times the longest of
/// the first and twice the longest of the second, so that a load which has
/// to compile once more still counts as one that worked. No shorter: on an
/// older PC's CPU Whisper Large v3 Turbo took 10 s to load (2026-12-15), and
/// a load that misses the limit makes the helper rest on that device.
pub(super) const PREPARED_LOAD_LIMIT: Duration = Duration::from_secs(20);

/// The longest piece the helper is asked to run: nine minutes of 16 kHz
/// audio. It ends its process on a frame of ten minutes or more, header
/// included, so a longer piece would go to the worker without asking. No
/// recording comes as one: whatever the engine that holds the model takes no
/// more of is cut ([`TranscriptionManager::whole_limits`]).
pub(super) const MAX_RUN_SAMPLES: usize = 16_000 * 60 * 9;

/// The catalog's family of the models Sharplight decodes with a prompt (the
/// word lists) and, as whisper.cpp does out of the box, with a second try
/// at what looks failed.
const WHISPER: &str = "whisper";

impl TranscriptionManager {
    /// How long the helper may take to load the file `model`: one it is
    /// prepared for, or one nothing says so of, whose load may compile
    /// first: a run names the helper for it (`--engine`), or only Sharplight
    /// reads it (`danywhere_core::recognition::FileFamily::worker_runs`).
    pub(super) fn helper_load_limit(&self, model: &Path) -> Duration {
        let named = lock(&self.sharplight.forced).is_some();
        let prepared = || {
            let recognition = self.host.recognition.as_ref();
            recognition.is_some_and(|recognition| recognition.prepared(model))
        };
        if !named && prepared() {
            PREPARED_LOAD_LIMIT
        } else {
            LOAD_LIMIT
        }
    }

    /// Whether the settings have the helper run on the CPU
    /// (`speech_devices::helper_on_cpu`).
    pub(super) fn helper_on_cpu(&self) -> bool {
        worker_load_target(
            &self.stored_settings(),
            None,
            transcribe_gpu_disabled_for_host(),
        )
        .0 == Accelerator::Cpu
    }

    /// The helper's part of a load, in its turn: `Ok(None)` when the rule
    /// leaves the model with the worker, or when the helper didn't load it in
    /// any way and the worker is to; `Err` when there is no worker to.
    ///
    /// While the helper rests on the GPU the model goes to the CPU, and
    /// while it rests there too, to the worker.
    pub(super) fn load_in_sharplight(
        &self,
        model_id: &str,
        model: &ModelInfo,
        spec: &LoadSpec,
        pinned: bool,
    ) -> Result<Option<LoadedInfo>, EngineError> {
        let Some(recognition) = self.host.recognition.as_ref() else {
            return Ok(None);
        };
        let wish = match *lock(&self.sharplight.forced) {
            Some(engine) => Wish::Forced(engine),
            None => Wish::Settings(Switches::stored(&self.stored_settings())),
        };
        let limit = self.helper_load_limit(&spec.path);
        let engine = recognition.engine();
        let catalog_id = danywhere_core::catalog::catalog_id(model_id);
        let rests = recognition.only_rests(wish, catalog_id, &spec.path, pinned);
        if !rests
            && recognition.engine_for(wish, catalog_id, &spec.path, pinned) != Engine::Sharplight
        {
            return Ok(None);
        }
        let wanted_on_cpu = spec.backend == Accelerator::Cpu;
        let cpu_only = wanted_on_cpu || engine.rests(false);
        if cpu_only && engine.rests(true) && self.worker_takes_over(&spec.path) {
            info!(
                "Sharplight failed on this computer a moment ago and rests; the transcription \
                 worker loads the model '{model_id}'"
            );
            self.sharplight.fell_back.store(true, Ordering::SeqCst);
            return Ok(None);
        }
        if cpu_only && !wanted_on_cpu {
            info!(
                "Sharplight failed on the GPU a moment ago and rests there; it loads the model \
                 '{model_id}' on the CPU"
            );
            self.sharplight.fell_back.store(true, Ordering::SeqCst);
        }
        // DanyWhere: the model this file is, also in another quantization or
        // under another name: what was measured of it holds for this file.
        let catalog_id =
            catalog_id.or_else(|| crate::speech_prepare::own_files::model_of(&spec.path));
        // Only one engine holds a model: the worker's has gone before the
        // helper loads.
        self.worker.unload().wait();
        let request = LoadRequest {
            model: spec.path.clone(),
            cpu_only,
            // DanyWhere: a model whose own stream writes the text streams
            // here too, so its live path is warmed up with it.
            live: danywhere_core::recognition::streams_in_helper(catalog_id),
        };
        let loaded = match engine.load(&request, limit) {
            Ok(loaded) => Ok((loaded, request)),
            Err(failed) => self.load_another_way(recognition, request, failed, limit),
        };
        // DanyWhere: a file it refuses, on the CPU too, isn't asked of it
        // again until the file or the helper is another one.
        if let Err(failed) = &loaded {
            if failed.how == Failure::Refused {
                recognition.file_refused(&spec.path, &failed.reason);
            }
        }
        match loaded {
            Ok((loaded, request)) => {
                let info = sharplight_info(catalog_id, &spec.path, model, &loaded);
                *lock(&self.sharplight.held) = Some(Held {
                    info: info.clone(),
                    spec: spec.clone(),
                    request,
                });
                Ok(Some(info))
            }
            Err(failed) if self.worker_takes_over(&spec.path) => {
                warn!(
                    "Sharplight didn't load the model '{model_id}' ({failed}); \
                     the transcription worker loads it"
                );
                // A file the helper can't load is no case for waiting.
                if failed.how != Failure::Refused {
                    self.sharplight.fell_back.store(true, Ordering::SeqCst);
                }
                Ok(None)
            }
            Err(failed) => {
                *lock(&self.sharplight.held) = None;
                engine.unload();
                Err(EngineError::Failed(format!(
                    "the model '{model_id}' wasn't loaded: {failed}"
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

/// The family of the model in `file`, as the worker reports it for a loaded
/// one: the catalog's for a model of the catalog's, else what the file's
/// header names (the person's own file, another quantization); empty where
/// neither says.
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
/// then goes to the helper (`live.rs`); any other stream would go to the
/// worker, which holds nothing. As taking the word lists only where the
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
    // as the variant. The worker reads the variant from the file and may
    // name it otherwise (Parakeet Ultra: `tdt-0.6b-ultra`); only a log line
    // shows it.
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
        supports_initial_prompt: false,
        // Long audio is cut at pauses into pieces the helper takes whole.
        supports_long_form: false,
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
        // and then; whisper.cpp decodes such a window again out of the box,
        // Sharplight only when asked.
        retry_failed: info.arch == WHISPER,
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
