//! DanyWhere: which spoken-language detector this computer keeps on disk for
//! Auto, and where. Where the speech helper runs, it is the identifier the
//! helper runs on Sharplight (`danywhere_core::model_selection::
//! language_identifier`: SpeechBrain's folder of four files); elsewhere the
//! catalog's GGUF, which only transcribe.cpp reads. The folder lies in the
//! models dir under its mirror release's name, or in the Hugging Face cache's
//! snapshot of its revision; it counts only with every one of its files.

use std::path::PathBuf;
use std::sync::atomic::Ordering;

use anyhow::Result;
use danywhere_core::catalog::{LanguageDetectorFile, MirrorFile, PinnedFile};
use danywhere_core::model_selection::LanguageIdentifier;
use hf_hub::api::tokio::CancellationToken;
use log::info;

use super::{FileTransfer, ModelManager, ProgressTarget};

/// The files of the detector a computer fetches.
#[derive(Clone, Copy)]
pub(super) enum DetectorFiles {
    /// The catalog's GGUF, for transcribe.cpp.
    Gguf(&'static LanguageDetectorFile),
    /// The speech helper's identifier, a folder of files.
    Folder(&'static LanguageIdentifier),
}

impl DetectorFiles {
    /// The bytes to fetch for all of it.
    pub(super) fn size_bytes(&self) -> u64 {
        match self {
            Self::Gguf(file) => file.size_bytes,
            Self::Folder(identifier) => identifier.size_bytes(),
        }
    }
}

impl ModelManager {
    /// Says that the speech helper identifies spoken languages on this
    /// computer: the identifier it runs is the detector to keep here.
    pub fn identify_through_helper(&self, yes: bool) {
        self.identify_through_helper.store(yes, Ordering::Relaxed);
    }

    /// The folder of the speech helper's identifier, when every one of its
    /// files is on disk together.
    pub fn language_identifier_folder(&self) -> Option<PathBuf> {
        let identifier = danywhere_core::model_selection::language_identifier()?;
        let local = self.models_dir.join(identifier.folder_name());
        if whole(&local, identifier) {
            return Some(local);
        }
        // Hugging Face's cache keeps a revision's files in one snapshot
        // folder: the first file's says where the others must be.
        let first = identifier.files.first()?;
        let cached = super::hf_cached_path(
            &self.paths,
            &identifier.repository,
            &identifier.revision,
            &first.name,
        )?;
        let snapshot = cached.parent()?.to_path_buf();
        whole(&snapshot, identifier).then_some(snapshot)
    }

    /// Whether Auto has a detector on this computer to ask: the helper's
    /// identifier where the helper identifies, or transcribe.cpp's GGUF.
    pub fn language_detector_ready(&self) -> bool {
        (self.identify_through_helper.load(Ordering::Relaxed)
            && self.language_identifier_folder().is_some())
            || self.language_detector_path().is_some()
    }

    /// The detector this computer fetches for Auto.
    pub(super) fn detector_for_this_computer(&self) -> Option<DetectorFiles> {
        if self.identify_through_helper.load(Ordering::Relaxed) {
            danywhere_core::model_selection::language_identifier().map(DetectorFiles::Folder)
        } else {
            danywhere_core::catalog::LANGUAGE_DETECTOR
                .as_ref()
                .map(DetectorFiles::Gguf)
        }
    }

    /// Whether `detector`'s files are all on disk.
    pub(super) fn detector_on_disk(&self, detector: DetectorFiles) -> bool {
        match detector {
            DetectorFiles::Gguf(_) => self.language_detector_path().is_some(),
            DetectorFiles::Folder(_) => self.language_identifier_folder().is_some(),
        }
    }
}

impl ModelManager {
    /// Fetches every file of `identifier` that isn't there yet, one after the
    /// other under `progress`'s bar, each from DanyWhere's own server, the
    /// mirror (into the models dir's folder of the identifier) or Hugging
    /// Face (into its cache), and checked against its pin. Files that came
    /// both ways are gathered into the models dir's folder. `Ok(false)` if
    /// cancelled.
    pub(super) async fn fetch_identifier_folder(
        &self,
        identifier: &'static LanguageIdentifier,
        progress: ProgressTarget,
        cancel_token: &CancellationToken,
    ) -> Result<bool> {
        let folder = identifier.folder_name();
        let total = progress
            .total
            .unwrap_or(progress.offset + identifier.size_bytes());
        let mut offset = progress.offset;
        for file in &identifier.files {
            let transfer = FileTransfer {
                label: "the language detector",
                repo_id: &identifier.repository,
                revision: &identifier.revision,
                filename: &file.name,
                folder: Some(&folder),
                mirrors: identifier
                    .mirror_urls(file)
                    .into_iter()
                    .map(|url| MirrorFile {
                        url,
                        sha256: file.sha256.clone(),
                        size_bytes: file.size,
                    })
                    .collect(),
                pinned: Some(PinnedFile {
                    size_bytes: file.size,
                    sha256: file.sha256.clone(),
                }),
                progress: ProgressTarget {
                    model_id: progress.model_id.clone(),
                    offset,
                    total: Some(total),
                },
            };
            if !self.fetch_hf_file(&transfer, cancel_token).await? {
                return Ok(false);
            }
            offset += file.size;
        }
        if self.language_identifier_folder().is_none() {
            self.gather_identifier(identifier)?;
        }
        Ok(true)
    }

    /// Copies the identifier's files that only the Hugging Face cache holds
    /// into the models dir's folder, which then holds them all.
    fn gather_identifier(&self, identifier: &LanguageIdentifier) -> Result<()> {
        let local = self.models_dir.join(identifier.folder_name());
        std::fs::create_dir_all(&local)?;
        for file in &identifier.files {
            let target = local.join(&file.name);
            if target.is_file() {
                continue;
            }
            let cached = super::hf_cached_path(
                &self.paths,
                &identifier.repository,
                &identifier.revision,
                &file.name,
            )
            .ok_or_else(|| anyhow::anyhow!("{} of the language detector is missing", file.name))?;
            std::fs::copy(&cached, &target)?;
        }
        info!("Gathered the language detector's files in {}", local.display());
        Ok(())
    }
}

/// Whether every file of `identifier` is in `folder`.
fn whole(folder: &std::path::Path, identifier: &LanguageIdentifier) -> bool {
    identifier
        .files
        .iter()
        .all(|file| folder.join(&file.name).is_file())
}

#[cfg(test)]
mod tests {
    use super::*;
    use danywhere_core::app_paths::{AppPaths, SystemDirs};
    use danywhere_core::events::testing::RecordingSink;
    use danywhere_core::settings::testing::MemoryFile;
    use std::fs;
    use std::sync::Arc;
    use tempfile::TempDir;

    fn manager() -> (TempDir, ModelManager) {
        let data = TempDir::new().unwrap();
        let paths = AppPaths::new(
            SystemDirs {
                app_data: Some(data.path().to_path_buf()),
                ..SystemDirs::default()
            },
            None,
            None,
        );
        let manager = ModelManager::new(
            &paths,
            Arc::new(RecordingSink::default()),
            Arc::new(MemoryFile::default()),
        )
        .unwrap();
        (data, manager)
    }

    fn identifier() -> &'static LanguageIdentifier {
        danywhere_core::model_selection::language_identifier().expect("the offer names one")
    }

    /// Lays the identifier's files but the last into the models dir.
    fn all_but_one(manager: &ModelManager) -> PathBuf {
        let folder = manager.models_dir().join(identifier().folder_name());
        fs::create_dir_all(&folder).unwrap();
        let files = &identifier().files;
        for file in &files[..files.len() - 1] {
            fs::write(folder.join(&file.name), b"x").unwrap();
        }
        folder
    }

    #[test]
    fn the_identifiers_folder_counts_only_with_every_one_of_its_files() {
        let (_data, manager) = manager();
        let folder = all_but_one(&manager);
        assert_eq!(manager.language_identifier_folder(), None);
        let last = identifier().files.last().unwrap();
        fs::write(folder.join(&last.name), b"x").unwrap();
        assert_eq!(manager.language_identifier_folder(), Some(folder));
    }

    #[test]
    fn a_computer_whose_helper_identifies_fetches_the_helpers_identifier() {
        let (_data, manager) = manager();
        assert!(matches!(
            manager.detector_for_this_computer(),
            Some(DetectorFiles::Gguf(_))
        ));
        manager.identify_through_helper(true);
        match manager.detector_for_this_computer() {
            Some(DetectorFiles::Folder(found)) => {
                assert_eq!(found.id, "voxlingua107-ecapa");
                assert_eq!(
                    DetectorFiles::Folder(found).size_bytes(),
                    85_240_633
                );
            }
            _ => panic!("the helper's identifier"),
        }
    }

    #[test]
    fn auto_has_a_detector_when_the_one_this_computer_asks_is_there() {
        let (_data, manager) = manager();
        manager.identify_through_helper(true);
        let folder = all_but_one(&manager);
        assert!(!manager.language_detector_ready());
        let last = identifier().files.last().unwrap();
        fs::write(folder.join(&last.name), b"x").unwrap();
        assert!(manager.language_detector_ready());
        // A computer whose helper doesn't identify can't use the folder.
        manager.identify_through_helper(false);
        assert_eq!(
            manager.language_detector_ready(),
            manager.language_detector_path().is_some()
        );
    }

    #[test]
    fn the_identifiers_folder_is_not_a_custom_model() {
        let (_data, manager) = manager();
        let folder = all_but_one(&manager);
        let last = identifier().files.last().unwrap();
        fs::write(folder.join(&last.name), b"x").unwrap();
        let mut models = std::collections::HashMap::new();
        ModelManager::discover_custom_transcribe_models(manager.models_dir(), &mut models)
            .unwrap();
        assert!(models.is_empty());
    }
}
