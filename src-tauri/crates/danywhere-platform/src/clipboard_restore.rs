//! DanyWhere: puts the user's clipboard back once the app in front could
//! pick up a pasted dictation (ROADMAP 0.9.2, point 5).
//!
//! A paste through the clipboard only queues the paste keys: the app in
//! front reads the clipboard whenever it gets to them, and nothing tells
//! DanyWhere when that was. The old content used to come back after a fixed
//! delay ("Paste Delay (After)", 60 ms on macOS and Windows), so an app that
//! was slow under load pasted the old content instead of the dictation
//! (TextEdit at a load of 70, 2026-12-05). Now the paste returns as soon as
//! the keys are out, and the old content comes back in the background after
//! [`PICKUP_WINDOW`], unless something else was put on the clipboard
//! meanwhile: the user copied, or DanyWhere left the dictation there on
//! purpose. The clipboard's change count tells (`PlatformHost::
//! clipboard_change_count`); where the platform has none (GNOME on
//! Wayland), the paste puts the old content back itself, after its fixed
//! delay, as before.
//!
//! Why not the receipt-sequenced paste (`paste_tx`, "Reliable Paste" in
//! Debug), which hears when the clipboard is read? It came from Handy as a
//! beta and was never on by default there: on macOS only the first read is
//! reported, so a clipboard manager reading first ends the wait early, and
//! the transcript is a promise the app's main thread has to serve, which
//! every app in front reads its own way. Handy's own fix (branch
//! `reliable-paste-restore-delay`, 2026-11-15) restores in the background
//! after a second as well. Making the promise the default would need a check
//! in real apps first.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use log::info;

use crate::clipboard::{paste_lock, restore_clipboard, save_clipboard, SavedClipboard};
use crate::clipboard::{PasteLock, Waits, PASTE_WAITS};
use crate::clipboard_copy::own_changes::OwnChanges;
use crate::platform_host::{Host, PlatformHost};

/// How long the old clipboard stays away after the paste keys at least: the
/// time an app in front gets to pick up the dictation. Handy chose a second
/// for the same fix; at a load of 70, half a second sufficed in 25 of 25
/// pastes into TextEdit (2026-12-05).
pub const PICKUP_WINDOW: Duration = Duration::from_secs(1);

/// The clipboard a paste puts back once its window is over. The app keeps
/// one in its state ([`PlatformHost::pending_restore`]).
#[derive(Default)]
pub struct PendingRestore {
    slot: Mutex<Option<Pending>>,
    next_id: AtomicU64,
    /// DanyWhere's own writes while a copy waits (`clipboard_copy`).
    pub(crate) own: OwnChanges,
    /// One more with every copy that went on the clipboard without waiting
    /// for the paste under way any longer ([`copy_went_over`]).
    copied_over: AtomicU64,
}

/// One paste's restore.
struct Pending {
    /// Tells this paste's restore from a later one's.
    id: u64,
    /// What the clipboard held before the paste.
    saved: SavedClipboard,
    /// The clipboard's change count with the dictation on it.
    change_count: i64,
    /// When the app in front had its time to pick up the dictation.
    due: Instant,
}

impl PendingRestore {
    fn lock(&self) -> std::sync::MutexGuard<'_, Option<Pending>> {
        self.slot.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether no restore is pending.
    #[cfg(test)]
    pub(crate) fn is_idle(&self) -> bool {
        self.lock().is_none()
    }
}

/// The clipboard a new paste is to put back. While an earlier paste's
/// restore is pending and the clipboard still holds that dictation, it is
/// the clipboard that restore would bring back; otherwise what the
/// clipboard holds now. Ends the pending restore either way: the new paste
/// takes it over. Says whether what it gives is that restore's
/// ([`Saved::taken_over`]).
pub(crate) fn take_saved(host: &dyn PlatformHost) -> Saved {
    let pending = host.pending_restore().and_then(|slot| slot.lock().take());
    match pending {
        Some(p) if host.clipboard_change_count() == Some(p.change_count) => Saved {
            clipboard: p.saved,
            taken_over: true,
        },
        _ => Saved {
            clipboard: save_clipboard(host),
            taken_over: false,
        },
    }
}

/// What [`take_saved`] gives a paste to put back.
pub(crate) struct Saved {
    pub clipboard: SavedClipboard,
    /// It is an earlier paste's restore, taken over: its dictation is
    /// written as [`crate::clipboard_copy::OwnWrite::PastedOver`].
    pub taken_over: bool,
}

/// After a paste whose keys went out: puts `saved` back `wait` from now, in
/// the background, if the clipboard's change count is still `change_count`
/// then. Gives `saved` back when the host can't do that (no change count or
/// no place for it), and the caller puts it back itself.
pub(crate) fn schedule(
    host: &Host,
    saved: SavedClipboard,
    change_count: Option<i64>,
    wait: Duration,
) -> Result<(), SavedClipboard> {
    schedule_with(host, saved, change_count, wait, paste_lock(), RESTORE_WAITS)
}

/// How long a restore waits for the pastes' turn behind a holder: as a
/// paste does.
pub(crate) const RESTORE_WAITS: Waits = PASTE_WAITS;

/// [`schedule`] on `lock`, waiting for its turn as `waits` allow.
pub(crate) fn schedule_with(
    host: &Host,
    saved: SavedClipboard,
    change_count: Option<i64>,
    wait: Duration,
    lock: &'static PasteLock,
    waits: Waits,
) -> Result<(), SavedClipboard> {
    let (Some(change_count), Some(pending)) = (change_count, host.pending_restore()) else {
        return Err(saved);
    };
    let id = pending.next_id.fetch_add(1, Ordering::Relaxed);
    *pending.lock() = Some(Pending {
        id,
        saved,
        change_count,
        due: Instant::now() + wait,
    });
    info!("Putting the previous clipboard back in {wait:?}, once the app in front could pick up the dictation");

    let host = host.clone();
    thread::spawn(move || {
        thread::sleep(wait);
        // The paste lock first, as pastes take it before this slot: a paste
        // or a copy under way finishes before the restore, and takes it over.
        // Behind a holder that keeps the turn past what it said, the restore
        // goes on without it, as a paste behind it would give up: a paste
        // that took this restore over has it out of the slot already, and
        // one that wrote the clipboard changed its count, so nothing comes
        // back over a dictation (`put_back`).
        let turn = lock.take_plain_within(waits);
        if turn.is_none() {
            log::warn!(
                "A paste holds its turn past its own limit; putting the previous clipboard back without waiting for it any longer"
            );
        }
        let Some(pending) = host.pending_restore() else {
            return;
        };
        let mut slot = pending.lock();
        let Some(p) = slot.take_if(|p| p.id == id) else {
            return;
        };
        put_back(&*host, p);
    });
    Ok(())
}

/// Puts a pending restore's clipboard back at once: before the
/// receipt-sequenced paste, which saves and restores the clipboard itself
/// (`clipboard::paste_as_configured`), and when DanyWhere quits. Call with the paste lock
/// held where one is.
pub fn settle_now(host: &dyn PlatformHost) {
    let Some(pending) = host.pending_restore() else {
        return;
    };
    let mut slot = pending.lock();
    if let Some(p) = slot.take() {
        put_back(host, p);
    }
}

/// Something the person copied is on the clipboard now
/// (`clipboard_copy`): a restore still due doesn't come over it. Call with
/// the paste lock held.
pub(crate) fn forget(host: &dyn PlatformHost) {
    let Some(pending) = host.pending_restore() else {
        return;
    };
    if pending.lock().take().is_some() {
        info!("A copy came before the previous clipboard was put back; the copy stays");
    }
}

/// Until when the app in front may still be picking up a pasted dictation
/// whose restore is pending: a copy waits for it (`clipboard_copy`).
pub(crate) fn pickup_until(host: &dyn PlatformHost) -> Option<Instant> {
    let pending = host.pending_restore()?;
    let due = pending.lock().as_ref().map(|p| p.due);
    due
}

/// Whether a paste's clipboard is still to be put back: a restart now
/// would put it back at once (`settle_now` at the app's end), before a
/// slow application in front read the dictation (`updates::replaced`).
pub fn restore_pending(host: &dyn PlatformHost) -> bool {
    pickup_until(host).is_some()
}

/// How many copies went on the clipboard without waiting for a paste any
/// longer: a paste that sees this move while it runs puts nothing back.
pub(crate) fn copied_over(host: &dyn PlatformHost) -> u64 {
    host.pending_restore()
        .map_or(0, |pending| pending.copied_over.load(Ordering::SeqCst))
}

/// A copy goes on the clipboard while a paste still holds it, past the
/// copy's wait (`clipboard_copy`): that paste puts nothing back over it,
/// nor does a restore still due.
pub(crate) fn copy_went_over(host: &dyn PlatformHost) {
    if let Some(pending) = host.pending_restore() {
        pending.copied_over.fetch_add(1, Ordering::SeqCst);
    }
    forget(host);
}

/// Puts `p`'s clipboard back, unless something else was put on the
/// clipboard since its paste.
fn put_back(host: &dyn PlatformHost, p: Pending) {
    if host.clipboard_change_count() == Some(p.change_count) {
        restore_clipboard(host, &p.saved);
        info!("Put the previous clipboard back");
    } else {
        info!("The clipboard changed since the paste; leaving it as it is");
    }
}

/// How long after the paste keys the old clipboard comes back in the
/// background: "Paste Delay (After)", but never before the app in front
/// could pick up the dictation.
pub(crate) fn wait_after_keys(paste_delay_after: Duration, pickup_window: Duration) -> Duration {
    paste_delay_after.max(pickup_window)
}

#[cfg(test)]
mod tests;
