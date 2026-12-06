//! DanyWhere: whether a microphone is connected over Bluetooth (user,
//! 2026-12-06, B (a); sidecar note
//! `2026-12-06_0545_haltetasten-loeschen-und-nachbearbeitung-je-taste`,
//! section 6): opening one switches a headset into its call mode, so a
//! hold shortcut's tap-through press opens it only once the press is a hold
//! (`dictation_start::secret_start_opens_microphone`).
//!
//! macOS reads the device's transport type from CoreAudio. Windows (the
//! Bluetooth driver's device ids `BTHENUM`, `BTHHFENUM`) and Linux
//! (PipeWire's `device.bus = bluetooth`) answer `false` for now:
//! tap-through is switched on only on macOS so far.

/// Whether the input device named `name` (the system's default input with
/// `None`) is connected over Bluetooth; `false` where it can't be told.
pub fn is_bluetooth_input(name: Option<&str>) -> bool {
    imp::is_bluetooth_input(name)
}

#[cfg(target_os = "macos")]
mod imp {
    use std::ffi::{c_void, CStr};
    use std::os::raw::c_char;

    type AudioObjectId = u32;
    type OsStatus = i32;

    #[repr(C)]
    struct PropertyAddress {
        selector: u32,
        scope: u32,
        element: u32,
    }

    const fn four(code: &[u8; 4]) -> u32 {
        u32::from_be_bytes(*code)
    }

    const SYSTEM_OBJECT: AudioObjectId = 1;
    const SCOPE_GLOBAL: u32 = four(b"glob");
    const SCOPE_INPUT: u32 = four(b"inpt");
    const ELEMENT_MAIN: u32 = 0;
    const HARDWARE_DEVICES: u32 = four(b"dev#");
    const DEFAULT_INPUT_DEVICE: u32 = four(b"dIn ");
    const OBJECT_NAME: u32 = four(b"lnam");
    const DEVICE_STREAMS: u32 = four(b"stm#");
    const TRANSPORT_TYPE: u32 = four(b"tran");
    const TRANSPORT_BLUETOOTH: u32 = four(b"blue");
    const TRANSPORT_BLUETOOTH_LE: u32 = four(b"blea");
    const UTF8: u32 = 0x0800_0100;

    #[link(name = "CoreAudio", kind = "framework")]
    extern "C" {
        fn AudioObjectGetPropertyDataSize(
            object: AudioObjectId,
            address: *const PropertyAddress,
            qualifier_size: u32,
            qualifier: *const c_void,
            size: *mut u32,
        ) -> OsStatus;
        fn AudioObjectGetPropertyData(
            object: AudioObjectId,
            address: *const PropertyAddress,
            qualifier_size: u32,
            qualifier: *const c_void,
            size: *mut u32,
            data: *mut c_void,
        ) -> OsStatus;
    }

    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        fn CFStringGetCString(
            string: *const c_void,
            buffer: *mut c_char,
            size: isize,
            encoding: u32,
        ) -> u8;
        fn CFRelease(object: *const c_void);
    }

    fn address(selector: u32, scope: u32) -> PropertyAddress {
        PropertyAddress {
            selector,
            scope,
            element: ELEMENT_MAIN,
        }
    }

    fn read_u32(object: AudioObjectId, selector: u32) -> Option<u32> {
        let address = address(selector, SCOPE_GLOBAL);
        let mut value: u32 = 0;
        let mut size = std::mem::size_of::<u32>() as u32;
        // SAFETY: `value` is a u32 and `size` says so; CoreAudio writes at
        // most `size` bytes.
        let status = unsafe {
            AudioObjectGetPropertyData(
                object,
                &address,
                0,
                std::ptr::null(),
                &mut size,
                (&mut value as *mut u32).cast(),
            )
        };
        (status == 0).then_some(value)
    }

    fn devices() -> Vec<AudioObjectId> {
        let address = address(HARDWARE_DEVICES, SCOPE_GLOBAL);
        let mut size: u32 = 0;
        // SAFETY: only the size is written.
        let status = unsafe {
            AudioObjectGetPropertyDataSize(SYSTEM_OBJECT, &address, 0, std::ptr::null(), &mut size)
        };
        if status != 0 || size == 0 {
            return Vec::new();
        }
        let mut ids =
            vec![0 as AudioObjectId; size as usize / std::mem::size_of::<AudioObjectId>()];
        // SAFETY: `ids` holds `size` bytes.
        let status = unsafe {
            AudioObjectGetPropertyData(
                SYSTEM_OBJECT,
                &address,
                0,
                std::ptr::null(),
                &mut size,
                ids.as_mut_ptr().cast(),
            )
        };
        if status != 0 {
            return Vec::new();
        }
        ids.truncate(size as usize / std::mem::size_of::<AudioObjectId>());
        ids
    }

    fn has_input(device: AudioObjectId) -> bool {
        let address = address(DEVICE_STREAMS, SCOPE_INPUT);
        let mut size: u32 = 0;
        // SAFETY: only the size is written.
        let status = unsafe {
            AudioObjectGetPropertyDataSize(device, &address, 0, std::ptr::null(), &mut size)
        };
        status == 0 && size > 0
    }

    fn name(device: AudioObjectId) -> Option<String> {
        let address = address(OBJECT_NAME, SCOPE_GLOBAL);
        let mut string: *const c_void = std::ptr::null();
        let mut size = std::mem::size_of::<*const c_void>() as u32;
        // SAFETY: the property is a CFStringRef the caller owns.
        let status = unsafe {
            AudioObjectGetPropertyData(
                device,
                &address,
                0,
                std::ptr::null(),
                &mut size,
                (&mut string as *mut *const c_void).cast(),
            )
        };
        if status != 0 || string.is_null() {
            return None;
        }
        let mut buffer = [0 as c_char; 512];
        // SAFETY: `buffer` has the size given; `string` is released once.
        let read = unsafe {
            let ok = CFStringGetCString(string, buffer.as_mut_ptr(), buffer.len() as isize, UTF8);
            CFRelease(string);
            ok != 0
        };
        read.then(|| {
            // SAFETY: CFStringGetCString wrote a NUL-terminated string.
            unsafe { CStr::from_ptr(buffer.as_ptr()) }
                .to_string_lossy()
                .into_owned()
        })
    }

    pub(super) fn is_bluetooth_input(wanted: Option<&str>) -> bool {
        let device = match wanted {
            None => read_u32(SYSTEM_OBJECT, DEFAULT_INPUT_DEVICE),
            Some(wanted) => devices()
                .into_iter()
                .filter(|&device| has_input(device))
                .find(|&device| name(device).as_deref() == Some(wanted)),
        };
        device
            .and_then(|device| read_u32(device, TRANSPORT_TYPE))
            .is_some_and(|transport| {
                transport == TRANSPORT_BLUETOOTH || transport == TRANSPORT_BLUETOOTH_LE
            })
    }
}

#[cfg(not(target_os = "macos"))]
mod imp {
    pub(super) fn is_bluetooth_input(_name: Option<&str>) -> bool {
        false
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;

    /// Reads the real devices: whatever they are, asking never fails, and a
    /// name no device has is no Bluetooth microphone.
    #[test]
    fn a_device_nobody_has_is_no_bluetooth_microphone() {
        let _ = is_bluetooth_input(None);
        assert!(!is_bluetooth_input(Some(
            "DanyWhere test device that does not exist"
        )));
    }
}
