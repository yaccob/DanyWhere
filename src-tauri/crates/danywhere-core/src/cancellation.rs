//! DanyWhere: waiting for a future while a cancellation may come
//! (`complete_unless_cancelled`), for the dictation's transcription and
//! post-processing.

use std::future::Future;
use std::time::Duration;

/// How often a wait looks whether it was cancelled.
const CANCELLATION_POLL_INTERVAL: Duration = Duration::from_millis(25);

/// `operation`'s output, or `None` as soon as `is_cancelled` says so.
pub(crate) async fn complete_unless_cancelled<F, C>(
    operation: F,
    is_cancelled: C,
) -> Option<F::Output>
where
    F: Future,
    C: Fn() -> bool,
{
    tokio::pin!(operation);

    loop {
        if is_cancelled() {
            return None;
        }

        if let Ok(result) =
            tokio::time::timeout(CANCELLATION_POLL_INTERVAL, operation.as_mut()).await
        {
            return Some(result);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::complete_unless_cancelled;
    use std::future;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;
    use std::thread;
    use std::time::Duration;

    #[test]
    fn completed_operation_returns_its_output() {
        let result =
            crate::runtime::block_on(complete_unless_cancelled(future::ready("done"), || false));

        assert_eq!(result, Some("done"));
    }

    #[test]
    fn pending_operation_stops_after_cancellation() {
        let cancelled = Arc::new(AtomicBool::new(false));
        let cancelled_for_thread = Arc::clone(&cancelled);
        let cancel_thread = thread::spawn(move || {
            thread::sleep(Duration::from_millis(10));
            cancelled_for_thread.store(true, Ordering::Release);
        });

        let result =
            crate::runtime::block_on(complete_unless_cancelled(future::pending::<()>(), || {
                cancelled.load(Ordering::Acquire)
            }));

        cancel_thread.join().unwrap();
        assert_eq!(result, None);
    }
}
