//! DanyWhere: where a dictation's text is about to go in, for the log
//! (`danywhere_core::insertion_place`): the application in front's
//! identifier and name and whether a text field has the focus there (the
//! name only to find it on "Excluded Apps"). Of the focused
//! element only its role is read (macOS), never its value or a title;
//! nothing of it is stored or sent.

use danywhere_core::insertion_place::InsertionPlace;

/// Where a text would go in now. Quick: one question to the system for the
/// application in front, and on macOS two Accessibility questions of at
/// most 100 ms each.
pub fn now() -> InsertionPlace {
    platform::now()
}

#[cfg(target_os = "macos")]
mod platform {
    use super::*;
    use objc2_app_kit::NSWorkspace;

    pub fn now() -> InsertionPlace {
        let Some(app) = NSWorkspace::sharedWorkspace().frontmostApplication() else {
            return InsertionPlace::not_known();
        };
        let app_id = app.bundleIdentifier().map(|id| id.to_string());
        let app_name = app.localizedName().map(|name| name.to_string());
        let role = crate::selected_text::focused_role_of(app.processIdentifier());
        InsertionPlace {
            app_id,
            app_name,
            text_field: danywhere_core::insertion_place::text_field_of_role(role.as_deref()),
        }
    }
}

#[cfg(target_os = "windows")]
mod platform {
    use super::*;
    use danywhere_core::insertion_place::TextFieldFocus;

    /// The foreground window's program file; whether a text field has the
    /// focus Windows doesn't say reliably (Chromium, WPF and terminals draw
    /// their own), so it is not known.
    pub fn now() -> InsertionPlace {
        let (app_id, app_name) = crate::window_capture::other_frontmost_app().unzip();
        InsertionPlace {
            app_id,
            app_name,
            text_field: TextFieldFocus::NotKnown,
        }
    }
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
mod platform {
    use super::*;

    /// Linux names no application in front (`window_capture::frontmost_app`)
    /// and no focused element: neither is known, on X11 and Wayland alike.
    pub fn now() -> InsertionPlace {
        InsertionPlace::not_known()
    }
}
