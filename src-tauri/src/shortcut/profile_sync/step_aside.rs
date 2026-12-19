//! DanyWhere: the profile's shortcuts stepping aside for a key of
//! DanyWhere's own (`danywhere_core::own_keys`): taken off on the
//! shortcuts' thread for the moment of the key, or of DanyWhere's
//! modifiers alone where the shortcuts hear them, and put back after it.

use tauri::AppHandle;

use super::{app_work, asked, lock, pass, FOLLOWING, WAIT_LIMIT};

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
/// DanyWhere's modifiers set off by themselves and the person doesn't hold
/// (`own_keys::ModifiersAside::takes_off`), for the moment those go out by
/// a way the shortcuts hear (dotool or ydotool under handy-keys on Linux);
/// as [`take_off`] otherwise.
pub fn take_off_modifiers(
    app: &AppHandle,
    aside: &danywhere_core::own_keys::ModifiersAside,
) -> Result<bool, String> {
    let aside = aside.clone();
    take_off_those(
        app,
        "take shortcuts off for modifiers of DanyWhere's",
        move |combination| aside.takes_off(combination),
    )
}

/// Takes off the shortcuts registered now whose combination `hears` says,
/// on the shortcuts' thread, waiting for it at most [`WAIT_LIMIT`].
fn take_off_those(
    app: &AppHandle,
    what: &'static str,
    hears: impl Fn(&str) -> bool + Send + 'static,
) -> Result<bool, String> {
    let work = app_work(app);
    let app = app.clone();
    asked(&work, &FOLLOWING, what, WAIT_LIMIT, move |following| {
        let backend = crate::shortcut::backend::active(&app);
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
    asked(
        &work,
        &FOLLOWING,
        "put shortcuts back",
        WAIT_LIMIT,
        move |following| {
            lock(following).put_back();
            once_more_if_failed(|| pass(&app, following));
            after();
        },
    );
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
    log::warn!("Shortcuts not back after a key of DanyWhere's, trying again: {failed:?}");
    let still = sync();
    if !still.is_empty() {
        log::error!("Shortcuts still not back after a key of DanyWhere's: {still:?}");
    }
    still
}
