//! DanyWhere: when the key of a system shortcut really went down or up.
//!
//! macOS hands a system shortcut's events (Carbon, `RegisterEventHotKey`) to
//! the main thread, so a busy one hears of them late: at the start of a
//! recording up to 0.4 s (2026-12-15), which made a tap of 80 ms a hold and
//! ended the recording it had started. Carbon's event, the one the shortcut
//! library gets, doesn't know: macOS stamps it when it hands it out. AppKit's
//! event behind it does, and it is the one in front while the library's
//! handler runs (`tests/hotkey_time.rs`).

use std::time::{Duration, Instant};

/// An older event than this isn't believed.
const OLDEST: Duration = Duration::from_secs(10);

/// How long ago the key moved whose system shortcut's handler runs on this
/// thread, for its going down (`pressed`) or coming up; `None` where the
/// system doesn't say, or says what can't be.
pub fn event_age(pressed: bool) -> Option<Duration> {
    believed(imp::event_age(pressed)?)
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
    use objc2::MainThreadMarker;
    use objc2_app_kit::{NSApplication, NSEventSubtype, NSEventType};
    use objc2_foundation::NSProcessInfo;

    /// The subtypes of AppKit's event for a system shortcut's key. Not in
    /// Apple's documentation; other programs go by the same numbers.
    const PRESSED: NSEventSubtype = NSEventSubtype(6);
    const RELEASED: NSEventSubtype = NSEventSubtype(9);

    /// The age in seconds of AppKit's event in front, when it is this edge's:
    /// any other, such as one left over while a menu is open, says nothing.
    pub fn event_age(pressed: bool) -> Option<f64> {
        let main = MainThreadMarker::new()?;
        let event = NSApplication::sharedApplication(main).currentEvent()?;
        // Only some kinds have a subtype; AppKit throws for the others.
        if event.r#type() != NSEventType::SystemDefined {
            return None;
        }
        let edge = if pressed { PRESSED } else { RELEASED };
        (event.subtype() == edge)
            .then(|| NSProcessInfo::processInfo().systemUptime() - event.timestamp())
    }
}

#[cfg(not(target_os = "macos"))]
mod imp {
    /// Elsewhere a shortcut's event is heard of on a thread of its own.
    pub fn event_age(_pressed: bool) -> Option<f64> {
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
    fn off_the_main_thread_the_system_does_not_say() {
        assert_eq!(event_age(true), None);
        assert_eq!(event_age(false), None);
    }
}
