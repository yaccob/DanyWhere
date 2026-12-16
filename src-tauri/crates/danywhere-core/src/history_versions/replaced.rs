//! DanyWhere: what a post-processing that takes the top's place (the redo
//! for another application's profile, `PostProcessTarget::InPlaceOfAiTop`)
//! keeps of the dictation's own AI step it replaces, so that History's line
//! "Sent" still names whom the dictation's own request went to and doesn't
//! turn a known "sent to X" into "nothing" or "not known"
//! (`VersionStep::replaced`).

use super::{HistoryVersion, SentRequest, VersionAuthor, VersionStep};

/// What the step that replaces `top` keeps: its AI step where that is the
/// dictation's own, else what that step kept of the one it replaced
/// itself; `None` for anything else. Of the request only what went along
/// is kept, never a text: no request word for word, no instruction.
pub(super) fn kept(top: HistoryVersion) -> Option<Box<VersionStep>> {
    let step = top
        .steps
        .into_iter()
        .find(|step| step.by == VersionAuthor::Ai)?;
    if step.added_later {
        return step.replaced;
    }
    Some(Box::new(VersionStep {
        instruction: None,
        request: step.request.map(|request| SentRequest {
            system: None,
            user: String::new(),
            context_entry_ids: request.context_entry_ids,
        }),
        replaced: None,
        ..step
    }))
}

#[cfg(test)]
mod tests {
    use super::super::tests::*;
    use super::super::*;

    fn own_step() -> VersionStep {
        let mut step = VersionStep::new(VersionAuthor::Ai, Some(5));
        step.provider = Some("anthropic".into());
        step.model = Some("claude-fable-5-2".into());
        step.instruction = Some("formeller".into());
        step.request = Some(SentRequest {
            system: Some("system words".into()),
            user: "the dictation's words".into(),
            context_entry_ids: vec![3],
        });
        step
    }

    fn redo(step: VersionStep) -> VersionStep {
        let versions = vec![
            HistoryVersion::transcribed("raw", Some(1)),
            HistoryVersion::made_of("Clean.", step),
        ];
        let mut redo = VersionStep::new(VersionAuthor::Ai, Some(9));
        redo.added_later = true;
        let applied =
            apply_post_processing(&versions, PostProcessTarget::InPlaceOfAiTop, "Other.", redo)
                .expect("replaced");
        assert_eq!(texts(&applied), vec!["raw", "Other."]);
        applied[1].steps[0].clone()
    }

    #[test]
    fn the_redo_keeps_where_the_dictations_own_request_went() {
        let replaced = redo(own_step()).replaced.expect("kept");
        assert_eq!(replaced.provider.as_deref(), Some("anthropic"));
        assert_eq!(replaced.model.as_deref(), Some("claude-fable-5-2"));
        assert!(!replaced.added_later);
        // Never a text of the dictation.
        assert_eq!(replaced.instruction, None);
        let request = replaced.request.expect("what went along");
        assert_eq!(request.system, None);
        assert_eq!(request.user, "");
        assert_eq!(request.context_entry_ids, vec![3]);
    }

    #[test]
    fn a_second_redo_keeps_the_dictations_own_not_the_first_redo() {
        let first = redo(own_step());
        let second = redo(first);
        assert_eq!(
            second.replaced.and_then(|step| step.provider),
            Some("anthropic".to_string())
        );
    }

    #[test]
    fn a_step_history_added_leaves_nothing_to_keep() {
        let mut later = own_step();
        later.added_later = true;
        assert_eq!(redo(later).replaced, None);
    }
}
