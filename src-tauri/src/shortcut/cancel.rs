//! Whether the cancel shortcut is registered with the backend now, kept in
//! Tauri's state ([`CancelShortcut`]). Its lock also puts the passes that change
//! that one after the other: a pass holds it while it asks the backend.

use std::sync::{Mutex, MutexGuard, TryLockError};

/// Whether the cancel shortcut is registered with the backend now. The app
/// keeps one in Tauri's state; Linux registers no cancel shortcut, so there
/// it stays `false`.
pub(crate) struct CancelShortcut {
    registered: Mutex<bool>,
}

impl CancelShortcut {
    /// Nothing registered yet.
    pub(crate) const fn new() -> Self {
        Self {
            registered: Mutex::new(false),
        }
    }

    /// One pass that may register or unregister the shortcut: holds the
    /// lock until the guard goes, so passes come one after the other. A
    /// poisoned lock is taken all the same.
    #[cfg_attr(target_os = "linux", allow(dead_code))]
    pub(crate) fn pass(&self) -> MutexGuard<'_, bool> {
        self.registered
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Whether it is registered, never waiting for a pass: `None` while one
    /// holds the lock.
    #[cfg_attr(target_os = "linux", allow(dead_code))]
    pub(crate) fn registered_now(&self) -> Option<bool> {
        match self.registered.try_lock() {
            Ok(registered) => Some(*registered),
            Err(TryLockError::Poisoned(poisoned)) => Some(*poisoned.into_inner()),
            Err(TryLockError::WouldBlock) => None,
        }
    }
}

#[cfg(test)]
mod tests;
