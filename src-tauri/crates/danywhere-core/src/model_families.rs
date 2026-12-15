//! DanyWhere: which speech model files this computer still runs, now that
//! all speech recognition moves to Sharplight and transcribe.cpp leaves the
//! app (the user's 173 a: models of other families placed by hand and the
//! old Whisper files `.bin` fall away, with a notice).
//!
//! A file stays when Sharplight's GGUF import loads its architecture: the
//! architectures of the importer's speech mappings at the speech helper's
//! pin (`src-live-host/sharplight.lock`, `0.6.0-alpha.1721`): `whisper`,
//! `parakeet` with a transducer head (`tdt`, `rnnt`; its mapping refuses any
//! other `stt.parakeet.head_kind`, the CTC heads among them), `canary`,
//! `qwen3_asr` and NVIDIA's own `asr` with an RNN-T head (Nemotron; its
//! mapping refuses Parakeet's `tdt` and `ctc` there, tried with NVIDIA's
//! files on 2026-12-15). Everything else falls away: the
//! Whisper files in GGML's old format (`.bin`), which the helper has no
//! importer for, and GGUF files of the other families transcribe.cpp ran
//! (Moonshine, SenseVoice, GigaAM, Cohere, Granite, Voxtral and others), or
//! whose header names no architecture.
//!
//! Every model DanyWhere offers stays: they are Whisper, Parakeet (TDT, and
//! Nemotron's RNN-T) and Canary.

use crate::notices::{Notice, NoticeCode, NoticeSource};

/// The architectures Sharplight's GGUF import loads as speech models.
pub const KEPT_ARCHITECTURES: &[&str] = &["whisper", "parakeet", "canary", "qwen3_asr", "asr"];

/// The heads of a `parakeet` file Sharplight loads.
pub const KEPT_PARAKEET_HEADS: &[&str] = &["tdt", "rnnt"];

/// The heads of one of NVIDIA's own files (`asr`) Sharplight loads.
pub const KEPT_NVIDIA_HEADS: &[&str] = &["rnnt"];

/// Why a speech model file falls away.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DropReason {
    /// A Whisper file in GGML's old format (`.bin`).
    OldWhisperFormat,
    /// A GGUF file of a family Sharplight doesn't load: its architecture as
    /// the header names it, `None` where it names none.
    OtherFamily(Option<String>),
    /// A `parakeet` file whose head isn't a transducer's: the head as the
    /// header names it, `None` where it names none.
    ParakeetHead(Option<String>),
    /// One of NVIDIA's own files (`asr`) with a head Sharplight doesn't load
    /// there: the head as the header names it, `None` where it names none.
    /// transcribe.cpp never ran these files.
    NvidiaHead(Option<String>),
}

impl DropReason {
    /// The reason in a few words for the log.
    pub fn describe(&self) -> String {
        match self {
            Self::OldWhisperFormat => "a Whisper file in the old GGML format".to_string(),
            Self::OtherFamily(Some(architecture)) => {
                format!("a model of the family '{architecture}'")
            }
            Self::OtherFamily(None) => "a file whose header names no model family".to_string(),
            Self::ParakeetHead(Some(head)) => format!("a Parakeet model with the head '{head}'"),
            Self::ParakeetHead(None) => "a Parakeet model whose header names no head".to_string(),
            Self::NvidiaHead(Some(head)) => {
                format!("one of NVIDIA's own files with the head '{head}'")
            }
            Self::NvidiaHead(None) => {
                "one of NVIDIA's own files whose header names no head".to_string()
            }
        }
    }
}

/// Why the speech model file `filename` falls away, from what its header
/// says (`architecture`: `general.architecture`, `head`:
/// `stt.parakeet.head_kind`, or `asr.head_type` in NVIDIA's own files);
/// `None` for a file this computer still runs.
pub fn drop_reason(
    filename: &str,
    architecture: Option<&str>,
    head: Option<&str>,
) -> Option<DropReason> {
    let extension = filename.rsplit_once('.').map(|(_, extension)| extension);
    if extension.is_some_and(|extension| extension.eq_ignore_ascii_case("bin")) {
        return Some(DropReason::OldWhisperFormat);
    }
    match architecture {
        Some("parakeet") => match head {
            Some(head) if KEPT_PARAKEET_HEADS.contains(&head) => None,
            head => Some(DropReason::ParakeetHead(head.map(str::to_string))),
        },
        Some("asr") => match head {
            Some(head) if KEPT_NVIDIA_HEADS.contains(&head) => None,
            head => Some(DropReason::NvidiaHead(head.map(str::to_string))),
        },
        Some(kept) if KEPT_ARCHITECTURES.contains(&kept) => None,
        other => Some(DropReason::OtherFamily(other.map(str::to_string))),
    }
}

/// The notice that the speech models `names` were chosen in the settings
/// and fell away, so DanyWhere doesn't run them any more; none without one.
pub fn dropped_choice_notice(names: &[String]) -> Option<Notice> {
    if names.is_empty() {
        return None;
    }
    Some(
        Notice::new(NoticeCode::ModelNoLongerSupported, NoticeSource::Model)
            .with_detail(names.join(", ")),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_old_whisper_file_falls_away() {
        for file in ["ggml-small.bin", "whisper-medium-q4_1.bin", "my-model.bin"] {
            assert_eq!(
                drop_reason(file, None, None),
                Some(DropReason::OldWhisperFormat),
                "{file}"
            );
        }
    }

    #[test]
    fn files_of_the_families_sharplight_loads_stay() {
        for architecture in ["whisper", "canary", "qwen3_asr"] {
            assert_eq!(
                drop_reason("model.gguf", Some(architecture), None),
                None,
                "{architecture}"
            );
        }
        for head in KEPT_PARAKEET_HEADS {
            assert_eq!(
                drop_reason("model.gguf", Some("parakeet"), Some(head)),
                None,
                "{head}"
            );
        }
        // NVIDIA's own Nemotron 3.5.
        assert_eq!(drop_reason("model.gguf", Some("asr"), Some("rnnt")), None);
    }

    #[test]
    fn nvidias_own_files_with_a_head_sharplight_refuses_fall_away() {
        // Its Parakeet TDT 0.6B v3 and CTC 1.1B, which the helper refused:
        // "The NeMo ASR head 'tdt' is not supported (rnnt only)".
        for head in [Some("tdt"), Some("ctc"), None] {
            assert_eq!(
                drop_reason("model.gguf", Some("asr"), head),
                Some(DropReason::NvidiaHead(head.map(str::to_string))),
                "{head:?}"
            );
        }
    }

    #[test]
    fn files_of_other_families_fall_away() {
        let others = [
            "moonshine",
            "moonshine_streaming",
            "sensevoice",
            "gigaam",
            "cohere",
            "cohere_asr",
            "granite_speech",
            "granite5_ctc",
            "voxtral",
            "voxtral_realtime",
            "funasr_nano",
            "canary_qwen",
            "medasr",
            "moss",
            "sortformer",
            "llama",
        ];
        for architecture in others {
            assert_eq!(
                drop_reason("model.gguf", Some(architecture), None),
                Some(DropReason::OtherFamily(Some(architecture.to_string()))),
                "{architecture}"
            );
        }
    }

    #[test]
    fn a_gguf_that_names_no_family_falls_away() {
        assert_eq!(
            drop_reason("model.gguf", None, None),
            Some(DropReason::OtherFamily(None))
        );
    }

    #[test]
    fn a_parakeet_file_without_a_transducer_head_falls_away() {
        assert_eq!(
            drop_reason("parakeet-ctc-0.6b-Q8_0.gguf", Some("parakeet"), Some("ctc")),
            Some(DropReason::ParakeetHead(Some("ctc".to_string())))
        );
        assert_eq!(
            drop_reason("parakeet.gguf", Some("parakeet"), None),
            Some(DropReason::ParakeetHead(None))
        );
    }

    #[test]
    fn the_extension_decides_before_the_header() {
        // A `.bin` is GGML's old format, whatever a reader made of it.
        assert_eq!(
            drop_reason("model.bin", Some("whisper"), None),
            Some(DropReason::OldWhisperFormat)
        );
        assert_eq!(drop_reason("model.GGUF", Some("whisper"), None), None);
    }

    #[test]
    fn a_chosen_model_that_fell_away_is_a_warning_naming_it() {
        assert!(dropped_choice_notice(&[]).is_none());
        let notice = dropped_choice_notice(&["Whisper Small".to_string()])
            .expect("a notice for a chosen model that fell away");
        assert_eq!(notice.code, NoticeCode::ModelNoLongerSupported);
        assert_eq!(notice.source, NoticeSource::Model);
        assert_eq!(notice.detail.as_deref(), Some("Whisper Small"));

        let two =
            dropped_choice_notice(&["Moonshine Base".to_string(), "Whisper Small".to_string()])
                .unwrap();
        assert_eq!(two.detail.as_deref(), Some("Moonshine Base, Whisper Small"));
    }
}
