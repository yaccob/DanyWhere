//! Linux: the whole clipboard as a paste saves and offers it back, where
//! DanyWhere can hold several targets at once.
//!
//! - X11 ([`x11`]): DanyWhere reads every target the selection's owner
//!   offers, and afterwards becomes the owner itself and serves them, each
//!   with its type and format, large ones in increments (INCR).
//! - Wayland with the data-control protocol ([`wayland`]; KDE Plasma,
//!   Sway, Hyprland and other wlroots compositors): every MIME type is read
//!   and offered back through wl-clipboard-rs.
//! - Wayland without it (GNOME, whose Mutter has no data-control protocol):
//!   a program outside the window in front can't read the clipboard's other
//!   types there, so the paste saves text or an image as before
//!   ([`Way::TextOrImage`]).
//!
//! Who holds the clipboard tells, as the change count does on macOS and
//! Windows, whether a dictation is still on it: each offer of DanyWhere's
//! gets a number of its own, which [`change_count`] gives while that offer
//! holds the clipboard, and 0 once another program took it.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::OnceLock;

use super::bounded::{read_within, Budget};
use super::linux_targets::{dictation_offers, offers_of, Way};
use super::{ClipboardSnapshot, LIMITS};
use danywhere_core::selection_request::primary::PrimaryRead;

mod wayland;
mod x11;

#[cfg(test)]
mod tests;

/// The number of the next offer of DanyWhere's.
static NEXT_OFFER: AtomicU64 = AtomicU64::new(1);
/// The number of DanyWhere's offer that holds the clipboard; 0 while
/// another program's does, or nobody's.
static HOLDING: AtomicU64 = AtomicU64::new(0);

/// A number for a new offer.
fn new_offer() -> u64 {
    NEXT_OFFER.fetch_add(1, Ordering::SeqCst)
}

/// The offer numbered `offer` holds the clipboard now.
fn holds(offer: u64) {
    HOLDING.store(offer, Ordering::SeqCst);
}

/// The offer numbered `offer` lost the clipboard, if it still held it.
fn lost(offer: u64) {
    let _ = HOLDING.compare_exchange(offer, 0, Ordering::SeqCst, Ordering::SeqCst);
}

/// The number of the offer that holds the clipboard, as DanyWhere last
/// heard; 0 for none of its own.
fn holding() -> u64 {
    HOLDING.load(Ordering::SeqCst)
}

/// The way of this session, found once: the session's kind doesn't change
/// while the app runs.
pub fn way() -> Way {
    static WAY: OnceLock<Way> = OnceLock::new();
    *WAY.get_or_init(|| {
        let display = std::env::var_os("DISPLAY").is_some_and(|d| !d.is_empty());
        let way =
            super::linux_targets::way(crate::utils::is_wayland(), wayland::data_control, display);
        log::info!("The clipboard is saved and put back on Linux by way of {way:?}");
        way
    })
}

/// Whether this session saves the whole clipboard.
pub fn whole_clipboard() -> bool {
    way() != Way::TextOrImage
}

/// Everything on the clipboard within [`LIMITS`]; none on the way of text
/// and images, or past a limit.
pub fn capture_general() -> Option<ClipboardSnapshot> {
    match way() {
        Way::X11 => read_within(LIMITS, x11::capture),
        Way::WaylandDataControl => read_within(LIMITS, wayland::capture),
        Way::TextOrImage => None,
    }
}

/// Puts `snapshot` back; an empty one empties the clipboard.
pub fn write_back_general(snapshot: &ClipboardSnapshot) -> Result<(), String> {
    if snapshot.is_empty() {
        return match way() {
            Way::X11 => x11::clear(),
            Way::WaylandDataControl => wayland::clear(),
            Way::TextOrImage => Err("this session doesn't save the whole clipboard".into()),
        };
    }
    let offers = offers_of(snapshot);
    match way() {
        Way::X11 => x11::serve(offers),
        Way::WaylandDataControl => wayland::serve(offers),
        Way::TextOrImage => Err("this session doesn't save the whole clipboard".into()),
    }
}

/// Puts a dictation on the clipboard; a `transient` one carries KDE's mark.
pub fn write_dictation_general(text: &str, transient: bool) -> Result<(), String> {
    let offers = dictation_offers(text, transient);
    match way() {
        Way::X11 => x11::serve(offers),
        Way::WaylandDataControl => wayland::serve(offers),
        Way::TextOrImage => Err("this session doesn't save the whole clipboard".into()),
    }
}

/// The number of DanyWhere's offer that holds the clipboard, 0 while
/// another program's does; none on the way of text and images.
pub fn change_count() -> Option<i64> {
    let offer = match way() {
        Way::X11 => x11::holding_offer(),
        Way::WaylandDataControl => holding(),
        Way::TextOrImage => return None,
    };
    i64::try_from(offer).ok()
}

/// What a read of the primary selection does with a text that carries a
/// password manager's mark ([`super::linux_targets::marked_secret`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Marked {
    /// Reads no such text: [`PrimaryRead::Secret`]. "Add to Text" and
    /// "Add to Context".
    Refuse,
    /// Reads it all the same, saying that it was marked: the paste's
    /// saving, which puts it back after the dictation.
    Read,
}

/// What a read of the primary selection found, and whether its owner
/// offered it with a password manager's mark.
#[derive(Debug, PartialEq, Eq)]
pub struct PrimaryFound {
    pub read: PrimaryRead,
    pub marked: bool,
}

impl PrimaryFound {
    fn unmarked(read: PrimaryRead) -> Self {
        Self {
            read,
            marked: false,
        }
    }
}

/// The primary selection's text within `budget`, with its owner as far as
/// the session tells: on Wayland through the data-control protocol
/// (`wayland::primary`), else on X11 (`x11::primary`). Both ask for the
/// offered types first, and read no text with a password manager's mark
/// where `marked` refuses it.
pub fn primary(budget: &mut Budget, marked: Marked) -> PrimaryFound {
    if crate::utils::is_wayland() {
        wayland::primary(budget, marked)
    } else if std::env::var_os("DISPLAY").is_some_and(|d| !d.is_empty()) {
        x11::primary::read(budget, marked)
    } else {
        PrimaryFound::unmarked(PrimaryRead::NoDisplay)
    }
}

/// Wayland: puts `text` on the primary selection with a password manager's
/// mark (`wayland::serve_marked_primary`); an error where the compositor
/// has no data-control for it, or the session isn't Wayland's.
pub fn serve_marked_primary(text: &str) -> Result<(), String> {
    if !crate::utils::is_wayland() {
        return Err("Not a Wayland session".into());
    }
    wayland::serve_marked_primary(text)
}

/// Whether this session has a primary selection a program can read
/// without a window in front of its own: X11 always, Wayland where the
/// compositor offers it through data-control (not GNOME's Mutter). Asks the
/// compositor and waits for its answer; the caller bounds the wait.
pub fn primary_offered() -> bool {
    if crate::utils::is_wayland() {
        wayland::primary_offered()
    } else {
        std::env::var_os("DISPLAY").is_some_and(|d| !d.is_empty())
    }
}

/// Whether nobody holds the clipboard; an error on the way of text and
/// images, which can't tell.
pub fn is_empty() -> Result<bool, String> {
    match way() {
        Way::X11 => x11::is_empty(),
        Way::WaylandDataControl => wayland::is_empty(),
        Way::TextOrImage => Err("this platform can't tell an empty clipboard".into()),
    }
}
