//! DanyWhere: what a post-processing that takes the top's place (the redo
//! for another application's profile, `PostProcessTarget::InPlaceOfAiTop`)
//! keeps of the dictation's own AI step it replaces, so that History's line
//! "Sent" still names whom the dictation's own request went to and doesn't
//! turn a known "sent to X" into "nothing" or "not known"
//! (`VersionStep::replaced`).

use super::{transcript_index, HistoryVersion, SentRequest, VersionAuthor, VersionStep};

/// What the step that replaces `top` keeps: its AI step where that is the
/// dictation's own, else what that step kept of the one it replaced
/// itself; `None` for anything else. Of the request only what went along
/// is kept, never a text: no request word for word, no instruction.
pub(super) fn kept(top: HistoryVersion) -> Option<Box<VersionStep>> {
    let step = top
        .steps
        .into_iter()
        .find(|step| step.by == VersionAuthor::Ai)?;
    own(step)
}

/// What a stack started anew keeps of `old` (the redo for another
/// application's profile that transcribes again, Handy's
/// `update_transcription`): the dictation's own AI step, or what a step
/// History added kept of it, as [`kept`] keeps it; only where it says whom
/// its request went to (a provider, a server or what went along), since a
/// step that says none of it tells nothing that would stay.
pub fn of_the_stack(old: &[HistoryVersion]) -> Option<Box<VersionStep>> {
    old.iter()
        .flat_map(|version| version.steps.iter())
        .find_map(|step| match step.by {
            VersionAuthor::Ai => own(step.clone()),
            // What an earlier such redo put onto the transcription.
            _ => step.replaced.clone(),
        })
        .filter(|step| step.provider.is_some() || step.server.is_some() || step.request.is_some())
}

/// Puts `kept` into the stack started anew, `versions`: on its AI step,
/// else on its transcription, so that History's line "Sent" still finds
/// it. Its AI steps are the redo's, not the dictation's (`added_later`).
pub fn keep_in(versions: &mut [HistoryVersion], kept: Box<VersionStep>) {
    let mut ai_steps = versions
        .iter_mut()
        .flat_map(|version| version.steps.iter_mut())
        .filter(|step| step.by == VersionAuthor::Ai)
        .peekable();
    if ai_steps.peek().is_some() {
        for step in ai_steps {
            step.added_later = true;
            step.replaced = Some(kept.clone());
        }
        return;
    }
    let step = transcript_index(versions).and_then(|index| versions[index].steps.first_mut());
    if let Some(step) = step {
        step.replaced = Some(kept);
    }
}

/// `step` where it is the dictation's own, without its texts; else what it
/// kept of the dictation's own.
fn own(step: VersionStep) -> Option<Box<VersionStep>> {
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
    use super::{keep_in, of_the_stack};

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
    fn a_stack_started_anew_keeps_where_the_dictations_own_request_went() {
        let old = vec![
            HistoryVersion::transcribed("raw", Some(1)),
            HistoryVersion::made_of("Clean.", own_step()),
        ];
        let kept = of_the_stack(&old).expect("kept");
        assert_eq!(kept.provider.as_deref(), Some("anthropic"));
        assert_eq!(kept.instruction, None);
        assert_eq!(kept.request.as_ref().map(|r| r.user.as_str()), Some(""));

        // Without a post-processing it goes onto the transcription.
        let mut bare = vec![HistoryVersion::transcribed("new", Some(9))];
        keep_in(&mut bare, kept.clone());
        assert_eq!(bare[0].steps[0].replaced.as_deref(), Some(&*kept));
        assert_eq!(of_the_stack(&bare).as_deref(), Some(&*kept));

        // With one onto the redo's AI step, which is History's.
        let mut redone = vec![
            HistoryVersion::transcribed("new", Some(9)),
            HistoryVersion::made_of("New.", VersionStep::new(VersionAuthor::Ai, Some(9))),
        ];
        keep_in(&mut redone, kept.clone());
        assert_eq!(redone[0].steps[0].replaced, None);
        assert!(redone[1].steps[0].added_later);
        assert_eq!(redone[1].steps[0].replaced.as_deref(), Some(&*kept));
        // A second such redo keeps the dictation's, not the first redo's.
        assert_eq!(of_the_stack(&redone).as_deref(), Some(&*kept));
    }

    #[test]
    fn a_stack_whose_own_step_says_nothing_of_its_way_keeps_nothing() {
        let old = vec![
            HistoryVersion::transcribed("raw", Some(1)),
            HistoryVersion::made_of("Clean.", VersionStep::new(VersionAuthor::Ai, Some(5))),
        ];
        assert_eq!(of_the_stack(&old), None);
        assert_eq!(of_the_stack(&old[..1]), None);
    }

    #[test]
    fn a_step_history_added_leaves_nothing_to_keep() {
        let mut later = own_step();
        later.added_later = true;
        assert_eq!(redo(later).replaced, None);
    }
}
