//! The log of the core's tests: one logger for the whole test binary,
//! which keeps every line with the thread that logged it, so a test can
//! say what its own log never holds.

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
