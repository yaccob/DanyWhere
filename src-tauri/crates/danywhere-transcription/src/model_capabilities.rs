//! Model capability probing — the seam between Handy's model UI and "what can
//! this GGUF actually do".
//!
//! Capabilities are canonical *in the GGUF itself*: streaming, translation,
//! language detection and the languages stand in the model's metadata, which
//! is read here from the header, without a load.
//!
//! Everything goes through the [`CapabilityProber`] trait; its implementation,
//! [`GgufHeaderProber`], parses a local GGUF's header directly via
//! [`crate::gguf_meta`].

use std::path::Path;

use super::gguf_meta::{self, GgufError, GgufMetadata};

// DanyWhere: the probe's values and the architectures of speech models are
// value types in the core (`model_spec`); reading them from a header stays here.
use danywhere_core::model_spec::{
    vocabulary_by_architecture, CapabilityProbe, Compatibility, KNOWN_ARCHES,
};

// GGUF metadata keys of the speech models converted for transcribe.cpp.
const KEY_ARCH: &str = "general.architecture";
const KEY_NAME: &str = "general.name";
const KEY_VARIANT: &str = "stt.variant";
const KEY_LANGUAGES: &str = "general.languages";
const KEY_CAP_STREAMING: &str = "stt.capability.streaming";
const KEY_CAP_TRANSLATE: &str = "stt.capability.translate";
const KEY_CAP_LANG_DETECT: &str = "stt.capability.lang_detect";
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
];

/// Build a probe from parsed GGUF metadata.
///
/// When the explicit `stt.capability.streaming` key is absent we leave it
/// `None` (unknown) — we never guess.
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
        supports_vocabulary: architecture.as_deref().and_then(vocabulary_by_architecture),
        architecture,
    }
}

/// Reads model capabilities from a local GGUF's header.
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

    /// Whisper decodes with a prompt; what the speech helper does with the
    /// word lists says `recognition::helper`.
    #[test]
    fn the_architecture_says_whether_a_model_takes_word_lists() {
        let of = |name: &str| {
            let kvs = vec![("general.architecture", GgufValue::String(name.into()))];
            probe_from_metadata(&meta_with(kvs)).supports_vocabulary
        };
        assert_eq!(of("whisper"), Some(true));
        for arch in ["parakeet", "canary", "qwen3_asr", "granite_speech"] {
            assert_eq!(of(arch), Some(false), "{arch}");
        }
        assert_eq!(of("llama"), None);
        assert_eq!(
            probe_from_metadata(&meta_with(vec![])).supports_vocabulary,
            None
        );
    }
}
