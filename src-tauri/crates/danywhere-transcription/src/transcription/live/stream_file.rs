//! DanyWhere: a file through a dictation's live path, without a window or
//! a microphone (`--stream-file`): its samples go to the live decode in the
//! recorder's frames, at the pace a recording hands them out, and its end is
//! a dictation's end. For measuring a model's own stream: its text, the time to it after the last frame, and
//! how much of the file had gone when the stream first showed text
//! ([`FirstText`]).

use std::sync::atomic::Ordering;
use std::sync::{Mutex, MutexGuard, PoisonError};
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

/// The rate of the samples a file is streamed with.
const SAMPLE_RATE: u64 = 16_000;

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
    /// How much of the file's audio had been handed over when the model's
    /// own stream first showed text; `None` when it showed none. A frame
    /// counts from the moment its hand-over begins: the stream may have it,
    /// and show text of it, before the hand-over returns.
    pub first_text_after_audio: Option<Duration>,
}

/// When the model's own stream first showed text in the live preview, for
/// a file streamed through the live path ([`TranscriptionManager::stream_file`]).
/// Only while a file streams ([`Self::arm`]); a dictation's stream notes
/// nothing.
#[derive(Debug, Default)]
pub struct FirstText(Mutex<Watch>);

#[derive(Debug, Default)]
enum Watch {
    /// No file streams.
    #[default]
    Off,
    /// A file streams; the moment its stream first showed text, once it has.
    On(Option<Instant>),
}

impl FirstText {
    fn watch(&self) -> MutexGuard<'_, Watch> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A file begins to stream: its first text is looked for.
    pub fn arm(&self) {
        *self.watch() = Watch::On(None);
    }

    /// The live preview shows `committed` and `tentative` of the model's own
    /// stream: the first of them that isn't blank is noted, with now.
    pub fn note(&self, committed: &str, tentative: &str) {
        if committed.trim().is_empty() && tentative.trim().is_empty() {
            return;
        }
        if let Watch::On(first @ None) = &mut *self.watch() {
            *first = Some(Instant::now());
        }
    }

    /// When the stream first showed text since [`Self::arm`]; looks for
    /// nothing more until the next file.
    pub fn take(&self) -> Option<Instant> {
        match std::mem::take(&mut *self.watch()) {
            Watch::On(first) => first,
            Watch::Off => None,
        }
    }
}

/// Where a file's streaming stands at one of its frames, by the frame's
/// index ([`TranscriptionManager::stream_file_stepped`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FrameStep {
    /// The frame is about to be handed over.
    Due(usize),
    /// The frame has been handed over, and the next one isn't due yet.
    Handed(usize),
}

/// The audio in `samples` samples at 16 kHz.
fn audio_of(samples: usize) -> Duration {
    Duration::from_micros(samples as u64 * 1_000_000 / SAMPLE_RATE)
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
        let mut began = None;
        self.stream_file_stepped(samples, settings, |step| {
            if let FrameStep::Due(index) = step {
                // A frame is handed over once its audio has been recorded.
                let began = *began.get_or_insert_with(Instant::now);
                let due = began + pace.saturating_mul(index as u32 + 1);
                let now = Instant::now();
                if due > now {
                    thread::sleep(due - now);
                }
            }
        })
    }

    /// [`Self::stream_file`], with `step` told of each frame before and
    /// after its hand-over, on the streaming thread: it paces the frames,
    /// and a test hands them over one by one.
    pub(crate) fn stream_file_stepped(
        &self,
        samples: &[f32],
        settings: &AppSettings,
        mut step: impl FnMut(FrameStep),
    ) -> Result<StreamedFile> {
        // The live decode of a file before ends a moment after its text is
        // handed over; a new one begins only once it has.
        let free_by = Instant::now() + Duration::from_secs(2);
        while self.active_stream_worker.load(Ordering::Acquire) != 0 && Instant::now() < free_by {
            thread::sleep(Duration::from_millis(5));
        }
        self.first_live_text.arm();
        self.start_stream(settings.clone());
        let router = self.stream_router();
        // When each frame's hand-over began, with the samples handed over
        // by its end.
        let mut handed = Vec::with_capacity(samples.len() / FRAME_SAMPLES + 1);
        let mut sent = 0;
        for (index, frame) in samples.chunks(FRAME_SAMPLES).enumerate() {
            step(FrameStep::Due(index));
            // Noted before the hand-over: the stream's worker may pass the
            // frame on, and the stream show text of it, before `feed`
            // returns.
            sent += frame.len();
            handed.push((Instant::now(), sent));
            router.feed(frame);
            step(FrameStep::Handed(index));
        }
        let last_frame = Instant::now();
        let live = self.finalize_live(samples.len())?;
        let streamed_by = live.outcome.as_ref().and(self.holding_engine());
        let transcription = self.complete(last_frame, samples.to_vec(), live, settings)?;
        let after_last_frame = last_frame.elapsed();
        let first_text_after_audio = self.first_live_text.take().map(|shown| {
            let before = handed
                .iter()
                .take_while(|(at, _)| *at <= shown)
                .last()
                .map_or(0, |(_, sent)| *sent);
            audio_of(before)
        });
        Ok(StreamedFile {
            text: transcription.text,
            streamed_by,
            after_last_frame,
            first_text_after_audio,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_text_is_the_first_that_isnt_blank_while_a_file_streams() {
        let first = FirstText::default();
        first.arm();
        first.note("", "");
        first.note("  ", " ");
        assert_eq!(first.take(), None, "blank text is no text");

        first.arm();
        let before = Instant::now();
        first.note("", " Heute");
        let after = Instant::now();
        first.note("Heute", " prüfen");
        let shown = first.take().expect("the first text was noted");
        assert!(before <= shown && shown <= after, "the first one counts");
        assert_eq!(first.take(), None, "taken once");
    }

    #[test]
    fn a_dictations_stream_notes_nothing() {
        let first = FirstText::default();
        first.note("Heute", "");
        assert_eq!(first.take(), None);
        // Nor after a file has been taken.
        first.arm();
        assert_eq!(first.take(), None);
        first.note("Heute", "");
        assert_eq!(first.take(), None);
    }

    #[test]
    fn audio_is_counted_at_sixteen_kilohertz() {
        assert_eq!(audio_of(0), Duration::ZERO);
        assert_eq!(audio_of(FRAME_SAMPLES), RECORDING_PACE);
        assert_eq!(audio_of(16_000), Duration::from_secs(1));
    }
}
