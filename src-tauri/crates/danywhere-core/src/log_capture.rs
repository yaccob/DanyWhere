//! The log of the core's tests: one logger for the whole test binary,
//! which keeps every line with the thread that logged it, so a test can
//! say what its own log never holds. A process has one logger, and the
//! first that is set stays: a test binary that set another one beside this
//! would leave the tests of one of them without their lines, depending on
//! which test ran first, so every test of a binary that reads the log reads
//! it here.

use log::{Level, LevelFilter, Log, Metadata, Record};
use std::sync::{Mutex, Once, PoisonError};
use std::thread::ThreadId;

static LINES: Mutex<Vec<(ThreadId, Level, String)>> = Mutex::new(Vec::new());

struct Capture;

impl Log for Capture {
    fn enabled(&self, _: &Metadata) -> bool {
        true
    }

    fn log(&self, record: &Record) {
        // DanyWhere: as the app's logger does (`tapped_key_log`).
        if crate::tapped_key_log::holds(record.level()) {
            crate::tapped_key_log::keep(record.level(), record.target(), record.args().to_string());
            return;
        }
        LINES.lock().unwrap_or_else(PoisonError::into_inner).push((
            std::thread::current().id(),
            record.level(),
            record.args().to_string(),
        ));
    }

    fn flush(&self) {}
}

static CAPTURE: Capture = Capture;

/// Keeps the log of every thread from now on.
pub fn start() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        if log::set_logger(&CAPTURE).is_ok() {
            log::set_max_level(LevelFilter::Trace);
        }
    });
}

/// The lines this thread logged.
pub fn mine() -> Vec<String> {
    mine_with_level()
        .into_iter()
        .map(|(_, line)| line)
        .collect()
}

/// The lines this thread logged, each with its level.
pub fn mine_with_level() -> Vec<(Level, String)> {
    let me = std::thread::current().id();
    LINES
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .iter()
        .filter(|(thread, _, _)| *thread == me)
        .map(|(_, level, line)| (*level, line.clone()))
        .collect()
}

/// Every line logged since [`start`], by any thread.
pub fn all() -> Vec<String> {
    LINES
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .iter()
        .map(|(_, _, line)| line.clone())
        .collect()
}

/// DanyWhere: the lines `thread` logged, each with its level.
pub fn of(thread: ThreadId) -> Vec<(Level, String)> {
    LINES
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .iter()
        .filter(|(by, _, _)| *by == thread)
        .map(|(_, level, line)| (*level, line.clone()))
        .collect()
}
