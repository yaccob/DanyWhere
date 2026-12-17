//! DanyWhere: what the notice says when a spoken instruction alone, nothing
//! dictated, came to nothing: the model answered with nothing, or with no
//! text ([`got_nothing_back`]). A dictation doesn't look at what is
//! selected, so the notice never speaks of a selection (user, 2026-12-16):
//! either collected pieces went along and the answer was empty, or there
//! was nothing to work on, and the notice says how a text gets there, with
//! the combination "Add to Text" has. The notice is `InstructionGaveNoText`; its
//! detail is [`NothingBack::detail`], which the frontend turns into its
//! sentences (`src/lib/instructionGaveNoText.ts`).

use crate::post_process_failure::{FailureReason, PostProcessFailure};
use crate::settings::AppSettings;

/// Whether a spoken instruction alone, whose post-processing ended as
/// `failure`, got nothing back: the model answered with nothing, or with
/// no text (`reply_check`). Any other failure has a reason of its own.
pub fn got_nothing_back(failure: Option<&PostProcessFailure>) -> bool {
    failure.is_some_and(|failure| {
        matches!(
            failure.reason,
            FailureReason::EmptyReply | FailureReason::ImplausibleReply
        )
    })
}

/// Why a spoken instruction alone came to nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NothingBack {
    /// Collected pieces went along, and the answer was empty.
    PiecesGaveNothing,
    /// Collected pieces went along, and the answer was no usable text.
    PiecesNoUsableText,
    /// Text pieces were there, but the profile it ended with never
    /// post-processes: nothing went in, and they stay collected.
    NotPostProcessed,
    /// Neither a dictation nor pieces went along. `add_key`: the
    /// combination of "Add to Text" in the dictation's settings, empty
    /// where it has none; `can_add`: whether a piece can be added here at
    /// all, a selection being read on request on this system
    /// (`SystemFacts::reads_selection`).
    NothingToWorkOn { add_key: String, can_add: bool },
}

impl NothingBack {
    /// What an instruction alone whose request carried pieces if
    /// `pieces_went` came to, with the dictation's `settings`, on a system
    /// that reads a selection on request where `can_add`;
    /// `turned_down`: an answer came, but no usable text
    /// (`FailureReason::ImplausibleReply`).
    pub fn of(pieces_went: bool, turned_down: bool, settings: &AppSettings, can_add: bool) -> Self {
        if pieces_went {
            return if turned_down {
                Self::PiecesNoUsableText
            } else {
                Self::PiecesGaveNothing
            };
        }
        let add_key = settings
            .bindings
            .get(crate::context_keys::ADD_TEXT_BINDING)
            .map(|binding| binding.current_binding.trim().to_string())
            .unwrap_or_default();
        Self::NothingToWorkOn { add_key, can_add }
    }

    /// The notice's detail: JSON with the reason, and the combination and
    /// whether a piece can be added here where there was nothing to work
    /// on.
    pub fn detail(&self) -> String {
        match self {
            Self::PiecesGaveNothing => serde_json::json!({ "reason": "pieces-gave-nothing" }),
            Self::PiecesNoUsableText => serde_json::json!({ "reason": "pieces-no-usable-text" }),
            Self::NotPostProcessed => serde_json::json!({ "reason": "not-post-processed" }),
            Self::NothingToWorkOn { add_key, can_add } => serde_json::json!({
                "reason": "nothing-to-work-on",
                "key": add_key,
                "can_add": can_add,
            }),
        }
        .to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with_add_key(key: Option<&str>) -> AppSettings {
        let mut settings = crate::settings::get_default_settings();
        match key {
            Some(key) => {
                settings
                    .bindings
                    .get_mut(crate::context_keys::ADD_TEXT_BINDING)
                    .expect("the factory settings name it")
                    .current_binding = key.to_string();
            }
            None => {
                settings
                    .bindings
                    .remove(crate::context_keys::ADD_TEXT_BINDING);
            }
        }
        settings
    }

    #[test]
    fn pieces_that_went_along_are_named_whatever_the_key() {
        for key in [Some("ctrl+shift+c"), Some(""), None] {
            let said = NothingBack::of(true, false, &with_add_key(key), true);
            assert_eq!(said, NothingBack::PiecesGaveNothing, "{key:?}");
            assert_eq!(said.detail(), r#"{"reason":"pieces-gave-nothing"}"#);
        }
    }

    #[test]
    fn an_answer_that_was_turned_down_is_not_called_empty() {
        let said = NothingBack::of(true, true, &with_add_key(None), true);
        assert_eq!(said.detail(), r#"{"reason":"pieces-no-usable-text"}"#);
        // Without pieces there was nothing to work on, whatever came back.
        assert_eq!(
            NothingBack::of(false, true, &with_add_key(None), true),
            NothingBack::of(false, false, &with_add_key(None), true)
        );
    }

    #[test]
    fn nothing_to_work_on_names_the_key_as_it_is_set() {
        for (key, expected) in [
            (Some("ctrl+shift+c"), "ctrl+shift+c"),
            (Some(" option+shift+KeyV "), "option+shift+KeyV"),
            (Some(""), ""),
            // A store without the binding: no key to name.
            (None, ""),
        ] {
            for can_add in [true, false] {
                let said = NothingBack::of(false, false, &with_add_key(key), can_add);
                assert_eq!(
                    said,
                    NothingBack::NothingToWorkOn {
                        add_key: expected.to_string(),
                        can_add,
                    },
                    "{key:?}"
                );
                assert_eq!(
                    said.detail(),
                    serde_json::json!({
                        "reason": "nothing-to-work-on",
                        "key": expected,
                        "can_add": can_add,
                    })
                    .to_string()
                );
            }
        }
    }

    #[test]
    fn the_detail_never_speaks_of_a_selection() {
        for said in [
            NothingBack::PiecesGaveNothing,
            NothingBack::NothingToWorkOn {
                add_key: "ctrl+shift+c".to_string(),
                can_add: true,
            },
        ] {
            assert!(!said.detail().contains("select"), "{said:?}");
        }
    }
}
