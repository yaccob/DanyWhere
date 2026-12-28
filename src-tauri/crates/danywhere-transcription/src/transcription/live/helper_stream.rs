//! DanyWhere: the dictation's own stream in the helper `danywhere-live-host`,
//! for a model whose stream writes the text
//! (`danywhere_core::recognition::OWN_STREAM_IN_HELPER`). It shows its words,
//! confirmed and tentative, and its end (`SpeechStream::finish`) is the
//! recording's text; without one the recording is run as a whole.

use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Instant;

use danywhere_core::settings::AppSettings;
use danywhere_core::speech_engine::{SpeechStream, StreamRequest, StreamUpdate};
use log::{info, warn};

use super::super::run_setup::RunSetup;
use super::super::stream::emit_stream_text;
use super::super::text::PreviewScript;
use super::super::TranscriptionManager;
use crate::cancels::CancelMark;
use crate::engine_types::{EngineError, LoadedInfo};
use danywhere_core::helper_rescue::run_limit;

/// The text the overlay shows: what the stream confirmed, then what is
/// tentative after it.
#[derive(Default)]
struct Shown {
    confirmed: String,
    tentative: String,
}

/// One recording's stream in the helper.
pub(super) struct HelperStream<'a> {
    tm: &'a TranscriptionManager,
    model_id: String,
    stream: Box<dyn SpeechStream>,
    /// The model runs on a GPU: how long its end may take.
    on_gpu: bool,
    /// The samples fed so far.
    fed: usize,
    /// Where a cancel since its begin is read.
    mark: CancelMark,
}

impl<'a> HelperStream<'a> {
    /// Begins the stream on the model the helper holds, in the language the
    /// run setup chose; `None` when the helper begins none (no process, no
    /// model), and the recording is then transcribed as a whole.
    pub(super) fn begin(
        tm: &'a TranscriptionManager,
        info: &LoadedInfo,
        settings: &AppSettings,
        setup: &RunSetup,
        model_id: &str,
    ) -> Option<Self> {
        let recognition = tm.host.recognition.as_ref()?;
        let output_language = setup.output_language(settings, None);
        let script = PreviewScript::new(settings.chinese_script, &output_language);
        let events = Arc::clone(&tm.events);
        // For `--stream-file`: when its first text showed.
        let first_text = Arc::clone(&tm.first_live_text);
        let shown = Mutex::new(Shown::default());
        let updates = Box::new(move |update: StreamUpdate| {
            let mut shown = shown.lock().unwrap_or_else(PoisonError::into_inner);
            match update {
                StreamUpdate::Final(text) => {
                    shown.confirmed.push_str(&text);
                    shown.tentative.clear();
                }
                StreamUpdate::Partial(text) => shown.tentative = text,
            }
            let (committed, tentative) = script.convert(&shown.confirmed, &shown.tentative);
            first_text.note(&committed, &tentative);
            // A model's own stream confirms at the end.
            emit_stream_text(events.as_ref(), &committed, &tentative, false);
        });
        let request = StreamRequest {
            language: setup.run_options.language.clone(),
        };
        let mark = tm.cancels.mark();
        let named = danywhere_core::model_choice::for_log(model_id);
        let Some(stream) = recognition.engine().begin_stream(&request, updates) else {
            warn!(
                "Live preview: the helper began no stream of model '{named}'; the recording \
                 is transcribed in batch"
            );
            return None;
        };
        tm.stream_begins();
        tm.stream_active.store(true, Ordering::Release);
        info!(
            "Live streaming transcription started in the helper (model '{named}', backend \
             '{}', language {:?})",
            info.backend, request.language
        );
        Some(Self {
            tm,
            model_id: model_id.to_string(),
            stream,
            on_gpu: info.on_gpu,
            fed: 0,
            mark,
        })
    }

    pub(super) fn model_id(&self) -> &str {
        &self.model_id
    }

    pub(super) fn feed(&mut self, pcm: Vec<f32>) {
        self.fed += pcm.len();
        self.stream.feed(&pcm);
    }

    /// Ends the stream: its text, or `None` to transcribe the recording in
    /// batch. The end may take as long as a run of the whole recording
    /// would; `Err(Cancelled)` when a cancel came meanwhile.
    pub(super) fn finish(self) -> Result<Option<String>, EngineError> {
        let limit = run_limit(self.on_gpu, self.fed);
        self.tm.work_step(limit);
        let asked = Instant::now();
        let text = self.stream.finish(limit);
        if self.tm.cancels.since(self.mark) {
            return Err(EngineError::Cancelled);
        }
        let seconds = self.fed as f64 / 16_000.0;
        match text {
            Some(text) if !text.trim().is_empty() => {
                info!(
                    "Live transcription in the helper: {seconds:.2} s of audio, its text {:.0} ms \
                     after the end",
                    asked.elapsed().as_secs_f64() * 1000.0
                );
                Ok(Some(text.trim().to_string()))
            }
            // A stream can miss what a run over the whole recording finds,
            // so empty text retries in batch.
            Some(_) => {
                info!("Live transcription in the helper produced no text; retrying in batch");
                Ok(None)
            }
            None => {
                info!(
                    "Live transcription in the helper gave no text; transcribing the recording \
                     in batch"
                );
                // The recording's run needn't wait for the same hang again.
                if asked.elapsed() >= limit {
                    self.tm
                        .stream_hung("the helper took too long to end its stream");
                }
                Ok(None)
            }
        }
    }
}
