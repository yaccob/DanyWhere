//! DanyWhere: the sheet of the editor window (user, 2026-12-23): a title and
//! a text the person types and dictates into, kept until the person deletes
//! it, over a new start and a crash too.
//!
//! The window hands the whole sheet over at each change ([`EditorSheet::take`]
//! and [`EditorSheet::write`]), which answers once it is on the disk, and hands over the next one only
//! then (`src/lib/editorSheet.ts`): what a crash can lose is what was typed
//! while the last one was written. The file is reached through the port
//! [`SheetFile`] (`danywhere-storage`'s `editor_file`, readable by the user
//! only). Without a character in it there is no file.
//!
//! "Clear" leaves what it took in memory only (`cleared`), for its "Undo":
//! until the person writes again, which the window decides, or DanyWhere
//! ends.
//!
//! Neither "Clear History" nor "Reset All Settings" touches the sheet. No
//! word of it is in the log: [`Sheet`]'s `Debug` says lengths only.

use std::sync::{Mutex, MutexGuard, PoisonError};

use serde::{Deserialize, Serialize};
use specta::Type;

/// What the editor window holds.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct Sheet {
    /// The title the person gave it; empty for none.
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub text: String,
}

impl Sheet {
    pub fn is_empty(&self) -> bool {
        self.title.is_empty() && self.text.is_empty()
    }
}

impl std::fmt::Debug for Sheet {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Sheet")
            .field("title_chars", &self.title.chars().count())
            .field("text_chars", &self.text.chars().count())
            .finish()
    }
}

/// The sheet as the window begins with it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct EditorView {
    pub sheet: Sheet,
    /// What the last "Clear" took, while it can be undone.
    pub cleared: Option<Sheet>,
    /// Where the file lies that couldn't be read at this start.
    pub set_aside: Option<String>,
}

/// The sheet's file. Errors are the system's reasons, never a text.
pub trait SheetFile: Send + Sync {
    /// The file's bytes, `None` where there is no file.
    fn read(&self) -> Result<Option<Vec<u8>>, String>;
    /// Replaces the file in one step: it holds the old bytes or the new.
    fn write(&self, bytes: &[u8]) -> Result<(), String>;
    /// Removes the file; one that isn't there counts as removed.
    fn remove(&self) -> Result<(), String>;
    /// Moves a file nothing can be read from to a name of its own beside it,
    /// and says where.
    fn set_aside(&self) -> Result<String, String>;
}

/// The file's content: the sheet, and what a newer version wrote beside it,
/// which stays.
#[derive(Default, Serialize, Deserialize)]
struct Stored {
    #[serde(flatten)]
    sheet: Sheet,
    #[serde(flatten)]
    rest: serde_json::Map<String, serde_json::Value>,
}

/// The one sheet of the app.
pub struct EditorSheet {
    file: Box<dyn SheetFile>,
    view: Mutex<EditorView>,
    disk: Mutex<Disk>,
}

/// What is known of the file. Its lock is held while the file is written, so
/// that a later sheet never comes before an earlier one.
struct Disk {
    rest: serde_json::Map<String, serde_json::Value>,
    /// The file there now couldn't be read nor set aside yet: nothing is
    /// written over it.
    unread: bool,
}

fn held<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(PoisonError::into_inner)
}

impl EditorSheet {
    /// The sheet as `file` holds it. One that can't be read is set aside,
    /// and the sheet begins empty.
    pub fn open(file: Box<dyn SheetFile>) -> Self {
        let read = file.read().and_then(|bytes| match bytes {
            None => Ok(Stored::default()),
            // The reason names no character of the file.
            Some(bytes) => serde_json::from_slice(&bytes)
                .map_err(|error| format!("it isn't a sheet (line {})", error.line())),
        });
        let mut unread = false;
        let mut set_aside = None;
        let stored = read.unwrap_or_else(|reason| {
            match file.set_aside() {
                Ok(place) => {
                    log::error!(
                        "The editor's file was unreadable ({reason}); moved aside to {place}"
                    );
                    set_aside = Some(place);
                }
                Err(error) => {
                    log::error!(
                        "The editor's file is unreadable ({reason}) and can't be moved aside \
                         ({error}); nothing is written over it"
                    );
                    unread = true;
                }
            }
            Stored::default()
        });
        Self {
            file,
            view: Mutex::new(EditorView {
                sheet: stored.sheet,
                cleared: None,
                set_aside,
            }),
            disk: Mutex::new(Disk {
                rest: stored.rest,
                unread,
            }),
        }
    }

    pub fn view(&self) -> EditorView {
        held(&self.view).clone()
    }

    /// The title the person gave the sheet, as the window's title shows it;
    /// `None` for none.
    pub fn title(&self) -> Option<String> {
        window_title(&held(&self.view).sheet.title)
    }

    /// Takes `sheet`, and `cleared`, which "Undo" brings back, into memory;
    /// [`Self::write`] is to follow.
    pub fn take(&self, sheet: Sheet, cleared: Option<Sheet>) {
        let mut view = held(&self.view);
        view.sheet = sheet;
        view.cleared = cleared;
    }

    /// Writes the sheet as it is now; returns once it is on the disk. Where
    /// that fails the sheet stays in memory, and the window hands it over
    /// again.
    pub fn write(&self) -> Result<(), String> {
        let mut disk = held(&self.disk);
        let sheet = held(&self.view).sheet.clone();
        if disk.unread {
            let place = self.file.set_aside()?;
            log::warn!("The editor's unreadable file is moved aside now, to {place}");
            disk.unread = false;
            held(&self.view).set_aside = Some(place);
        }
        if sheet.is_empty() && disk.rest.is_empty() {
            return self.file.remove();
        }
        let stored = Stored {
            sheet,
            rest: std::mem::take(&mut disk.rest),
        };
        let bytes = serde_json::to_vec(&stored);
        disk.rest = stored.rest;
        // The reason could name a value: none of it goes on.
        let bytes = bytes.map_err(|_| "the sheet can't be written as JSON".to_string())?;
        self.file.write(&bytes)
    }
}

/// Both steps in one, for tests.
#[cfg(any(test, feature = "test-support"))]
impl EditorSheet {
    pub fn keep(&self, sheet: Sheet, cleared: Option<Sheet>) -> Result<(), String> {
        self.take(sheet, cleared);
        self.write()
    }
}

/// `title` as a window's title: on one line, without white space around it;
/// `None` where nothing is left.
fn window_title(title: &str) -> Option<String> {
    let line: String = title
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let line = line.trim();
    (!line.is_empty()).then(|| line.to_string())
}

#[cfg(test)]
mod tests;
