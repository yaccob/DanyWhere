//! DanyWhere: why a spoken instruction alone had no selected text to rework
//! (sidecar note `qa/2026-12-01_1125_auftrag-markierung-ohne-bedienungshilfen.md`,
//! way D). An instruction spoken with nothing dictated reworks the text
//! selected when the recording started (`selected_text::selection_use`); with
//! no selection it asks the model for a text of its own (F5 i), and an answer
//! of nothing, or no text, may be a rework that found no selection. Then the
//! dictation ends with the notice `InstructionGaveNoText` instead of
//! silence: no text came back, and should the instruction have reworked a
//! selection, this is why there was none. Its detail is
//! [`MissingSelection::code`], which the frontend turns into the sentence
//! that names the reason (`src/lib/notices.ts`). An instruction alone
//! without a selection is an ordinary use (user, 2026-12-01), so the notice
//! never assumes a selection was meant.
//!
//! The reasons, in the order they are checked:
//!
//! 1. the end it ended with sends no context, so no selection goes along;
//! 2. this system doesn't read the selection (Windows, Linux);
//! 3. macOS without Accessibility: the selection is read only from fields one
//!    can type into, with DanyWhere's input source added;
//! 4. otherwise nothing was selected, or it couldn't be read.

use crate::post_process_failure::{FailureReason, PostProcessFailure};
use crate::settings::AppSettings;

/// Why no selection went along with a spoken instruction alone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MissingSelection {
    /// The end it ended with doesn't send context ("Send Context" off).
    EndSendsNoContext,
    /// This system doesn't read the selection yet (Windows, Linux).
    NotReadHere,
    /// macOS without Accessibility: only fields one can type into, with
    /// DanyWhere's input source added.
    WithoutAccessibility,
    /// Nothing was selected, or it couldn't be read.
    NothingSelected,
}

impl MissingSelection {
    /// The notice's detail, which the frontend maps to its sentence.
    pub(crate) fn code(self) -> &'static str {
        match self {
            Self::EndSendsNoContext => "end-sends-no-context",
            Self::NotReadHere => "not-read-here",
            Self::WithoutAccessibility => "without-accessibility",
            Self::NothingSelected => "nothing-selected",
        }
    }
}

/// Why a dictation with `settings` (the dictation's) on the system `os`
/// (`std::env::consts::OS`) had no selection, when its end sends context if
/// `with_context`.
pub(crate) fn why(os: &str, with_context: bool, settings: &AppSettings) -> MissingSelection {
    if !with_context {
        MissingSelection::EndSendsNoContext
    } else if os != "macos" {
        MissingSelection::NotReadHere
    } else if !crate::accessibility::state(settings).can_read_windows() {
        MissingSelection::WithoutAccessibility
    } else {
        MissingSelection::NothingSelected
    }
}

/// Whether a spoken instruction alone, whose post-processing ended as
/// `failure`, got nothing back for want of a selection: the model answered
/// with nothing, or with no text (`reply_check`). Any other failure has a
/// reason of its own, which the selection isn't.
pub(crate) fn got_nothing_back(failure: Option<&PostProcessFailure>) -> bool {
    failure.is_some_and(|failure| {
        matches!(
            failure.reason,
            FailureReason::EmptyReply | FailureReason::ImplausibleReply
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::accessibility::testing::{settings_without_accessibility, with_system_trusted};
    use crate::settings::get_default_settings;

    #[test]
    fn the_reason_is_checked_in_its_order() {
        let with = get_default_settings();
        let without = settings_without_accessibility();
        for (os, with_context, settings, trusted, expected) in [
            // The end comes first, on every system.
            (
                "macos",
                false,
                &with,
                true,
                MissingSelection::EndSendsNoContext,
            ),
            (
                "windows",
                false,
                &with,
                true,
                MissingSelection::EndSendsNoContext,
            ),
            (
                "macos",
                false,
                &without,
                false,
                MissingSelection::EndSendsNoContext,
            ),
            // Then the system.
            ("windows", true, &with, true, MissingSelection::NotReadHere),
            ("linux", true, &with, true, MissingSelection::NotReadHere),
            ("linux", true, &without, true, MissingSelection::NotReadHere),
            // Then Accessibility on macOS: chosen to go without, or not
            // granted.
            (
                "macos",
                true,
                &without,
                true,
                MissingSelection::WithoutAccessibility,
            ),
            (
                "macos",
                true,
                &with,
                false,
                MissingSelection::WithoutAccessibility,
            ),
            // Else nothing was selected, or it couldn't be read.
            (
                "macos",
                true,
                &with,
                true,
                MissingSelection::NothingSelected,
            ),
        ] {
            let found = with_system_trusted(trusted, || why(os, with_context, settings));
            assert_eq!(
                found, expected,
                "{os}, context {with_context}, skipped {}, trusted {trusted}",
                settings.accessibility_skipped
            );
        }
    }

    #[test]
    fn every_reason_has_a_code_of_its_own() {
        let codes = [
            MissingSelection::EndSendsNoContext,
            MissingSelection::NotReadHere,
            MissingSelection::WithoutAccessibility,
            MissingSelection::NothingSelected,
        ]
        .map(MissingSelection::code);
        assert_eq!(
            codes,
            [
                "end-sends-no-context",
                "not-read-here",
                "without-accessibility",
                "nothing-selected",
            ]
        );
    }
}
