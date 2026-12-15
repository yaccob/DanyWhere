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
    /// One run; where the engine takes no more in one, as few pieces as it
    /// allows ([`whole_limits`]).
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
    /// (`whisper-text-loss` in the sidecar's watchlist); the worker has
    /// always given Whisper the whole recording.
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

/// The pieces for the engine that holds the model
/// ([`crate::recognition::Engine`]) and the kind of model it is.
pub fn piece_limits(engine: Engine, model: PieceModel) -> PieceLimits {
    match (engine, model) {
        (Engine::Worker, _) => PieceLimits::WORKER,
        // A server runs its pieces with Sharplight.
        (Engine::Sharplight | Engine::Server, PieceModel::Whisper) => {
            PieceLimits::SHARPLIGHT_WHISPER
        }
        (Engine::Sharplight | Engine::Server, PieceModel::Other) => PieceLimits::SHARPLIGHT,
    }
}

/// How a recording that isn't to be cut ([`BatchDecode::Whole`]) is cut all
/// the same because `engine` takes no more in one run; `None`: it takes a
/// recording of any length whole.
///
/// Sharplight's are as long as the helper takes: a recording up to nine
/// minutes stays whole, a longer one is cut at pauses into as few pieces as
/// that allows and stays with the engine that holds the model. Before, the
/// worker loaded the model for it, and without transcribe.cpp nothing would.
pub fn whole_limits(engine: Engine) -> Option<PieceLimits> {
    match engine {
        Engine::Worker => None,
        Engine::Sharplight | Engine::Server => Some(PieceLimits::SHARPLIGHT_LONGEST),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_uncut_recording_is_cut_only_where_the_engine_takes_no_more() {
        // The worker takes any length in one run.
        assert_eq!(whole_limits(Engine::Worker), None);
        // The helper's frame holds less than ten minutes; a server's piece
        // must fit it too, since this computer runs what the server fails.
        for engine in [Engine::Sharplight, Engine::Server] {
            let limits = whole_limits(engine).expect("a limit");
            assert_eq!(limits.max_samples(), 16_000 * 60 * 9, "{engine:?}");
            assert!(limits.target_seconds < limits.max_seconds as f64);
        }
    }

    #[test]
    fn the_workers_pieces_are_what_they_always_were() {
        for model in [PieceModel::Other, PieceModel::Whisper] {
            assert_eq!(
                piece_limits(Engine::Worker, model),
                PieceLimits {
                    target_seconds: 30.0,
                    max_seconds: 40
                }
            );
        }
    }

    #[test]
    fn sharplight_gets_no_piece_it_would_cut_itself() {
        // Sharplight takes 480 000 samples whole and cuts one more.
        let limits = piece_limits(Engine::Sharplight, PieceModel::Other);
        assert!(limits.max_samples() <= 480_000, "{limits:?}");
        assert!(limits.target_seconds < limits.max_seconds as f64);
    }

    #[test]
    fn a_servers_pieces_are_sharplights_which_runs_them_there() {
        for model in [PieceModel::Other, PieceModel::Whisper] {
            assert_eq!(
                piece_limits(Engine::Server, model),
                piece_limits(Engine::Sharplight, model)
            );
        }
        assert_eq!(
            piece_limits(Engine::Server, PieceModel::Other),
            PieceLimits::SHARPLIGHT
        );
    }

    #[test]
    fn whisper_in_sharplight_gets_a_recording_of_up_to_nine_minutes_whole() {
        // The helper ends its process on a frame of ten minutes or more.
        for engine in [Engine::Sharplight, Engine::Server] {
            let limits = piece_limits(engine, PieceModel::Whisper);
            assert_eq!(limits, PieceLimits::SHARPLIGHT_WHISPER, "{engine:?}");
            assert_eq!(limits.max_samples(), 16_000 * 60 * 9, "{engine:?}");
            assert!(limits.target_seconds < limits.max_seconds as f64);
        }
    }

    #[test]
    fn only_whisper_reads_as_whisper() {
        assert_eq!(PieceModel::of_arch("whisper"), PieceModel::Whisper);
        for arch in ["parakeet", "canary", "nemotron", "", "Whisper"] {
            assert_eq!(PieceModel::of_arch(arch), PieceModel::Other, "{arch}");
        }
    }
}
