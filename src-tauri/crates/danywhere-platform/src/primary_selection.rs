//! The Linux PRIMARY selection (the text last highlighted, pasted with
//! middle-click). Shift+Insert reads it instead of the clipboard in many
//! terminals (kitty, Ghostty, Alacritty, foot, xterm, VTE/GNOME Terminal),
//! while GUI apps read the clipboard. Writing the transcript to both lets one
//! Shift+Insert paste it everywhere.
//!
//! DanyWhere: one reader for every use ([`read_now`]): the paste's saving
//! of the selection before it writes the transcript
//! ([`PrimarySelection::save`]) and "Add Selected Text"
//! ([`PrimarySelection::on_request`], the core's
//! `selection_request::primary`). It reads on X11 with a link of its own
//! and, on Wayland, through the data-control protocol (`clipboard_snapshot`),
//! on a thread of its own that is given up after
//! `selection_request::primary::READ_LIMIT`, so an owner that doesn't
//! answer costs no more. Where a Wayland compositor offers no primary
//! selection to read that way (GNOME), the paste's saving takes
//! `wl-paste --primary` or arboard as before; a request doesn't, since
//! `wl-paste` opens a window of its own there to get the focus.
//!
//! Writing goes through wl-clipboard where it is installed under Wayland
//! (the same tool Handy uses for the clipboard there), else through arboard.
//! What DanyWhere wrote last is noted in the [`PrimarySelection`] the app
//! keeps ([`PrimarySelection::written`]): the dictation, which a request
//! never takes for the person's selection, or the person's own selection
//! put back after it ([`PrimarySelection::restore`]), which stays theirs,
//! from the application it came from and with a password manager's mark if
//! it had one, also over the dictations after it, whose saving finds
//! DanyWhere holding it ([`PrimarySelection::save`]). A password goes back
//! with its mark, so it stays one where the note is gone (a new start; on
//! Wayland it is offered from DanyWhere's process then, and goes with it).
//! The note of a dictation is set before it is written and taken off only
//! once what follows it is there, so a press in between never finds the
//! dictation unnoted; and the selection is not put back where PRIMARY is
//! known to hold another text than the dictation, so a text selected in
//! that moment stays.

use log::{debug, warn};
use std::hash::{Hash, Hasher};
use std::io::Read;
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use danywhere_core::selection_request::primary::{
    ClipboardSince, Owner, OwnerProcess, PrimaryPort, PrimaryRead, Written, READ_LIMIT,
};
use danywhere_core::selection_request::SelectionAnswer;

use crate::clipboard_snapshot::bounded::{run_within, OutOfTime};
use crate::clipboard_snapshot::{Limits, Marked, PrimaryFound};
use crate::selected_text::OwnWindowSelection;

use crate::tool_lookup::is_installed;
use crate::utils::is_wayland;
use arboard::{ClearExtLinux, Clipboard, GetExtLinux, LinuxClipboardKind, SetExtLinux};

/// A frozen selection owner must not hang the paste: wl-paste waits for it.
const READ_TIMEOUT: Duration = READ_LIMIT;

/// What DanyWhere keeps of the primary selection: what it wrote there last
/// ([`Wrote`]) and the arboard `Clipboard` it writes through, under one
/// lock. arboard serves X11 selections from a background context that
/// lives as long as a `Clipboard` does, so the one opened here lives as
/// long as this value: the app makes one at its start and keeps it in its
/// state for the life of the process, the paste gets it through
/// `PlatformHost::primary_selection` and a request through
/// `RequestedSelection::watching_clipboard`, so both see the same note.
#[derive(Default)]
pub struct PrimarySelection {
    held: Mutex<Held>,
}

#[derive(Default)]
struct Held {
    arboard: Option<Clipboard>,
    wrote: Wrote,
}

impl PrimarySelection {
    fn held(&self) -> std::sync::MutexGuard<'_, Held> {
        self.held.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn with_arboard<T>(
        &self,
        f: impl FnOnce(&mut Clipboard) -> Result<T, arboard::Error>,
    ) -> Result<T, String> {
        let mut guard = self.held();
        if guard.arboard.is_none() {
            guard.arboard =
                Some(Clipboard::new().map_err(|e| format!("Failed to open clipboard: {e}"))?);
        }
        f(guard.arboard.as_mut().expect("initialized above")).map_err(|e| e.to_string())
    }

    /// The note of what DanyWhere wrote, under the value's lock, which a
    /// caller holds only for the note, never while it writes.
    fn wrote(&self) -> WroteGuard<'_> {
        WroteGuard(self.held())
    }
}

fn use_wl_clipboard() -> bool {
    is_wayland() && is_installed("wl-copy") && is_installed("wl-paste")
}

/// The time and the bytes a read of the selection may take: as many bytes
/// as a saved clipboard.
const LIMITS: Limits = Limits {
    time: READ_LIMIT,
    bytes: crate::clipboard_snapshot::LIMITS.bytes,
};

/// The primary selection now, with its owner as far as the session tells,
/// and none with a password manager's mark ([`PrimaryRead::Secret`]);
/// [`PrimaryRead::NoAnswer`] once [`READ_LIMIT`] is over, whatever its
/// owner does.
pub fn read_now() -> PrimaryRead {
    read_within(Marked::Refuse).read
}

fn read_within(marked: Marked) -> PrimaryFound {
    match run_within("primary-selection", LIMITS, move |budget| {
        Some(crate::clipboard_snapshot::primary(budget, marked))
    }) {
        Ok(Some(found)) => found,
        Ok(None) | Err(OutOfTime) => {
            log::info!("The primary selection's owner didn't hand it over within {READ_LIMIT:?}");
            PrimaryFound {
                read: PrimaryRead::NoAnswer,
                marked: false,
            }
        }
    }
}

/// The person's primary selection as the paste saves it before it writes
/// the dictation, to put it back after ([`PrimarySelection::restore`]).
#[derive(Clone, PartialEq, Eq)]
pub struct SavedPrimary {
    text: String,
    owner: Owner,
    marked: bool,
}

/// Without the text.
impl std::fmt::Debug for SavedPrimary {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SavedPrimary")
            .field("chars", &self.text.chars().count())
            .field("owner", &self.owner)
            .field("marked", &self.marked)
            .finish()
    }
}

impl SavedPrimary {
    /// The saved text.
    pub fn text(&self) -> &str {
        &self.text
    }
}

impl PrimarySelection {
    /// The current PRIMARY, or `None` when it is empty, not text,
    /// unreadable, or the dictation DanyWhere wrote there: a read that
    /// takes a text with a password manager's mark too, and notes it, and
    /// where the compositor offers it no other way, `wl-paste --primary` or
    /// arboard, as before. What DanyWhere put back after an earlier
    /// dictation keeps what was noted of it ([`settled`]).
    pub fn save(&self) -> Option<SavedPrimary> {
        let found = read_within(Marked::Read);
        let (text, owner) = match found.read {
            PrimaryRead::Text { text, owner } => (Some(text), owner),
            PrimaryRead::NotOffered => (self.read_without_data_control(), Owner::default()),
            _ => (None, Owner::default()),
        };
        let text = text.filter(|t| !t.is_empty())?;
        settled(text, owner, found.marked, &self.wrote())
    }

    /// The text where the compositor offers the primary selection to no
    /// program without a window of its own (GNOME's Wayland): `wl-paste
    /// --primary` where it is used, else arboard.
    fn read_without_data_control(&self) -> Option<String> {
        if use_wl_clipboard() {
            return read_via_wl_paste();
        }
        self.with_arboard(|c| c.get().clipboard(LinuxClipboardKind::Primary).text())
            .map_err(|e| debug!("No primary selection to read: {e}"))
            .ok()
    }
}

/// The selection to save, from what was read and what DanyWhere `wrote`:
/// another program's as it is; else the dictation is none of the person's,
/// and what DanyWhere put back after an earlier dictation (which it holds
/// itself now, without the owner it came from, on Wayland without its
/// mark where `wl-copy` put it back) is saved with the owner and the mark
/// it had when it was saved first.
fn settled(text: String, owner: Owner, marked: bool, wrote: &Wrote) -> Option<SavedPrimary> {
    let saved = |owner, marked| {
        Some(SavedPrimary {
            text: text.clone(),
            owner,
            marked,
        })
    };
    if owner.process == OwnerProcess::Other {
        return saved(owner, marked);
    }
    let hash = hash_of(&text);
    if wrote.dictation == Some(hash) {
        return None;
    }
    match &wrote.put_back {
        Some((put, before, was_marked)) if *put == hash => {
            saved(before.clone(), marked || *was_marked)
        }
        _ => saved(owner, marked),
    }
}

/// What DanyWhere put on PRIMARY last, by the hash of its text.
#[derive(Default)]
struct Wrote {
    /// The dictation for Shift+Insert.
    dictation: Option<u64>,
    /// The person's selection put back after it: its owner then and
    /// whether it had a password manager's mark.
    put_back: Option<(u64, Owner, bool)>,
}

/// The note of what DanyWhere wrote, under [`PrimarySelection`]'s lock.
struct WroteGuard<'a>(std::sync::MutexGuard<'a, Held>);

impl std::ops::Deref for WroteGuard<'_> {
    type Target = Wrote;
    fn deref(&self) -> &Wrote {
        &self.0.wrote
    }
}

impl std::ops::DerefMut for WroteGuard<'_> {
    fn deref_mut(&mut self) -> &mut Wrote {
        &mut self.0.wrote
    }
}

fn hash_of(text: &str) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    text.hash(&mut hasher);
    hasher.finish()
}

impl PrimarySelection {
    /// What `text` is of what DanyWhere put on PRIMARY last.
    pub fn written(&self, text: &str) -> Written {
        let hash = hash_of(text);
        let wrote = self.wrote();
        if wrote.dictation == Some(hash) {
            return Written::Dictation;
        }
        match &wrote.put_back {
            Some((put, _, true)) if *put == hash => Written::PutBackMarked,
            Some((put, owner, false)) if *put == hash => Written::PutBack(owner.clone()),
            _ => Written::Not,
        }
    }

    /// The answer to "Add to Context" and "Add to Text" on Linux: the
    /// primary selection, not from an application in `excluded`, nor what
    /// DanyWhere's own window has selected (`own_window`).
    pub fn on_request(
        &self,
        excluded: &[String],
        own_window: &OwnWindowSelection,
    ) -> SelectionAnswer {
        danywhere_core::selection_request::primary::answer(
            &PrimaryOnRequest {
                own_window,
                primary: self,
            },
            excluded,
        )
    }
}

/// "Add to Context" and "Add to Text" on Linux: the core's port over [`read_now`].
pub struct PrimaryOnRequest<'a> {
    /// What DanyWhere's own window said it has selected.
    pub own_window: &'a OwnWindowSelection,
    /// What DanyWhere wrote on PRIMARY.
    pub primary: &'a PrimarySelection,
}

impl PrimaryPort for PrimaryOnRequest<'_> {
    /// What DanyWhere's own window said it has selected is forgotten once
    /// a read brings another text of the person's: they selected elsewhere
    /// since. The dictation in PRIMARY is none of theirs.
    fn read(&self) -> PrimaryRead {
        let read = read_now();
        if let PrimaryRead::Text { text, owner } = &read {
            self.primary
                .forget_own_window_after(self.own_window, text, owner);
        }
        read
    }

    fn written(&self, text: &str) -> Written {
        self.primary.written(text)
    }

    fn own_window_selected(&self, text: &str) -> bool {
        self.own_window.holds(text)
    }

    /// Never certain on Linux: it is asked only where the compositor
    /// offers no primary selection to read, and there either the clipboard
    /// can't be read without a window of DanyWhere's own in front (GNOME's
    /// Wayland, where `clipboard_snapshot::change_count` says nothing), or
    /// its count says only whether DanyWhere's own offer still holds it,
    /// not since when another program's does.
    fn clipboard_since_last_piece(&self) -> ClipboardSince {
        ClipboardSince::Unknown
    }
}

impl PrimarySelection {
    /// Forgets what DanyWhere's own window said it has selected where a
    /// read brought another `text` that isn't the dictation DanyWhere wrote.
    fn forget_own_window_after(&self, own_window: &OwnWindowSelection, text: &str, owner: &Owner) {
        if owner.process == OwnerProcess::Other || self.written(text) != Written::Dictation {
            own_window.seen(text);
        }
    }
}

/// Whether this session has a primary selection a request can read
/// (`clipboard_snapshot::primary_offered`): asked once at the app's start
/// for the settings' facts, within [`READ_LIMIT`]; a compositor that doesn't
/// answer in that time counts as none.
pub fn offered() -> bool {
    match run_within("primary-offered", LIMITS, |_| {
        Some(crate::clipboard_snapshot::primary_offered())
    }) {
        Ok(Some(offered)) => offered,
        Ok(None) | Err(OutOfTime) => {
            log::info!("The compositor didn't say within {READ_LIMIT:?} whether it offers the primary selection");
            false
        }
    }
}

fn read_via_wl_paste() -> Option<String> {
    let mut child = Command::new("wl-paste")
        .args(["--primary", "--no-newline", "--type", "text"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| warn!("Failed to run wl-paste: {e}"))
        .ok()?;
    let deadline = Instant::now() + READ_TIMEOUT;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                if !status.success() {
                    // Exits non-zero when nothing is selected.
                    return None;
                }
                let mut out = Vec::new();
                child.stdout.take()?.read_to_end(&mut out).ok()?;
                return String::from_utf8(out).ok();
            }
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(5)),
            _ => {
                warn!("wl-paste --primary did not answer in time; not saving the selection");
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
}

/// What PRIMARY holds now, of what the paste needs to know before it puts
/// the person's selection back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Holds {
    /// The dictation DanyWhere wrote.
    Dictation,
    /// Something else: the person selected anew, or emptied it.
    Other,
    /// Can't be told.
    Unknown,
}

/// What PRIMARY holds by what a read brought, against the hash of the
/// dictation. Where the session offers no primary selection to read
/// (GNOME's Wayland), it isn't asked another way: `wl-paste` would take a
/// second there and may touch the focus.
fn holds_of(read: PrimaryRead, dictation: u64) -> Holds {
    match read {
        PrimaryRead::Text { owner, .. } if owner.process == OwnerProcess::Other => Holds::Other,
        PrimaryRead::Text { text, .. } if hash_of(&text) == dictation => Holds::Dictation,
        PrimaryRead::Text { .. } | PrimaryRead::Empty | PrimaryRead::Secret => Holds::Other,
        PrimaryRead::NotOffered | PrimaryRead::NoAnswer | PrimaryRead::NoDisplay => Holds::Unknown,
    }
}

impl PrimarySelection {
    /// Puts the dictation `text` on PRIMARY: with wl-copy where it is used,
    /// the text on its standard input (`crate::wl_copy`), else, or where
    /// wl-copy fails, through arboard. It is noted as DanyWhere's before it is
    /// written; a write that fails leaves the note as it was.
    pub fn write(&self, text: &str) -> Result<(), String> {
        self.write_with(text, |text| self.write_text(text))
    }

    fn write_with(
        &self,
        text: &str,
        write: impl FnOnce(&str) -> Result<(), String>,
    ) -> Result<(), String> {
        let before = {
            let mut wrote = self.wrote();
            let before = wrote.dictation;
            wrote.dictation = Some(hash_of(text));
            before
        };
        let written = write(text);
        let mut wrote = self.wrote();
        match written {
            Ok(()) => wrote.put_back = None,
            Err(_) => wrote.dictation = before,
        }
        written
    }

    fn write_text(&self, text: &str) -> Result<(), String> {
        if use_wl_clipboard() {
            let Err(tool) = crate::wl_copy::write(&["--primary"], text) else {
                return Ok(());
            };
            return self.with_arboard(|c| c.set().clipboard(LinuxClipboardKind::Primary).text(text))
                .map_err(|plugin| {
                    format!(
                        "{tool} (does the compositor support the primary selection?); arboard: {plugin}"
                    )
                });
        }
        self.with_arboard(|c| c.set().clipboard(LinuxClipboardKind::Primary).text(text))
    }

    /// Puts back what [`Self::save`] saved, as the person's selection, or empties
    /// PRIMARY if there was nothing; a password with its mark. Not where
    /// PRIMARY is known to hold something else than the dictation: a
    /// selection made since stays; where that can't be told, it is put back
    /// as it always was. A password that can't go back with its mark empties
    /// PRIMARY only where it still holds the dictation then. The dictation
    /// stays noted until what follows it is there.
    pub fn restore(&self, saved: Option<SavedPrimary>) {
        self.restore_with(
            saved,
            || self.holds_dictation(),
            |text, marked| self.write_put_back(text, marked),
            || self.clear_selection(),
        );
    }

    fn restore_with(
        &self,
        saved: Option<SavedPrimary>,
        holds: impl Fn() -> Holds,
        write: impl FnOnce(&str, bool) -> Result<(), String>,
        empty: impl FnOnce() -> Result<(), String>,
    ) {
        match holds() {
            Holds::Dictation => {}
            Holds::Unknown => {
                debug!("Can't tell whether the primary selection still holds the dictation; putting it back as always");
            }
            Holds::Other => {
                debug!("The primary selection changed since the dictation; leaving it as it is");
                *self.wrote() = Wrote::default();
                return;
            }
        }
        let result = match saved {
            Some(saved) if saved.marked => self.put_back(saved, |text| write(text, true)).or_else(|e| {
                // Never put back without its mark: emptied instead, where
                // PRIMARY still holds the dictation.
                if holds() != Holds::Dictation {
                    warn!("Could not put back a password with its mark ({e}); the primary selection doesn't hold the dictation now, leaving it");
                    return Ok(());
                }
                warn!(
                    "Could not put back a password with its mark ({e}); emptying the primary selection"
                );
                self.clear(empty)
            }),
            Some(saved) => self.put_back(saved, |text| write(text, false)),
            None => self.clear(empty),
        };
        if let Err(e) = result {
            warn!("Failed to restore the primary selection: {e}");
        }
    }

    fn holds_dictation(&self) -> Holds {
        let Some(dictation) = self.wrote().dictation else {
            return Holds::Unknown;
        };
        holds_of(read_within(Marked::Read).read, dictation)
    }

    /// Writes a put-back: as the dictation is written, or, `marked`, with a
    /// password manager's mark beside it (X11 through arboard, which offers
    /// it as KDE's `x-kde-passwordManagerHint`, Wayland through data-control,
    /// `clipboard_snapshot::serve_marked_primary`).
    fn write_put_back(&self, text: &str, marked: bool) -> Result<(), String> {
        if !marked {
            return self.write_text(text);
        }
        if is_wayland() {
            return crate::clipboard_snapshot::serve_marked_primary(text);
        }
        self.with_arboard(|c| {
            c.set()
                .clipboard(LinuxClipboardKind::Primary)
                .exclude_from_history()
                .text(text)
        })
    }

    fn put_back(
        &self,
        saved: SavedPrimary,
        write: impl FnOnce(&str) -> Result<(), String>,
    ) -> Result<(), String> {
        let before = {
            let mut wrote = self.wrote();
            let before = wrote.put_back.take();
            wrote.put_back = Some((hash_of(&saved.text), saved.owner, saved.marked));
            before
        };
        let written = write(&saved.text);
        let mut wrote = self.wrote();
        match written {
            Ok(()) => wrote.dictation = None,
            Err(_) => wrote.put_back = before,
        }
        written
    }

    fn clear(&self, empty: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
        empty()?;
        *self.wrote() = Wrote::default();
        Ok(())
    }

    fn clear_selection(&self) -> Result<(), String> {
        if use_wl_clipboard() {
            let status = Command::new("wl-copy")
                .args(["--primary", "--clear"])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .map_err(|e| format!("Failed to execute wl-copy: {e}"))?;
            return if status.success() {
                Ok(())
            } else {
                Err("wl-copy --primary --clear failed".into())
            };
        }
        self.with_arboard(|c| c.clear_with().clipboard(LinuxClipboardKind::Primary))
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod note_tests;
