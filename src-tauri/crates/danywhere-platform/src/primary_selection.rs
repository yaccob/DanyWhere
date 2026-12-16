//! The Linux PRIMARY selection (the text last highlighted, pasted with
//! middle-click). Shift+Insert reads it instead of the clipboard in many
//! terminals (kitty, Ghostty, Alacritty, foot, xterm, VTE/GNOME Terminal),
//! while GUI apps read the clipboard. Writing the transcript to both lets one
//! Shift+Insert paste it everywhere.
//!
//! DanyWhere: one reader for every use ([`read_now`]): the paste's saving
//! of the selection before it writes the transcript ([`read`]) and "Add
//! Selected Text" ([`on_request`], the core's
//! `selection_request::primary`), which isn't asked yet
//! (`selection_request::reads_on_request`). It reads on X11 with a link of its own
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
//! What DanyWhere wrote last is noted ([`is_own`]), so a request never takes
//! it for the person's selection.

use log::{debug, warn};
use std::hash::{Hash, Hasher};
use std::io::Read;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use danywhere_core::selection_request::primary::{
    ClipboardSince, PrimaryPort, PrimaryRead, READ_LIMIT,
};
use danywhere_core::selection_request::SelectionAnswer;

use crate::clipboard_snapshot::bounded::{run_within, OutOfTime};
use crate::clipboard_snapshot::Limits;

use crate::tool_lookup::is_installed;
use crate::utils::is_wayland;
use arboard::{ClearExtLinux, Clipboard, GetExtLinux, LinuxClipboardKind, SetExtLinux};

/// A frozen selection owner must not hang the paste: wl-paste waits for it.
const READ_TIMEOUT: Duration = READ_LIMIT;

/// arboard serves X11 selections from a background context that lives as
/// long as a `Clipboard` does, so keep one for the life of the process.
static ARBOARD: Mutex<Option<Clipboard>> = Mutex::new(None);

fn with_arboard<T>(
    f: impl FnOnce(&mut Clipboard) -> Result<T, arboard::Error>,
) -> Result<T, String> {
    let mut guard = ARBOARD.lock().unwrap_or_else(|e| e.into_inner());
    if guard.is_none() {
        *guard = Some(Clipboard::new().map_err(|e| format!("Failed to open clipboard: {e}"))?);
    }
    f(guard.as_mut().expect("initialized above")).map_err(|e| e.to_string())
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

/// The primary selection now, with its owner as far as the session tells;
/// [`PrimaryRead::NoAnswer`] once [`READ_LIMIT`] is over, whatever its
/// owner does.
pub fn read_now() -> PrimaryRead {
    match run_within("primary-selection", LIMITS, |budget| {
        Some(crate::clipboard_snapshot::primary(budget))
    }) {
        Ok(Some(read)) => read,
        Ok(None) | Err(OutOfTime) => {
            log::info!("The primary selection's owner didn't hand it over within {READ_LIMIT:?}");
            PrimaryRead::NoAnswer
        }
    }
}

/// The current PRIMARY text, or `None` when it is empty, not text, or
/// unreadable: [`read_now`], and where the compositor offers it no other
/// way, `wl-paste --primary` or arboard, as before.
pub fn read() -> Option<String> {
    let text = match read_now() {
        PrimaryRead::Text { text, .. } => Some(text),
        PrimaryRead::NotOffered if use_wl_clipboard() => read_via_wl_paste(),
        PrimaryRead::NotOffered => {
            with_arboard(|c| c.get().clipboard(LinuxClipboardKind::Primary).text())
                .map_err(|e| debug!("No primary selection to save: {e}"))
                .ok()
        }
        _ => None,
    };
    text.filter(|t| !t.is_empty())
}

/// A hash of the text DanyWhere put on PRIMARY last; 0 for none.
static OWN_TEXT: AtomicU64 = AtomicU64::new(0);

fn hash_of(text: &str) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    text.hash(&mut hasher);
    hasher.finish().max(1)
}

/// Whether `text` is what DanyWhere put on PRIMARY last: a transcript for
/// Shift+Insert, or the earlier selection it put back.
pub fn is_own(text: &str) -> bool {
    let own = OWN_TEXT.load(Ordering::SeqCst);
    own != 0 && own == hash_of(text)
}

/// The answer to "Add to Context" and "Add to Text" on Linux: the primary selection, not
/// from an application in `excluded`.
pub fn on_request(excluded: &[String]) -> SelectionAnswer {
    danywhere_core::selection_request::primary::answer(&PrimaryOnRequest, excluded)
}

/// "Add to Context" and "Add to Text" on Linux: the core's port over [`read_now`].
pub struct PrimaryOnRequest;

impl PrimaryPort for PrimaryOnRequest {
    fn read(&self) -> PrimaryRead {
        read_now()
    }

    fn own_text(&self, text: &str) -> bool {
        is_own(text)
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

/// Puts `text` on PRIMARY: with wl-copy where it is used, the text on its
/// standard input (`crate::wl_copy`), else, or where wl-copy fails, through
/// arboard.
pub fn write(text: &str) -> Result<(), String> {
    let written = write_text(text);
    if written.is_ok() {
        OWN_TEXT.store(hash_of(text), Ordering::SeqCst);
    }
    written
}

fn write_text(text: &str) -> Result<(), String> {
    if use_wl_clipboard() {
        let Err(tool) = crate::wl_copy::write(&["--primary"], text) else {
            return Ok(());
        };
        return with_arboard(|c| c.set().clipboard(LinuxClipboardKind::Primary).text(text))
            .map_err(|plugin| {
                format!(
                    "{tool} (does the compositor support the primary selection?); arboard: {plugin}"
                )
            });
    }
    with_arboard(|c| c.set().clipboard(LinuxClipboardKind::Primary).text(text))
}

/// Puts back what [`read`] saved, or empties PRIMARY if there was nothing.
pub fn restore(saved: Option<String>) {
    let result = match saved {
        Some(text) => write(&text),
        None => clear(),
    };
    if let Err(e) = result {
        warn!("Failed to restore the primary selection: {e}");
    }
}

fn clear() -> Result<(), String> {
    OWN_TEXT.store(0, Ordering::SeqCst);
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
    with_arboard(|c| c.clear_with().clipboard(LinuxClipboardKind::Primary))
}

#[cfg(test)]
mod tests;
