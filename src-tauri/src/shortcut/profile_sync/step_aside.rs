//! DanyWhere: the profile's shortcuts stepping aside for a key of
//! DanyWhere's own (`danywhere_core::own_keys`): taken off on the
//! shortcuts' thread for the moment of the key, or of DanyWhere's
//! modifiers alone where the shortcuts hear them, and put back after it.

use std::sync::Mutex;
use std::time::Duration;

use tauri::AppHandle;

use super::{app_work, asked, lock, pass, Following, ShortcutWork, FOLLOWING, WAIT_LIMIT};
use crate::shortcut::backend::ShortcutBackend;
use danywhere_core::workflow::decide::{said_id, Said};

/// DanyWhere: takes off the shortcuts registered now that would hear `key`,
/// for the moment of a key of DanyWhere's (`shortcut::step_aside`); waits
/// for the shortcuts' thread at most [`WAIT_LIMIT`], and fails after it.
pub fn take_off(
    app: &AppHandle,
    key: danywhere_core::append_text::AppendKey,
) -> Result<bool, String> {
    take_off_those(
        app,
        "take shortcuts off for a key of DanyWhere's",
        move |combination| danywhere_core::own_keys::heard_by(combination, key),
    )
}

/// DanyWhere: takes off the shortcuts registered now on modifiers alone that
/// DanyWhere's `modifiers` set off by themselves and the person doesn't
/// hold (`own_keys::ModifiersAside::takes_off`), for the moment those go
/// out by a way the shortcuts hear (dotool or ydotool under handy-keys on
/// Linux); waits for the shortcuts' thread at most [`WAIT_LIMIT`], and
/// fails after it, while the taking off runs there all the same
/// ([`take_off_modifiers_on`]).
pub fn take_off_modifiers(
    app: &AppHandle,
    own: Option<&danywhere_core::own_keys::OwnKeys>,
    modifiers: danywhere_core::key_combo::Modifiers,
) -> Result<bool, String> {
    let backend_app = app.clone();
    take_off_modifiers_on(
        &app_work(app),
        &FOLLOWING,
        WAIT_LIMIT,
        move || crate::shortcut::backend::active(&backend_app),
        own.cloned(),
        modifiers,
    )
}

/// [`take_off_modifiers`] on the thread `work`, with the table `following`
/// and the backend `backend` gives there, waiting at most `limit`. The
/// person's keyboard is read there right before the taking off, and the
/// ledger `own` hears there of each shortcut that went, whenever the job
/// runs and also where the backend refused one after others went, and of
/// one whose taking off the backend gave up waiting for once the backend
/// carried it out (`own_keys::modifiers_step_aside`,
/// `backend::Unregistered`): a hold the person pressed meanwhile
/// gets its release, which handy-keys never reports once the shortcut is
/// registered again. The table is locked only while the backend takes the
/// shortcuts off, not while the keyboard is read or the ledger told.
pub(crate) fn take_off_modifiers_on(
    work: &ShortcutWork,
    following: &'static Mutex<Following>,
    limit: Duration,
    backend: impl FnOnce() -> Box<dyn ShortcutBackend> + Send + 'static,
    own: Option<danywhere_core::own_keys::OwnKeys>,
    modifiers: danywhere_core::key_combo::Modifiers,
) -> Result<bool, String> {
    asked(
        work,
        following,
        "take shortcuts off for modifiers of DanyWhere's",
        limit,
        move |following| {
            let backend = backend();
            danywhere_core::own_keys::modifiers_step_aside(own.as_ref(), modifiers, |aside| {
                lock(following).take_off_noting(backend.as_ref(), |binding| {
                    aside.takes_off(&binding.current_binding)
                })
            })
        },
    )
    .unwrap_or_else(|| Err("the shortcuts' thread didn't answer in time".to_string()))
}

/// Takes off the shortcuts registered now whose combination `hears` says,
/// on the shortcuts' thread, waiting for it at most [`WAIT_LIMIT`].
fn take_off_those(
    app: &AppHandle,
    what: &'static str,
    hears: impl Fn(&str) -> bool + Send + 'static,
) -> Result<bool, String> {
    let backend_app = app.clone();
    take_off_those_on(
        &app_work(app),
        &FOLLOWING,
        what,
        WAIT_LIMIT,
        move || crate::shortcut::backend::active(&backend_app),
        hears,
    )
}

/// [`take_off_those`] on the thread `work`, with the table `following` and
/// the backend `backend` gives there, waiting at most `limit`.
pub(crate) fn take_off_those_on(
    work: &ShortcutWork,
    following: &'static Mutex<Following>,
    what: &'static str,
    limit: Duration,
    backend: impl FnOnce() -> Box<dyn ShortcutBackend> + Send + 'static,
    hears: impl Fn(&str) -> bool + Send + 'static,
) -> Result<bool, String> {
    asked(work, following, what, limit, move |following| {
        let backend = backend();
        lock(following).take_off(backend.as_ref(), |binding| hears(&binding.current_binding))
    })
    .unwrap_or_else(|| Err("the shortcuts' thread didn't answer in time".to_string()))
}

/// DanyWhere: whether a shortcut registered now would hear `key`, asked
/// where nothing can be taken off (the main thread): never waiting for the
/// lock, which a pass holds while a registration may wait for the main
/// thread; `None` while a pass holds it.
pub fn lies_on(key: danywhere_core::append_text::AppendKey) -> Option<bool> {
    let following = match FOLLOWING.try_lock() {
        Ok(following) => following,
        Err(std::sync::TryLockError::Poisoned(poisoned)) => poisoned.into_inner(),
        Err(std::sync::TryLockError::WouldBlock) => return None,
    };
    Some(
        following
            .lies_on(|binding| danywhere_core::own_keys::heard_by(&binding.current_binding, key)),
    )
}

/// DanyWhere: registers what [`take_off`] took off, where it is still
/// wanted now: not an end shortcut whose recording ended meanwhile, and as
/// the settings are now; on the shortcuts' thread, then `after`. Waits for
/// it at most [`WAIT_LIMIT`].
pub fn put_back(app: &AppHandle, after: impl FnOnce() + Send + 'static) {
    let work = app_work(app);
    let app = app.clone();
    put_back_on(&work, &FOLLOWING, WAIT_LIMIT, move |following| {
        lock(following).put_back();
        once_more_if_failed(|| pass(&app, following));
        after();
    });
}

/// [`put_back`] on the thread `work`, with the table `following`: `back`
/// lets go of what was taken off and registers what is wanted now. Waits
/// at most `limit`.
pub(crate) fn put_back_on(
    work: &ShortcutWork,
    following: &'static Mutex<Following>,
    limit: Duration,
    back: impl FnOnce(&'static Mutex<Following>) + Send + 'static,
) {
    asked(work, following, "put shortcuts back", limit, back);
}

/// DanyWhere: runs `sync` once more at once when it left a shortcut
/// unregistered, so a registration that failed in the moment of a key of
/// DanyWhere's doesn't stay off until the next pass. What still failed.
pub(super) fn once_more_if_failed(
    mut sync: impl FnMut() -> Vec<(String, String)>,
) -> Vec<(String, String)> {
    let failed = sync();
    if failed.is_empty() {
        return failed;
    }
    let said = said_failures(&failed);
    log::warn!("Shortcuts not back after a key of DanyWhere's, trying again: {said:?}");
    let still = sync();
    if !still.is_empty() {
        let said = said_failures(&still);
        log::error!("Shortcuts still not back after a key of DanyWhere's: {said:?}");
    }
    still
}

/// The bindings that `failed` to register, each with its error, as they may be
/// written.
fn said_failures(failed: &[(String, String)]) -> Vec<(Said, Said)> {
    let said = |(id, error): &(String, String)| (said_id(id), Said::of(id, error));
    failed.iter().map(said).collect()
}

#[cfg(test)]
mod tests;
