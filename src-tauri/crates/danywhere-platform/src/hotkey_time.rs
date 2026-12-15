//! DanyWhere: when the key of a system shortcut really went down or up.
//!
//! macOS hands a system shortcut's events (Carbon, `RegisterEventHotKey`) to
//! the main thread, so a busy one hears of them late: at the start of a
//! recording up to 0.4 s (2026-12-15), which made a tap of 80 ms a hold and
//! ended the recording it had started. The event itself says when the key
//! moved, but the library that registers the shortcuts (`global-hotkey`)
//! keeps it to itself, and Carbon doesn't name it either while its handler
//! runs (`GetCurrentEvent` gives none for an event sent straight to the
//! application). So a handler of ours runs before the library's: it notes
//! the event's time and passes the event on.

use std::time::{Duration, Instant};

/// An older event than this isn't believed.
const OLDEST: Duration = Duration::from_secs(10);

/// Notes the time of every system shortcut's event from now on, for
/// [`event_age`]. Carbon asks the youngest handler first, so call it once the
/// library has installed its own, on the main thread; `Err` with macOS's
/// error code.
pub fn watch() -> Result<(), i32> {
    imp::watch()
}

/// How long ago the key moved whose system shortcut's handler runs on this
/// thread; `None` outside one, and where the system doesn't say or says what
/// can't be.
pub fn event_age() -> Option<Duration> {
    believed(imp::event_age()?)
}

/// `seconds` as an age, unless it lies in the future or too far back.
fn believed(seconds: f64) -> Option<Duration> {
    Duration::try_from_secs_f64(seconds)
        .ok()
        .filter(|age| *age <= OLDEST)
}

/// The moment `age` before `now`; `now` without one.
pub fn time_of(now: Instant, age: Option<Duration>) -> Instant {
    age.and_then(|age| now.checked_sub(age)).unwrap_or(now)
}

#[cfg(target_os = "macos")]
mod imp {
    use std::cell::Cell;
    use std::ffi::{c_ulong, c_void};
    use std::ptr;

    pub type Ref = *mut c_void;
    pub type Handler = unsafe extern "C" fn(Ref, Ref, Ref) -> i32;

    #[repr(C)]
    struct EventTypeSpec {
        class: u32,
        kind: u32,
    }

    pub const KEYBOARD: u32 = u32::from_be_bytes(*b"keyb");
    pub const HOT_KEY_PRESSED: u32 = 5;
    pub const HOT_KEY_RELEASED: u32 = 6;

    #[link(name = "Carbon", kind = "framework")]
    extern "C" {
        pub fn GetApplicationEventTarget() -> Ref;
        fn InstallEventHandler(
            target: Ref,
            handler: Handler,
            kinds: c_ulong,
            list: *const EventTypeSpec,
            context: Ref,
            installed: *mut Ref,
        ) -> i32;
        fn CallNextEventHandler(next: Ref, event: Ref) -> i32;
        /// When `event` happened, in seconds since the system started.
        fn GetEventTime(event: Ref) -> f64;
        /// Now, on the same clock.
        pub fn GetCurrentEventTime() -> f64;
    }

    thread_local! {
        /// The time of the event whose handlers run on this thread.
        static HAPPENED: Cell<Option<f64>> = const { Cell::new(None) };
    }

    /// Runs before the library's handler, around it: the time is known as
    /// long as that runs, and never to a later event.
    unsafe extern "C" fn note(next: Ref, event: Ref, _context: Ref) -> i32 {
        let outer = HAPPENED.replace(Some(GetEventTime(event)));
        let status = CallNextEventHandler(next, event);
        HAPPENED.set(outer);
        status
    }

    pub fn watch() -> Result<(), i32> {
        // SAFETY: `note` fits the type, keeps no pointer and stays for good.
        unsafe { install(note) }
    }

    /// `handler` for the events of system shortcuts, before those installed
    /// so far.
    ///
    /// # Safety
    /// `handler` is called with Carbon's references, valid during the call.
    pub unsafe fn install(handler: Handler) -> Result<(), i32> {
        let kinds = [HOT_KEY_PRESSED, HOT_KEY_RELEASED].map(|kind| EventTypeSpec {
            class: KEYBOARD,
            kind,
        });
        let status = InstallEventHandler(
            GetApplicationEventTarget(),
            handler,
            kinds.len() as c_ulong,
            kinds.as_ptr(),
            ptr::null_mut(),
            ptr::null_mut(),
        );
        if status == 0 {
            Ok(())
        } else {
            Err(status)
        }
    }

    /// How long ago the event happened whose handlers run, in seconds.
    pub fn event_age() -> Option<f64> {
        // SAFETY: takes nothing and only reads the clock.
        HAPPENED
            .get()
            .map(|happened| unsafe { GetCurrentEventTime() } - happened)
    }
}

#[cfg(not(target_os = "macos"))]
mod imp {
    /// Elsewhere a shortcut's event is heard of on a thread of its own.
    pub fn watch() -> Result<(), i32> {
        Ok(())
    }

    pub fn event_age() -> Option<f64> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_event_that_waited_counts_from_when_it_happened() {
        let now = Instant::now() + Duration::from_secs(60);
        let age = believed(0.336);
        assert_eq!(age, Some(Duration::from_millis(336)));
        assert_eq!(time_of(now, age), now - Duration::from_millis(336));
    }

    #[test]
    fn an_age_that_can_not_be_is_not_believed() {
        for seconds in [-0.5, f64::NAN, 3600.0] {
            assert_eq!(believed(seconds), None, "{seconds}");
        }
        let now = Instant::now();
        assert_eq!(time_of(now, None), now);
    }

    #[test]
    fn outside_a_handler_there_is_no_event() {
        assert_eq!(event_age(), None);
    }

    /// macOS sends a real press straight to the application, as here; nothing
    /// is pressed.
    #[cfg(target_os = "macos")]
    mod carbon {
        use super::super::imp::{self, Ref};
        use super::*;
        use std::cell::RefCell;
        use std::ptr;

        extern "C" {
            fn CreateEvent(
                allocator: Ref,
                class: u32,
                kind: u32,
                when: f64,
                attributes: u32,
                event: *mut Ref,
            ) -> i32;
            fn SendEventToEventTarget(event: Ref, target: Ref) -> i32;
            fn ReleaseEvent(event: Ref);
        }

        thread_local! {
            static HEARD: RefCell<Vec<Option<Duration>>> = const { RefCell::new(Vec::new()) };
        }

        /// Stands where the library's handler does: the older one, which ends
        /// the event.
        unsafe extern "C" fn library(_next: Ref, _event: Ref, _context: Ref) -> i32 {
            HEARD.with_borrow_mut(|heard| heard.push(event_age()));
            0
        }

        fn send(kind: u32, ago: f64) -> i32 {
            // SAFETY: the event is made, sent and released here.
            unsafe {
                let mut event = ptr::null_mut();
                let when = imp::GetCurrentEventTime() - ago;
                let made = CreateEvent(ptr::null_mut(), imp::KEYBOARD, kind, when, 0, &mut event);
                assert_eq!(made, 0, "the event is made");
                let status = SendEventToEventTarget(event, imp::GetApplicationEventTarget());
                ReleaseEvent(event);
                status
            }
        }

        #[test]
        fn the_librarys_handler_learns_when_the_key_moved() {
            // SAFETY: `library` fits the type and keeps no pointer.
            unsafe { imp::install(library) }.expect("the library's handler");
            watch().expect("ours, before it");

            assert_eq!(send(imp::HOT_KEY_PRESSED, 0.4), 0, "the library's word");
            assert_eq!(send(imp::HOT_KEY_RELEASED, 0.32), 0, "the library's word");

            let heard = HEARD.take();
            assert_eq!(heard.len(), 2, "the library hears of both: {heard:?}");
            for (age, wanted) in heard.iter().zip([0.4, 0.32]) {
                let off = age.map(|age| (age.as_secs_f64() - wanted).abs());
                assert!(
                    off.is_some_and(|off| off < 0.05),
                    "heard of after {age:?}, wanted {wanted} s"
                );
            }
            assert_eq!(event_age(), None, "known to no later event");
        }
    }
}
