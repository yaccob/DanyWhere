//! A recording's live decode: a stream the model decodes as audio arrives,
//! in the speech helper (`helper_stream.rs`), or long-form chunks decoded as
//! the recording goes.

use log::{debug, info};

use super::batch::{join_chunks, Joined, RunOutcome};
use super::chunked::{ChunkSetup, ChunkedDecode, PendingSetup};
use super::run_setup::RunSetup;
use super::stream::StreamFinalizeReply;
use super::TranscriptionManager;
use crate::engine_types::{EngineError, LoadedInfo};
use danywhere_core::decode_policy::{live_decode, LiveDecode};
use danywhere_core::recognition::Engine;
use danywhere_core::settings::AppSettings;
use helper_stream::HelperStream;
pub(super) use stream_file::FirstText;
#[cfg(test)]
pub(crate) use stream_file::FrameStep;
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
                "Live preview: model '{}' isn't loaded; streaming is unavailable, using batch \
                 transcription",
                danywhere_core::model_choice::for_log(model_id)
            );
            return None;
        };
        let caps = &info.capabilities;
        info!(
            "Live preview: model '{}' arch='{}' variant='{}' supports_streaming={} \
             supports_translate={} languages={:?}",
            danywhere_core::model_choice::for_log(model_id),
            info.arch,
            info.variant,
            caps.supports_streaming,
            caps.supports_translate,
            caps.languages,
        );
        let mode = live_decode(
            caps.supports_streaming,
            // DanyWhere: the dictation's profile's switch.
            settings.long_form_chunking,
        );
        LiveSession::begin(self, mode, &info, model_id, settings, heard)
    }
}

enum LiveDecoder<'a> {
    /// The model's own stream in the helper, with the run setup its result
    /// finishes with.
    Stream(HelperStream<'a>, Box<RunSetup>),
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
                let stream = HelperStream::begin(tm, info, &settings, &setup, model_id)?;
                LiveDecoder::Stream(stream, Box::new(setup))
            }
            LiveDecode::Chunked => {
                // A recording that may end with a step for this computer
                // sends no piece before its end is known.
                let may_stay = danywhere_core::step_models::an_end_stays_here(&settings);
                if may_stay && tm.holding_engine() == Some(Engine::Server) {
                    info!("One of this dictation's ends runs here; it is transcribed once it ends");
                    return None;
                }
                let stays =
                    may_stay || danywhere_core::model_choice::only_here(&settings.selected_model);
                info!(
                    "Live long-form chunking started (model '{}')",
                    danywhere_core::model_choice::for_log(model_id)
                );
                let chunks = ChunkedDecode::new(
                    tm,
                    tm.cancels.mark(),
                    ChunkSetup::Pending(Box::new(PendingSetup {
                        plan,
                        info: info.clone(),
                        settings,
                        stays,
                    })),
                    model_id,
                    tm.piece_limits(),
                );
                LiveDecoder::Chunked(Box::new(chunks.sent_while_spoken(heard && !stays)))
            }
        };
        Some(Self { decoder })
    }

    pub(super) fn feed(&mut self, pcm: Vec<f32>) {
        match &mut self.decoder {
            LiveDecoder::Stream(stream, _) => stream.feed(pcm),
            LiveDecoder::Chunked(chunks) => chunks.push(pcm),
        }
    }

    /// The live result; `None` to transcribe the recording in batch instead.
    /// `recorded_samples` is the whole recording's length.
    pub(super) fn finish(self, recorded_samples: usize) -> StreamFinalizeReply {
        match self.decoder {
            LiveDecoder::Stream(stream, setup) => {
                let model_id = stream.model_id().to_string();
                Ok(stream.finish()?.map(|text| RunOutcome {
                    setup: *setup,
                    text,
                    // The helper's stream says no language at its end.
                    model_detected_language: None,
                    model_id,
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
                server,
            } = join_chunks(transcripts);
            Ok(Some(RunOutcome {
                setup,
                text,
                model_detected_language,
                model_id,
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
