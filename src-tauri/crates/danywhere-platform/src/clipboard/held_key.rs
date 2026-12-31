//! DanyWhere: what a paste sends waits as long as the person holds a key it
//! would be lost to (`danywhere_core::own_keys::held_down`): Tauri's shortcuts
//! under X11 have the whole keyboard then. Whether one is held, the app's
//! shortcuts say ([`StepAside::held`](danywhere_core::own_keys::StepAside::held));
//! on macOS and Windows no text ever waits.

use std::time::{Duration, Instant};

use danywhere_core::own_keys::{Going, Why, MODIFIER_POLL};

use crate::platform_host::Host;

/// Whose text a paste puts in, as far as its waits go. A closure that hears
/// the limits is one that never cancels.
pub trait PasteCaller {
    /// The wait for the pastes' turn may still last `limit`, or the turn is
    /// the paste's own and may take that long: the keys typed meanwhile wait
    /// as long (`typed_keys::Keeper::on_step`).
    fn waits(&self, limit: Duration);
    /// The dictation was cancelled: what waits for the person's key doesn't
    /// go in any more.
    fn cancelled(&self) -> bool {
        false
    }
}

impl<F: Fn(Duration)> PasteCaller for F {
    fn waits(&self, limit: Duration) {
        self(limit);
    }
}

/// Whether a text sent now would be lost to a key the person holds.
pub(super) fn text_held(host: &Host) -> bool {
    host.step_aside().held(Going::Text)
}

/// Waits until a text can go out: whether it still is to, the dictation not
/// cancelled meanwhile.
pub(super) fn text_can_go(host: &Host, caller: &dyn PasteCaller) -> bool {
    until_up(host, caller, &mut || text_held(host)).is_ok()
}

/// Waits as long as `held` says that the person holds a key, however long; at
/// once where they hold none. [`Why::Cancelled`] where the dictation was
/// cancelled meanwhile.
pub(crate) fn until_up(
    host: &Host,
    caller: &dyn PasteCaller,
    held: &mut dyn FnMut() -> bool,
) -> Result<(), Why> {
    if !held() {
        return Ok(());
    }
    let since = Instant::now();
    host.while_a_key_is_held(&mut || {
        while held() && !caller.cancelled() {
            std::thread::sleep(MODIFIER_POLL);
        }
    });
    log::info!(
        "What DanyWhere sends waited {} ms for a key the person held",
        since.elapsed().as_millis()
    );
    if caller.cancelled() {
        return Err(Why::Cancelled);
    }
    Ok(())
}
