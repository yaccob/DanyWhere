//! How audio is decoded: the one place the model's traits and the settings
//! choose between streaming, long-form chunking and a single run; and how a
//! recording's frames are filtered (`VadPolicy`). Values and decisions of the
//! core; the engine (`managers::transcription`) and the recorder
//! (`audio_toolkit`) carry them out.

use crate::recognition::Engine;

/// How 16 kHz mono frames should be filtered for one recording session.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VadPolicy {
    /// Bypass VAD and forward every frame.
    Disabled,
    /// Current offline-tuned VAD profile.
    Offline,
    /// VAD profile with a longer post-speech tail for streaming-capable models.
    Streaming,
}

/// What a model can do that decides how its audio is decoded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ModelTraits {
    /// Decodes audio incrementally as it is recorded.
    pub streaming: bool,
    /// Keeps its accuracy on audio longer than its native window in one run
    /// (whisper today).
    pub long_form: bool,
}

/// How a recording is decoded while it is still going.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LiveDecode {
    /// The model decodes the audio as it arrives.
    Stream,
    /// Long audio is cut at pauses and each chunk decoded once its cut is
    /// certain.
    Chunked,
    /// Nothing until the recording stops; then it is decoded in batch.
    None,
}

/// How a whole clip is decoded: a recording without a live result, a
/// re-transcribed history entry, or a file from the CLI.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BatchDecode {
    /// Cut at pauses into chunks of about 30 s, each decoded in turn; a clip
    /// of 40 s or less is one chunk.
    Chunked,
    /// One run.
    Whole,
}

/// Streaming wins: a streaming model handles long audio itself. Otherwise
/// long audio is chunked unless the model keeps its accuracy on it.
pub fn live_decode(model: ModelTraits, long_form_chunking: bool) -> LiveDecode {
    if model.streaming {
        LiveDecode::Stream
    } else if long_form_chunking && !model.long_form {
        LiveDecode::Chunked
    } else {
        LiveDecode::None
    }
}

/// As live, except that a streaming model takes a whole clip in one run, as
/// it did before long-form chunking existed.
pub fn batch_decode(model: ModelTraits, long_form_chunking: bool) -> BatchDecode {
    if long_form_chunking && !model.long_form && !model.streaming {
        BatchDecode::Chunked
    } else {
        BatchDecode::Whole
    }
}

/// How long the pieces of a long recording are: audio longer than
/// `max_seconds` is cut at pauses, each cut as near `target_seconds` after the
/// last one as a pause allows and never later than `max_seconds`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PieceLimits {
    pub target_seconds: f64,
    pub max_seconds: usize,
}

impl PieceLimits {
    /// The transcription worker's: most models keep their accuracy for 30 to
    /// 40 s of audio in one run.
    pub const WORKER: Self = Self {
        target_seconds: 30.0,
        max_seconds: 40,
    };

    /// Sharplight's: it cuts any audio above 30.0 s itself (480 000 samples
    /// for Canary, 3000 frames for Parakeet) and joins what its pieces say;
    /// for Canary by their text, which loses words at a seam. A piece it
    /// gets whole never goes through that. The target keeps its share of the
    /// limit, three quarters.
    pub const SHARPLIGHT: Self = Self {
        target_seconds: 22.5,
        max_seconds: 30,
    };

    /// The longest piece, in samples of 16 kHz audio.
    pub fn max_samples(self) -> usize {
        self.max_seconds * 16_000
    }
}

/// The pieces for the engine that holds the model
/// ([`crate::recognition::Engine`]).
pub fn piece_limits(engine: Engine) -> PieceLimits {
    match engine {
        Engine::Worker => PieceLimits::WORKER,
        Engine::Sharplight => PieceLimits::SHARPLIGHT,
        // A server runs its pieces with Sharplight.
        Engine::Server => PieceLimits::SHARPLIGHT,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_workers_pieces_are_what_they_always_were() {
        assert_eq!(
            piece_limits(Engine::Worker),
            PieceLimits {
                target_seconds: 30.0,
                max_seconds: 40
            }
        );
    }

    #[test]
    fn sharplight_gets_no_piece_it_would_cut_itself() {
        // Sharplight takes 480 000 samples whole and cuts one more.
        let limits = piece_limits(Engine::Sharplight);
        assert!(limits.max_samples() <= 480_000, "{limits:?}");
        assert!(limits.target_seconds < limits.max_seconds as f64);
    }

    #[test]
    fn a_servers_pieces_are_sharplights_which_runs_them_there() {
        assert_eq!(piece_limits(Engine::Server), PieceLimits::SHARPLIGHT);
    }
}
