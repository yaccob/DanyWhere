//! DanyWhere: the selection and the cursor on macOS, through the
//! Accessibility API, with ⌘C as the last resort (the platform package,
//! WP-A). Only the calls themselves: what to call when is `reader`'s.
//!
//! The calls are those of the measurement's probe
//! (`qa/skripte/2026-11-29_2235_markierung-als-kontext_messung.swift` in the
//! sidecar): the app in front from NSWorkspace (the system-wide element's
//! `AXFocusedApplication` failed there with `kAXErrorCannotComplete`), the
//! app element's `AXFocusedUIElement`, `AXSelectedText`, the text markers
//! (`AXSelectedTextMarkerRange`, `AXStringForTextMarkerRange`),
//! `AXSelectedTextRange`, and keys posted to the HID event tap. The
//! Accessibility FFI is duplicated from `window_capture` on purpose (a shared
//! module comes later).

use std::cell::OnceCell;
use std::ffi::c_void;
use std::sync::{mpsc, OnceLock, TryLockError};
use std::time::{Duration, Instant};

use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_app_kit::{
    NSPasteboard, NSPasteboardItem, NSPasteboardTypeString, NSPasteboardWriting, NSWorkspace,
};
use objc2_foundation::{NSArray, NSData, NSString};
use tauri::AppHandle;

use super::reader::{FrontApp, SelectionPlatform, PASTE_LOCK_WAIT, POLL};
use super::TextRange;

type CFTypeRef = *const c_void;
type AXUIElementRef = *const c_void;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct CFRange {
    location: isize,
    length: isize,
}

#[repr(C)]
struct CFArrayCallBacks {
    version: isize,
    retain: *const c_void,
    release: *const c_void,
    copy_description: *const c_void,
    equal: *const c_void,
}

const AX_SUCCESS: i32 = 0;
/// `kAXValueTypeCFRange`.
const AX_VALUE_CF_RANGE: u32 = 4;
/// How long one Accessibility call may wait for its app: a hung app must
/// not hold up the read (the plan's budget is about 600 ms in all).
const MESSAGING_TIMEOUT: f32 = 0.25;
/// `kCGEventSourceStateCombinedSessionState`, as the probe posted its keys.
const SOURCE_COMBINED_SESSION: i32 = 0;
/// `kCGEventSourceStateHIDSystemState`: the keys physically held.
const SOURCE_HID_SYSTEM: i32 = 1;
/// `kCGHIDEventTap`.
const HID_EVENT_TAP: u32 = 0;
/// `kCGEventFlagMaskCommand`.
const FLAG_COMMAND: u64 = 0x0010_0000;
/// ⇧, ⌃, ⌥, ⌘ and fn (`kCGEventFlagMaskShift` … `kCGEventFlagMaskSecondaryFn`);
/// not Caps Lock, which may stay on.
const HELD_MODIFIERS: u64 = 0x0002_0000 | 0x0004_0000 | 0x0008_0000 | 0x0010_0000 | 0x0080_0000;
/// `kVK_RightArrow`: the same key in every layout.
const RIGHT_ARROW: u16 = 124;
/// `kVK_ANSI_C`, when the layout's key can't be resolved.
const ANSI_C: u16 = 8;
/// How long the main thread may take to resolve the layout's C.
const KEYCODE_WAIT: Duration = Duration::from_millis(300);
/// A clipboard holding more than this isn't saved for a copy, so no copy
/// comes (the plan's limit for large contents).
const CLIPBOARD_LIMIT: usize = 32 * 1024 * 1024;
/// The mark password managers put on a copied password (nspasteboard.org).
/// Such a clipboard isn't saved for a copy, so no copy comes: put back, it
/// would have a new change count, and the password manager, which clears
/// the clipboard later only while it still holds its own copy, would leave
/// the password there.
const CONCEALED_TYPE: &str = "org.nspasteboard.ConcealedType";

/// Roles that take typed text.
const TEXT_ROLES: &[&str] = &["AXTextField", "AXTextArea", "AXComboBox", "AXSearchField"];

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
    fn AXUIElementIsAttributeSettable(
        element: AXUIElementRef,
        attribute: CFTypeRef,
        settable: *mut u8,
    ) -> i32;
    fn AXUIElementCopyParameterizedAttributeValue(
        element: AXUIElementRef,
        attribute: CFTypeRef,
        parameter: CFTypeRef,
        value: *mut CFTypeRef,
    ) -> i32;
    fn AXUIElementSetMessagingTimeout(element: AXUIElementRef, seconds: f32) -> i32;
    fn AXUIElementGetTypeID() -> usize;
    fn AXValueCreate(value_type: u32, value: *const c_void) -> CFTypeRef;
    fn AXValueGetValue(value: CFTypeRef, value_type: u32, out: *mut c_void) -> u8;
    fn AXValueGetType(value: CFTypeRef) -> u32;
    fn AXValueGetTypeID() -> usize;
}

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGEventSourceCreate(state: i32) -> CFTypeRef;
    fn CGEventSourceFlagsState(state: i32) -> u64;
    fn CGEventCreateKeyboardEvent(source: CFTypeRef, key: u16, key_down: bool) -> CFTypeRef;
    fn CGEventSetFlags(event: CFTypeRef, flags: u64);
    fn CGEventPost(tap: u32, event: CFTypeRef);
}

#[link(name = "CoreFoundation", kind = "framework")]
#[allow(non_upper_case_globals)]
extern "C" {
    static kCFBooleanTrue: CFTypeRef;
    static kCFTypeArrayCallBacks: CFArrayCallBacks;
    fn CFRetain(cf: CFTypeRef) -> CFTypeRef;
    fn CFRelease(cf: CFTypeRef);
    fn CFEqual(a: CFTypeRef, b: CFTypeRef) -> u8;
    fn CFGetTypeID(cf: CFTypeRef) -> usize;
    fn CFStringGetTypeID() -> usize;
    fn CFArrayCreate(
        allocator: CFTypeRef,
        values: *const CFTypeRef,
        count: isize,
        callbacks: *const CFArrayCallBacks,
    ) -> CFTypeRef;
}

/// The app, for resolving the layout's C on the main thread; set by every
/// read, so the copy at the end has it too.
static APP: OnceLock<AppHandle> = OnceLock::new();

/// Keeps `app` for the main-thread calls of later copies.
pub(super) fn remember_app(app: &AppHandle) {
    let _ = APP.set(app.clone());
}

/// The app kept by [`remember_app`].
pub(super) fn app() -> Option<AppHandle> {
    APP.get().cloned()
}

/// A CF object this side owns (+1), released when it goes.
struct Cf(CFTypeRef);

impl Cf {
    /// Takes over `value`'s +1 reference; `None` for null.
    fn owned(value: CFTypeRef) -> Option<Self> {
        (!value.is_null()).then_some(Self(value))
    }
}

impl Drop for Cf {
    fn drop(&mut self) {
        // SAFETY: `self.0` is a non-null CF object this side owns.
        unsafe { CFRelease(self.0) }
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

/// An element of an app's accessibility tree, retained while it lives.
pub(super) struct AxElement(AXUIElementRef);

// SAFETY: an AXUIElementRef is an immutable CF object; every AX call on it
// is a message to its app and may come from any thread. It is retained for
// as long as this lives (Clone retains, Drop releases).
unsafe impl Send for AxElement {}
unsafe impl Sync for AxElement {}

impl Clone for AxElement {
    fn clone(&self) -> Self {
        // SAFETY: `self.0` is a valid, retained AXUIElementRef.
        unsafe { CFRetain(self.0) };
        Self(self.0)
    }
}

impl Drop for AxElement {
    fn drop(&mut self) {
        // SAFETY: balances the reference this element owns.
        unsafe { CFRelease(self.0) }
    }
}

impl AxElement {
    /// The application element of process `pid`.
    fn application(pid: i32) -> Option<Self> {
        // SAFETY: AXUIElementCreateApplication returns a +1 reference or null.
        let element = unsafe { AXUIElementCreateApplication(pid) };
        Self::adopt(element)
    }

    /// Takes over `value` (+1) if it is an AXUIElement, with the short
    /// messaging timeout; releases it otherwise.
    fn adopt(value: CFTypeRef) -> Option<Self> {
        let value = Cf::owned(value)?;
        // SAFETY: `value` is a live CF object.
        if unsafe { CFGetTypeID(value.0) != AXUIElementGetTypeID() } {
            return None;
        }
        let element = value.0;
        std::mem::forget(value);
        // SAFETY: `element` is a live AXUIElementRef this side owns.
        unsafe { AXUIElementSetMessagingTimeout(element, MESSAGING_TIMEOUT) };
        Some(Self(element))
    }

    fn copy(&self, attribute: &str) -> Option<Cf> {
        let attribute = name(attribute);
        let mut value: CFTypeRef = std::ptr::null();
        // SAFETY: a valid element and attribute name; on success the value is
        // ours (+1), released by `Cf`.
        let error =
            unsafe { AXUIElementCopyAttributeValue(self.0, cf_name(&attribute), &mut value) };
        let value = Cf::owned(value);
        (error == AX_SUCCESS).then_some(value).flatten()
    }

    fn copy_with(&self, attribute: &str, parameter: CFTypeRef) -> Option<Cf> {
        let attribute = name(attribute);
        let mut value: CFTypeRef = std::ptr::null();
        // SAFETY: as in `copy`; `parameter` is a live CF object of the caller.
        let error = unsafe {
            AXUIElementCopyParameterizedAttributeValue(
                self.0,
                cf_name(&attribute),
                parameter,
                &mut value,
            )
        };
        let value = Cf::owned(value);
        (error == AX_SUCCESS).then_some(value).flatten()
    }

    fn set(&self, attribute: &str, value: CFTypeRef) -> bool {
        let attribute = name(attribute);
        // SAFETY: a valid element, attribute name and value.
        unsafe { AXUIElementSetAttributeValue(self.0, cf_name(&attribute), value) == AX_SUCCESS }
    }

    fn settable(&self, attribute: &str) -> bool {
        let attribute = name(attribute);
        let mut settable = 0u8;
        // SAFETY: a valid element and attribute name; `settable` is ours.
        let error =
            unsafe { AXUIElementIsAttributeSettable(self.0, cf_name(&attribute), &mut settable) };
        error == AX_SUCCESS && settable != 0
    }

    fn string(&self, attribute: &str) -> Option<String> {
        string_of(&self.copy(attribute)?)
    }

    fn element(&self, attribute: &str) -> Option<AxElement> {
        let value = self.copy(attribute)?;
        let raw = value.0;
        std::mem::forget(value);
        Self::adopt(raw)
    }

    fn range(&self) -> Option<TextRange> {
        range_of(&self.copy("AXSelectedTextRange")?)
    }
}

fn string_of(value: &Cf) -> Option<String> {
    // SAFETY: `value` is a live CF object; a CFString is an NSString that
    // lives at least as long as `value`.
    unsafe {
        if CFGetTypeID(value.0) != CFStringGetTypeID() {
            return None;
        }
        Some((*(value.0 as *const NSString)).to_string())
    }
}

fn range_of(value: &Cf) -> Option<TextRange> {
    let mut range = CFRange::default();
    // SAFETY: `value` is a live CF object, checked to be a CFRange AXValue
    // before it is read into `range`.
    let read = unsafe {
        CFGetTypeID(value.0) == AXValueGetTypeID()
            && AXValueGetType(value.0) == AX_VALUE_CF_RANGE
            && AXValueGetValue(
                value.0,
                AX_VALUE_CF_RANGE,
                (&mut range as *mut CFRange).cast(),
            ) != 0
    };
    if !read || range.location < 0 || range.length < 0 {
        return None;
    }
    Some(TextRange {
        location: range.location as usize,
        length: range.length as usize,
    })
}

/// Posts `key` down and up with exactly `flags`, as the probe did.
fn post_key(key: u16, flags: u64) -> bool {
    // SAFETY: the source and events are created here and released below.
    unsafe {
        let source = CGEventSourceCreate(SOURCE_COMBINED_SESSION);
        let mut posted = true;
        for down in [true, false] {
            let event = CGEventCreateKeyboardEvent(source, key, down);
            if event.is_null() {
                posted = false;
                continue;
            }
            CGEventSetFlags(event, flags);
            CGEventPost(HID_EVENT_TAP, event);
            CFRelease(event);
        }
        if !source.is_null() {
            CFRelease(source);
        }
        posted
    }
}

/// The key of C in the active layout, resolved on the main thread (TIS
/// needs it); ANSI C when that can't be done in time.
fn resolve_copy_key() -> u16 {
    let Some(app) = APP.get() else {
        return ANSI_C;
    };
    let (sender, receiver) = mpsc::sync_channel(1);
    let asked = app.run_on_main_thread(move || {
        let _ = sender.send(crate::input::command_c_keycode());
    });
    if asked.is_err() {
        return ANSI_C;
    }
    receiver.recv_timeout(KEYCODE_WAIT).unwrap_or_else(|_| {
        log::warn!("Selection: the main thread didn't resolve ⌘C in time; using ANSI C");
        ANSI_C
    })
}

/// What the clipboard held: every item with every type's data.
pub(super) type SavedClipboard = Vec<Vec<(Retained<NSString>, Retained<NSData>)>>;

/// macOS as `reader` uses it.
#[derive(Default)]
pub(super) struct MacPlatform {
    copy_key: OnceCell<u16>,
}

impl MacPlatform {
    pub(super) fn new() -> Self {
        Self::default()
    }

    fn markers(&self, element: &AxElement) -> Option<Cf> {
        element.copy("AXSelectedTextMarkerRange")
    }
}

impl SelectionPlatform for MacPlatform {
    type Element = AxElement;
    type Saved = SavedClipboard;

    fn front_app(&self) -> Option<FrontApp> {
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
        string_of(&element.copy_with("AXStringForTextMarkerRange", range.0)?)
    }

    fn selected_range(&self, element: &AxElement) -> Option<TextRange> {
        element.range()
    }

    fn same_element(&self, a: &AxElement, b: &AxElement) -> bool {
        // SAFETY: two live AXUIElementRefs.
        unsafe { CFEqual(a.0, b.0) != 0 }
    }

    fn is_editable(&self, element: &AxElement) -> bool {
        element
            .string("AXRole")
            .is_some_and(|role| TEXT_ROLES.contains(&role.as_str()))
            || element.settable("AXValue")
            // Inside an editable web area (Mail, contenteditable).
            || element.copy("AXEditableAncestor").is_some()
    }

    fn set_range(&self, element: &AxElement, range: TextRange) -> bool {
        let range = CFRange {
            location: range.location as isize,
            length: range.length as isize,
        };
        // SAFETY: AXValueCreate copies `range` into a new AXValue (+1).
        let Some(value) = Cf::owned(unsafe {
            AXValueCreate(AX_VALUE_CF_RANGE, (&range as *const CFRange).cast())
        }) else {
            return false;
        };
        element.set("AXSelectedTextRange", value.0)
    }

    fn collapse_markers(&self, element: &AxElement) -> bool {
        let Some(range) = self.markers(element) else {
            return false;
        };
        let Some(end) = element.copy_with("AXEndTextMarkerForTextMarkerRange", range.0) else {
            return false;
        };
        let markers = [end.0, end.0];
        // SAFETY: the array retains both markers (kCFTypeArrayCallBacks) and
        // is ours (+1).
        let Some(pair) = Cf::owned(unsafe {
            CFArrayCreate(
                std::ptr::null(),
                markers.as_ptr(),
                2,
                std::ptr::addr_of!(kCFTypeArrayCallBacks),
            )
        }) else {
            return false;
        };
        let Some(collapsed) = element.copy_with("AXTextMarkerRangeForUnorderedTextMarkers", pair.0)
        else {
            return false;
        };
        element.set("AXSelectedTextMarkerRange", collapsed.0)
    }

    fn modifiers_held(&self) -> bool {
        // SAFETY: a plain query of the keys held.
        unsafe { CGEventSourceFlagsState(SOURCE_HID_SYSTEM) & HELD_MODIFIERS != 0 }
    }

    fn with_paste_lock(&self, run: &mut dyn FnMut()) -> bool {
        let lock = crate::clipboard::paste_lock();
        let deadline = Instant::now() + PASTE_LOCK_WAIT;
        loop {
            match lock.try_lock() {
                Ok(_guard) => {
                    run();
                    return true;
                }
                Err(TryLockError::Poisoned(poisoned)) => {
                    let _guard = poisoned.into_inner();
                    run();
                    return true;
                }
                Err(TryLockError::WouldBlock) if Instant::now() < deadline => {
                    std::thread::sleep(POLL);
                }
                Err(TryLockError::WouldBlock) => return false,
            }
        }
    }

    fn clipboard_count(&self) -> i64 {
        NSPasteboard::generalPasteboard().changeCount() as i64
    }

    fn save_clipboard(&self) -> Option<SavedClipboard> {
        let board = NSPasteboard::generalPasteboard();
        let mut total = 0usize;
        let mut saved = Vec::new();
        for item in board
            .pasteboardItems()
            .map(|items| items.to_vec())
            .unwrap_or_default()
        {
            let mut kept = Vec::new();
            for kind in item.types().to_vec() {
                if kind.to_string() == CONCEALED_TYPE {
                    return None;
                }
                let Some(data) = item.dataForType(&kind) else {
                    continue;
                };
                total += data.len();
                if total > CLIPBOARD_LIMIT {
                    return None;
                }
                kept.push((kind, data));
            }
            saved.push(kept);
        }
        Some(saved)
    }

    fn restore_clipboard(&self, saved: SavedClipboard) {
        let board = NSPasteboard::generalPasteboard();
        board.clearContents();
        if saved.is_empty() {
            return;
        }
        let items: Vec<Retained<ProtocolObject<dyn NSPasteboardWriting>>> = saved
            .into_iter()
            .map(|kept| {
                let item = NSPasteboardItem::new();
                for (kind, data) in kept {
                    item.setData_forType(&data, &kind);
                }
                ProtocolObject::from_retained(item)
            })
            .collect();
        if !board.writeObjects(&NSArray::from_retained_slice(&items)) {
            log::warn!("Selection: could not put the clipboard back after ⌘C");
        }
    }

    fn clipboard_text(&self) -> Option<String> {
        // SAFETY: NSPasteboardTypeString is a constant of AppKit.
        let kind = unsafe { NSPasteboardTypeString };
        NSPasteboard::generalPasteboard()
            .stringForType(kind)
            .map(|text| text.to_string())
    }

    fn press_copy(&self) -> bool {
        let key = *self.copy_key.get_or_init(resolve_copy_key);
        post_key(key, FLAG_COMMAND)
    }

    fn press_right_arrow(&self) -> bool {
        post_key(RIGHT_ARROW, 0)
    }

    fn pause(&self, duration: Duration) {
        std::thread::sleep(duration);
    }
}
