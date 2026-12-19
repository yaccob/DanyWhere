//! Windows and Linux: when handy-keys' sluice may hold a fresh key press.
//! Neither keeps a listener away from a password field as macOS does, so
//! the app looks at the field with the focus while a dictation holds and
//! opens the sluice's gate (`handy_keys::SluiceGate`) for the window it
//! looked at, for a moment only ([`change_for`]): a password field shuts it,
//! and a key typed then goes to the application at once, as without the
//! setting, while what is held keeps waiting; a look that is late or didn't
//! answer leaves it to run out, and a key typed after that lets out what is
//! held first and then goes on, so it never overtakes what was typed before
//! it. On Windows a terminal, a remote desktop or a virtual machine is never
//! looked at as a field ([`super::keys_go_beyond`]). Linux's listener reads
//! evdev beneath every window, so there the look stands for whatever is in
//! front (`handy_keys::LINUX_WINDOW`). No `cfg` here; the looks themselves
//! are `danywhere-platform`'s `focused_field`.
//!
//! Linux asks AT-SPI (`danywhere-platform`'s `focused_field`, a few
//! questions over the session bus, the whole look within [`LOOK_WITHIN`]):
//! a look never holds up a dictation, it runs on a thread of its own.
//!
//! What a look costs (2026-12-18, from the documentation and DanyWhere's
//! own UI Automation reader, not measured on Windows): a classic `Edit`'s
//! style through `GetGUIThreadInfo` and `GetWindowLongPtrW` takes
//! microseconds and asks the other program nothing; UI Automation's
//! `GetFocusedElement` and `CurrentIsPassword` take a few milliseconds in
//! a native application, up to seconds in a browser that builds its tree
//! at the first question, and an application that doesn't answer holds the
//! call until UI Automation's own time-out. The gate therefore never waits
//! for an answer: it is open only until [`OPEN_FOR`] after the last one.

use std::time::{Duration, Instant};

use super::secret_field::{may_hold, FieldLook};

/// How often the app looks while the sluice holds: this long after the
/// last look ended.
pub const LOOK_EVERY: Duration = Duration::from_millis(100);

/// How long one look may take in all; a look that takes longer is
/// unknown, and its answer counts for nothing.
pub const LOOK_WITHIN: Duration = Duration::from_millis(250);

/// How long one answer keeps the gate open for its window, counted from the
/// beginning of its look: past the end of the next look, however late each
/// of the two ends ([`LOOK_WITHIN`], [`LOOK_EVERY`]), and a tenth of a
/// second besides, so the gate runs out only where an answer is missing,
/// never because a look was slow.
pub const OPEN_FOR: Duration =
    Duration::from_millis((LOOK_WITHIN.as_millis() * 2 + LOOK_EVERY.as_millis() + 100) as u64);

/// What a look does to the gate ([`change_for`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GateChange {
    /// Open it for `window` until `until`.
    Open { window: isize, until: Instant },
    /// Shut it: a password field (or a screen that locked) has the focus.
    /// What is typed goes on at once, and what is held keeps waiting.
    Shut,
    /// Leave it as it is: nobody knows. An open gate runs out at its time,
    /// and a press after that lets out what is held first, then goes on
    /// (`handy_keys::GateVerdict::LetOutFirst`), so it never overtakes what
    /// was typed before it; a shut gate stays shut.
    Leave,
}

/// What one look found: the window in front while it looked (by its
/// handle's value; `None` where there was none, or another one came to the
/// front meanwhile) and what the field with the focus is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Look {
    pub window: Option<isize>,
    pub field: FieldLook,
}

/// What Windows' two answers say of the field with the focus:
///
/// - `classic`: a classic `Edit` has the focus, with `ES_PASSWORD`
///   (`Some(true)`) or without (`Some(false)`); `None` where the focus is no
///   classic `Edit` (a browser, a WinUI, WPF or Qt application);
/// - `automation`: UI Automation's `IsPassword` of the focused element;
///   `None` where it wasn't asked or didn't answer.
///
/// A classic field's own style is the surest word; else UI Automation's;
/// else nobody knows.
pub fn field_of(classic: Option<bool>, automation: Option<bool>) -> FieldLook {
    match (classic, automation) {
        (Some(true), _) | (None, Some(true)) => FieldLook::Secret,
        (Some(false), _) | (None, Some(false)) => FieldLook::NotSecret,
        (None, None) => FieldLook::Unknown,
    }
}

/// What kind of element UI Automation names as the one with the keyboard
/// focus, as far as the gate cares.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusedRole {
    /// An edit field (`UIA_EditControlTypeId`).
    Edit,
    /// A document (`UIA_DocumentControlTypeId`): a word processor's page, or
    /// a browser's page whose tree isn't built yet.
    Document,
    /// Anything else: a pane, a group, a custom control.
    Other,
}

/// What UI Automation's answer says of the field, for [`field_of`]: a
/// password is one wherever it is said; that it is none only of an edit
/// field, or of a document outside Chromium (its `FrameworkId` "Chrome":
/// Chrome, Edge, Electron), whose page stands for any field of it until
/// its tree is built. A document whose framework couldn't be read, or
/// names none, may be Chromium's: it says nothing. Anything else says
/// nothing.
pub fn automation_says(is_password: bool, role: FocusedRole, framework: &str) -> Option<bool> {
    if is_password {
        return Some(true);
    }
    let framework = framework.trim();
    match role {
        FocusedRole::Edit => Some(false),
        FocusedRole::Document
            if !framework.is_empty() && !framework.eq_ignore_ascii_case("Chrome") =>
        {
            Some(false)
        }
        FocusedRole::Document | FocusedRole::Other => None,
    }
}

/// Whether UI Automation must be asked after the classic look.
pub fn asks_automation(classic: Option<bool>) -> bool {
    classic.is_none()
}

/// For which window and until when the gate is open after `look`, which
/// answered at `answered_at`; `None`: shut.
pub fn open_until(look: Look, answered_at: Instant) -> Option<(isize, Instant)> {
    let window = look.window?;
    may_hold(look.field).then_some((window, answered_at + OPEN_FOR))
}

/// What `look`, which began at `began`, does to the gate: a field known
/// not to take a password opens it until [`OPEN_FOR`] after `began`; a
/// password field shuts it; doubt leaves it to run out. A look that began
/// before the gate was shut or ran out opens nothing (`SluiceGate::ticket`).
pub fn change_for(look: Look, began: Instant) -> GateChange {
    match look.field {
        FieldLook::Secret => GateChange::Shut,
        FieldLook::Unknown => GateChange::Leave,
        FieldLook::NotSecret => match look.window {
            Some(window) => GateChange::Open {
                window,
                until: began + OPEN_FOR,
            },
            None => GateChange::Leave,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_classic_fields_own_style_decides() {
        for automation in [None, Some(true), Some(false)] {
            assert_eq!(field_of(Some(true), automation), FieldLook::Secret);
            assert_eq!(field_of(Some(false), automation), FieldLook::NotSecret);
        }
        assert!(!asks_automation(Some(true)));
        assert!(!asks_automation(Some(false)));
    }

    #[test]
    fn elsewhere_ui_automation_decides_and_silence_is_doubt() {
        assert!(asks_automation(None));
        assert_eq!(field_of(None, Some(true)), FieldLook::Secret);
        assert_eq!(field_of(None, Some(false)), FieldLook::NotSecret);
        assert_eq!(field_of(None, None), FieldLook::Unknown);
    }

    #[test]
    fn the_gate_opens_for_a_moment_and_only_for_a_field_known_not_to_be_secret() {
        let at = Instant::now();
        let look = |field| Look {
            window: Some(0x1234),
            field,
        };
        assert_eq!(
            open_until(look(FieldLook::NotSecret), at),
            Some((0x1234, at + OPEN_FOR))
        );
        assert_eq!(open_until(look(FieldLook::Secret), at), None);
        assert_eq!(open_until(look(FieldLook::Unknown), at), None);
        let nowhere = Look {
            window: None,
            field: FieldLook::NotSecret,
        };
        assert_eq!(open_until(nowhere, at), None, "no window, no gate");
    }

    #[test]
    fn an_answer_outlives_the_next_look_but_not_two() {
        assert!(
            OPEN_FOR > LOOK_EVERY,
            "a gate that closes between looks holds nothing"
        );
        // An answer counts from its look's beginning; the next look begins
        // at most LOOK_WITHIN + LOOK_EVERY later and answers at most
        // LOOK_WITHIN after that.
        assert!(OPEN_FOR > LOOK_WITHIN + LOOK_EVERY + LOOK_WITHIN);
        assert!(OPEN_FOR < (LOOK_WITHIN + LOOK_EVERY) * 3);
    }

    #[test]
    fn an_answer_outlives_the_next_look_at_its_longest() {
        // Found in review: the guard looks again LOOK_EVERY after an answer; a
        // look that takes as long as it may mustn't leave the gate shut in
        // between.
        assert!(
            OPEN_FOR > LOOK_EVERY + LOOK_WITHIN,
            "{OPEN_FOR:?} <= {LOOK_EVERY:?} + {LOOK_WITHIN:?}"
        );
    }

    #[test]
    fn a_look_opens_from_its_beginning_shuts_for_a_secret_and_leaves_doubt_to_run_out() {
        let began = Instant::now();
        let look = |field| Look {
            window: Some(7),
            field,
        };
        assert_eq!(
            change_for(look(FieldLook::NotSecret), began),
            GateChange::Open {
                window: 7,
                until: began + OPEN_FOR
            }
        );
        assert_eq!(change_for(look(FieldLook::Secret), began), GateChange::Shut);
        assert_eq!(
            change_for(look(FieldLook::Unknown), began),
            GateChange::Leave
        );
        let nowhere = Look {
            window: None,
            field: FieldLook::NotSecret,
        };
        assert_eq!(change_for(nowhere, began), GateChange::Leave);
    }

    /// R7/B4 of the second reading: UI Automation vouches that a field
    /// takes no password only for an edit field, or a document outside
    /// Chromium; a page whose tree isn't built, a pane, anything else
    /// stays in doubt.
    #[test]
    fn automation_vouches_only_for_text_fields() {
        use FocusedRole::*;
        let cases = [
            (true, Edit, "Win32", Some(true)),
            (true, Other, "Chrome", Some(true)),
            (true, Document, "Chrome", Some(true)),
            (false, Edit, "Chrome", Some(false)),
            (false, Edit, "XAML", Some(false)),
            (false, Document, "Win32", Some(false)),
            (false, Document, "Gecko", Some(false)),
            (false, Document, "Chrome", None),
            (false, Document, "chrome", None),
            // A framework that couldn't be read, or names nothing: doubt.
            (false, Document, "", None),
            (false, Document, " ", None),
            (false, Other, "Win32", None),
            (false, Other, "Chrome", None),
            (false, Other, "", None),
        ];
        for (password, role, framework, says) in cases {
            assert_eq!(
                automation_says(password, role, framework),
                says,
                "{password} {role:?} {framework}"
            );
        }
    }
}
