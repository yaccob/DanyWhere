//! DanyWhere: the selection on macOS as `on_request` reads it, through the
//! Accessibility API alone (the platform package, WP-A). Only the calls
//! themselves: what to call when is `on_request`'s.
//!
//! The calls are those of the measurement's probe
//! (`qa/skripte/2026-11-29_2235_markierung-als-kontext_messung.swift` in the
//! sidecar): the app in front from NSWorkspace (the system-wide element's
//! `AXFocusedApplication` failed there with `kAXErrorCannotComplete`), the
//! app element's `AXFocusedUIElement`, `AXSelectedText`, the text markers
//! (`AXSelectedTextMarkerRange`, `AXStringForTextMarkerRange`) and
//! `AXSelectedTextRange`. The Accessibility FFI is duplicated from
//! `window_capture` on purpose (a shared module comes later).

use std::ffi::c_void;
use std::ptr::NonNull;
use std::time::Duration;

use objc2::rc::Retained;
use objc2_app_kit::NSWorkspace;
use objc2_foundation::NSString;

use super::reader::{FrontApp, SelectionPlatform};

type CFTypeRef = *const c_void;
type AXUIElementRef = *const c_void;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct CFRange {
    location: isize,
    length: isize,
}

const AX_SUCCESS: i32 = 0;
/// `kAXValueTypeCFRange`.
const AX_VALUE_CF_RANGE: u32 = 4;
/// How long one Accessibility call may wait for its app: a hung app must
/// not hold up the read (the plan's budget is about 600 ms in all).
const MESSAGING_TIMEOUT: f32 = 0.25;
/// `kCGEventSourceStateHIDSystemState`: the keys physically held.
const SOURCE_HID_SYSTEM: i32 = 1;
/// The modifier keys, left and right (`kVK_RightCommand`, `kVK_Command`,
/// `kVK_Shift`, `kVK_Option`, `kVK_Control`, `kVK_RightShift`,
/// `kVK_RightOption`, `kVK_RightControl`, `kVK_Function`); not Caps Lock,
/// which may stay on.
const MODIFIER_KEYS: [u16; 9] = [54, 55, 56, 58, 59, 60, 61, 62, 63];
/// Whether a modifier key is physically held now, one by one, not the
/// state's flags: those also carry what posted events said, such as a
/// scripted key, and Dev saw "a modifier key is
/// still held" seconds after ⌥↩ (2026-11-30). Also asked before DanyWhere's
/// own keys (`own_keys_out`).
pub(crate) fn modifier_keys_held() -> bool {
    MODIFIER_KEYS.iter().any(|&key| {
        // SAFETY: a plain query of a key's state.
        unsafe { CGEventSourceKeyState(SOURCE_HID_SYSTEM, key) }
    })
}

#[link(name = "ApplicationServices", kind = "framework")]
extern "C" {
    fn AXUIElementCreateApplication(pid: i32) -> AXUIElementRef;
    fn AXUIElementCopyAttributeValue(
        element: AXUIElementRef,
        attribute: CFTypeRef,
        value: *mut CFTypeRef,
    ) -> i32;
    fn AXUIElementSetAttributeValue(
        element: AXUIElementRef,
        attribute: CFTypeRef,
        value: CFTypeRef,
    ) -> i32;
    fn AXUIElementCopyParameterizedAttributeValue(
        element: AXUIElementRef,
        attribute: CFTypeRef,
        parameter: CFTypeRef,
        value: *mut CFTypeRef,
    ) -> i32;
    fn AXUIElementSetMessagingTimeout(element: AXUIElementRef, seconds: f32) -> i32;
    fn AXUIElementGetTypeID() -> usize;
    fn AXValueGetValue(value: CFTypeRef, value_type: u32, out: *mut c_void) -> u8;
    fn AXValueGetType(value: CFTypeRef) -> u32;
    fn AXValueGetTypeID() -> usize;
}

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGEventSourceKeyState(state: i32, key: u16) -> bool;
}

#[link(name = "CoreFoundation", kind = "framework")]
#[allow(non_upper_case_globals)]
extern "C" {
    static kCFBooleanTrue: CFTypeRef;
    static kCFBooleanFalse: CFTypeRef;
    fn CFRetain(cf: CFTypeRef) -> CFTypeRef;
    fn CFRelease(cf: CFTypeRef);
    fn CFEqual(a: CFTypeRef, b: CFTypeRef) -> u8;
    fn CFGetTypeID(cf: CFTypeRef) -> usize;
    fn CFStringGetTypeID() -> usize;
}

/// A CF object this side owns (+1), released once when it goes; every CF
/// object of this module is held in one. It can't hold NULL: a Create or
/// Copy call that gave nothing gives no `Cf` at all, so nothing here ever
/// releases NULL. (Dev stopped with "CFRelease() called with NULL" on
/// 2026-11-30 after an attribute TextEdit's text area doesn't have: the
/// former `then_some(Self(value))` built a `Cf` for NULL and dropped it, as
/// `input_method::platform::cf` once did, 2026-11-24.)
struct Cf(NonNull<c_void>);

impl Cf {
    /// Takes over `value`'s +1 reference; `None` for NULL, which owns
    /// nothing.
    fn owned(value: CFTypeRef) -> Option<Self> {
        NonNull::new(value.cast_mut()).map(Self)
    }

    /// The reference, for a CF call; it stays this one's.
    fn get(&self) -> CFTypeRef {
        self.0.as_ptr().cast_const()
    }
}

impl Clone for Cf {
    fn clone(&self) -> Self {
        // SAFETY: a live CF object; the reference taken is the clone's.
        unsafe { CFRetain(self.get()) };
        Self(self.0)
    }
}

impl Drop for Cf {
    fn drop(&mut self) {
        // SAFETY: a non-null CF object this side owns (+1).
        unsafe { CFRelease(self.get()) }
    }
}

/// An attribute name as the CFString the AX calls take.
fn name(attribute: &str) -> Retained<NSString> {
    NSString::from_str(attribute)
}

fn cf_name(name: &NSString) -> CFTypeRef {
    // A CFString is an NSString (toll-free bridged).
    (name as *const NSString).cast()
}

/// An element of an app's accessibility tree, retained while it lives
/// (a [`Cf`]: a clone retains, each drop releases once).
#[derive(Clone)]
pub(super) struct AxElement(Cf);

// SAFETY: an AXUIElementRef is an immutable CF object; every AX call on it
// is a message to its app and may come from any thread. It is retained for
// as long as this lives.
unsafe impl Send for AxElement {}
unsafe impl Sync for AxElement {}

impl AxElement {
    /// The element's reference, for the AX calls; it stays this element's.
    fn raw(&self) -> AXUIElementRef {
        self.0.get()
    }

    /// The application element of process `pid`.
    fn application(pid: i32) -> Option<Self> {
        // SAFETY: AXUIElementCreateApplication returns a +1 reference or null.
        Self::adopt(unsafe { AXUIElementCreateApplication(pid) })
    }

    /// Takes over `value` (+1) if it is an AXUIElement, with the short
    /// messaging timeout; releases it otherwise; NULL gives nothing.
    fn adopt(value: CFTypeRef) -> Option<Self> {
        Self::from_owned(Cf::owned(value)?)
    }

    /// `value` as an element if it is an AXUIElement; released otherwise.
    fn from_owned(value: Cf) -> Option<Self> {
        // SAFETY: `value` is a live CF object.
        if unsafe { CFGetTypeID(value.get()) != AXUIElementGetTypeID() } {
            return None;
        }
        // SAFETY: a live AXUIElementRef this side owns.
        unsafe { AXUIElementSetMessagingTimeout(value.get(), MESSAGING_TIMEOUT) };
        Some(Self(value))
    }

    fn copy(&self, attribute: &str) -> Option<Cf> {
        let attribute = name(attribute);
        let mut value: CFTypeRef = std::ptr::null();
        // SAFETY: a valid element and attribute name; on success the value is
        // ours (+1), released by `Cf`.
        let error =
            unsafe { AXUIElementCopyAttributeValue(self.raw(), cf_name(&attribute), &mut value) };
        owned_result(error, value)
    }

    fn copy_with(&self, attribute: &str, parameter: CFTypeRef) -> Option<Cf> {
        let attribute = name(attribute);
        let mut value: CFTypeRef = std::ptr::null();
        // SAFETY: as in `copy`; `parameter` is a live CF object of the caller.
        let error = unsafe {
            AXUIElementCopyParameterizedAttributeValue(
                self.raw(),
                cf_name(&attribute),
                parameter,
                &mut value,
            )
        };
        owned_result(error, value)
    }

    fn set(&self, attribute: &str, value: CFTypeRef) -> bool {
        let attribute = name(attribute);
        // SAFETY: a valid element, attribute name and value.
        unsafe {
            AXUIElementSetAttributeValue(self.raw(), cf_name(&attribute), value) == AX_SUCCESS
        }
    }

    fn string(&self, attribute: &str) -> Option<String> {
        string_of(&self.copy(attribute)?)
    }

    fn element(&self, attribute: &str) -> Option<AxElement> {
        Self::from_owned(self.copy(attribute)?)
    }

    /// The length of `AXSelectedTextRange`.
    fn range_length(&self) -> Option<usize> {
        range_length_of(&self.copy("AXSelectedTextRange")?)
    }
}

/// What an AX Copy call left in its out value, as this side's: the value
/// when the call succeeded, else nothing; a value left despite an error is
/// released, and NULL owns nothing either way.
fn owned_result(error: i32, value: CFTypeRef) -> Option<Cf> {
    let value = Cf::owned(value);
    if error == AX_SUCCESS {
        value
    } else {
        None
    }
}

fn string_of(value: &Cf) -> Option<String> {
    // SAFETY: `value` is a live CF object; a CFString is an NSString that
    // lives at least as long as `value`.
    unsafe {
        if CFGetTypeID(value.get()) != CFStringGetTypeID() {
            return None;
        }
        Some((*(value.get() as *const NSString)).to_string())
    }
}

fn range_length_of(value: &Cf) -> Option<usize> {
    let mut range = CFRange::default();
    // SAFETY: `value` is a live CF object, checked to be a CFRange AXValue
    // before it is read into `range`.
    let read = unsafe {
        CFGetTypeID(value.get()) == AXValueGetTypeID()
            && AXValueGetType(value.get()) == AX_VALUE_CF_RANGE
            && AXValueGetValue(
                value.get(),
                AX_VALUE_CF_RANGE,
                (&mut range as *mut CFRange).cast(),
            ) != 0
    };
    if !read || range.location < 0 || range.length < 0 {
        return None;
    }
    Some(range.length as usize)
}

/// macOS as `on_request` reads it.
pub(super) struct MacPlatform;

impl MacPlatform {
    pub(super) fn new() -> Self {
        Self
    }

    fn markers(&self, element: &AxElement) -> Option<Cf> {
        element.copy("AXSelectedTextMarkerRange")
    }
}

impl SelectionPlatform for MacPlatform {
    type Element = AxElement;

    fn front_app(&self) -> Option<FrontApp> {
        front_app_now()
    }

    fn secure_input(&self) -> bool {
        crate::secure_input::is_enabled_now()
    }

    fn focused_element(&self, pid: i32) -> Option<AxElement> {
        AxElement::application(pid)?.element("AXFocusedUIElement")
    }

    fn ask_for_tree(&self, pid: i32, enhanced: bool) {
        let Some(app) = AxElement::application(pid) else {
            return;
        };
        // SAFETY: kCFBooleanTrue is a constant CFBoolean.
        let yes = unsafe { kCFBooleanTrue };
        app.set("AXManualAccessibility", yes);
        if enhanced {
            app.set("AXEnhancedUserInterface", yes);
        }
    }

    fn reset_enhanced(&self, pid: i32) {
        let Some(app) = AxElement::application(pid) else {
            return;
        };
        // SAFETY: kCFBooleanFalse is a constant CFBoolean.
        let no = unsafe { kCFBooleanFalse };
        if !app.set("AXEnhancedUserInterface", no) {
            log::debug!("Selection: process {pid} kept AXEnhancedUserInterface on");
        }
    }

    fn role(&self, element: &AxElement) -> Option<String> {
        element.string("AXRole")
    }

    fn subrole(&self, element: &AxElement) -> Option<String> {
        element.string("AXSubrole")
    }

    fn parent(&self, element: &AxElement) -> Option<AxElement> {
        element.element("AXParent")
    }

    fn selected_text(&self, element: &AxElement) -> Option<String> {
        element.string("AXSelectedText")
    }

    fn marker_text(&self, element: &AxElement) -> Option<String> {
        let range = self.markers(element)?;
        string_of(&element.copy_with("AXStringForTextMarkerRange", range.get())?)
    }

    fn selected_range(&self, element: &AxElement) -> Option<usize> {
        element.range_length()
    }

    fn pause(&self, duration: Duration) {
        std::thread::sleep(duration);
    }

    fn window_title(&self, pid: i32) -> Option<String> {
        AxElement::application(pid)?
            .element("AXFocusedWindow")?
            .string("AXTitle")
    }
}

/// The bundle identifier of the running process `pid`; `None` when no
/// application runs as it.
pub(super) fn app_id_of(pid: i32) -> Option<String> {
    let app = objc2_app_kit::NSRunningApplication::runningApplicationWithProcessIdentifier(pid)?;
    Some(app.bundleIdentifier()?.to_string())
}

/// The application in front, from NSWorkspace (no Accessibility needed).
fn front_app_now() -> Option<FrontApp> {
    let app = NSWorkspace::sharedWorkspace().frontmostApplication()?;
    let id = app.bundleIdentifier()?.to_string();
    let name = app
        .localizedName()
        .map(|n| n.to_string())
        .unwrap_or_else(|| id.clone());
    Some(FrontApp {
        id,
        name,
        pid: app.processIdentifier(),
    })
}

/// DanyWhere: how long the application in front may take to say which of
/// its windows has the keyboard focus (`FocusedAxWindow::of`), asked once
/// before a text goes in and once after a wait before a key of DanyWhere's.
const FOCUS_TIMEOUT: f32 = 0.1;

/// DanyWhere: the window with the keyboard focus of the application in
/// front, its `AXFocusedWindow`, as `own_keys` compares it before a key of
/// DanyWhere's after a wait: two are one window if `CFEqual` says so. A
/// list of suggestions, a completion list, a tooltip or a palette doesn't
/// take that focus; a dialog or another window does.
pub(crate) struct FocusedAxWindow(AxElement);

impl FocusedAxWindow {
    /// Process `pid`'s focused window; `None` where it doesn't answer
    /// within [`FOCUS_TIMEOUT`], has none, or DanyWhere may not ask
    /// (Accessibility). Never DanyWhere's own process, whose answer would
    /// need the main thread that may be the one asking.
    pub(crate) fn of(pid: i32) -> Option<Self> {
        if pid == std::process::id() as i32 {
            return None;
        }
        let app = AxElement::application(pid)?;
        // SAFETY: a live AXUIElementRef this side owns.
        unsafe { AXUIElementSetMessagingTimeout(app.raw(), FOCUS_TIMEOUT) };
        app.element("AXFocusedWindow").map(Self)
    }
}

/// DanyWhere: the Accessibility role of process `pid`'s focused element,
/// for the log's line before a text goes in
/// (`danywhere_core::insertion_place`): its role alone, nothing of its value
/// or title. `None` where it doesn't answer within [`FOCUS_TIMEOUT`], has
/// none, or DanyWhere may not ask; never DanyWhere's own process.
pub(crate) fn focused_role_of(pid: i32) -> Option<String> {
    if pid == std::process::id() as i32 {
        return None;
    }
    let app = AxElement::application(pid)?;
    // SAFETY: a live AXUIElementRef this side owns.
    unsafe { AXUIElementSetMessagingTimeout(app.raw(), FOCUS_TIMEOUT) };
    let focused = app.element("AXFocusedUIElement")?;
    // SAFETY: a live AXUIElementRef this side owns.
    unsafe { AXUIElementSetMessagingTimeout(focused.raw(), FOCUS_TIMEOUT) };
    focused.string("AXRole")
}

impl danywhere_core::own_keys::SameWindow for FocusedAxWindow {
    fn same_as(&self, other: &dyn danywhere_core::own_keys::SameWindow) -> bool {
        other
            .as_any()
            .downcast_ref::<FocusedAxWindow>()
            // SAFETY: two live AXUIElementRefs.
            .is_some_and(|other| unsafe { CFEqual(self.0.raw(), other.0.raw()) != 0 })
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

#[cfg(test)]
mod tests {
    //! The ownership of CF objects, without Accessibility: no app is asked
    //! anything, the objects are CFStrings made here and an application
    //! element of DanyWhere's own process (creating one asks nothing).

    use super::*;

    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        fn CFGetRetainCount(cf: CFTypeRef) -> isize;
        fn CFStringCreateWithBytes(
            allocator: CFTypeRef,
            bytes: *const u8,
            length: isize,
            encoding: u32,
            external: u8,
        ) -> CFTypeRef;
    }

    /// `kCFStringEncodingUTF8`.
    const UTF8: u32 = 0x0800_0100;
    /// `kAXErrorNoValue`: the element has no such attribute (TextEdit's text
    /// area and `AXSubrole`).
    const AX_NO_VALUE: i32 = -25212;
    /// `kAXErrorFailure`.
    const AX_FAILURE: i32 = -25200;

    /// A CFString on the heap (long, so not a tagged pointer), owned by the
    /// test: its retain count is 1.
    fn heap_string() -> CFTypeRef {
        let text = "DanyWhere prüft, wem dieser Text gehört, und gibt ihn einmal frei.";
        // SAFETY: the bytes are valid for their length and copied.
        let string = unsafe {
            CFStringCreateWithBytes(
                std::ptr::null(),
                text.as_ptr(),
                text.len() as isize,
                UTF8,
                0,
            )
        };
        assert!(!string.is_null());
        string
    }

    fn count(cf: CFTypeRef) -> isize {
        // SAFETY: a live CF object.
        unsafe { CFGetRetainCount(cf) }
    }

    /// `cf` with one more reference, for an owner to take over.
    fn one_more(cf: CFTypeRef) -> CFTypeRef {
        // SAFETY: a live CF object.
        unsafe { CFRetain(cf) }
    }

    fn release(cf: CFTypeRef) {
        // SAFETY: balances the test's own reference.
        unsafe { CFRelease(cf) }
    }

    #[test]
    fn taking_null_owns_nothing_and_releases_nothing() {
        // Dev, 2026-11-30 01:10: "CFRelease() called with NULL" on the
        // read's thread, after an attribute TextEdit doesn't have.
        assert!(Cf::owned(std::ptr::null()).is_none());
    }

    #[test]
    fn a_copy_that_left_nothing_releases_nothing() {
        for error in [AX_NO_VALUE, AX_FAILURE, AX_SUCCESS] {
            assert!(owned_result(error, std::ptr::null()).is_none(), "{error}");
        }
    }

    #[test]
    fn a_copy_that_failed_but_left_a_value_releases_it_once() {
        let string = heap_string();
        let taken = owned_result(AX_FAILURE, one_more(string));
        assert!(taken.is_none());
        assert_eq!(count(string), 1, "released once");
        release(string);
    }

    #[test]
    fn a_copied_value_is_owned_and_released_once_on_drop() {
        let string = heap_string();
        let owned = owned_result(AX_SUCCESS, one_more(string)).expect("owned");
        assert_eq!(count(string), 2, "taken over, not retained again");
        drop(owned);
        assert_eq!(count(string), 1, "released once");
        release(string);
    }

    #[test]
    fn what_isnt_an_element_is_released_once_and_an_element_is_kept() {
        // Not an AXUIElement: given back released.
        let string = heap_string();
        assert!(AxElement::adopt(one_more(string)).is_none());
        assert_eq!(count(string), 1);
        release(string);
        // NULL: nothing.
        assert!(AxElement::adopt(std::ptr::null()).is_none());
        // An application element: kept, a clone retains, each releases once.
        let element = AxElement::application(std::process::id() as i32).expect("an element");
        let before = count(element.raw());
        let clone = element.clone();
        assert_eq!(count(element.raw()), before + 1);
        drop(clone);
        assert_eq!(count(element.raw()), before);
    }
}
