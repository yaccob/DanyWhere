//! A recording's live decode: a stream the model decodes as audio arrives,
//! or long-form chunks decoded as the recording goes. DanyWhere: the stream
//! runs in the worker, or in the helper where the helper holds the model
//! (`helper_stream.rs`).

use log::{debug, info};

use super::batch::{join_chunks, Joined, RunOutcome};
use super::chunked::{ChunkSetup, ChunkedDecode, PendingSetup};
use super::run_setup::RunSetup;
use super::stream::StreamFinalizeReply;
use super::worker::StreamSession;
use super::TranscriptionManager;
use crate::engine_supervisor::{EngineError, LoadedInfo};
use danywhere_core::decode_policy::{live_decode, LiveDecode};
use danywhere_core::recognition::Engine;
use danywhere_core::settings::AppSettings;
use helper_stream::HelperStream;
pub(super) use stream_file::FirstText;
pub use stream_file::{StreamedFile, FRAME_SAMPLES, RECORDING_PACE};

// DanyWhere: the own stream of a model the helper holds
// (`danywhere_core::recognition::OWN_STREAM_IN_HELPER`).
mod helper_stream;
// DanyWhere: a file through the live path without a window (`--stream-file`).
mod stream_file;

/// One recording's live decode.
pub(super) struct LiveSession<'a> {
    decoder: LiveDecoder<'a>,
}

impl TranscriptionManager {
    /// Begins the live decode the model loaded now calls for, with the
    /// dictation's `settings`; `None` when no model is loaded, the model has
    /// nothing to decode while the recording runs, or its decode couldn't
    /// begin. (The stream worker's steps, moved here unchanged when a
    /// preview engine of its own came to run beside them.) DanyWhere:
    /// `heard`: a server shows the recording's preview and gets its samples
    /// as they come, so the piece being spoken may go there too (`ahead`).
    pub(super) fn begin_live_decode(
        &self,
        model_id: &str,
        settings: AppSettings,
        heard: bool,
    ) -> Option<LiveSession<'_>> {
        // The loaded model (not the ModelManager copy) is the source of truth
        // for run-path capabilities.
        let Some(info) = self.loaded_info() else {
            info!(
                "Live preview: model '{}' is not a loaded transcribe-cpp model; \
                 streaming is unavailable, using batch transcription",
                model_id
            );
            return None;
        };
        let caps = &info.capabilities;
        info!(
            "Live preview: model '{}' arch='{}' variant='{}' supports_streaming={} \
             supports_translate={} languages={:?}",
            model_id,
            info.arch,
            info.variant,
            caps.supports_streaming,
            caps.supports_translate,
            caps.languages,
        );
        let mode = live_decode(
            super::policy::traits_of(&info),
            // DanyWhere: the dictation's profile's switch.
            settings.long_form_chunking,
        );
        LiveSession::begin(self, mode, &info, model_id, settings, heard)
    }
}

enum LiveDecoder<'a> {
    /// With the run setup its result finishes with.
    Stream(StreamSession<'a>, Box<RunSetup>),
    /// DanyWhere: the model's own stream in the helper, which holds the
    /// model; with the run setup its result finishes with.
    Helper(HelperStream<'a>, Box<RunSetup>),
    /// Its setup is resolved by its first chunk.
    Chunked(Box<ChunkedDecode<'a>>),
}

impl<'a> LiveSession<'a> {
    /// Begins the live decode `mode` picks on the loaded model. `None` when
    /// there is none or it couldn't begin: the recording is then transcribed
    /// in batch when it stops.
    pub(super) fn begin(
        tm: &'a TranscriptionManager,
        mode: LiveDecode,
        info: &LoadedInfo,
        model_id: &str,
        settings: AppSettings,
        heard: bool,
    ) -> Option<Self> {
        if mode == LiveDecode::None {
            return None;
        }
        // The same run setup as the batch path: task + language gated
        // against what the model actually advertises.
        // DanyWhere: with the dictation's settings, its profile's values
        // over the stored ones (`TranscriptionManager::start_stream`).
        let plan = tm.language_plan(&settings, model_id, info);
        let decoder = match mode {
            LiveDecode::None => unreachable!("returned above"),
            LiveDecode::Stream => {
                // A stream's language is fixed before any audio, so it can't
                // be detected; a detect plan falls back.
                let setup = tm.setup_for(info, &settings, &plan, &[]);
                // DanyWhere: the helper streams a model it holds itself.
                if tm.holding_engine() == Some(Engine::Sharplight) {
                    let stream = HelperStream::begin(tm, info, &settings, &setup, model_id)?;
                    LiveDecoder::Helper(stream, Box::new(setup))
                } else {
                    let stream = StreamSession::begin(tm, info, &settings, &setup, model_id)?;
                    LiveDecoder::Stream(stream, Box::new(setup))
                }
            }
            LiveDecode::Chunked => {
                info!("Live long-form chunking started (model '{}')", model_id);
                let backend = settings.vad_backend;
                let chunks = ChunkedDecode::new(
                    tm,
                    tm.engine.cancel_mark(),
                    ChunkSetup::Pending(Box::new(PendingSetup {
                        plan,
                        info: info.clone(),
                        settings,
                    })),
                    model_id,
                    backend,
                    tm.piece_limits(),
                );
                LiveDecoder::Chunked(Box::new(chunks.sent_while_spoken(heard)))
            }
        };
        Some(Self { decoder })
    }

    pub(super) fn feed(&mut self, pcm: Vec<f32>) {
        match &mut self.decoder {
            LiveDecoder::Stream(stream, _) => stream.feed(pcm),
            LiveDecoder::Helper(stream, _) => stream.feed(pcm),
            LiveDecoder::Chunked(chunks) => chunks.push(pcm),
        }
    }

    /// The live result; `None` to transcribe the recording in batch instead.
    /// `recorded_samples` is the whole recording's length.
    pub(super) fn finish(self, recorded_samples: usize) -> StreamFinalizeReply {
        match self.decoder {
            LiveDecoder::Stream(stream, setup) => {
                let model_id = stream.model_id.clone();
                Ok(stream
                    .finish()?
                    .map(|(text, model_detected_language)| RunOutcome {
                        setup: *setup,
                        text,
                        model_detected_language,
                        model_id,
                        // A stream that stops early fails its finalize, and
                        // the recording is transcribed in batch.
                        cut_short: None,
                        // DanyWhere: the worker's own stream; who says why
                        // this computer wrote it is `complete_with`.
                        server: None,
                    }))
            }
            LiveDecoder::Helper(stream, setup) => {
                let model_id = stream.model_id().to_string();
                Ok(stream.finish()?.map(|text| RunOutcome {
                    setup: *setup,
                    text,
                    // The helper's stream says no language at its end.
                    model_detected_language: None,
                    model_id,
                    cut_short: None,
                    server: None,
                }))
            }
            LiveDecoder::Chunked(chunks) => finish_chunks(*chunks, recorded_samples),
        }
    }
}

fn finish_chunks(
    chunks: ChunkedDecode<'_>,
    recorded_samples: usize,
) -> Result<Option<RunOutcome>, EngineError> {
    // A failure stops the decode short of the recording; report the failure.
    if chunks.samples() != recorded_samples && !chunks.failed() {
        debug!(
            "Live chunks saw {} of the recording's {} samples; transcribing it in batch",
            chunks.samples(),
            recorded_samples
        );
        return Ok(None);
    }
    let while_recording = chunks.decoded();
    let model_id = chunks.model_id().to_string();
    match chunks.finish() {
        Ok((transcripts, setup)) => {
            if while_recording > 0 {
                info!(
                    "{} of {} chunks were decoded while recording",
                    while_recording,
                    transcripts.len()
                );
            }
            let Joined {
                text,
                model_detected_language,
                cut_short,
                server,
            } = join_chunks(transcripts);
            Ok(Some(RunOutcome {
                setup,
                text,
                model_detected_language,
                model_id,
                cut_short,
                server,
            }))
        }
        Err(EngineError::Cancelled) => Err(EngineError::Cancelled),
        Err(e) => {
            info!("Live chunks failed ({}); transcribing in batch", e);
            Ok(None)
        }
    }
}
