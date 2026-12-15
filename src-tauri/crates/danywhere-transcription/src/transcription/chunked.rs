//! Long-form chunked decoding, shared by a live recording and a batch clip:
//! both cut the same audio at the same pauses and decode it the same way.

use std::time::Instant;

use log::info;

use super::ahead::PieceAhead;
use super::run_setup::RunSetup;
use super::TranscriptionManager;
use crate::cancels::CancelMark;
use crate::engine_types::{Decoded, EngineError, LoadedInfo};
use crate::language_detection::Plan;
use danywhere_audio::audio_toolkit::chunking::Chunker;
use danywhere_audio::recorder::create_detector;
use danywhere_core::decode_policy::PieceLimits;
use danywhere_core::recognition::RunAhead;
use danywhere_core::settings::{AppSettings, VadBackend};

/// How a chunked decode's runs are set up: known up front (a whole clip), or
/// once the first chunk's audio can pick the language (a live recording).
pub(super) enum ChunkSetup {
    Ready(Box<RunSetup>),
    Pending(Box<PendingSetup>),
}

/// What a chunked decode's setup is resolved from.
pub(super) struct PendingSetup {
    pub plan: Plan,
    pub info: LoadedInfo,
    pub settings: AppSettings,
}

impl ChunkSetup {
    /// The setup, resolving a pending one with `audio`.
    fn resolve(&mut self, tm: &TranscriptionManager, audio: &[f32]) -> &RunSetup {
        if let Self::Pending(pending) = self {
            let setup = tm.setup_for(&pending.info, &pending.settings, &pending.plan, audio);
            *self = Self::Ready(Box::new(setup));
        }
        match self {
            Self::Ready(setup) => setup,
            Self::Pending(_) => unreachable!("resolved above"),
        }
    }
}

/// Cuts audio at pauses as it arrives and decodes each chunk once its cut is
/// certain, so a recording has only its last chunk left when it stops.
pub(super) struct ChunkedDecode<'a> {
    tm: &'a TranscriptionManager,
    /// Every chunk's run stops with one cancel.
    mark: CancelMark,
    setup: ChunkSetup,
    model_id: String,
    chunker: Chunker,
    /// DanyWhere: the piece being spoken, on its way to the server already
    /// (`ahead`).
    ahead: PieceAhead,
    transcripts: Vec<Decoded>,
    /// The first run that failed or was cancelled; nothing more is decoded
    /// after it.
    failure: Option<EngineError>,
}

impl<'a> ChunkedDecode<'a> {
    /// DanyWhere: `limits`: how long the pieces are, by the engine that holds
    /// the model (`recognition`, `TranscriptionManager::piece_limits` and
    /// `whole_limits`).
    pub(super) fn new(
        tm: &'a TranscriptionManager,
        mark: CancelMark,
        setup: ChunkSetup,
        model_id: &str,
        backend: VadBackend,
        limits: PieceLimits,
    ) -> Self {
        // The VAD is only loaded if the audio turns out long enough to cut.
        let paths = tm.host.paths.clone();
        Self {
            tm,
            mark,
            setup,
            model_id: model_id.to_string(),
            chunker: Chunker::with_limits(
                Box::new(move || create_detector(backend, &paths)),
                limits,
            ),
            ahead: PieceAhead::when(false),
            transcripts: Vec::new(),
            failure: None,
        }
    }

    /// DanyWhere: sends the piece being spoken to the server that holds the
    /// model as it is spoken, where `heard`: the server gets the recording
    /// as it is spoken anyway, for its live preview (`ahead`).
    pub(super) fn sent_while_spoken(mut self, heard: bool) -> Self {
        self.ahead = PieceAhead::when(heard);
        self
    }

    /// DanyWhere: with `chunker`'s cuts instead of the voice activity
    /// detector's, for the tests.
    #[cfg(test)]
    pub(super) fn cut_by(mut self, chunker: Chunker) -> Self {
        self.chunker = chunker;
        self
    }

    /// A whole clip's chunks, decoded in order, and the setup they ran with.
    pub(super) fn decode_clip(
        tm: &'a TranscriptionManager,
        mark: CancelMark,
        setup: ChunkSetup,
        audio: Vec<f32>,
        model_id: &str,
        backend: VadBackend,
        limits: PieceLimits,
    ) -> Result<(Vec<Decoded>, RunSetup), EngineError> {
        let mut decode = Self::new(tm, mark, setup, model_id, backend, limits);
        decode.push(audio);
        decode.finish()
    }

    /// DanyWhere: the id of the model every chunk is decoded with.
    pub(super) fn model_id(&self) -> &str {
        &self.model_id
    }

    /// Samples pushed so far.
    pub(super) fn samples(&self) -> usize {
        self.chunker.samples()
    }

    /// Chunks decoded so far.
    pub(super) fn decoded(&self) -> usize {
        self.transcripts.len()
    }

    /// Whether a failure already ended the decode; [`finish`](Self::finish)
    /// reports it.
    pub(super) fn failed(&self) -> bool {
        self.failure.is_some()
    }

    /// Adds audio, decoding each chunk it makes certain.
    pub(super) fn push(&mut self, pcm: Vec<f32>) {
        if self.failure.is_some() {
            return;
        }
        let chunks = self.chunker.push(pcm);
        if !chunks.is_empty() {
            self.ahead.cut();
            self.decode(chunks, None);
        }
        if self.failure.is_none() {
            let longest = self.chunker.longest();
            self.ahead.follow(self.tm, self.chunker.pending(), longest);
        }
    }

    /// Decodes what is left. Every chunk's transcript in order and the setup
    /// they ran with, or the run that failed or was cancelled.
    pub(super) fn finish(mut self) -> Result<(Vec<Decoded>, RunSetup), EngineError> {
        if self.failure.is_none() {
            let chunks = self.chunker.finish();
            let ahead = self.ahead.take_for(&chunks);
            self.decode(chunks, ahead);
        }
        if let Some(failure) = self.failure {
            return Err(failure);
        }
        if self.transcripts.len() > 1 {
            info!(
                "Decoded {:.1}s of audio in {} chunks",
                self.samples() as f64 / 16_000.0,
                self.transcripts.len()
            );
        }
        // No chunk at all (no audio) still needs a setup to finish with.
        self.setup.resolve(self.tm, &[]);
        let ChunkSetup::Ready(setup) = self.setup else {
            unreachable!("resolved above")
        };
        Ok((self.transcripts, *setup))
    }

    /// DanyWhere: `ahead`: the run that has the first chunk's audio already.
    fn decode(&mut self, chunks: Vec<Vec<f32>>, mut ahead: Option<Box<dyn RunAhead>>) {
        for chunk in chunks {
            if self.failure.is_some() {
                return;
            }
            // The first chunk picks the language for every chunk.
            let run_options = self.setup.resolve(self.tm, &chunk).run_options.clone();
            let samples = chunk.len();
            let audio_secs = samples as f64 / 16_000.0;
            let started = Instant::now();
            match self.tm.run_batch_ahead(
                self.mark,
                chunk,
                ahead.take(),
                &run_options,
                &self.model_id,
            ) {
                Ok(transcript) => {
                    self.transcripts.push(transcript);
                    // Real-time factor: audio seconds decoded per second of
                    // wall clock. Floored so a near-instant decode reports a
                    // large factor instead of infinity.
                    let elapsed_secs = started.elapsed().as_secs_f64().max(1e-6);
                    // DanyWhere: with the piece's exact length, which a
                    // measurement cuts the same pieces by.
                    info!(
                        "Decoded long-form chunk {} ({:.1}s of audio, {} samples) in {:.2}s \
                         ({:.0}x real time)",
                        self.transcripts.len(),
                        audio_secs,
                        samples,
                        elapsed_secs,
                        audio_secs / elapsed_secs
                    );
                }
                Err(e) => {
                    info!("Chunk decoding stopped: {}", e);
                    self.failure = Some(e);
                }
            }
        }
    }
}
