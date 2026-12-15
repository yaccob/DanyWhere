//! DanyWhere: what the system says this computer's processor is, apart from
//! what this build is for, as raw answers. What follows from them (a
//! package for another processor) is the core's rule,
//! `danywhere_core::package_fit`.
//!
//! - macOS: `sysctl.proc_translated` (1 in a process Rosetta translates, 0
//!   in a native one on Apple silicon, no such name on an Intel Mac) and
//!   `machdep.cpu.brand_string`.
//! - Windows: the native machine of `IsWow64Process2`, resolved at run time
//!   so that a Windows without it still starts the app (the transcription
//!   crate reads the same for its own purpose in
//!   `src-tauri/crates/danywhere-transcription/src/transcription/emulation.rs`;
//!   an adapter crate can't reach into another).
//! - Linux: nothing. Under an emulator such as qemu-user, `uname -m` names
//!   the emulated machine and no interface says that it is emulated, so
//!   there is nothing reliable to read.

use danywhere_core::package_fit::SystemAnswer;

/// Reads what the system says about the processor.
pub trait ProcessorReading {
    fn answer(&self) -> SystemAnswer;
}

/// The running system's answer.
pub struct SystemProcessor;

impl ProcessorReading for SystemProcessor {
    fn answer(&self) -> SystemAnswer {
        read()
    }
}

#[cfg(target_os = "macos")]
fn read() -> SystemAnswer {
    SystemAnswer::Mac {
        translated: sysctl_int(c"sysctl.proc_translated"),
        brand: sysctl_string(c"machdep.cpu.brand_string"),
    }
}

#[cfg(windows)]
fn read() -> SystemAnswer {
    SystemAnswer::Windows {
        native_machine: native_windows_machine(),
    }
}

#[cfg(not(any(target_os = "macos", windows)))]
fn read() -> SystemAnswer {
    SystemAnswer::Nothing
}

/// An integer sysctl, or `None` where the name doesn't exist or isn't one.
#[cfg(target_os = "macos")]
fn sysctl_int(name: &std::ffi::CStr) -> Option<i64> {
    let mut value: libc::c_int = 0;
    let mut len = std::mem::size_of::<libc::c_int>();
    // SAFETY: `value` and `len` are valid for writes of a C int, which the
    // names asked for are; no new value is passed.
    let result = unsafe {
        libc::sysctlbyname(
            name.as_ptr(),
            (&mut value as *mut libc::c_int).cast(),
            &mut len,
            std::ptr::null_mut(),
            0,
        )
    };
    (result == 0 && len == std::mem::size_of::<libc::c_int>()).then_some(i64::from(value))
}

/// A string sysctl, or `None` where the name doesn't exist or isn't text.
#[cfg(target_os = "macos")]
fn sysctl_string(name: &std::ffi::CStr) -> Option<String> {
    let mut len: libc::size_t = 0;
    // SAFETY: a null buffer asks for the length only.
    let result = unsafe {
        libc::sysctlbyname(
            name.as_ptr(),
            std::ptr::null_mut(),
            &mut len,
            std::ptr::null_mut(),
            0,
        )
    };
    if result != 0 || len == 0 || len > 4096 {
        return None;
    }
    let mut buffer = vec![0u8; len];
    // SAFETY: `buffer` is valid for writes of `len` bytes.
    let result = unsafe {
        libc::sysctlbyname(
            name.as_ptr(),
            buffer.as_mut_ptr().cast(),
            &mut len,
            std::ptr::null_mut(),
            0,
        )
    };
    if result != 0 {
        return None;
    }
    buffer.truncate(len);
    let text = std::ffi::CStr::from_bytes_until_nul(&buffer)
        .ok()?
        .to_str()
        .ok()?
        .trim()
        .to_string();
    (!text.is_empty()).then_some(text)
}

#[cfg(windows)]
fn native_windows_machine() -> Option<u16> {
    use windows::core::{s, w, BOOL};
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
    use windows::Win32::System::Threading::GetCurrentProcess;

    type IsWow64Process2 = unsafe extern "system" fn(HANDLE, *mut u16, *mut u16) -> BOOL;

    // SAFETY: GetProcAddress returned the documented IsWow64Process2, whose
    // signature this is; both machines are written by the call.
    unsafe {
        let kernel32 = GetModuleHandleW(w!("kernel32.dll")).ok()?;
        let address = GetProcAddress(kernel32, s!("IsWow64Process2"))?;
        let is_wow64_process2: IsWow64Process2 = std::mem::transmute(address);
        let mut process_machine = 0u16;
        let mut native_machine = 0u16;
        is_wow64_process2(
            GetCurrentProcess(),
            &mut process_machine,
            &mut native_machine,
        )
        .as_bool()
        .then_some(native_machine)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use danywhere_core::package_fit::{self, MACHINE_AMD64, MACHINE_ARM64};
    use danywhere_core::recognition::Computer;

    /// The tests run as a native build, so the system's answer says so:
    /// on a Mac a native process is "not translated" (0 on Apple silicon,
    /// no such name on an Intel Mac), on Windows the native machine is the
    /// build's, and Linux has nothing to say. Either way the build fits.
    #[test]
    fn a_native_build_is_not_in_the_wrong_package() {
        let answer = SystemProcessor.answer();
        println!("system's answer: {answer:?}");
        match &answer {
            SystemAnswer::Mac { translated, brand } => {
                assert_eq!(std::env::consts::OS, "macos");
                if cfg!(target_arch = "aarch64") {
                    assert_eq!(*translated, Some(0), "not translated");
                    assert!(brand.as_deref().is_some_and(|b| b.contains("Apple")));
                } else {
                    assert_ne!(*translated, Some(1), "not translated");
                }
            }
            SystemAnswer::Windows { native_machine } => {
                assert_eq!(std::env::consts::OS, "windows");
                let own = if cfg!(target_arch = "aarch64") {
                    MACHINE_ARM64
                } else {
                    MACHINE_AMD64
                };
                // CI's Windows runners are native; None on a Windows
                // without IsWow64Process2.
                if let Some(native) = native_machine {
                    assert_eq!(*native, own);
                }
            }
            SystemAnswer::Nothing => {
                assert!(!["macos", "windows"].contains(&std::env::consts::OS));
            }
        }
        assert_eq!(package_fit::of(Computer::this(), &answer), None);
    }
}
