//! DanyWhere: a file through a dictation's live path, without a window or
//! a microphone (`--stream-file`): its samples go to the live decode in the
//! recorder's frames, at the pace a recording hands them out, and its end is
//! a dictation's end. For measuring a model's own stream in one engine
//! against the other.

use std::sync::atomic::Ordering;
use std::thread;
use std::time::{Duration, Instant};

use anyhow::Result;
use danywhere_core::audio_stream::LiveFrames;
use danywhere_core::recognition::Engine;
use danywhere_core::settings::AppSettings;

use super::super::TranscriptionManager;

/// The samples the recorder hands out at a time: 32 ms at 16 kHz.
pub const FRAME_SAMPLES: usize = 512;

/// The time between two of the recorder's frames.
pub const RECORDING_PACE: Duration = Duration::from_millis(32);

/// What one file streamed through the live path gave.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StreamedFile {
    /// The text, as a dictation's before post-processing.
    pub text: String,
    /// The engine whose live decode wrote the text (for a model that
    /// streams: its own stream); `None` when there was no live result and
    /// the recording was transcribed as a whole.
    pub streamed_by: Option<Engine>,
    /// From the moment the last frame was handed over to the text.
    pub after_last_frame: Duration,
}

impl TranscriptionManager {
    /// Streams `samples` (16 kHz mono) through the live path of the model
    /// loaded now, as a recording with `settings` would: in frames of
    /// [`FRAME_SAMPLES`], each handed over `pace` after the one before (a
    /// recording's is [`RECORDING_PACE`]; a test's none), the first `pace`
    /// after the start. Then ends it as a dictation's end does: the live
    /// decode's text, or a run of the whole recording where it gives none.
    /// No voice activity detection: every sample goes.
    pub fn stream_file(
        &self,
        samples: &[f32],
        settings: &AppSettings,
        pace: Duration,
    ) -> Result<StreamedFile> {
        // The live decode of a file before ends a moment after its text is
        // handed over; a new one begins only once it has.
        let free_by = Instant::now() + Duration::from_secs(2);
        while self.active_stream_worker.load(Ordering::Acquire) != 0 && Instant::now() < free_by {
            thread::sleep(Duration::from_millis(5));
        }
        self.start_stream(settings.clone());
        let router = self.stream_router();
        let began = Instant::now();
        for (index, frame) in samples.chunks(FRAME_SAMPLES).enumerate() {
            // A frame is handed over once its audio has been recorded.
            let due = began + pace.saturating_mul(index as u32 + 1);
            let now = Instant::now();
            if due > now {
                thread::sleep(due - now);
            }
            router.feed(frame);
        }
        let last_frame = Instant::now();
        let live = self.finalize_live(samples.len())?;
        let streamed_by = live.outcome.as_ref().and(self.holding_engine());
        let transcription = self.complete(last_frame, samples.to_vec(), live, settings)?;
        Ok(StreamedFile {
            text: transcription.text,
            streamed_by,
            after_last_frame: last_frame.elapsed(),
        })
    }
}
