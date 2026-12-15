//! How audio is decoded: the one place the model's traits and the settings
//! choose between streaming, long-form chunking and a single run; and how a
//! recording's frames are filtered (`VadPolicy`). Values and decisions of the
//! core; the engine (`managers::transcription`) and the recorder
//! (`audio_toolkit`) carry them out.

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
    /// Cut at pauses into chunks ([`piece_limits`]), each decoded in turn.
    Chunked,
    /// One run; past nine minutes, which is all the speech helper takes in
    /// one, as few pieces as that allows
    /// ([`PieceLimits::SHARPLIGHT_LONGEST`]).
    Whole,
}

/// How a model that streams its own text (`streams`), or one that doesn't,
/// decodes a running recording. Streaming wins: a streaming model handles
/// long audio itself. Otherwise long audio is cut, as far as
/// `long_form_chunking` says.
pub fn live_decode(streams: bool, long_form_chunking: bool) -> LiveDecode {
    if streams {
        LiveDecode::Stream
    } else if long_form_chunking {
        LiveDecode::Chunked
    } else {
        LiveDecode::None
    }
}

/// As live, except that a streaming model takes a whole clip in one run, as
/// it did before long-form chunking existed.
pub fn batch_decode(streams: bool, long_form_chunking: bool) -> BatchDecode {
    if long_form_chunking && !streams {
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
    /// Sharplight's: it cuts any audio above 30.0 s itself (480 000 samples
    /// for Canary, 3000 frames for Parakeet) and joins what its pieces say;
    /// for Canary by their text, which loses words at a seam. A piece it
    /// gets whole never goes through that. The target keeps its share of the
    /// limit, three quarters.
    pub const SHARPLIGHT: Self = Self {
        target_seconds: 22.5,
        max_seconds: 30,
    };

    /// As long as the speech helper takes in one frame (nine minutes), in
    /// the helper as on a server: what a server fails, this computer's
    /// helper runs. The target keeps its share of the limit, three quarters.
    pub const SHARPLIGHT_LONGEST: Self = Self {
        target_seconds: 405.0,
        max_seconds: 540,
    };

    /// Whisper's in Sharplight: as long as the speech helper takes
    /// ([`Self::SHARPLIGHT_LONGEST`]), so that a recording up to that length
    /// reaches Sharplight whole and Sharplight lays Whisper's windows of 30 s
    /// itself.
    /// In DanyWhere's pieces of 30 s at most Whisper left out a passage
    /// before the start of a piece's text, 42 words of a piece of 21 s, with
    /// every Sharplight state measured up to engine main of 2026-12-14
    /// (`whisper-text-loss` in the sidecar's watchlist).
    pub const SHARPLIGHT_WHISPER: Self = Self::SHARPLIGHT_LONGEST;

    /// The longest piece, in samples of 16 kHz audio.
    pub fn max_samples(self) -> usize {
        self.max_seconds * 16_000
    }
}

/// The kind of model whose pieces are asked for: Whisper decodes a long
/// recording in Sharplight in windows of its own, every other model in
/// DanyWhere's pieces.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PieceModel {
    Whisper,
    Other,
}

impl PieceModel {
    /// By the architecture a loaded model reports (`whisper` for Whisper).
    pub fn of_arch(arch: &str) -> Self {
        if arch == "whisper" {
            Self::Whisper
        } else {
            Self::Other
        }
    }
}

/// The pieces for the kind of model that holds the dictation: the same on
/// this computer and on a server, which runs its pieces with Sharplight too.
pub fn piece_limits(model: PieceModel) -> PieceLimits {
    match model {
        PieceModel::Whisper => PieceLimits::SHARPLIGHT_WHISPER,
        PieceModel::Other => PieceLimits::SHARPLIGHT,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_streaming_model_streams_and_every_other_is_cut_as_the_setting_says() {
        for chunking in [true, false] {
            assert_eq!(live_decode(true, chunking), LiveDecode::Stream);
            assert_eq!(batch_decode(true, chunking), BatchDecode::Whole);
        }
        assert_eq!(live_decode(false, true), LiveDecode::Chunked);
        assert_eq!(batch_decode(false, true), BatchDecode::Chunked);
        assert_eq!(live_decode(false, false), LiveDecode::None);
        assert_eq!(batch_decode(false, false), BatchDecode::Whole);
    }

    #[test]
    fn no_piece_is_longer_than_the_helper_takes_in_one_frame() {
        // Its frame holds less than ten minutes; a server's piece must fit
        // it too, since this computer runs what the server fails.
        for limits in [
            PieceLimits::SHARPLIGHT_LONGEST,
            piece_limits(PieceModel::Whisper),
            piece_limits(PieceModel::Other),
        ] {
            assert!(limits.max_samples() <= 16_000 * 60 * 9, "{limits:?}");
            assert!(limits.target_seconds < limits.max_seconds as f64);
        }
    }

    #[test]
    fn sharplight_gets_no_piece_it_would_cut_itself() {
        // Sharplight takes 480 000 samples whole and cuts one more.
        let limits = piece_limits(PieceModel::Other);
        assert!(limits.max_samples() <= 480_000, "{limits:?}");
    }

    #[test]
    fn whisper_gets_a_recording_of_up_to_nine_minutes_whole() {
        let limits = piece_limits(PieceModel::Whisper);
        assert_eq!(limits, PieceLimits::SHARPLIGHT_WHISPER);
        assert_eq!(limits.max_samples(), 16_000 * 60 * 9);
    }

    #[test]
    fn only_whisper_reads_as_whisper() {
        assert_eq!(PieceModel::of_arch("whisper"), PieceModel::Whisper);
        for arch in ["parakeet", "canary", "nemotron", "", "Whisper"] {
            assert_eq!(PieceModel::of_arch(arch), PieceModel::Other, "{arch}");
        }
    }
}
