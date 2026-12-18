//! Whether this computer is strong enough for the first setup to start on
//! it rather than on DanyWhere's server (the user, 2026-12-18: a strong
//! computer runs Whisper well for speech, and Gemma 4 26B for
//! post-processing, or else Gemma 4 12B beside Whisper): Gemma 4 12B and
//! Whisper Large v3 Turbo fit its graphics together, as Sharplight judges
//! it, and its graphics are an Apple silicon Mac's or a card of its own,
//! never integrated graphics that share a PC's memory.
//!
//! Sharplight judges one candidate whose memory is the sum of both
//! ([`together`]): a model fits the graphics where it needs at most 90 % of
//! what a load may place there now (on a Mac Metal's
//! `recommendedMaxWorkingSetSize` less what the process holds; on a card
//! the driver's budget, less what other programs hold). The two models run
//! in two processes; on a Mac counting them against one process's limit is
//! the careful side, on a card it is the card's memory. Where 26B fits, 12B
//! fits all the more. Without an answer the computer isn't strong, and the
//! setup starts on the server.

use super::view::HelperVerdict;
use super::Catalog;

/// The post-processing model that has to fit beside Whisper.
pub const POST_PROCESS_MODEL: &str = "gemma-4-12b";

/// What Whisper Large v3 Turbo (Q8_0, the catalog's file of 886 381 760
/// bytes) occupies on the graphics, estimated, not measured (2026-12-18):
/// its file, 845 MiB, and whisper.cpp's buffers for this model, the
/// cross-attention and self-attention caches of its four decoder layers
/// and the encoder's compute buffer for 30 s of audio, some 300 to 450 MiB,
/// rounded up to 1.3 GiB. Sharplight's own room for a context, 12 % and at
/// least 256 MiB, would give 1.08 GiB. No Mac at hand had the speech helper
/// to measure it with; measured, the number replaces this one.
pub const WHISPER_ON_GPU_BYTES: u64 = 1_395_864_371;

/// The candidate Sharplight is asked about: both models at once.
pub const TOGETHER_ID: &str = "gemma-4-12b+whisper-large-v3-turbo";

/// The graphics the models would run on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Graphics {
    /// An Apple silicon Mac's (Metal), which share its memory.
    AppleSilicon,
    /// A graphics card with memory of its own.
    Card,
    /// Integrated graphics of a PC, which share its memory.
    Integrated,
}

impl Graphics {
    /// The graphics Sharplight names with `device_id` (`metal:0`,
    /// `vulkan:0`, …), sharing the system's memory where `unified`.
    pub fn of(device_id: &str, unified: bool) -> Self {
        if device_id.starts_with("metal") {
            Graphics::AppleSilicon
        } else if unified {
            Graphics::Integrated
        } else {
            Graphics::Card
        }
    }
}

/// The memory Gemma 4 12B (context included, from `catalog`) and Whisper
/// need together; `None` where the catalog lacks the model.
pub fn together(catalog: &Catalog) -> Option<u64> {
    catalog
        .model(POST_PROCESS_MODEL)
        .map(|entry| entry.memory_bytes.saturating_add(WHISPER_ON_GPU_BYTES))
}

/// Whether the setup starts on this computer: its `graphics` count, and
/// Sharplight said both models fit them together (`verdict` of the
/// candidate [`TOGETHER_ID`]; `None`: no answer).
pub fn strong(graphics: Option<Graphics>, verdict: Option<HelperVerdict>) -> bool {
    matches!(graphics, Some(Graphics::AppleSilicon | Graphics::Card))
        && verdict == Some(HelperVerdict::Fits { on_gpu: true })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::local_models::bundled;

    #[test]
    fn graphics_are_told_by_their_device_and_whether_they_share_memory() {
        assert_eq!(Graphics::of("metal:0", true), Graphics::AppleSilicon);
        assert_eq!(Graphics::of("vulkan:0", false), Graphics::Card);
        assert_eq!(Graphics::of("vulkan:1", true), Graphics::Integrated);
        assert_eq!(Graphics::of("cuda:0", false), Graphics::Card);
    }

    #[test]
    fn only_both_models_on_a_mac_s_or_a_card_s_graphics_count() {
        let on_gpu = Some(HelperVerdict::Fits { on_gpu: true });
        assert!(strong(Some(Graphics::AppleSilicon), on_gpu));
        assert!(strong(Some(Graphics::Card), on_gpu));
        assert!(!strong(Some(Graphics::Integrated), on_gpu));
        assert!(!strong(None, on_gpu));
        for verdict in [
            Some(HelperVerdict::Fits { on_gpu: false }),
            Some(HelperVerdict::TooLittleMemory),
            Some(HelperVerdict::TooLittleDisk),
            None,
        ] {
            assert!(
                !strong(Some(Graphics::AppleSilicon), verdict),
                "{verdict:?}"
            );
            assert!(!strong(Some(Graphics::Card), verdict), "{verdict:?}");
        }
    }

    #[test]
    fn together_is_gemma_4_12b_with_its_context_and_whisper() {
        assert_eq!(
            together(bundled()),
            Some(8_424_914_374 + WHISPER_ON_GPU_BYTES)
        );
        assert_eq!(WHISPER_ON_GPU_BYTES, 13 * crate::local_models::GIB / 10);
    }
}
