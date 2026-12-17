//! DanyWhere: what History keeps of a selection that went along with a
//! dictation of a build before. A dictation no longer looks at what is
//! selected; a selection goes along only as a piece, by "Add to Context" or
//! "Add to Text" (`selection_request`, `context_keys`). An entry from
//! before still shows its selection and what it went along as
//! ([`SelectionUse`], `history_entry::EntrySelection`), and a redo sends it
//! as a piece (`dictation_context::redo_query`), used as that build used
//! it ([`kept_selection_use`]).

use serde::{Deserialize, Serialize};
use specta::Type;

/// What a post-processing did with the selection, as History keeps it with
/// the step (`history_versions`): a build before's, or a redo's of an entry
/// that kept one ([`kept_selection_use`]). A dictation never sets it now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum SelectionUse {
    /// It went along as context for the dictation.
    Context,
    /// It was the text to work on: the dictation was a spoken instruction
    /// alone, and the result replaced the selection.
    Rework,
}

/// What a redo does with the selection an entry of a build before kept, as
/// that build did: reworks it when `transcript` is blank and a
/// `spoken_instruction` was heard, else sends it as context.
pub fn kept_selection_use(transcript: &str, spoken_instruction: Option<&str>) -> SelectionUse {
    if crate::collected_context::instruction_alone(transcript, spoken_instruction) {
        SelectionUse::Rework
    } else {
        SelectionUse::Context
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_kept_selection_is_reworked_by_an_instruction_alone_only() {
        assert_eq!(
            kept_selection_use("", Some("mach das höflicher")),
            SelectionUse::Rework
        );
        assert_eq!(
            kept_selection_use("  ", Some("mach das höflicher")),
            SelectionUse::Rework
        );
        assert_eq!(
            kept_selection_use("ja passt", Some("mach das höflicher")),
            SelectionUse::Context
        );
        assert_eq!(kept_selection_use("ja passt", None), SelectionUse::Context);
        // Nothing heard of the instruction: nothing to rework it with.
        assert_eq!(kept_selection_use("", Some("  ")), SelectionUse::Context);
        assert_eq!(kept_selection_use("", None), SelectionUse::Context);
    }
}
