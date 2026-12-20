//! The workflows kept beside the settings (`workflows.json`, the core's
//! `workflow::stored::Kept`): every layer's workflow with the checksum of
//! the lists it came from, so that one an older app dropped from the
//! settings comes back where the lists are as they were (plan of the
//! workflows, 2d).
//!
//! It is written atomically for the user only (`private_file`), as the
//! collected context's file is, and only by the settings' read and change
//! under their lock (the core's `SettingsFile::keep_workflows`). One copy
//! only: the settings file holds every workflow too, with its backups. A
//! file that doesn't read counts as none and the next write replaces it;
//! a run that changes nothing on disk (`passive`) never writes it. The log
//! gets the reason only, never the file's content.
//!
//! The disk is read once, at the first read; after that the file's content
//! is kept in memory, and a write replaces it there and on disk, so a read
//! of the settings never waits for the disk (review of W9, 2026-12-20).
//! Another program's change of the file meanwhile counts from the next run
//! on; only this app writes it.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use crate::private_file::{remove_stale_temporaries, write_atomically};

/// The file's name, in the folder of the settings file.
pub const FILE_NAME: &str = danywhere_core::workflow::stored::KEPT_FILE;

/// The file `workflows.json` beside a settings file.
pub struct WorkflowsFile {
    path: PathBuf,
    passive: bool,
    memory: Mutex<Memory>,
}

/// What the file holds, once read.
#[derive(Default)]
struct Memory {
    /// `None` until the first read; then the content, `None` for none.
    content: Option<Option<serde_json::Value>>,
    /// Counts the writes.
    generation: u64,
}

impl WorkflowsFile {
    /// The file in the folder of `settings_path`; with `passive` it is read
    /// and never written.
    pub fn beside(settings_path: &Path, passive: bool) -> Self {
        let folder = settings_path.parent().unwrap_or_else(|| Path::new("."));
        Self {
            path: folder.join(FILE_NAME),
            passive,
            memory: Mutex::new(Memory::default()),
        }
    }

    /// The file's path.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The number of writes so far: the same number, the same content.
    pub fn generation(&self) -> u64 {
        self.memory().generation
    }

    fn memory(&self) -> std::sync::MutexGuard<'_, Memory> {
        self.memory
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// The file's content; `None` where there is none or it doesn't read.
    /// Read from the disk at the first call only.
    pub fn read(&self) -> Option<serde_json::Value> {
        let mut memory = self.memory();
        if let Some(content) = &memory.content {
            return content.clone();
        }
        let content = self.read_disk();
        memory.content = Some(content.clone());
        content
    }

    fn read_disk(&self) -> Option<serde_json::Value> {
        let bytes = match std::fs::read(&self.path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return None,
            Err(error) => {
                log::warn!("{FILE_NAME} can't be read: {}", error.kind());
                return None;
            }
        };
        match serde_json::from_slice(&bytes) {
            Ok(value) => Some(value),
            Err(_) => {
                log::warn!("{FILE_NAME} holds no JSON; the next write replaces it");
                None
            }
        }
    }

    /// Writes `value`, for the user only; a failure is logged, since the
    /// settings hold every workflow all the same. A passive run keeps it in
    /// memory only, as its settings file does.
    pub fn write(&self, value: &serde_json::Value) {
        let mut memory = self.memory();
        memory.content = Some(Some(value.clone()));
        memory.generation += 1;
        if self.passive {
            return;
        }
        remove_stale_temporaries(&self.path);
        let bytes = match serde_json::to_vec_pretty(value) {
            Ok(bytes) => bytes,
            Err(_) => return,
        };
        if let Err(error) = write_atomically(&self.path, &bytes) {
            log::warn!("{FILE_NAME} can't be written: {}", error.kind());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn file(passive: bool) -> (tempfile::TempDir, WorkflowsFile) {
        let folder = tempfile::tempdir().unwrap();
        let file = WorkflowsFile::beside(&folder.path().join("settings_store.json"), passive);
        (folder, file)
    }

    #[test]
    fn it_lies_beside_the_settings_and_reads_what_was_written() {
        let (folder, file) = file(false);
        assert_eq!(file.path(), folder.path().join("workflows.json"));
        assert_eq!(file.read(), None);
        let kept =
            json!({ "format": 1, "layers": { "default": { "workflow": {}, "sha256": "ab" } } });
        file.write(&kept);
        assert_eq!(file.read(), Some(kept));
    }

    #[cfg(unix)]
    #[test]
    fn it_is_written_for_the_user_only() {
        use std::os::unix::fs::PermissionsExt;
        let (_folder, file) = file(false);
        file.write(&json!({ "format": 1 }));
        let mode = std::fs::metadata(file.path()).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }

    #[test]
    fn a_file_that_doesnt_read_counts_as_none_and_is_replaced() {
        let (_folder, file) = file(false);
        std::fs::write(file.path(), b"{ not json").unwrap();
        assert_eq!(file.read(), None);
        file.write(&json!({ "format": 1 }));
        assert_eq!(file.read(), Some(json!({ "format": 1 })));
    }

    /// Every read of the settings asks for the kept workflows where it has
    /// to settle them: the disk is read once, at the first read, and what
    /// this run writes is what the next read gives (review of W9).
    #[test]
    fn it_is_read_from_the_disk_once_and_kept_in_memory() {
        let (_folder, file) = file(false);
        std::fs::write(file.path(), br#"{ "format": 1 }"#).unwrap();
        assert_eq!(file.read(), Some(json!({ "format": 1 })));
        std::fs::write(file.path(), br#"{ "format": 2 }"#).unwrap();
        assert_eq!(file.read(), Some(json!({ "format": 1 })));
        std::fs::remove_file(file.path()).unwrap();
        assert_eq!(file.read(), Some(json!({ "format": 1 })));
    }

    #[test]
    fn a_write_is_what_the_next_read_gives_and_a_new_generation() {
        let (_folder, file) = file(false);
        assert_eq!(file.read(), None);
        let before = file.generation();
        file.write(&json!({ "format": 1 }));
        assert_ne!(file.generation(), before);
        std::fs::remove_file(file.path()).unwrap();
        assert_eq!(file.read(), Some(json!({ "format": 1 })));
        // A read changes no generation.
        let after = file.generation();
        let _ = file.read();
        assert_eq!(file.generation(), after);
    }

    #[test]
    fn a_passive_run_never_writes_it() {
        let (_folder, file) = file(true);
        file.write(&json!({ "format": 1 }));
        assert!(!file.path().exists());
    }
}
