//! DanyWhere: the selection on Linux, from the primary selection (the
//! platform package, WP-A). The cursor isn't moved on Linux yet ("Später für
//! Linux" in the plan): `cursor_at_end` is `Unknown` there. Switched off for
//! now (`super::wanted`, review of 2026-11-30): the primary selection would
//! go out without the checks for excluded applications and password fields.

use super::reader::PrimaryMemory;
use danywhere_core::text_selection::{SelectedText, SelectionSource};

/// The primary selection the last dictation saw.
static PRIMARY: PrimaryMemory = PrimaryMemory::new();

/// The primary selection, when it changed since the last dictation: it can
/// still hold a highlight made long ago in another window, and DanyWhere's
/// own Shift+Insert paste puts it back afterwards (`clipboard`). Not read on
/// GNOME under Wayland: without the data-control protocol `wl-paste` opens a
/// surface of its own to get the focus, which would take it from the window
/// the dictation goes to (the plan: measure first or leave it out). Linux
/// tells no application in front (`window_capture`), so the selection has
/// neither app id nor name, and excluded applications can't apply.
pub(super) fn read() -> Option<SelectedText> {
    if crate::utils::is_gnome_wayland() {
        log::debug!("Selection: GNOME on Wayland; the primary selection isn't read");
        return None;
    }
    let text = crate::primary_selection::read()?;
    if !PRIMARY.is_new(&text) {
        log::debug!("Selection: the primary selection is the last dictation's; not taken");
        return None;
    }
    SelectedText::new(&text, SelectionSource::Primary, ("", ""), None)
}
