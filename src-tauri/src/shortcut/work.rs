//! DanyWhere: the one thread that registers and lets go of the shortcuts
//! that follow the profile (`profile_sync`), the dictation shortcuts
//! released during a locked recording (`app_dictation_keys`) and the cancel
//! shortcut, in the order they were asked for.
//!
//! Tauri's global-shortcut plugin waits for the main thread for each
//! registration, and handy-keys for its own thread. Whoever held the table
//! of what is registered while registering made every other thread that
//! wanted it wait as long, the main thread too: a profile chosen in the
//! tray waited for a worker that waited for the main thread, and neither
//! moved again. Here only this thread holds those tables. Whoever asks for
//! work hands it over ([`ShortcutWork::send`]) and goes on; whoever needs
//! its answer ([`ShortcutWork::ask`]) waits for it with a time limit, never
//! on the main thread, which the work may be waiting for.

use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::Mutex;
use std::thread::ThreadId;
use std::time::Duration;

/// How long a caller waits for the answer of work it asked for: longer than
/// a pass over every shortcut takes, X11's some 50 ms each.
pub(crate) const WAIT_LIMIT: Duration = Duration::from_secs(5);

type Job = Box<dyn FnOnce() + Send>;

/// The thread and its queue.
pub(crate) struct ShortcutWork {
    name: &'static str,
    queue: Mutex<Sender<Job>>,
    thread: ThreadId,
    /// The thread that must never wait for this one (the app's main thread,
    /// in the tests the one that plays it); `None` until known.
    main: Mutex<Option<ThreadId>>,
}

impl ShortcutWork {
    /// Starts the thread `name`.
    pub(crate) fn start(name: &'static str) -> std::io::Result<Self> {
        let (queue, jobs) = mpsc::channel::<Job>();
        let thread = std::thread::Builder::new()
            .name(name.to_string())
            .spawn(move || run(jobs))?;
        Ok(Self {
            name,
            queue: Mutex::new(queue),
            thread: thread.thread().id(),
            main: Mutex::new(None),
        })
    }

    /// The thread that never waits for this one.
    pub(crate) fn never_waits(&self, main: ThreadId) {
        *self.main.lock().unwrap_or_else(|e| e.into_inner()) = Some(main);
    }

    /// Whether the calling thread is this one.
    pub(crate) fn on_it(&self) -> bool {
        std::thread::current().id() == self.thread
    }

    fn on_main(&self) -> bool {
        *self.main.lock().unwrap_or_else(|e| e.into_inner()) == Some(std::thread::current().id())
    }

    /// Runs `job` after the work asked for before it, without waiting for
    /// it; at once where this is the thread itself (work that asks for more
    /// work, which comes before what was asked after it).
    pub(crate) fn send(&self, what: &'static str, job: impl FnOnce() + Send + 'static) {
        if self.on_it() {
            job();
            return;
        }
        let sent = self
            .queue
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .send(Box::new(job));
        if sent.is_err() {
            log::error!("The thread {} has ended; not done: {what}", self.name);
        }
    }

    /// Runs `job` after the work asked for before it and gives its answer,
    /// waiting at most `limit`; `None` where the time ran out or the caller
    /// is the main thread, which this thread may be waiting for: the job
    /// runs all the same then, and the log says what was given up on.
    pub(crate) fn ask<T: Send + 'static>(
        &self,
        what: &'static str,
        limit: Duration,
        job: impl FnOnce() -> T + Send + 'static,
    ) -> Option<T> {
        if self.on_it() {
            return Some(job());
        }
        if self.on_main() {
            log::error!(
                "Not waiting on the main thread for the thread {}: {what} runs without its answer",
                self.name
            );
            self.send(what, move || drop(job()));
            return None;
        }
        let (answer, answered) = mpsc::channel();
        self.send(what, move || {
            let _ = answer.send(job());
        });
        wait_for(&answered, limit, self.name, what)
    }
}

/// Waits at most `limit` for `answered`; says in the log what it gave up
/// on, with names only.
pub(crate) fn wait_for<T>(
    answered: &Receiver<T>,
    limit: Duration,
    thread: &str,
    what: &str,
) -> Option<T> {
    match answered.recv_timeout(limit) {
        Ok(answer) => Some(answer),
        Err(RecvTimeoutError::Timeout) => {
            log::error!("Gave up waiting {limit:?} for the thread {thread}: {what}");
            None
        }
        Err(RecvTimeoutError::Disconnected) => {
            log::error!("The thread {thread} gave no answer: {what}");
            None
        }
    }
}

fn run(jobs: Receiver<Job>) {
    while let Ok(job) = jobs.recv() {
        // A job that panics takes only itself.
        if std::panic::catch_unwind(std::panic::AssertUnwindSafe(job)).is_err() {
            log::error!("A job of the shortcuts' thread panicked");
        }
    }
}

/// The app's one ([`ShortcutWork`]), started by `run` on the main thread,
/// which never waits for it, and kept in Tauri's state.
pub(crate) fn start_for_app() -> ShortcutWork {
    let work = ShortcutWork::start("shortcuts").expect("the shortcuts' thread starts");
    work.never_waits(std::thread::current().id());
    work
}

/// The app's one, from Tauri's state ([`start_for_app`]).
pub(crate) fn app_work(app: &tauri::AppHandle) -> tauri::State<'_, ShortcutWork> {
    use tauri::Manager as _;
    app.state::<ShortcutWork>()
}

#[cfg(test)]
mod tests;
