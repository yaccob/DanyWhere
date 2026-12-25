//! macOS's side of [`super`]: everything on the main thread.

use std::ffi::c_void;

use danywhere_core::key_combo::key_labels::{KeySign, Keyboard, Layout};

use super::Hears;
use crate::mac_layout::{Held, MacLayout};

/// The writing keys' places and macOS's virtual keycodes (`kVK_ANSI_*`), by
/// which handy-keys and global-hotkey name and register them. On an ISO
/// keyboard macOS itself gives the key beside "1" the code of
/// `kVK_ISO_Section` and the one beside the left Shift that of
/// `kVK_ANSI_Grave`.
const PLACES: [(&str, u16); 48] = [
    ("KeyA", 0x00),
    ("KeyS", 0x01),
    ("KeyD", 0x02),
    ("KeyF", 0x03),
    ("KeyH", 0x04),
    ("KeyG", 0x05),
    ("KeyZ", 0x06),
    ("KeyX", 0x07),
    ("KeyC", 0x08),
    ("KeyV", 0x09),
    ("IntlBackslash", 0x0A),
    ("KeyB", 0x0B),
    ("KeyQ", 0x0C),
    ("KeyW", 0x0D),
    ("KeyE", 0x0E),
    ("KeyR", 0x0F),
    ("KeyY", 0x10),
    ("KeyT", 0x11),
    ("Digit1", 0x12),
    ("Digit2", 0x13),
    ("Digit3", 0x14),
    ("Digit4", 0x15),
    ("Digit6", 0x16),
    ("Digit5", 0x17),
    ("Equal", 0x18),
    ("Digit9", 0x19),
    ("Digit7", 0x1A),
    ("Minus", 0x1B),
    ("Digit8", 0x1C),
    ("Digit0", 0x1D),
    ("BracketRight", 0x1E),
    ("KeyO", 0x1F),
    ("KeyU", 0x20),
    ("BracketLeft", 0x21),
    ("KeyI", 0x22),
    ("KeyP", 0x23),
    ("KeyL", 0x25),
    ("KeyJ", 0x26),
    ("Quote", 0x27),
    ("KeyK", 0x28),
    ("Semicolon", 0x29),
    ("Backslash", 0x2A),
    ("Comma", 0x2B),
    ("Slash", 0x2C),
    ("KeyN", 0x2D),
    ("KeyM", 0x2E),
    ("Period", 0x2F),
    ("Backquote", 0x32),
];

fn signs(layout: &MacLayout) -> Layout {
    let says = |code: u16| {
        Some(KeySign {
            plain: layout.says(code, Held::Nothing)?,
            shifted: layout.says(code, Held::Shift),
            virtual_key: 0,
        })
    };
    Layout(
        PLACES
            .iter()
            .filter_map(|(place, code)| Some((*place, says(*code)?)))
            .collect(),
    )
}

/// The keyboard now: the layout in use and the Latin one used last. Main
/// thread only.
pub fn read() -> Option<Keyboard> {
    let layouts: Vec<Layout> = [MacLayout::in_use(), MacLayout::latin()]
        .into_iter()
        .filter_map(|layout| {
            layout
                .inspect_err(|e| log::warn!("Can't read the keyboard's layout: {e}"))
                .ok()
        })
        .map(|layout| signs(&layout))
        .collect();
    (!layouts.is_empty()).then_some(Keyboard {
        layouts,
        keymap: None,
    })
}

type CfStringRef = *const c_void;
type Center = *const c_void;

#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    static kTISNotifySelectedKeyboardInputSourceChanged: CfStringRef;
    fn TISCreateInputSourceList(properties: *const c_void, all_installed: u8) -> *const c_void;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFNotificationCenterGetDistributedCenter() -> Center;
    fn CFNotificationCenterAddObserver(
        center: Center,
        observer: *const c_void,
        callback: extern "C" fn(Center, *mut c_void, CfStringRef, *const c_void, *const c_void),
        name: CfStringRef,
        object: *const c_void,
        suspension_behavior: isize,
    );
}

/// `CFNotificationSuspensionBehaviorDeliverImmediately`: also while another
/// app is in front, where the overlay may be showing keys.
const DELIVER_IMMEDIATELY: isize = 4;

extern "C" fn switched(
    _: Center,
    hears: *mut c_void,
    _: CfStringRef,
    _: *const c_void,
    _: *const c_void,
) {
    // SAFETY: the pointer `follow` gave, to a value that is never let go of.
    let hears = unsafe { &*hears.cast::<Hears>() };
    hears(read());
}

/// Tells `hears` the keyboard now and at each switch. The notification comes
/// through the main thread's run loop.
pub(super) fn follow(hears: Hears) {
    // Heard as long as the app runs.
    let hears: &'static Hears = Box::leak(Box::new(hears));
    // SAFETY: the name is Carbon's constant, and the observer handed to the
    // callback lives as long as the program.
    unsafe {
        CFNotificationCenterAddObserver(
            CFNotificationCenterGetDistributedCenter(),
            std::ptr::from_ref(hears).cast(),
            switched,
            kTISNotifySelectedKeyboardInputSourceChanged,
            std::ptr::null(),
            DELIVER_IMMEDIATELY,
        );
    }
    hears(read());
}

/// The installed layout with the input source `id`
/// ("com.apple.keylayout.German"), whether it is set up or not, for the test
/// on macOS's own layouts. Main thread only.
pub fn layout_named(id: &str) -> Option<Layout> {
    use objc2::rc::Retained;
    use objc2_foundation::{NSArray, NSDictionary, NSString};

    // `kTISPropertyInputSourceID` has its own name as its value.
    let filter = NSDictionary::from_slices(
        &[&*NSString::from_str("TISPropertyInputSourceID")],
        &[&*NSString::from_str(id)],
    );
    // SAFETY: a CFDictionary is an NSDictionary; the list comes with a
    // reference of its own, and so does the source `MacLayout` takes over.
    unsafe {
        let list = TISCreateInputSourceList(Retained::as_ptr(&filter).cast(), 1);
        let list: Retained<NSArray> = Retained::from_raw(list.cast_mut().cast())?;
        let source = Retained::into_raw(list.firstObject()?);
        MacLayout::of(source.cast_const().cast())
            .ok()
            .map(|layout| signs(&layout))
    }
}
