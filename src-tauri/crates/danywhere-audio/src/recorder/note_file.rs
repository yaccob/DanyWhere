//! DanyWhere: a note of something DanyWhere changed in the system and has
//! to give back, kept in a file of its own in the app's data folder until
//! it is back, so that the next start finds it after a crash: a raised
//! microphone level (`input_level`) and a muted output (`output_mute`).
//!
//! The file is written whole or not at all (a temporary file renamed over
//! it), and removed once nothing is left to give back. Its text is entries
//! of `name=value` lines, an empty line between two entries.

use std::path::{Path, PathBuf};

use log::warn;

/// The note's file; `what` names what it notes, for the log.
pub struct NoteFile {
    path: PathBuf,
    what: &'static str,
}

impl NoteFile {
    pub fn new(path: PathBuf, what: &'static str) -> Self {
        Self { path, what }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The note's text; `None` where there is no note (or it can't be
    /// read, which leaves it as it is).
    pub fn read(&self) -> Option<String> {
        match std::fs::read_to_string(&self.path) {
            Ok(text) => Some(text),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(error) => {
                warn!("Can't read the note of {} ({error})", self.what);
                None
            }
        }
    }

    /// Writes `entries` in place of the note; none removes it.
    pub fn write(&self, entries: &[String]) {
        if entries.is_empty() {
            self.remove();
            return;
        }
        let temporary = self.path.with_extension("partial");
        let written = std::fs::write(&temporary, entries.join("\n"))
            .and_then(|()| std::fs::rename(&temporary, &self.path));
        if let Err(error) = written {
            warn!(
                "Can't note {} ({error}); a crash would leave it as it is",
                self.what
            );
        }
    }

    pub fn remove(&self) {
        match std::fs::remove_file(&self.path) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => warn!("Can't remove the note of {}: {error}", self.what),
        }
    }

    /// The entries of the note's text that `parse` reads as a whole; a
    /// note with text of which nothing reads is dropped and removed.
    pub fn load<T>(&self, parse: impl Fn(&str) -> Option<T>) -> Vec<T> {
        let Some(text) = self.read() else {
            return Vec::new();
        };
        let noted: Vec<T> = entries(&text).filter_map(parse).collect();
        if noted.is_empty() && !text.trim().is_empty() {
            warn!("The note of {} doesn't read; it is dropped", self.what);
            self.remove();
        }
        noted
    }
}

/// The entries of a note's text: its parts between empty lines.
pub fn entries(text: &str) -> impl Iterator<Item = &str> {
    text.split("\n\n").filter(|entry| !entry.trim().is_empty())
}

/// The `name=value` pairs of an entry; a line without `=` is left out.
pub fn fields(entry: &str) -> impl Iterator<Item = (&str, &str)> {
    entry.lines().filter_map(|line| line.split_once('='))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_note_is_written_whole_read_back_and_removed_when_empty() {
        let folder = tempfile::tempdir().unwrap();
        let note = NoteFile::new(folder.path().join("note.txt"), "a test");
        assert_eq!(note.read(), None);
        note.write(&["a=1\n".to_string(), "a=2\n".to_string()]);
        assert_eq!(note.read().as_deref(), Some("a=1\n\na=2\n"));
        assert!(!note.path().with_extension("partial").exists());
        let read: Vec<String> = note.load(|entry| {
            fields(entry)
                .find(|(name, _)| *name == "a")
                .map(|(_, value)| value.to_string())
        });
        assert_eq!(read, vec!["1", "2"]);
        note.write(&[]);
        assert!(!note.path().exists());
    }

    #[test]
    fn a_note_of_which_nothing_reads_is_removed() {
        let folder = tempfile::tempdir().unwrap();
        let note = NoteFile::new(folder.path().join("note.txt"), "a test");
        std::fs::write(note.path(), "\u{0}garbage").unwrap();
        let read: Vec<()> = note.load(|_| None);
        assert!(read.is_empty());
        assert!(!note.path().exists());
    }
}
