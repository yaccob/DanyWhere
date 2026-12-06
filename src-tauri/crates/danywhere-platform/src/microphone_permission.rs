//! DanyWhere: whether macOS lets DanyWhere use the microphone, read without
//! a prompt, for the app's start (`danywhere_core::shortcut_startup`).
//!
//! It is the question the frontend asks through the permissions plugin
//! (`checkMicrophonePermission`): `+[AVCaptureDevice
//! authorizationStatusForMediaType:]` for audio. That reads the answer macOS
//! already has; only `requestAccessForMediaType:` shows the prompt, and
//! nothing here calls it. Other systems have no such answer to read here
//! (Windows' privacy settings are read by the app, `commands::audio`).

/// `AVAuthorizationStatusAuthorized`; 0 is "not determined", 1 "restricted",
/// 2 "denied".
const AUTHORIZED: isize = 3;

/// Whether macOS has allowed the microphone for DanyWhere. `true` where
/// there is no such answer: on other systems, and on a Mac that can't be
/// asked, where the frontend goes on too when its check fails (`App.tsx`).
pub fn granted() -> bool {
    allows(system_status())
}

/// Whether the status macOS gave allows the microphone; `None`: no answer.
fn allows(status: Option<isize>) -> bool {
    status.is_none() || status == Some(AUTHORIZED)
}

/// macOS's stored answer for audio capture, as its `AVAuthorizationStatus`.
#[cfg(target_os = "macos")]
fn system_status() -> Option<isize> {
    use objc2::msg_send;
    use objc2::runtime::AnyClass;
    use objc2_foundation::NSString;

    // `AVCaptureDevice` and the media type live in AVFoundation. Referring
    // to its constant links the framework, whatever else would load it.
    #[link(name = "AVFoundation", kind = "framework")]
    extern "C" {
        static AVMediaTypeAudio: *const NSString;
    }

    let class = AnyClass::get(c"AVCaptureDevice")?;
    // SAFETY: a constant of AVFoundation, set when the framework loads and
    // never changed; `as_ref` turns a null pointer into `None`.
    let audio = unsafe { AVMediaTypeAudio.as_ref() }?;
    // SAFETY: a class method that takes an `NSString` and returns an
    // `AVAuthorizationStatus`, which is an `NSInteger`. It reads the stored
    // answer and never asks the user.
    let status: isize = unsafe { msg_send![class, authorizationStatusForMediaType: audio] };
    Some(status)
}

#[cfg(not(target_os = "macos"))]
fn system_status() -> Option<isize> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_authorized_status_allows_the_microphone() {
        // Not determined, restricted, denied.
        for status in [0, 1, 2] {
            assert!(!allows(Some(status)), "{status}");
        }
        assert!(allows(Some(AUTHORIZED)));
    }

    #[test]
    fn a_system_without_an_answer_counts_as_allowed() {
        assert!(allows(None));
    }

    /// Asks macOS itself, as the app does: the answer is one of the four
    /// states, and asking again gives the same one, since asking for the
    /// status decides nothing.
    #[cfg(target_os = "macos")]
    #[test]
    fn macos_answers_with_one_of_its_states_and_asking_changes_nothing() {
        let first = system_status().expect("macOS answers");
        assert!((0..=3).contains(&first), "{first}");
        assert_eq!(system_status(), Some(first));
        assert_eq!(granted(), first == AUTHORIZED);
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn other_systems_have_no_answer_and_count_as_allowed() {
        assert_eq!(system_status(), None);
        assert!(granted());
    }
}
