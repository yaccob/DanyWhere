//! DanyWhere: the age of a system shortcut's event, as the handler of the
//! shortcut library hears it on macOS. A program of its own without the test
//! harness, since AppKit's events need the main thread.
//!
//! A real press reaches that handler as a Carbon event that macOS makes while
//! it hands out AppKit's own, stamped with the time of handing out; only
//! AppKit's event knows when the key moved (seen in the app on 2026-12-15: a
//! release heard of 0.66 s late, 0.07 ms old by Carbon's event and 670 ms by
//! AppKit's). So here: AppKit's event is old, Carbon's is new. Nothing is
//! pressed.

#[cfg(not(target_os = "macos"))]
fn main() {}

#[cfg(target_os = "macos")]
fn main() {
    macos::a_late_release_is_as_old_as_appkits_event();
    macos::another_event_in_front_says_nothing();
    println!("test hotkey_time ... ok");
}

#[cfg(target_os = "macos")]
mod macos {
    use danywhere_platform::hotkey_time::event_age;
    use objc2::MainThreadMarker;
    use objc2_app_kit::{
        NSApplication, NSEvent, NSEventMask, NSEventModifierFlags, NSEventSubtype, NSEventType,
    };
    use objc2_foundation::{NSDate, NSDefaultRunLoopMode, NSPoint, NSProcessInfo};
    use std::cell::Cell;
    use std::ffi::{c_ulong, c_void};
    use std::ptr;
    use std::time::Duration;

    type Ref = *mut c_void;

    #[repr(C)]
    struct EventTypeSpec {
        class: u32,
        kind: u32,
    }

    const KEYBOARD: u32 = u32::from_be_bytes(*b"keyb");
    /// Carbon's `kEventHotKeyPressed` and `kEventHotKeyReleased`.
    const CARBON: [u32; 2] = [5, 6];
    /// AppKit's subtypes for the same two.
    const APPKIT: [i16; 2] = [6, 9];
    const PRESSED: usize = 0;
    const RELEASED: usize = 1;

    #[link(name = "Carbon", kind = "framework")]
    extern "C" {
        fn GetApplicationEventTarget() -> Ref;
        fn InstallEventHandler(
            target: Ref,
            handler: unsafe extern "C" fn(Ref, Ref, Ref) -> i32,
            kinds: c_ulong,
            list: *const EventTypeSpec,
            context: Ref,
            installed: *mut Ref,
        ) -> i32;
        fn RemoveEventHandler(installed: Ref) -> i32;
        fn GetEventKind(event: Ref) -> u32;
        fn GetCurrentEventTime() -> f64;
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

    /// Stands where the library's handler does, and asks what the app asks.
    unsafe extern "C" fn library(_next: Ref, event: Ref, context: Ref) -> i32 {
        let heard = &*context.cast_const().cast::<Cell<Option<Duration>>>();
        heard.set(event_age(GetEventKind(event) == CARBON[PRESSED]));
        0
    }

    /// What the library's handler hears of `edge` while AppKit's event in
    /// front is of `kind` and `subtype` and happened `ago` seconds ago.
    fn heard(edge: usize, kind: NSEventType, subtype: i16, ago: f64) -> Option<Duration> {
        let main = MainThreadMarker::new().expect("the main thread");
        let app = NSApplication::sharedApplication(main);
        let up = NSProcessInfo::processInfo().systemUptime();
        // SAFETY: the pointers are Carbon's own or this function's, used
        // while they live; `library` takes this context and is gone with it.
        unsafe {
            let event = NSEvent::otherEventWithType_location_modifierFlags_timestamp_windowNumber_context_subtype_data1_data2(
                kind,
                NSPoint::new(0.0, 0.0),
                NSEventModifierFlags::empty(),
                up - ago,
                0,
                None,
                subtype,
                0,
                0,
            )
            .expect("AppKit's event");
            app.postEvent_atStart(&event, true);
            let in_front = app
                .nextEventMatchingMask_untilDate_inMode_dequeue(
                    NSEventMask::Any,
                    Some(&NSDate::dateWithTimeIntervalSinceNow(2.0)),
                    NSDefaultRunLoopMode,
                    true,
                )
                .expect("the event comes to the front");
            assert_eq!(in_front.r#type(), kind);
            assert_eq!(in_front.subtype(), NSEventSubtype(subtype));

            let heard = Cell::new(None);
            let kinds = CARBON.map(|kind| EventTypeSpec {
                class: KEYBOARD,
                kind,
            });
            let mut installed = ptr::null_mut();
            let status = InstallEventHandler(
                GetApplicationEventTarget(),
                library,
                kinds.len() as c_ulong,
                kinds.as_ptr(),
                ptr::from_ref(&heard).cast_mut().cast(),
                &mut installed,
            );
            assert_eq!(status, 0, "the library's handler");
            let mut carbon = ptr::null_mut();
            let now = GetCurrentEventTime();
            let status = CreateEvent(ptr::null_mut(), KEYBOARD, CARBON[edge], now, 0, &mut carbon);
            assert_eq!(status, 0, "Carbon's event");
            let status = SendEventToEventTarget(carbon, GetApplicationEventTarget());
            assert_eq!(status, 0, "the library's handler takes it");
            ReleaseEvent(carbon);
            RemoveEventHandler(installed);
            heard.get()
        }
    }

    pub fn a_late_release_is_as_old_as_appkits_event() {
        for (edge, ago) in [(PRESSED, 0.002), (RELEASED, 0.67)] {
            let age = heard(edge, NSEventType::SystemDefined, APPKIT[edge], ago);
            let off = age.map(|age| (age.as_secs_f64() - ago).abs());
            assert!(
                off.is_some_and(|off| off < 0.05),
                "heard of after {age:?}, wanted {ago} s"
            );
        }
    }

    pub fn another_event_in_front_says_nothing() {
        let system = NSEventType::SystemDefined;
        let others = [
            (RELEASED, system, APPKIT[PRESSED], "the press"),
            (PRESSED, system, APPKIT[RELEASED], "the release"),
            (RELEASED, system, 8, "a media key"),
            (
                RELEASED,
                NSEventType::ApplicationDefined,
                9,
                "the app's own",
            ),
        ];
        for (edge, kind, subtype, what) in others {
            assert_eq!(heard(edge, kind, subtype, 0.5), None, "{what} in front");
        }
    }
}
