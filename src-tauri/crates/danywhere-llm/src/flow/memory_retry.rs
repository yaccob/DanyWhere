//! DanyWhere: a model on this computer that had too little memory to load
//! or to answer (`FailureReason::TooLittleMemory`): something holds the
//! memory it needs (a game, another model, DanyWhere's own speech model),
//! and may let go of it a moment later. The
//! request is asked once more after [`MEMORY_PAUSE`], within the time limit
//! that is there already; nobody waits longer than before.

use std::future::Future;
use std::time::Duration;

use danywhere_core::llm_timeouts;
use danywhere_core::post_process_failure::FailureReason;
use log::{info, warn};

/// The pause before the second try.
pub const MEMORY_PAUSE: Duration = Duration::from_secs(2);

/// `ask`, and once more after [`MEMORY_PAUSE`] where it failed for too
/// little memory.
///
/// Under a time limit (`llm_timeouts::within_limit_once_ready`, the
/// request's own or the caller's) the pause and the second try together
/// get what is left of it when the first try failed, by the clock: a wait
/// for the local model's server to start again counts here, though not
/// toward the limit itself, so the second try never ends later than the
/// limit would have once the first failed. With less left than the pause,
/// nothing is tried again. A second try that runs out of time ends with
/// the first one's reason. A cancel drops the future, the pause with it.
pub(super) async fn once_more<T, F, Fut>(mut ask: F) -> Result<T, FailureReason>
where
    F: FnMut() -> Fut,
    Fut: Future<Output = Result<T, FailureReason>>,
{
    let first = ask().await;
    if !matches!(first, Err(FailureReason::TooLittleMemory)) {
        return first;
    }
    let left = llm_timeouts::time_left();
    if left.is_some_and(|left| left <= MEMORY_PAUSE) {
        warn!("The model on this computer had too little memory; no time is left to try again");
        return first;
    }
    warn!("The model on this computer had too little memory; trying once more in {MEMORY_PAUSE:?}");
    let again = async {
        tokio::time::sleep(MEMORY_PAUSE).await;
        ask().await
    };
    let second = match left {
        Some(left) => tokio::time::timeout(left, again)
            .await
            .unwrap_or(Err(FailureReason::TooLittleMemory)),
        None => again.await,
    };
    match &second {
        Ok(_) => info!("The model on this computer answered when asked once more"),
        Err(reason) => warn!("Asked once more, the model on this computer failed ({reason:?})"),
    }
    second
}
