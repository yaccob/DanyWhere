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
//! An access normally holds the turn for well under a millisecond. Only one
//! that asks a program for a type it promised and delivers late (Office's
//! PDF of a large selection, Universal Clipboard) holds it longer, and no
//! other access is held up by that program for long:
//! - the whole clipboard's read says when it asks for a type and when its
//!   time is over ([`asking_a_program`]); from then on the paste has given
//!   it up (`clipboard_snapshot::bounded`), and the others go past it while
//!   it waits inside AppKit for that program. Back from there it waits for
//!   the turn before it touches the pasteboard again;
//! - behind any other access that lasts, a text the program itself delivers
//!   late, one goes ahead after [`WAIT_AT_MOST`], on the main thread after
//!   [`WAIT_ON_MAIN_AT_MOST`], and the log names both.
//!
//! So the turn never makes an access fail, nothing waits for ever, also not
//! the main thread, which no access waits for while it holds the turn, and a
//! dictation goes in as soon as it would without the turn. An access that
//! raised an Objective-C exception fails; it is caught here and logged by
//! its name only. A thread that holds the turn and comes back to it (a
//! provider AppKit calls during that thread's own read) goes on at once.
//!
//! Elsewhere [`in_turn`] runs the access as it is.

use std::time::Duration;

/// How long an access waits for the turn before it goes ahead beside the one
/// that holds it.
pub const WAIT_AT_MOST: Duration = Duration::from_secs(3);

/// [`WAIT_AT_MOST`] on the main thread, which every window waits for.
pub const WAIT_ON_MAIN_AT_MOST: Duration = Duration::from_secs(1);

/// How long AppKit has a request for a type before it only waits for the
/// program that promised it, and others may go past it.
#[cfg(target_os = "macos")]
const AT_THE_PROGRAM_AFTER: Duration = Duration::from_millis(20);

/// Runs `access` in the pasteboards' turn, waiting for it as the module
/// says. An error, naming `what`, when the access raised an Objective-C
/// exception.
#[cfg(target_os = "macos")]
pub fn in_turn<T>(what: &'static str, access: impl FnOnce() -> T) -> Result<T, String> {
    let wait = if objc2::MainThreadMarker::new().is_some() {
        WAIT_ON_MAIN_AT_MOST
    } else {
        WAIT_AT_MOST
    };
    let _turn = mac::take(what, wait);
    mac::caught(what, access)
}

#[cfg(not(target_os = "macos"))]
pub fn in_turn<T>(_what: &'static str, access: impl FnOnce() -> T) -> Result<T, String> {
    Ok(access())
}

/// [`in_turn`] for the whole clipboard's read, whose caller gives it up at
/// `until`. An error too when the turn didn't come before that.
#[cfg(target_os = "macos")]
pub(crate) fn in_turn_until<T>(
    what: &'static str,
    until: std::time::Instant,
    access: impl FnOnce() -> T,
) -> Result<T, String> {
    let _turn = mac::take_until(what, until)
        .ok_or_else(|| format!("{what}: the pasteboard was in use all the while"))?;
    mac::caught(what, access)
}

/// Runs `ask`, the part of an [`in_turn_until`] that asks for one type,
/// which the program that promised it may deliver late: from `until` on the
/// others go past it. Has the turn again once it returns.
#[cfg(target_os = "macos")]
pub(crate) fn asking_a_program<T>(until: std::time::Instant, ask: impl FnOnce() -> T) -> T {
    let _asking = mac::ask(until);
    ask()
}

/// Whether a read ([`asking_a_program`]) waits for a program right now; to
/// be asked after one was given up.
#[cfg(target_os = "macos")]
pub(crate) fn a_read_waits_for_a_promise() -> bool {
    mac::a_read_asks()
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
    what: &'static str,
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
    use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
    use std::time::{Duration, Instant};

    /// Who holds the turn, and which reads ask a program for a type.
    struct State {
        holder: Option<Holder>,
        /// The reads inside [`super::asking_a_program`], by the number of
        /// their turn and with the moment from which others go past them.
        asking: Vec<(u64, Instant)>,
        /// The next holder's number.
        next: u64,
    }

    #[derive(Clone, Copy)]
    struct Holder {
        number: u64,
        what: &'static str,
    }

    static STATE: Mutex<State> = Mutex::new(State {
        holder: None,
        asking: Vec::new(),
        next: 0,
    });
    static FREED: Condvar = Condvar::new();

    thread_local! {
        /// The turn this thread holds (a provider called during its own
        /// access comes back to it).
        static HELD_HERE: Cell<Option<Holder>> = const { Cell::new(None) };
    }

    fn state() -> MutexGuard<'static, State> {
        STATE.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The turn while it is held; dropped, it is free again, after a panic
    /// too, unless another access went ahead beside it.
    pub(super) struct Turn {
        /// None: the thread held it already.
        number: Option<u64>,
        /// What the thread held before: a turn another went ahead beside.
        before: Option<Holder>,
    }

    impl Drop for Turn {
        fn drop(&mut self) {
            let Some(number) = self.number else {
                return;
            };
            HELD_HERE.with(|held| held.set(self.before));
            let mut state = state();
            if state.holder.is_some_and(|holder| holder.number == number) {
                state.holder = None;
                drop(state);
                FREED.notify_all();
            }
        }
    }

    /// The turn, after `wait` at most: past that, beside the access that
    /// still holds it.
    pub(super) fn take(what: &'static str, wait: Duration) -> Turn {
        taken(what, Instant::now() + wait, true).expect("only a read goes without the turn")
    }

    /// The turn for a read; none where it didn't come before `until`.
    pub(super) fn take_until(what: &'static str, until: Instant) -> Option<Turn> {
        taken(what, until, false)
    }

    fn taken(what: &'static str, wait_until: Instant, beside: bool) -> Option<Turn> {
        let before = HELD_HERE.with(Cell::get);
        let state = state();
        let held = state.holder.map(|holder| holder.number);
        if before.is_some() && before.map(|held| held.number) == held {
            return Some(Turn {
                number: None,
                before,
            });
        }
        let mut state = once_free(state, what, wait_until, beside)?;
        let holder = Holder {
            number: state.next,
            what,
        };
        state.next += 1;
        state.holder = Some(holder);
        drop(state);
        HELD_HERE.with(|held| held.set(Some(holder)));
        Some(Turn {
            number: Some(holder.number),
            before,
        })
    }

    /// Waits until nobody holds the turn, the one that does may be gone
    /// past, or `wait_until` came: then it goes ahead `beside` the holder,
    /// or gives none.
    fn once_free(
        mut state: MutexGuard<'static, State>,
        what: &'static str,
        wait_until: Instant,
        beside: bool,
    ) -> Option<MutexGuard<'static, State>> {
        while let Some(holder) = state.holder {
            let now = Instant::now();
            let past = state
                .asking
                .iter()
                .find(|(number, _)| *number == holder.number)
                .map(|(_, past)| *past);
            if past.is_some_and(|past| past <= now) {
                log::info!(
                    "{what}: goes past \"{}\", which still waits for another program",
                    holder.what
                );
                break;
            }
            if wait_until <= now {
                if !beside {
                    return None;
                }
                log::warn!(
                    "{what}: \"{}\" still holds the pasteboard; goes ahead beside it",
                    holder.what
                );
                break;
            }
            let end = past.map_or(wait_until, |past| past.min(wait_until));
            state = FREED
                .wait_timeout(state, end - now)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
        Some(state)
    }

    /// A read while it asks a program for a type; dropped, after an
    /// exception too, it has the turn again.
    pub(super) struct Asking(Holder);

    /// The turn this thread holds may be gone past from `until` on, and not
    /// before AppKit only waits for that program.
    pub(super) fn ask(until: Instant) -> Option<Asking> {
        let read = HELD_HERE.with(Cell::get)?;
        let past = until.max(Instant::now() + super::AT_THE_PROGRAM_AFTER);
        state().asking.push((read.number, past));
        FREED.notify_all();
        Some(Asking(read))
    }

    impl Drop for Asking {
        fn drop(&mut self) {
            let read = self.0;
            let mut state = state();
            state.asking.retain(|(number, _)| *number != read.number);
            if state.holder.is_some_and(|held| held.number == read.number) {
                return;
            }
            let wait_until = Instant::now() + super::WAIT_AT_MOST;
            if let Some(mut state) = once_free(state, read.what, wait_until, true) {
                state.holder = Some(read);
            }
        }
    }

    pub(super) fn a_read_asks() -> bool {
        !state().asking.is_empty()
    }

    /// Runs `access`; an Objective-C exception it raises is an error that
    /// names `what` and the exception's name, never its reason.
    pub(super) fn caught<T>(what: &'static str, access: impl FnOnce() -> T) -> Result<T, String> {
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

        /// Long enough that no test waits it out.
        const LONG: Duration = Duration::from_secs(20);

        /// A turn held on a thread of its own as `take` takes it there,
        /// until the closure it gives is called.
        fn held<T>(take: impl FnOnce() -> T + Send + 'static) -> impl FnOnce() {
            let (held, holding) = mpsc::channel();
            let (release, released) = mpsc::channel::<()>();
            let holder = std::thread::spawn(move || {
                let _turn = take();
                held.send(()).unwrap();
                let _ = released.recv_timeout(LONG);
            });
            holding.recv().unwrap();
            move || {
                release.send(()).unwrap();
                holder.join().unwrap();
            }
        }

        /// Whether nobody holds the turn once the accesses under way are
        /// over: seen from a thread of its own, which never holds it.
        fn free_within(wait: Duration) -> bool {
            std::thread::spawn(move || {
                take_until("the test's look", Instant::now() + wait).is_some()
            })
            .join()
            .unwrap()
        }

        /// A program that promised a type delivers it late: the paste gave
        /// the whole clipboard's read up, and its next accesses, reading the
        /// text and writing the dictation, don't wait for that program.
        #[test]
        fn an_access_goes_past_a_read_once_its_time_is_over() {
            let _alone = alone();
            let time = Duration::from_millis(300);
            let started = Instant::now();
            let release = held(move || {
                let until = Instant::now() + time;
                let turn = take_until("the test's read", until).unwrap();
                (ask(until), turn)
            });
            drop(take("the test's dictation", LONG));
            let after = started.elapsed();
            let read_waits = a_read_asks();
            release();
            assert!(after >= time, "within the read's time: {after:?}");
            assert!(after < LONG / 2, "after {after:?}");
            assert!(read_waits, "the read is still at it");
            assert!(!a_read_asks(), "the read is over");
        }

        /// The read others went past frees nothing of theirs, and it waits
        /// for the turn before it is at the pasteboard again.
        #[test]
        fn a_read_gone_past_waits_for_the_turn_once_the_program_answered() {
            let _alone = alone();
            let (at_program, waiting) = mpsc::channel();
            let (answer, answered) = mpsc::channel::<()>();
            let (over, ended) = mpsc::channel();
            let read = std::thread::spawn(move || {
                let now = Instant::now();
                let turn = take_until("the test's read", now).unwrap();
                let asking = ask(now);
                at_program.send(()).unwrap();
                answered.recv_timeout(LONG).unwrap();
                drop(asking);
                let has_it = !free_within(Duration::from_millis(50));
                drop(turn);
                over.send(has_it).unwrap();
            });
            waiting.recv().unwrap();
            let writes = take("the test's dictation", LONG);
            answer.send(()).unwrap();
            let beside = ended.recv_timeout(Duration::from_millis(200));
            drop(writes);
            let has_it = ended.recv_timeout(LONG).unwrap();
            read.join().unwrap();
            assert!(beside.is_err(), "the read went on beside the write");
            assert!(has_it, "others went past the read's end");
            assert!(free_within(LONG));
        }

        /// A read past its time that waits for no program is at the
        /// pasteboard, and nobody goes past it.
        #[test]
        fn a_read_past_its_time_that_asks_no_program_is_waited_for() {
            let _alone = alone();
            let read = take_until("the test's read", Instant::now()).unwrap();
            assert!(!free_within(Duration::from_millis(50)));
            drop(ask(Instant::now()));
            assert!(!free_within(Duration::from_millis(50)));
            drop(read);
            assert!(free_within(LONG));
        }

        /// The turn may be late, a dictation isn't lost for it.
        #[test]
        fn an_access_waits_for_the_turn_and_goes_ahead_once_its_wait_is_over() {
            let _alone = alone();
            let release = held(|| take("the test's holder", LONG));
            let wait = Duration::from_millis(100);
            let started = Instant::now();
            let beside = take("the test's access", wait);
            let after = started.elapsed();
            // The one that went ahead is waited for now, also once the one
            // it went past is over.
            let held_still = !free_within(wait);
            release();
            assert!(held_still && !free_within(wait));
            assert!(after >= wait && after < LONG / 2, "after {after:?}");
            drop(beside);
            assert!(free_within(LONG));
        }

        #[test]
        fn an_access_goes_on_as_soon_as_the_turn_is_free() {
            let _alone = alone();
            let release = held(|| take("the test's holder", LONG));
            let started = Instant::now();
            let waiting = std::thread::spawn(|| drop(take("the test's access", LONG)));
            release();
            waiting.join().unwrap();
            assert!(started.elapsed() < LONG / 2);
        }

        #[test]
        fn the_thread_that_holds_the_turn_comes_back_to_it_at_once() {
            let _alone = alone();
            let _outer = take("the test's access", LONG);
            let started = Instant::now();
            drop(take("the same thread's", LONG));
            assert!(started.elapsed() < LONG / 2);
            assert!(
                !free_within(Duration::from_millis(50)),
                "the outer one still holds it"
            );
        }

        #[test]
        fn a_panic_leaves_the_turn_free() {
            let _alone = alone();
            let _ = std::thread::spawn(|| {
                let _turn = take("the test's access", LONG);
                panic!("in the turn");
            })
            .join();
            assert!(free_within(LONG));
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
