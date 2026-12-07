//! The process's one async runtime, owned by the core.
//!
//! The core and the adapters start async work from threads of every kind:
//! from Tauri's async commands (on a worker of the runtime), but also from
//! the shortcut handler's thread and DanyWhere's other plain `std` threads,
//! which run outside any runtime. `tokio::spawn` and
//! `tokio::runtime::Handle::current()` panic there, so tokio's free functions
//! are no drop-in. Until now this code used `tauri::async_runtime`, which
//! builds a runtime on first use and works from any thread. The core must not
//! depend on Tauri, so it owns that runtime here instead, built as Tauri's
//! default one is, and the app hands it to Tauri at its start
//! (`tauri::async_runtime::set` in `run`): Tauri and the core share one
//! runtime, as before.
//!
//! One thing runs beside it, on a thread and a small runtime of its own: the
//! app's session with a DanyWhere server
//! (`danywhere_transcription::server_client`). A task of this runtime keeps
//! its thread while it transcribes a recording, and what that thread wakes
//! or starts waits for it; the session must not.
//!
//! The functions mirror Tauri's: [`spawn`], [`spawn_blocking`] and
//! [`block_on`] work from any thread outside the runtime and return tokio's
//! [`JoinHandle`], whose error is tokio's `JoinError` (Tauri's error showed
//! the same text).

use std::future::Future;
use std::sync::OnceLock;

use tokio::runtime::{Handle, Runtime};

pub use tokio::task::JoinHandle;

static RUNTIME: OnceLock<Runtime> = OnceLock::new();

/// The runtime, built on first use as Tauri's default one is
/// (`tokio::runtime::Runtime::new`: the multi-threaded scheduler with every
/// driver enabled) and kept for the life of the process.
///
/// The app builds it at its start, before any logger is installed: building
/// it logs at Trace level, and a log target that spawns a task while the
/// runtime is still being built would wait for itself.
fn runtime() -> &'static Runtime {
    RUNTIME.get_or_init(|| Runtime::new().expect("failed to build the async runtime"))
}

/// A handle to the runtime, e.g. to hand it to Tauri.
pub fn handle() -> Handle {
    runtime().handle().clone()
}

/// Spawns `task` onto the runtime, from any thread.
#[track_caller]
pub fn spawn<F>(task: F) -> JoinHandle<F::Output>
where
    F: Future + Send + 'static,
    F::Output: Send + 'static,
{
    runtime().spawn(task)
}

/// Runs `func` on the runtime's threads for blocking work, from any thread.
#[track_caller]
pub fn spawn_blocking<F, R>(func: F) -> JoinHandle<R>
where
    F: FnOnce() -> R + Send + 'static,
    R: Send + 'static,
{
    runtime().spawn_blocking(func)
}

/// Runs `task` to its end on the calling thread, inside the runtime.
///
/// Panics when called from inside the runtime (an async task), as tokio's
/// and Tauri's `block_on` do.
#[track_caller]
pub fn block_on<F: Future>(task: F) -> F::Output {
    runtime().block_on(task)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    /// Runs `body` on a thread of its own, outside any runtime, as the
    /// shortcut handler's and DanyWhere's other plain threads call the core.
    fn on_plain_thread<T: Send + 'static>(body: impl FnOnce() -> T + Send + 'static) -> T {
        std::thread::spawn(body)
            .join()
            .expect("the call panicked on a thread outside any runtime")
    }

    #[test]
    fn block_on_runs_a_future_on_a_thread_outside_any_runtime() {
        assert_eq!(on_plain_thread(|| block_on(async { 21 * 2 })), 42);
    }

    #[test]
    fn block_on_drives_timers() {
        on_plain_thread(|| block_on(async { tokio::time::sleep(Duration::from_millis(1)).await }));
    }

    #[test]
    fn spawn_runs_a_task_from_a_thread_outside_any_runtime() {
        let answer = on_plain_thread(|| block_on(spawn(async { 21 * 2 })));
        assert_eq!(answer.expect("the task failed"), 42);
    }

    #[test]
    fn a_spawned_task_runs_without_anyone_waiting_for_it() {
        let (sent, received) = std::sync::mpsc::channel();
        on_plain_thread(move || {
            spawn(async move {
                let _ = sent.send(42);
            });
        });
        assert_eq!(received.recv_timeout(Duration::from_secs(10)), Ok(42));
    }

    #[test]
    fn spawn_blocking_runs_from_a_thread_outside_any_runtime() {
        let answer = on_plain_thread(|| block_on(spawn_blocking(|| 21 * 2)));
        assert_eq!(answer.expect("the function failed"), 42);
    }

    #[test]
    fn the_runtime_is_multi_threaded_as_tauris_default_one() {
        let flavor = on_plain_thread(|| handle().runtime_flavor());
        assert_eq!(flavor, tokio::runtime::RuntimeFlavor::MultiThread);
    }
}
