use anyhow::Result;

use crate::audio_toolkit::constants;

pub const VAD_PREFILL_MS: u64 = 450;
pub const VAD_OFFLINE_HANGOVER_MS: u64 = 450;
pub const VAD_STREAMING_HANGOVER_MS: u64 = 1650;
pub const VAD_ONSET_MS: u64 = 60;

/// Convert a VAD timing duration to whole detector frames, rounding up so an
/// alternate backend never shortens Handy's onset, pre-roll, or hangover tail.
pub const fn frames_for_duration_ms(duration_ms: u64, frame_samples: usize) -> usize {
    assert!(frame_samples > 0, "VAD frame size must be non-zero");
    let numerator = duration_ms * constants::WHISPER_SAMPLE_RATE as u64;
    let denominator = frame_samples as u64 * 1000;
    numerator.div_ceil(denominator) as usize
}

pub enum VadFrame<'a> {
    /// Speech – may aggregate several frames (prefill + current + hangover)
    Speech(&'a [f32]),
    /// Non-speech (silence, noise). Down-stream code can ignore it.
    Noise,
}

impl<'a> VadFrame<'a> {
    #[inline]
    pub fn is_speech(&self) -> bool {
        matches!(self, VadFrame::Speech(_))
    }
}

pub trait VoiceActivityDetector: Send + Sync {
    /// Primary streaming API: feed one backend-sized frame, get a keep/drop decision.
    fn push_frame<'a>(&'a mut self, frame: &'a [f32]) -> Result<VadFrame<'a>>;

    /// Required number of mono 16 kHz samples per prediction.
    fn frame_samples(&self) -> usize;

    fn is_voice(&mut self, frame: &[f32]) -> Result<bool> {
        Ok(self.push_frame(frame)?.is_speech())
    }

    /// Set the post-speech hangover tail (in backend-sized frames) applied to
    /// subsequent frames. Detectors without a smoothing tail can ignore this.
    fn set_hangover_frames(&mut self, _frames: usize) {}

    /// End-of-recording diagnostic snapshot, taken after the final frame.
    /// Purely observational — implementations must not change what they emit.
    /// Detectors without smoothing state return None.
    fn tail_report(&self) -> Option<VadTailReport> {
        None
    }

    /// DanyWhere: whether the detector itself heard a voice in the last
    /// frame it was given, before smoothing: a frame kept only as pre-roll
    /// or hangover was not voiced. `None`: it can't tell (no smoothing of
    /// its own), so a kept frame counts as voiced. The spoken instruction
    /// uses it to tell a section with speech from one that only holds the
    /// hangover of the speech before the cut.
    fn last_frame_voiced(&self) -> Option<bool> {
        None
    }

    /// DanyWhere: how many frames of a fresh stream the detector hears
    /// before it can judge any (Earshot's warm-up): it calls them noise,
    /// whatever they hold, and hands them back only as the pre-roll of a
    /// voice that sets in after them.
    fn unjudged_frames(&self) -> usize {
        0
    }

    fn reset(&mut self) {}
}

/// How long-form chunking reads a detector's probabilities as speech and
/// pauses: each detector's probabilities need their own.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SegmentThresholds {
    /// A frame scored at least this is speech.
    pub speech: f32,
    /// Speech ends at a frame scored below this…
    pub pause: f32,
    /// …once frames stayed below `speech` this long.
    pub min_pause_ms: u64,
}

impl SegmentThresholds {
    /// Earshot's, measured on 208 recordings with pauses known from their
    /// clean versions, on the audio a recording keeps, as the chunker sees it
    /// (`qa/2026-12-10_2150_auftrag-earshot-statt-silero.md` in the sidecar).
    pub const EARSHOT: Self = Self {
        speech: 0.75,
        pause: 0.6,
        min_pause_ms: 200,
    };
}

/// A detector's own speech probabilities, before any threshold or smoothing:
/// what long-form chunking cuts at.
pub trait SpeechScorer: VoiceActivityDetector {
    /// One probability per frame of `frames`, which must be whole frames.
    /// Scoring carries on from the frames scored before, so a clip scored in
    /// pieces gets the same probabilities as scored in one go.
    fn score(&mut self, frames: &[f32]) -> Result<Vec<f32>>;

    /// How chunking reads these probabilities.
    fn segment_thresholds(&self) -> SegmentThresholds;
}

fn check_whole_frames(frames: &[f32], frame_samples: usize) -> Result<()> {
    if !frames.len().is_multiple_of(frame_samples) {
        anyhow::bail!(
            "expected whole {frame_samples}-sample frames, got {} samples",
            frames.len()
        );
    }
    Ok(())
}

/// End-of-recording snapshot of a smoothing detector's state. Voiced frames
/// in the withheld tail suggest — but don't prove — a final word cut off at
/// the stop; a clean report doesn't rule VAD loss out either (soft trailing
/// speech can be classified as noise).
#[derive(Debug, Clone, Copy)]
pub struct VadTailReport {
    /// Trailing frames buffered but never emitted downstream.
    pub withheld_frames: usize,
    /// How many of those withheld frames the inner VAD classified as voiced.
    pub withheld_voiced_frames: usize,
    pub in_speech: bool,
    /// Voiced frames counted toward an unconfirmed speech onset.
    pub onset_counter: usize,
    pub hangover_counter: usize,
}

mod earshot;
mod smoothed;

pub use earshot::EarshotVad;
pub use smoothed::SmoothedVad;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn duration_profiles_fit_frames_of_32_ms() {
        assert_eq!(frames_for_duration_ms(VAD_PREFILL_MS, 512), 15);
        assert_eq!(frames_for_duration_ms(VAD_OFFLINE_HANGOVER_MS, 512), 15);
        assert_eq!(frames_for_duration_ms(VAD_STREAMING_HANGOVER_MS, 512), 52);
        assert_eq!(frames_for_duration_ms(VAD_ONSET_MS, 512), 2);
    }

    #[test]
    fn duration_profiles_round_up_for_earshot_frames() {
        assert_eq!(frames_for_duration_ms(VAD_PREFILL_MS, 256), 29);
        assert_eq!(frames_for_duration_ms(VAD_OFFLINE_HANGOVER_MS, 256), 29);
        assert_eq!(frames_for_duration_ms(VAD_STREAMING_HANGOVER_MS, 256), 104);
        assert_eq!(frames_for_duration_ms(VAD_ONSET_MS, 256), 4);
    }
}
