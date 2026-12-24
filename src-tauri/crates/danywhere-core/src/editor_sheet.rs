//! DanyWhere: the sheet of the editor window (user, 2026-12-23): a title and
//! a text the person types and dictates into, kept until the person deletes
//! it, over a new start and a crash too.
//!
//! The window hands the whole sheet over at each change ([`EditorSheet::take`]
//! and [`EditorSheet::write`]), which answers once it is on the disk, and hands over the next one only
//! then (`src/lib/editorSheet.ts`): what a crash can lose is what was typed
//! while the last one was written. What a write that failed left behind is
//! written once more as the app ends ([`EditorSheet::write_rest`]). The file is reached through the port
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
    /// Where the file lies that couldn't be read, at this start or an
    /// earlier one since which nothing was written.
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
    /// Where the newest file lies that an earlier run set aside.
    fn set_aside_before(&self) -> Option<String>;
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
    /// Never waited for long: nothing is written while it is held.
    now: Mutex<Now>,
    disk: Mutex<Disk>,
}

/// The sheet in memory.
struct Now {
    view: EditorView,
    /// How many times the window handed one over.
    taken: u64,
}

/// What is known of the file. Its lock is held while the file is written, so
/// that a later sheet never comes before an earlier one; taken before
/// [`EditorSheet::now`]'s where both are.
struct Disk {
    rest: serde_json::Map<String, serde_json::Value>,
    /// The file there now couldn't be read nor set aside yet: nothing is
    /// written over it.
    unread: bool,
    /// The [`Now::taken`] the file has.
    written: u64,
}

fn held<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What the file gave as it was read.
#[derive(Default)]
struct Read {
    stored: Stored,
    set_aside: Option<String>,
    unread: bool,
}

/// Reads `file`. One that can't be read is set aside, and the sheet begins
/// empty; one that can't be moved either stays where it is.
fn read(file: &dyn SheetFile) -> Read {
    let read = file.read().and_then(|bytes| match bytes {
        None => Ok(None),
        // The reason names no character of the file.
        Some(bytes) => serde_json::from_slice(&bytes)
            .map(Some)
            .map_err(|error| format!("it isn't a sheet (line {})", error.line())),
    });
    let reason = match read {
        Ok(Some(stored)) => {
            return Read {
                stored,
                ..Read::default()
            }
        }
        // Said again until something is written: nobody may have opened the
        // window in the run that moved the file.
        Ok(None) => {
            return Read {
                set_aside: file.set_aside_before(),
                ..Read::default()
            }
        }
        Err(reason) => reason,
    };
    match file.set_aside() {
        Ok(place) => {
            log::error!("The editor's file was unreadable ({reason}); moved aside to {place}");
            Read {
                set_aside: Some(place),
                ..Read::default()
            }
        }
        Err(error) => {
            log::error!(
                "The editor's file is unreadable ({reason}) and can't be moved aside ({error}); \
                 nothing is written over it"
            );
            Read {
                unread: true,
                ..Read::default()
            }
        }
    }
}

impl EditorSheet {
    /// The sheet as `file` holds it ([`read`]).
    pub fn open(file: Box<dyn SheetFile>) -> Self {
        let read = read(&*file);
        Self {
            file,
            now: Mutex::new(Now {
                view: EditorView {
                    sheet: read.stored.sheet,
                    cleared: None,
                    set_aside: read.set_aside,
                },
                taken: 0,
            }),
            disk: Mutex::new(Disk {
                rest: read.stored.rest,
                unread: read.unread,
                written: 0,
            }),
        }
    }

    /// The sheet as the window begins with it. A file another program held
    /// at the start is read now, where the window wrote nothing yet. Waits
    /// for the disk.
    pub fn view(&self) -> EditorView {
        let mut disk = held(&self.disk);
        let mut now = held(&self.now);
        if disk.unread && now.taken == 0 {
            let read = read(&*self.file);
            disk.rest = read.stored.rest;
            disk.unread = read.unread;
            now.view.sheet = read.stored.sheet;
            now.view.set_aside = read.set_aside;
        }
        now.view.clone()
    }

    /// The title the person gave the sheet, as the window's title shows it;
    /// `None` for none.
    pub fn title(&self) -> Option<String> {
        window_title(&held(&self.now).view.sheet.title)
    }

    /// Takes `sheet`, and `cleared`, which "Undo" brings back, into memory;
    /// [`Self::write`] is to follow. Whether the title is another one now.
    pub fn take(&self, sheet: Sheet, cleared: Option<Sheet>) -> bool {
        let mut now = held(&self.now);
        let retitled = now.view.sheet.title != sheet.title;
        now.view.sheet = sheet;
        now.view.cleared = cleared;
        now.taken += 1;
        retitled
    }

    /// Writes the sheet as it is now; returns once it is on the disk, with
    /// the place of a file set aside. Where that fails the sheet stays in
    /// memory, and the window hands it over again.
    pub fn write(&self) -> Result<Option<String>, String> {
        self.write_to(&mut held(&self.disk))
    }

    /// Writes what no write put on the disk yet, as the app ends: one failed
    /// and the window waits before it tries again, or it was handed over a
    /// moment ago. Waits for the disk.
    pub fn write_rest(&self) -> Result<(), String> {
        let mut disk = held(&self.disk);
        if disk.written == held(&self.now).taken {
            return Ok(());
        }
        self.write_to(&mut disk).map(|_| ())
    }

    fn write_to(&self, disk: &mut Disk) -> Result<Option<String>, String> {
        let (sheet, taken) = {
            let now = held(&self.now);
            (now.view.sheet.clone(), now.taken)
        };
        if disk.unread {
            // One that is gone since (a virus scanner took it) holds nothing up.
            if !matches!(self.file.read(), Ok(None)) {
                let place = self.file.set_aside()?;
                log::warn!("The editor's unreadable file is moved aside now, to {place}");
                held(&self.now).view.set_aside = Some(place);
            }
            disk.unread = false;
        }
        if sheet.is_empty() && disk.rest.is_empty() {
            self.file.remove()?;
        } else {
            let stored = Stored {
                sheet,
                rest: std::mem::take(&mut disk.rest),
            };
            let bytes = serde_json::to_vec(&stored);
            disk.rest = stored.rest;
            // The reason could name a value: none of it goes on.
            let bytes = bytes.map_err(|_| "the sheet can't be written as JSON".to_string())?;
            self.file.write(&bytes)?;
        }
        disk.written = taken;
        Ok(held(&self.now).view.set_aside.clone())
    }
}

/// Both steps in one, for tests.
#[cfg(any(test, feature = "test-support"))]
impl EditorSheet {
    pub fn keep(&self, sheet: Sheet, cleared: Option<Sheet>) -> Result<Option<String>, String> {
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
