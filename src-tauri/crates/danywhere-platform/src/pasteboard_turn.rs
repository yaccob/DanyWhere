//! macOS: every access of DanyWhere's to a pasteboard takes one turn
//! ([`in_turn`]), the app's own (`clipboard_probe`, `clipboard_snapshot`,
//! the receipt-sequenced paste, the "Insert Last Dictation" service), the
//! clipboard plugin's (arboard, through the app's `PlatformHost`) and the
//! tests' alike.
//!
//! `NSPasteboard` is not safe to use from several threads at once: in a
//! login session, eight threads writing and reading one pasteboard made
//! AppKit raise an exception ("Rust cannot catch foreign exceptions", the
//! process aborted), and threads reading their own pasteboards while another
//! released its own crashed it (SIGSEGV in `-[NSPasteboard
//! _updateTypeCacheIfNeeded]`). The app reaches the general pasteboard from
//! the main thread (the paste's promise and its provider, which AppKit calls
//! when the application in front reads it, the restore at its settle) and
//! from worker threads at the same moment (a copy, the whole clipboard's
//! read on a thread of its own, the change count the copy and the restore
//! ask), so one access waits for the other.
//!
//! The turn is waited for [`WAIT_AT_MOST`] at most; past that the access
//! fails, and so does one that raised an Objective-C exception, which is
//! caught here and logged by its name only. An access normally holds the
//! turn for well under a millisecond; only a program that promised a type
//! and answers slowly holds it longer: the whole clipboard's read
//! ([`in_turn_reading_promises`]) waits for it on its thread, also after the
//! paste gave that read up (`clipboard_snapshot::bounded`), until that one
//! answer came. An access off the main thread (the paste's thread, a copy)
//! that finds the turn held by such a read waits for it up to
//! [`WAIT_FOR_PROMISE_AT_MOST`] instead, so the paste's next steps, reading
//! the text and writing the dictation, take longer then rather than fail;
//! the main thread never waits longer than [`WAIT_AT_MOST`], and the
//! receipt-sequenced paste, which saves the clipboard there, leaves such a
//! moment to the paste's thread (`clipboard::save_clipboard_on_main_thread`).
//! So nothing waits for ever, also not the main thread, which no access
//! waits for while it holds the turn. A thread that holds the turn and comes
//! back to it (a provider AppKit calls during that thread's own read) goes
//! on at once.
//!
//! Elsewhere [`in_turn`] runs the access as it is.

use std::time::Duration;

/// How long an access waits for the turn before it fails.
pub const WAIT_AT_MOST: Duration = Duration::from_secs(1);

/// How long an access off the main thread waits for the turn while the
/// whole clipboard's read holds it ([`in_turn_reading_promises`]): that read
/// reads one more type at most once it was given up, and waits for its
/// program's answer. Past this the access fails as any.
pub const WAIT_FOR_PROMISE_AT_MOST: Duration = Duration::from_secs(10);

/// Runs `access` in the pasteboards' turn, waiting [`WAIT_AT_MOST`] for it,
/// or, off the main thread behind the whole clipboard's read,
/// [`WAIT_FOR_PROMISE_AT_MOST`]. An error, naming `what`, when the turn
/// didn't come in time or the access raised an Objective-C exception.
#[cfg(target_os = "macos")]
pub fn in_turn<T>(what: &str, access: impl FnOnce() -> T) -> Result<T, String> {
    let patient = objc2::MainThreadMarker::new().is_none();
    turn_then(what, WAIT_AT_MOST, patient, false, access)
}

#[cfg(not(target_os = "macos"))]
pub fn in_turn<T>(_what: &str, access: impl FnOnce() -> T) -> Result<T, String> {
    Ok(access())
}

/// [`in_turn`], waiting `wait` at most for the turn, also behind the whole
/// clipboard's read.
#[cfg(target_os = "macos")]
pub fn in_turn_within<T>(
    what: &str,
    wait: Duration,
    access: impl FnOnce() -> T,
) -> Result<T, String> {
    turn_then(what, wait, false, false, access)
}

#[cfg(target_os = "macos")]
fn turn_then<T>(
    what: &str,
    wait: Duration,
    patient: bool,
    reads_promises: bool,
    access: impl FnOnce() -> T,
) -> Result<T, String> {
    let _turn = mac::take(wait, patient, reads_promises).ok_or_else(|| {
        log::warn!("{what}: the pasteboard was still in use after {wait:?}; not accessed");
        format!("{what}: the pasteboard is in use")
    })?;
    mac::caught(what, access)
}

#[cfg(not(target_os = "macos"))]
pub fn in_turn_within<T>(
    _what: &str,
    _wait: Duration,
    access: impl FnOnce() -> T,
) -> Result<T, String> {
    Ok(access())
}

/// [`in_turn_within`] for a read that may wait for a program that promised a
/// type (the whole clipboard's read): while it holds the turn, an access off
/// the main thread waits for it up to [`WAIT_FOR_PROMISE_AT_MOST`].
#[cfg(target_os = "macos")]
pub fn in_turn_reading_promises<T>(
    what: &str,
    wait: Duration,
    access: impl FnOnce() -> T,
) -> Result<T, String> {
    turn_then(what, wait, false, true, access)
}

#[cfg(not(target_os = "macos"))]
pub fn in_turn_reading_promises<T>(
    _what: &str,
    _wait: Duration,
    access: impl FnOnce() -> T,
) -> Result<T, String> {
    Ok(access())
}

/// Whether the whole clipboard's read of another thread holds the turn now
/// ([`in_turn_reading_promises`]): right after that read was given up, it
/// waits for the program that promised the type it is at.
#[cfg(target_os = "macos")]
pub(crate) fn a_read_waits_for_a_promise() -> bool {
    mac::held_by_a_read_of_promises()
}

/// The turn for one test at a time: the tests that hold it, time their waits
/// for it or use a pasteboard of their own (`test_pasteboard`) would find it
/// taken by each other else.
#[cfg(all(test, target_os = "macos"))]
pub(crate) fn alone() -> std::sync::MutexGuard<'static, ()> {
    static ONE_AT_A_TIME: std::sync::Mutex<()> = std::sync::Mutex::new(());
    // A test that failed while it held it left nothing half done.
    ONE_AT_A_TIME
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// [`in_turn`] with the general pasteboard.
#[cfg(target_os = "macos")]
pub(crate) fn general<T>(
    what: &str,
    access: impl FnOnce(&objc2_app_kit::NSPasteboard) -> T,
) -> Result<T, String> {
    in_turn(what, || {
        access(&objc2_app_kit::NSPasteboard::generalPasteboard())
    })
}

#[cfg(target_os = "macos")]
mod mac {
    use std::cell::Cell;
    use std::panic::AssertUnwindSafe;
    use std::sync::{Condvar, Mutex};
    use std::time::{Duration, Instant};

    /// Who holds the turn.
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Holder {
        Nobody,
        /// An access that holds it briefly.
        Access,
        /// The whole clipboard's read, which may wait for a program's
        /// promised type (`in_turn_reading_promises`).
        ReadingPromises,
    }

    static TAKEN: Mutex<Holder> = Mutex::new(Holder::Nobody);
    static FREED: Condvar = Condvar::new();

    thread_local! {
        /// Whether this thread holds the turn (a provider called during
        /// its own access comes back to it).
        static HELD_HERE: Cell<bool> = const { Cell::new(false) };
    }

    /// The turn while it is held; dropped, it is free again, after a panic
    /// too.
    pub(super) struct Turn {
        owner: bool,
    }

    impl Drop for Turn {
        fn drop(&mut self) {
            if !self.owner {
                return;
            }
            HELD_HERE.with(|held| held.set(false));
            let mut taken = TAKEN
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            *taken = Holder::Nobody;
            drop(taken);
            FREED.notify_all();
        }
    }

    /// The turn, or none when another thread still held it after `wait`;
    /// a `patient` taker waits up to `WAIT_FOR_PROMISE_AT_MOST` while the
    /// whole clipboard's read holds it. `reads_promises` takes it as that
    /// read.
    pub(super) fn take(wait: Duration, patient: bool, reads_promises: bool) -> Option<Turn> {
        if HELD_HERE.with(Cell::get) {
            return Some(Turn { owner: false });
        }
        let started = Instant::now();
        let until = started + wait;
        let until_promise = started + wait.max(super::WAIT_FOR_PROMISE_AT_MOST);
        let mut taken = TAKEN
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        while *taken != Holder::Nobody {
            let end = if patient && *taken == Holder::ReadingPromises {
                until_promise
            } else {
                until
            };
            let left = end.checked_duration_since(Instant::now())?;
            taken = FREED
                .wait_timeout(taken, left)
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .0;
        }
        *taken = if reads_promises {
            Holder::ReadingPromises
        } else {
            Holder::Access
        };
        HELD_HERE.with(|held| held.set(true));
        Some(Turn { owner: true })
    }

    /// Whether another thread's `reads_promises` holds the turn.
    pub(super) fn held_by_a_read_of_promises() -> bool {
        !HELD_HERE.with(Cell::get)
            && *TAKEN
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                == Holder::ReadingPromises
    }

    /// Runs `access`; an Objective-C exception it raises is an error that
    /// names `what` and the exception's name, never its reason.
    pub(super) fn caught<T>(what: &str, access: impl FnOnce() -> T) -> Result<T, String> {
        objc2::exception::catch(AssertUnwindSafe(access)).map_err(|exception| {
            let name = exception
                .as_deref()
                .map(name_of)
                .unwrap_or_else(|| "an exception without an object".to_string());
            log::warn!("{what}: AppKit raised {name}; the access counts as failed");
            format!("{what}: AppKit raised {name}")
        })
    }

    fn name_of(exception: &objc2::exception::Exception) -> String {
        use objc2::rc::Retained;
        use objc2_foundation::{NSException, NSString};
        let Some(exception) = exception.downcast_ref::<NSException>() else {
            return format!(
                "an object of {}",
                exception.class().name().to_string_lossy()
            );
        };
        let name: Retained<NSString> = exception.name();
        name.to_string()
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use crate::pasteboard_turn::alone;
        use std::sync::mpsc;

        /// An access off the main thread (the paste's thread, the copies')
        /// waits for a whole read that holds the turn while it waits for a
        /// program's promised type, past its usual wait: the read was given
        /// up and still holds the turn until that program answers.
        #[test]
        fn an_access_waits_past_its_usual_wait_for_a_read_that_waits_for_a_promise() {
            let _alone = alone();
            let (held, holding) = mpsc::channel();
            let holder = std::thread::spawn(move || {
                super::super::in_turn_reading_promises(
                    "the test's whole read",
                    Duration::from_secs(5),
                    || {
                        held.send(()).unwrap();
                        std::thread::sleep(super::super::WAIT_AT_MOST * 5 / 2);
                    },
                )
            });
            holding.recv().unwrap();
            let started = Instant::now();
            let text = super::super::in_turn("the test's text", || "kept");
            assert_eq!(text, Ok("kept"), "after {:?}", started.elapsed());
            assert!(started.elapsed() >= super::super::WAIT_AT_MOST);
            holder.join().unwrap().unwrap();
        }

        /// The main thread waits for such a read no longer than for any
        /// access.
        #[test]
        fn an_impatient_access_fails_behind_a_read_that_waits_for_a_promise() {
            let _alone = alone();
            let (held, holding) = mpsc::channel();
            let (release, released) = mpsc::channel::<()>();
            let holder = std::thread::spawn(move || {
                let _turn = take(Duration::from_secs(5), false, true).unwrap();
                held.send(()).unwrap();
                released.recv().unwrap();
            });
            holding.recv().unwrap();
            let started = Instant::now();
            assert!(take(Duration::from_millis(200), false, false).is_none());
            assert!(started.elapsed() < Duration::from_secs(1));
            release.send(()).unwrap();
            holder.join().unwrap();
        }

        #[test]
        fn a_thread_waits_for_the_turn_and_fails_once_its_wait_is_over() {
            let _alone = alone();
            let (held, holding) = mpsc::channel();
            let (release, released) = mpsc::channel::<()>();
            let holder = std::thread::spawn(move || {
                let _turn = take(Duration::from_secs(5), false, false).unwrap();
                held.send(()).unwrap();
                released.recv().unwrap();
            });
            holding.recv().unwrap();
            let started = Instant::now();
            assert!(take(Duration::from_millis(100), false, false).is_none());
            assert!(started.elapsed() >= Duration::from_millis(100));
            release.send(()).unwrap();
            holder.join().unwrap();
            assert!(take(Duration::from_millis(100), false, false).is_some());
        }

        #[test]
        fn the_thread_that_holds_the_turn_comes_back_to_it_at_once() {
            let _alone = alone();
            let _outer = take(Duration::from_secs(5), false, false).unwrap();
            let started = Instant::now();
            assert!(take(Duration::from_secs(5), false, false).is_some());
            assert!(started.elapsed() < Duration::from_secs(1));
        }

        #[test]
        fn a_panic_leaves_the_turn_free() {
            let _alone = alone();
            let _ = std::thread::spawn(|| {
                let _turn = take(Duration::from_secs(5), false, false).unwrap();
                panic!("in the turn");
            })
            .join();
            assert!(take(Duration::from_secs(1), false, false).is_some());
        }

        #[test]
        fn an_objective_c_exception_is_an_error_named_after_it() {
            use objc2_foundation::{NSException, NSString};
            let result: Result<(), String> = caught("the test", || {
                let exception = NSException::new(
                    &NSString::from_str("DanyWhereTestException"),
                    Some(&NSString::from_str("a reason that stays out of the log")),
                    None,
                )
                .unwrap();
                exception.raise();
            });
            let error = result.unwrap_err();
            assert!(error.contains("DanyWhereTestException"), "{error}");
            assert!(!error.contains("reason"), "{error}");
        }
    }
}
