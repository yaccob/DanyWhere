//! DanyWhere: macOS's keyboard layouts, and what each key says in one
//! (`UCKeyTranslate`), for the paste's Cmd+V (`input`) and the labels of the
//! keys (`keyboard_signs`).
//!
//! The Text Input Sources API belongs to the main thread: macOS ends the app
//! that calls it from another one.

use std::ffi::c_void;

type TisInputSourceRef = *const c_void;
type CfDataRef = *const c_void;
type CfStringRef = *const c_void;

/// macOS's virtual keycodes go from 0 to 127.
pub(crate) const KEYCODE_COUNT: u16 = 128;
const UC_KEY_ACTION_DISPLAY: u16 = 3;
const UC_KEY_TRANSLATE_NO_DEAD_KEYS_MASK: u32 = 1;

#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    fn TISCopyCurrentKeyboardLayoutInputSource() -> TisInputSourceRef;
    fn TISCopyCurrentASCIICapableKeyboardLayoutInputSource() -> TisInputSourceRef;
    fn TISGetInputSourceProperty(
        input_source: TisInputSourceRef,
        property_key: CfStringRef,
    ) -> CfDataRef;
    static kTISPropertyUnicodeKeyLayoutData: CfStringRef;
    fn UCKeyTranslate(
        key_layout: *const u8,
        virtual_key_code: u16,
        key_action: u16,
        modifier_key_state: u32,
        keyboard_type: u32,
        key_translate_options: u32,
        dead_key_state: *mut u32,
        max_string_length: usize,
        actual_string_length: *mut usize,
        unicode_string: *mut u16,
    ) -> i32;
    fn LMGetKbdType() -> u8;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFDataGetBytePtr(data: CfDataRef) -> *const u8;
    fn CFRelease(value: *const c_void);
}

/// The modifier held with a key. `UCKeyTranslate` expects Carbon's modifiers
/// shifted right by 8: `cmdKey` is bit 8 there, `shiftKey` bit 9.
#[derive(Clone, Copy)]
pub(crate) enum Held {
    Nothing = 0,
    Command = 1,
    Shift = 2,
}

/// A keyboard layout, kept as long as this value lives.
pub(crate) struct MacLayout {
    source: TisInputSourceRef,
    /// The layout's `UCKeyboardLayout`, owned by `source`.
    data: *const u8,
    keyboard_type: u32,
}

impl Drop for MacLayout {
    fn drop(&mut self) {
        // SAFETY: `of` got `source` with a reference of its own, which this
        // gives back.
        unsafe { CFRelease(self.source) };
    }
}

impl MacLayout {
    /// The layout in use, an input method's underlying one included. Main
    /// thread only.
    pub(crate) fn in_use() -> Result<Self, String> {
        // SAFETY: called on the main thread; the reference returned is ours.
        Self::of(unsafe { TISCopyCurrentKeyboardLayoutInputSource() })
    }

    /// The layout with Latin letters used last, by which macOS reads Cmd
    /// shortcuts while one without them is in use. Main thread only.
    pub(crate) fn latin() -> Result<Self, String> {
        // SAFETY: as in `in_use`.
        Self::of(unsafe { TISCopyCurrentASCIICapableKeyboardLayoutInputSource() })
    }

    /// The layout of `source`, whose reference it takes over.
    pub(crate) fn of(source: TisInputSourceRef) -> Result<Self, String> {
        if source.is_null() {
            return Err("macOS returned no current keyboard layout input source".into());
        }
        let mut layout = Self {
            source,
            data: std::ptr::null(),
            // SAFETY: LMGetKbdType has no arguments and returns the type of
            // the physical keyboard used last.
            keyboard_type: u32::from(unsafe { LMGetKbdType() }),
        };
        // SAFETY: `source` is retained as long as `layout` lives, and the
        // property constant is provided by Carbon.
        let data = unsafe { TISGetInputSourceProperty(source, kTISPropertyUnicodeKeyLayoutData) };
        if data.is_null() {
            return Err("current macOS keyboard layout has no Unicode layout data".into());
        }
        // SAFETY: `data` is a CFData owned by the retained source.
        layout.data = unsafe { CFDataGetBytePtr(data) };
        if layout.data.is_null() {
            return Err("current macOS keyboard layout data is empty".into());
        }
        Ok(layout)
    }

    /// The one character the key says with `held`, a dead key's accent by
    /// itself.
    pub(crate) fn says(&self, keycode: u16, held: Held) -> Option<char> {
        let mut dead_key_state = 0;
        let mut chars = [0_u16; 4];
        let mut length = 0_usize;
        // SAFETY: `data` points to a UCKeyboardLayout the retained source
        // owns. All output pointers reference initialized local storage of
        // the declared sizes.
        let status = unsafe {
            UCKeyTranslate(
                self.data,
                keycode,
                UC_KEY_ACTION_DISPLAY,
                held as u32,
                self.keyboard_type,
                UC_KEY_TRANSLATE_NO_DEAD_KEYS_MASK,
                &mut dead_key_state,
                chars.len(),
                &mut length,
                chars.as_mut_ptr(),
            )
        };
        let said = chars.get(..length).filter(|_| status == 0)?;
        let mut said = char::decode_utf16(said.iter().copied());
        match (said.next(), said.next()) {
            (Some(Ok(one)), None) => Some(one),
            _ => None,
        }
    }
}
