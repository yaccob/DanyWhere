//! STUB
use std::path::{Path, PathBuf};

use danywhere_core::context_collection::{CollectionFile, ContextCollection, Opened};

use crate::settings_disk::Clock;

pub const FILE_NAME: &str = "collected_context.json";

pub struct ContextFile {
    path: PathBuf,
    _clock: Clock,
}

impl ContextFile {
    pub fn in_folder(folder: &Path, clock: Clock) -> Self {
        Self {
            path: folder.join(FILE_NAME),
            _clock: clock,
        }
    }
    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl CollectionFile for ContextFile {
    fn read(&self) -> Result<Option<Vec<u8>>, String> {
        Ok(None)
    }
    fn write(&self, _bytes: &[u8]) -> Result<(), String> {
        Err("stub".into())
    }
    fn remove(&self) -> Result<(), String> {
        Err("stub".into())
    }
    fn set_aside(&self) -> Result<String, String> {
        Err("stub".into())
    }
}

pub fn open(folder: &Path) -> (ContextCollection, Opened) {
    open_with(
        folder,
        std::sync::Arc::new(|| chrono::Local::now().naive_local()),
    )
}

pub fn open_with(folder: &Path, clock: Clock) -> (ContextCollection, Opened) {
    ContextCollection::load(Box::new(ContextFile::in_folder(folder, clock)))
}

#[cfg(test)]
mod tests;
