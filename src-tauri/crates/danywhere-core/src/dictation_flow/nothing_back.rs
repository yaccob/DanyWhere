//! DanyWhere: what the notice says when a spoken instruction alone, nothing
//! dictated, came to nothing: the model answered with nothing, or with no
//! text (`missing_selection::got_nothing_back`). A dictation no longer looks
//! at what is selected (`text_selection::LOOKED_AT_BY_DICTATION`), so the
//! notice never speaks of a selection (user, 2026-12-16): either collected
//! pieces went along and the answer was empty, or there was nothing to work
//! on, and the notice says how a text gets there, with the combination
//! "Add to Text" has. The notice is `InstructionGaveNoText`; its
//! detail is [`NothingBack::detail`], which the frontend turns into its
//! sentences (`src/lib/instructionGaveNoText.ts`).

use crate::settings::AppSettings;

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
    /// where it has none.
    NothingToWorkOn { add_key: String },
}

impl NothingBack {
    /// What an instruction alone whose request carried pieces if
    /// `pieces_went` came to, with the dictation's `settings`;
    /// `turned_down`: an answer came, but no usable text
    /// (`FailureReason::ImplausibleReply`).
    pub fn of(pieces_went: bool, turned_down: bool, settings: &AppSettings) -> Self {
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
        Self::NothingToWorkOn { add_key }
    }

    /// The notice's detail: JSON with the reason, and the combination where
    /// there was nothing to work on.
    pub fn detail(&self) -> String {
        match self {
            Self::PiecesGaveNothing => serde_json::json!({ "reason": "pieces-gave-nothing" }),
            Self::PiecesNoUsableText => serde_json::json!({ "reason": "pieces-no-usable-text" }),
            Self::NotPostProcessed => serde_json::json!({ "reason": "not-post-processed" }),
            Self::NothingToWorkOn { add_key } => serde_json::json!({
                "reason": "nothing-to-work-on",
                "key": add_key,
            }),
        }
        .to_string()
    }
}

/// Whether a spoken instruction alone (`instruction_alone`: nothing
/// dictated, no text piece, no selection) has nothing to work on: no
/// collected context goes along either. Then no request goes out, nothing
/// is inserted and the notice says there was no text
/// ([`NothingBack::NothingToWorkOn`]); the model would otherwise make a
/// text up for an instruction such as "translate that" (user, 2026-12-16).
/// With context pieces along it asks the model as before.
pub fn nothing_to_work_on(
    instruction_alone: bool,
    snapshot: &crate::dictation_snapshot::DictationSnapshot,
) -> bool {
    instruction_alone && snapshot.text_pieces.is_empty() && snapshot.pieces_to_send().is_empty()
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
            let said = NothingBack::of(true, false, &with_add_key(key));
            assert_eq!(said, NothingBack::PiecesGaveNothing, "{key:?}");
            assert_eq!(said.detail(), r#"{"reason":"pieces-gave-nothing"}"#);
        }
    }

    #[test]
    fn an_answer_that_was_turned_down_is_not_called_empty() {
        let said = NothingBack::of(true, true, &with_add_key(None));
        assert_eq!(said.detail(), r#"{"reason":"pieces-no-usable-text"}"#);
        // Without pieces there was nothing to work on, whatever came back.
        assert_eq!(
            NothingBack::of(false, true, &with_add_key(None)),
            NothingBack::of(false, false, &with_add_key(None))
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
            let said = NothingBack::of(false, false, &with_add_key(key));
            assert_eq!(
                said,
                NothingBack::NothingToWorkOn {
                    add_key: expected.to_string()
                },
                "{key:?}"
            );
            assert_eq!(
                said.detail(),
                serde_json::json!({ "reason": "nothing-to-work-on", "key": expected }).to_string()
            );
        }
    }

    #[test]
    fn the_detail_never_speaks_of_a_selection() {
        for said in [
            NothingBack::PiecesGaveNothing,
            NothingBack::NothingToWorkOn {
                add_key: "ctrl+shift+c".to_string(),
            },
        ] {
            assert!(!said.detail().contains("select"), "{said:?}");
        }
    }
}
