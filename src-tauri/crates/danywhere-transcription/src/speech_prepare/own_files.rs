//! The model files the helper is prepared for that aren't the default files
//! of the core's tables (`danywhere_core::recognition::switch_of_file`): the
//! person's own, and other quantizations. Nobody knows them before they are
//! there, so the preparation looks them up each time: those the settings
//! chose when the app started, and those a load asked for since. A file that
//! only lies there costs nothing: Hugging Face's cache may hold a dozen of
//! other programs.

use super::FileStamp;
use crate::model_capabilities::{CapabilityProber, GgufHeaderProber};
use danywhere_core::recognition::FileFamily;
use sha2::{Digest, Sha256};
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

/// The files asked for, and what their headers say.
#[derive(Default)]
pub struct OwnFiles {
    asked: Mutex<BTreeSet<PathBuf>>,
    /// Each file's family as its header named it, for the state of the file
    /// it was read from: a header can be megabytes long (a tokenizer's
    /// words), and every load and every look at the settings asks.
    families: Mutex<HashMap<PathBuf, (FileStamp, FileFamily)>>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl OwnFiles {
    /// The file `model` is in use: it is prepared from now on.
    pub fn ask(&self, model: &Path) {
        lock(&self.asked).insert(model.to_path_buf());
    }

    /// The files in use, in the order of their paths.
    pub fn asked(&self) -> Vec<PathBuf> {
        lock(&self.asked).iter().cloned().collect()
    }

    /// What the header of `model` says of its family; `None` for a file that
    /// isn't there.
    pub fn family(&self, model: &Path) -> Option<FileFamily> {
        let stamp = FileStamp::of(model).ok()?;
        if let Some((of, family)) = lock(&self.families).get(model) {
            if *of == stamp {
                return Some(family.clone());
            }
        }
        let probe = GgufHeaderProber.probe_file(model);
        let family = FileFamily {
            architecture: probe.architecture,
            parakeet_head: probe.parakeet_head,
        };
        lock(&self.families).insert(model.to_path_buf(), (stamp, family.clone()));
        Some(family)
    }
}

/// The catalog's model the file `model` is, whichever quantization, by its
/// name or, under another name, by what its header says of itself; `None`
/// for a model the catalog doesn't list. What was measured of a model in the
/// helper, such as its own stream
/// (`danywhere_core::recognition::streams_in_helper`), holds for each of its
/// files.
pub fn model_of(model: &Path) -> Option<&'static str> {
    let name = model.file_name().and_then(|name| name.to_str());
    name.and_then(danywhere_core::catalog::model_with_file)
        .or_else(|| {
            let probe = GgufHeaderProber.probe_file(model);
            danywhere_core::catalog::model_of_variant(
                probe.architecture.as_deref()?,
                probe.variant.as_deref()?,
            )
        })
}

/// Names the marker of the file `model` among the helper's preparations
/// ([`super::marker_path`]): its name, for whoever looks into the folder, and
/// a checksum of its path, since two files may share a name (two
/// repositories in Hugging Face's cache).
pub fn file_key(model: &Path) -> String {
    let stem = model
        .file_stem()
        .map(|stem| stem.to_string_lossy())
        .unwrap_or_default();
    let name: String = stem
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '-' | '_') {
                c
            } else {
                '-'
            }
        })
        .take(60)
        .collect();
    let digest = Sha256::digest(model.to_string_lossy().as_bytes());
    let short: String = digest.iter().take(6).map(|b| format!("{b:02x}")).collect();
    format!("recognition-file-{name}-{short}")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A GGUF header with these texts and nothing else.
    fn gguf(keys: &[(&str, &str)]) -> Vec<u8> {
        fn push(out: &mut Vec<u8>, text: &str) {
            out.extend_from_slice(&(text.len() as u64).to_le_bytes());
            out.extend_from_slice(text.as_bytes());
        }
        let mut out = b"GGUF".to_vec();
        out.extend_from_slice(&3u32.to_le_bytes());
        out.extend_from_slice(&0u64.to_le_bytes());
        out.extend_from_slice(&(keys.len() as u64).to_le_bytes());
        for (key, value) in keys {
            push(&mut out, key);
            out.extend_from_slice(&8u32.to_le_bytes());
            push(&mut out, value);
        }
        out
    }

    #[test]
    fn a_files_family_is_its_headers_and_changes_with_the_file() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("mine.gguf");
        let own = OwnFiles::default();
        assert_eq!(own.family(&file), None, "no file, no family");

        std::fs::write(
            &file,
            gguf(&[
                ("general.architecture", "parakeet"),
                ("stt.parakeet.head_kind", "tdt"),
            ]),
        )
        .unwrap();
        let parakeet = FileFamily {
            architecture: Some("parakeet".to_string()),
            parakeet_head: Some("tdt".to_string()),
        };
        assert_eq!(own.family(&file), Some(parakeet.clone()));
        assert_eq!(own.family(&file), Some(parakeet), "asked again");

        std::fs::write(&file, gguf(&[("general.architecture", "canary")])).unwrap();
        assert_eq!(
            own.family(&file).and_then(|family| family.architecture),
            Some("canary".to_string())
        );

        std::fs::write(&file, b"no model at all").unwrap();
        assert_eq!(own.family(&file), Some(FileFamily::default()));
    }

    #[test]
    fn a_file_is_the_catalogs_model_by_its_name_or_by_its_headers_word() {
        let folder = tempfile::tempdir().unwrap();
        let file = |name: &str, variant: &str| {
            let path = folder.path().join(name);
            let keys = [
                ("general.architecture", "parakeet"),
                ("stt.variant", variant),
            ];
            std::fs::write(&path, gguf(&keys)).unwrap();
            path
        };
        for (path, model) in [
            (
                file("parakeet-unified-en-0.6b-Q4_K_M.gguf", "anything"),
                Some("parakeet-unified-en-0.6b"),
            ),
            (
                file("mine.gguf", "unified-en-0.6b"),
                Some("parakeet-unified-en-0.6b"),
            ),
            (file("other.gguf", "nobodys-0.6b"), None),
        ] {
            assert_eq!(model_of(&path), model, "{path:?}");
        }
        assert_eq!(model_of(Path::new("/nowhere/gone.gguf")), None);
    }

    #[test]
    fn the_files_asked_for_are_kept_each_once() {
        let own = OwnFiles::default();
        assert!(own.asked().is_empty());
        for file in ["/m/b.gguf", "/m/a.gguf", "/m/b.gguf"] {
            own.ask(Path::new(file));
        }
        assert_eq!(
            own.asked(),
            [PathBuf::from("/m/a.gguf"), PathBuf::from("/m/b.gguf")]
        );
    }

    #[test]
    fn a_files_key_is_its_own_and_a_files_name() {
        let key = |path: &str| file_key(Path::new(path));
        let one = key("/cache/models--a--x/snapshots/1/model-Q8_0.gguf");
        let other = key("/cache/models--b--x/snapshots/1/model-Q8_0.gguf");
        assert!(one.starts_with("recognition-file-model-Q8_0-"), "{one}");
        assert_ne!(one, other, "two repositories' files of one name");
        assert_eq!(one, key("/cache/models--a--x/snapshots/1/model-Q8_0.gguf"));
        // Whatever the person called it, it names a file in one folder.
        let odd = key("/m/größe: 3.5/../ \u{1F600}?.gguf");
        assert!(
            odd.chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_')),
            "{odd}"
        );
        assert!(key(&format!("/m/{}.gguf", "x".repeat(400))).len() < 100);
    }
}
