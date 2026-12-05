//! DanyWhere: whether the system clipboard holds anything at all, in any
//! format, for the app's side of `PlatformHost::clipboard_is_empty`. The
//! clipboard plugin reads only text and images and reports "nothing there"
//! for an empty clipboard and for one holding something else alike (a file
//! copied in the Finder or Explorer, an app's own format); a paste through
//! the clipboard must not take the one for the other (`clipboard`).

/// Whether the general pasteboard holds no type at all.
#[cfg(target_os = "macos")]
pub fn is_empty() -> Result<bool, String> {
    let types = objc2_app_kit::NSPasteboard::generalPasteboard().types();
    Ok(types.is_none_or(|types| types.count() == 0))
}

/// Whether the clipboard holds no format at all. `CountClipboardFormats`
/// needs no `OpenClipboard`, so another program holding the clipboard open
/// doesn't make it fail.
#[cfg(windows)]
pub fn is_empty() -> Result<bool, String> {
    use windows::Win32::Foundation::{GetLastError, SetLastError, ERROR_SUCCESS};
    use windows::Win32::System::DataExchange::CountClipboardFormats;

    // SAFETY: plain Win32 calls without pointers. 0 means "empty" or "failed";
    // only a thread error set by this call tells the two apart, so a stale one
    // from an earlier call is cleared first.
    unsafe {
        SetLastError(ERROR_SUCCESS);
        let formats = CountClipboardFormats();
        if formats > 0 {
            return Ok(false);
        }
        let error = GetLastError();
        if error == ERROR_SUCCESS {
            Ok(true)
        } else {
            Err(format!("CountClipboardFormats failed: {error:?}"))
        }
    }
}

/// X11 and Wayland offer no way to ask this through the libraries DanyWhere
/// uses; the caller treats it as "can't tell".
#[cfg(not(any(target_os = "macos", windows)))]
pub fn is_empty() -> Result<bool, String> {
    Err("this platform can't tell an empty clipboard".into())
}
