//! DanyWhere: what a spoken instruction alone that came to nothing got back
//! ([`got_nothing_back`]), which the notice of `nothing_back` follows. The
//! rest goes with the old way: a dictation no longer reads a selection
//! (`text_selection::LOOKED_AT_BY_DICTATION`), so [`why`] is asked by
//! nobody.
//!
//! Before: why a spoken instruction alone had no selected text to rework
//! (sidecar note `qa/2026-12-01_1125_auftrag-markierung-ohne-bedienungshilfen.md`,
//! way D). An instruction spoken with nothing dictated reworks the text
//! selected when the recording started (`text_selection::selection_use`); with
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

/// Why no selection went along with a spoken instruction alone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MissingSelection {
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
    pub fn code(self) -> &'static str {
        match self {
            Self::EndSendsNoContext => "end-sends-no-context",
            Self::NotReadHere => "not-read-here",
            Self::WithoutAccessibility => "without-accessibility",
            Self::NothingSelected => "nothing-selected",
        }
    }
}

/// Why a dictation on the system `os` (`std::env::consts::OS`) had no
/// selection, when its end sends context if `with_context`.
/// `can_read_windows`: whether DanyWhere may read other applications with
/// the dictation's settings (`AccessibilityState::can_read_windows`), asked
/// only on macOS with context.
pub fn why(
    os: &str,
    with_context: bool,
    can_read_windows: impl FnOnce() -> bool,
) -> MissingSelection {
    if !with_context {
        MissingSelection::EndSendsNoContext
    } else if os != "macos" {
        MissingSelection::NotReadHere
    } else if !can_read_windows() {
        MissingSelection::WithoutAccessibility
    } else {
        MissingSelection::NothingSelected
    }
}

/// Whether a spoken instruction alone, whose post-processing ended as
/// `failure`, got nothing back for want of a selection: the model answered
/// with nothing, or with no text (`reply_check`). Any other failure has a
/// reason of its own, which the selection isn't.
pub fn got_nothing_back(failure: Option<&PostProcessFailure>) -> bool {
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

    #[test]
    fn the_reason_is_checked_in_its_order() {
        for (os, with_context, can_read, expected) in [
            // The end comes first, on every system.
            ("macos", false, true, MissingSelection::EndSendsNoContext),
            ("windows", false, true, MissingSelection::EndSendsNoContext),
            ("macos", false, false, MissingSelection::EndSendsNoContext),
            // Then the system.
            ("windows", true, true, MissingSelection::NotReadHere),
            ("linux", true, true, MissingSelection::NotReadHere),
            ("linux", true, false, MissingSelection::NotReadHere),
            // Then Accessibility on macOS: chosen to go without, or not
            // granted (`AccessibilityState::can_read_windows`).
            ("macos", true, false, MissingSelection::WithoutAccessibility),
            // Else nothing was selected, or it couldn't be read.
            ("macos", true, true, MissingSelection::NothingSelected),
        ] {
            let found = why(os, with_context, || can_read);
            assert_eq!(
                found, expected,
                "{os}, context {with_context}, can read {can_read}"
            );
        }
    }

    #[test]
    fn accessibility_is_asked_only_on_macos_with_context() {
        for (os, with_context) in [("macos", false), ("windows", true), ("linux", true)] {
            why(os, with_context, || {
                panic!("asked on {os}, context {with_context}")
            });
        }
        let asked = std::cell::Cell::new(false);
        why("macos", true, || {
            asked.set(true);
            true
        });
        assert!(asked.get());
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
