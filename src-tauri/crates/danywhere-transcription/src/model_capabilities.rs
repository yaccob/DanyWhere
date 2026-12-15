//! Model capability probing — the seam between Handy's model UI and "what can
//! this GGUF actually do".
//!
//! Capabilities are canonical *in the GGUF itself*: transcribe-cpp reads them
//! from the model's metadata at load time, and the runtime reconciles the
//! registry against that ground truth once a model is loaded — streaming,
//! translation, language detection, and the supported-language set (see
//! [`crate::model::ModelManager::set_runtime_capabilities`]). This
//! module covers the other half — reading the same values from the GGUF header
//! *before* download, so search/listing can show them honestly ahead of a load.
//!
//! Everything goes through the [`CapabilityProber`] trait. Today the only
//! implementation, [`GgufHeaderProber`], parses a local GGUF's header directly
//! via [`crate::gguf_meta`]. If transcribe-cpp later exposes a
//! metadata-only probe (covering parakeet-style *inferred* streaming and legacy
//! `.bin`), a `TranscribeCppProber` can be dropped in behind this same trait
//! without touching any caller.

use std::path::Path;

use super::gguf_meta::{self, GgufError, GgufMetadata};

// DanyWhere: the probe's values and the architectures transcribe-cpp loads are
// value types in the core (`model_spec`); reading them from a header stays here.
use danywhere_core::model_spec::{
    vocabulary_by_architecture, CapabilityProbe, Compatibility, KNOWN_ARCHES,
};

// GGUF metadata keys transcribe-cpp writes for ASR models.
const KEY_ARCH: &str = "general.architecture";
const KEY_NAME: &str = "general.name";
const KEY_VARIANT: &str = "stt.variant";
const KEY_LANGUAGES: &str = "general.languages";
const KEY_CAP_STREAMING: &str = "stt.capability.streaming";
const KEY_CAP_TRANSLATE: &str = "stt.capability.translate";
const KEY_CAP_LANG_DETECT: &str = "stt.capability.lang_detect";
// DanyWhere: Granite Speech writes whether it takes a vocabulary.
const KEY_CAP_VOCABULARY: &str = "stt.capability.vocabulary";
// DanyWhere: a Parakeet file's head, which decides whether Sharplight loads
// it (`danywhere_core::model_families`).
const KEY_PARAKEET_HEAD: &str = "stt.parakeet.head_kind";
/// The same in NVIDIA's own files.
const KEY_NVIDIA_HEAD: &str = "asr.head_type";
const PROBE_KEYS: &[&str] = &[
    KEY_ARCH,
    KEY_PARAKEET_HEAD,
    KEY_NVIDIA_HEAD,
    KEY_NAME,
    KEY_VARIANT,
    KEY_LANGUAGES,
    KEY_CAP_STREAMING,
    KEY_CAP_TRANSLATE,
    KEY_CAP_LANG_DETECT,
    KEY_CAP_VOCABULARY,
];

/// Build a probe from parsed GGUF metadata.
///
/// Streaming for the parakeet family is *inferred* by transcribe-cpp's
/// native loader from encoder hparams rather than a flat bool, so when the
/// explicit `stt.capability.streaming` key is absent we leave it `None`
/// (unknown) and let post-load reconciliation settle it — we never guess.
///
/// DanyWhere: a function here rather than a method of [`CapabilityProbe`],
/// since that type lives in the core crate and reading a header doesn't.
pub fn probe_from_metadata(meta: &GgufMetadata) -> CapabilityProbe {
    let architecture = meta.get_str(KEY_ARCH).map(str::to_string);
    let verdict = match architecture.as_deref() {
        Some(arch) if KNOWN_ARCHES.contains(&arch) => Compatibility::Compatible,
        _ => Compatibility::MaybeIncompatible,
    };
    CapabilityProbe {
        verdict,
        display_name: meta.get_str(KEY_NAME).map(str::to_string),
        variant: meta.get_str(KEY_VARIANT).map(str::to_string),
        head: meta
            .get_str(KEY_PARAKEET_HEAD)
            .or_else(|| meta.get_str(KEY_NVIDIA_HEAD))
            .map(str::to_string),
        languages: meta.get_string_array(KEY_LANGUAGES),
        supports_streaming: meta.get_bool(KEY_CAP_STREAMING),
        supports_translation: meta.get_bool(KEY_CAP_TRANSLATE),
        supports_language_detect: meta.get_bool(KEY_CAP_LANG_DETECT),
        supports_vocabulary: vocabulary_from_header(
            architecture.as_deref(),
            meta.get_bool(KEY_CAP_VOCABULARY),
        ),
        architecture,
    }
}

/// [`vocabulary_by_architecture`], completed by a GGUF header: Granite
/// Speech takes a vocabulary exactly when its header says so; an absent key
/// means no, as transcribe-cpp reads it.
fn vocabulary_from_header(architecture: Option<&str>, flag: Option<bool>) -> Option<bool> {
    match architecture? {
        "granite" | "granite_speech" => Some(flag.unwrap_or(false)),
        arch => vocabulary_by_architecture(arch),
    }
}

/// Reads model capabilities from a local GGUF's header. See the module docs for
/// the substitution story (`GgufHeaderProber` now, a transcribe-cpp-backed
/// prober later).
pub trait CapabilityProber: Send + Sync {
    /// Probe a GGUF already on disk (custom-dir + HF-cache scans, post-download).
    fn probe_file(&self, path: &Path) -> CapabilityProbe;
}

/// Pure-Rust prober backed by [`crate::gguf_meta`]. The default and,
/// for the foreseeable future, only implementation.
pub struct GgufHeaderProber;

impl CapabilityProber for GgufHeaderProber {
    fn probe_file(&self, path: &Path) -> CapabilityProbe {
        match read_header_metadata(path) {
            Ok(meta) => probe_from_metadata(&meta),
            Err(_) => CapabilityProbe::unsupported(),
        }
    }
}

/// Read just enough of `path` to parse its GGUF metadata header, without ever
/// loading the (potentially multi-GB) tensor data. Grows the prefix
/// geometrically if a header is unusually large.
fn read_header_metadata(path: &Path) -> Result<GgufMetadata, GgufError> {
    // The KV metadata block precedes the tensor-info table. Shipping ASR models
    // place all of it well within the first 64 KiB, so that's the common-case
    // read. Older / community GGUFs may carry it deeper, so the loop grows the
    // prefix geometrically (jumping straight to the size the parser reports it
    // needs) up to a hard cap.
    const INITIAL_PREFIX: usize = 64 << 10; // 64 KiB
    const MAX_PREFIX: usize = 16 << 20; // 16 MiB

    /// Read up to `size` bytes from the start of `path`, tolerating short reads.
    fn read_prefix(path: &Path, size: usize) -> std::io::Result<Vec<u8>> {
        use std::io::Read;
        let mut file = std::fs::File::open(path)?;
        let mut buf = vec![0u8; size];
        let mut filled = 0;
        while filled < buf.len() {
            match file.read(&mut buf[filled..]) {
                Ok(0) => break,
                Ok(n) => filled += n,
                Err(ref e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(e),
            }
        }
        buf.truncate(filled);
        Ok(buf)
    }

    let mut size = INITIAL_PREFIX;
    loop {
        let buf = read_prefix(path, size).map_err(|_| GgufError::Malformed("cannot read file"))?;
        let read_len = buf.len();
        match gguf_meta::parse_header(&buf, PROBE_KEYS) {
            Ok(meta) => return Ok(meta),
            Err(GgufError::Truncated { needed }) => {
                if read_len < size {
                    // Hit EOF and still truncated → file shorter than its header.
                    return Err(GgufError::Malformed("file shorter than its header"));
                }
                let next = needed.max(size.saturating_mul(2)).min(MAX_PREFIX);
                if next <= size {
                    return Err(GgufError::Truncated { needed });
                }
                size = next;
            }
            Err(e) => return Err(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::gguf_meta::{GgufMetadata, GgufValue};
    use super::*;
    use std::collections::HashMap;

    fn meta_with(kvs: Vec<(&str, GgufValue)>) -> GgufMetadata {
        let mut kv = HashMap::new();
        for (k, v) in kvs {
            kv.insert(k.to_string(), v);
        }
        GgufMetadata { kv }
    }

    #[test]
    fn a_models_head_is_read_from_parakeets_key_and_from_nvidias() {
        for (architecture, key, head) in [
            ("parakeet", "stt.parakeet.head_kind", "tdt"),
            ("asr", "asr.head_type", "rnnt"),
        ] {
            let meta = meta_with(vec![
                (
                    "general.architecture",
                    GgufValue::String(architecture.into()),
                ),
                (key, GgufValue::String(head.into())),
            ]);
            let probe = probe_from_metadata(&meta);
            assert_eq!(probe.architecture.as_deref(), Some(architecture));
            assert_eq!(probe.head.as_deref(), Some(head));
        }
    }

    #[test]
    fn known_arch_is_compatible_and_reads_caps() {
        let meta = meta_with(vec![
            ("general.architecture", GgufValue::String("parakeet".into())),
            (
                "general.name",
                GgufValue::String("Parakeet Unified EN 0.6B".into()),
            ),
            ("stt.capability.streaming", GgufValue::Bool(true)),
            (
                "general.languages",
                GgufValue::Array(vec![GgufValue::String("en".into())]),
            ),
        ]);
        let probe = probe_from_metadata(&meta);
        assert_eq!(probe.verdict, Compatibility::Compatible);
        assert_eq!(
            probe.display_name.as_deref(),
            Some("Parakeet Unified EN 0.6B")
        );
        assert_eq!(probe.architecture.as_deref(), Some("parakeet"));
        assert_eq!(probe.supports_streaming, Some(true));
        assert_eq!(probe.languages, Some(vec!["en".to_string()]));
        // Absent key stays unknown rather than defaulting to false.
        assert_eq!(probe.supports_translation, None);
    }

    #[test]
    fn unknown_arch_is_maybe_incompatible() {
        let meta = meta_with(vec![(
            "general.architecture",
            GgufValue::String("llama".into()),
        )]);
        assert_eq!(
            probe_from_metadata(&meta).verdict,
            Compatibility::MaybeIncompatible
        );
    }

    #[test]
    fn the_architecture_says_whether_a_model_takes_word_lists() {
        // As transcribe-cpp 0.4.2 sets Feature::Vocabulary per architecture.
        for arch in ["whisper", "qwen3_asr", "funasr_nano"] {
            assert_eq!(vocabulary_by_architecture(arch), Some(true), "{arch}");
        }
        for arch in [
            "parakeet",
            "canary",
            "canary_qwen",
            "moonshine",
            "moonshine_streaming",
            "sensevoice",
            "gigaam",
            "cohere_asr",
            "voxtral",
            "granite_speech_nar",
            "granite5_ctc",
        ] {
            assert_eq!(vocabulary_by_architecture(arch), Some(false), "{arch}");
        }
        // Only the file tells: Granite Speech by a header flag, MOSS by its
        // weights; and an architecture we don't know.
        for arch in ["granite_speech", "moss", "llama"] {
            assert_eq!(vocabulary_by_architecture(arch), None, "{arch}");
        }
    }

    #[test]
    fn a_header_says_whether_its_model_takes_word_lists() {
        let arch = |name: &str| ("general.architecture", GgufValue::String(name.into()));
        let probe = |kvs| probe_from_metadata(&meta_with(kvs));
        assert_eq!(probe(vec![arch("whisper")]).supports_vocabulary, Some(true));
        assert_eq!(
            probe(vec![arch("parakeet")]).supports_vocabulary,
            Some(false)
        );
        assert_eq!(
            probe(vec![
                arch("granite_speech"),
                ("stt.capability.vocabulary", GgufValue::Bool(true)),
            ])
            .supports_vocabulary,
            Some(true)
        );
        // An absent flag means no, as transcribe-cpp reads it.
        assert_eq!(
            probe(vec![arch("granite_speech")]).supports_vocabulary,
            Some(false)
        );
        assert_eq!(probe(vec![arch("moss")]).supports_vocabulary, None);
        assert_eq!(probe(vec![]).supports_vocabulary, None);
    }
}
