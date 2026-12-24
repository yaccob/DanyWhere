//! DanyWhere: what a post-processing that takes the top's place (the redo
//! for another application's profile, `PostProcessTarget::InPlaceOfAiTop`)
//! keeps of the dictation's own AI step it replaces, so that History's line
//! "Sent" still names whom the dictation's own request went to and doesn't
//! turn a known "sent to X" into "nothing" or "not known"
//! (`VersionStep::replaced`).
//!
//! What went out once stays said: a step History or the redo added whose
//! request left this computer is kept as well when a later redo replaces
//! it, a post-processing whose text equals the top's adds no version and
//! keeps its request on the top, and a version deleted leaves its requests
//! on the transcript. Each keeps a chain: the step kept, and through its
//! own `replaced` what it kept in turn; each way a request took is in a
//! chain once, at the first time it took it ([`compact`]).

use super::{transcript_index, HistoryVersion, SentRequest, VersionAuthor, VersionStep};

/// Every chain of kept steps in `stack`, compacted ([`compact`]).
pub(super) fn compact_stack(stack: &mut [HistoryVersion]) {
    for step in stack
        .iter_mut()
        .flat_map(|version| version.steps.iter_mut())
    {
        step.replaced = compact(step.replaced.take());
    }
}

/// `chain` with each step it keeps once (`VersionStep::replaced`): steps
/// that say the same of their request but its time and the earlier
/// dictations that went along are one step, at the first time, with every
/// earlier dictation any of them took. So a chain grows only with a way a
/// request took that it doesn't keep yet, however often History asks again,
/// and stays within what `serde_json` reads. Walks the chain without
/// recursion, however deep it came.
pub fn compact(chain: Option<Box<VersionStep>>) -> Option<Box<VersionStep>> {
    chain.map(compact_from)
}

/// [`compact`] of a chain that starts with `first`.
fn compact_from(first: Box<VersionStep>) -> Box<VersionStep> {
    let mut first = *first;
    let mut next = first.replaced.take();
    let mut steps: Vec<VersionStep> = vec![first];
    while let Some(mut step) = next {
        next = step.replaced.take();
        let step = *step;
        let way = way_of(&step);
        match steps.iter_mut().find(|kept| way_of(kept) == way) {
            Some(kept) => merge(kept, step),
            None => steps.push(step),
        }
    }
    let mut chain = None;
    while steps.len() > 1 {
        if let Some(mut step) = steps.pop() {
            step.replaced = chain;
            chain = Some(Box::new(step));
        }
    }
    first = steps.swap_remove(0);
    first.replaced = chain;
    Box::new(first)
}

/// What `step` (kept without what it kept in turn) says of its request
/// apart from its time and the earlier dictations that went along.
fn way_of(step: &VersionStep) -> VersionStep {
    VersionStep {
        at: None,
        request: step.request.as_ref().map(|request| SentRequest {
            context_entry_ids: Vec::new(),
            ..request.clone()
        }),
        ..step.clone()
    }
}

/// `kept` and `step`, which take the same way, as one: the first time, and
/// every earlier dictation either took.
fn merge(kept: &mut VersionStep, step: VersionStep) {
    kept.at = crate::sent_recording::first_of(kept.at, step.at);
    if let (Some(kept), Some(request)) = (kept.request.as_mut(), step.request) {
        let ids = &mut kept.context_entry_ids;
        ids.extend(request.context_entry_ids);
        ids.sort_unstable();
        ids.dedup();
    }
}

/// What the step that replaces `top` keeps: its AI step where that is the
/// dictation's own or its request left this computer, and what that step
/// kept in turn; `None` for anything else. Of the request only what went
/// along is kept, never a text: no request word for word, no instruction.
pub(super) fn kept(top: HistoryVersion) -> Option<Box<VersionStep>> {
    compact(of_version(top))
}

/// What a stack started anew keeps of `old` (the redo for another
/// application's profile that transcribes again, Handy's
/// `update_transcription`): every step [`kept`] would keep of each
/// version, in a chain; only from the first that says whom its request
/// went to (a provider, a server or what went along), since a step that
/// says none of it tells nothing that would stay.
pub fn of_the_stack(old: &[HistoryVersion]) -> Option<Box<VersionStep>> {
    let mut chain = linked(old.iter().cloned().filter_map(of_version));
    while let Some(step) = chain {
        if step.provider.is_some() || step.server.is_some() || step.request.is_some() {
            return Some(step);
        }
        chain = step.replaced;
    }
    None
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

/// Keeps the request of `step`, a post-processing whose text equals that
/// of `top` and so adds no version, on `top`'s first step, before what it
/// kept already: where it left this computer, with what it kept in turn.
/// One that stayed here and kept nothing leaves the stack as it was.
pub(super) fn keep_on_top(top: &mut HistoryVersion, step: VersionStep) {
    if !left_this_computer(&step) && step.replaced.is_none() {
        return;
    }
    if let (Some(kept), Some(first)) = (own(step), top.steps.first_mut()) {
        first.replaced = Some(link(kept, first.replaced.take()));
    }
}

/// Deletes version `index` of `left`, and keeps what it kept (as [`kept`]
/// does) on the transcript's first step, else on the first version's:
/// whom its requests went to stays said.
pub(super) fn remove(left: &mut Vec<HistoryVersion>, index: usize) {
    let Some(kept) = of_version(left.remove(index)) else {
        return;
    };
    let index = transcript_index(left).unwrap_or(0);
    if let Some(first) = left
        .get_mut(index)
        .and_then(|version| version.steps.first_mut())
    {
        first.replaced = Some(link(kept, first.replaced.take()));
    }
}

/// `step` without what it kept.
pub(super) fn bare(step: &VersionStep) -> VersionStep {
    VersionStep {
        replaced: None,
        ..step.clone()
    }
}

/// Version `at` of `stack`, once deleted, is back (`deleted::restore`): what
/// [`remove`] kept of it on another version it says itself again, and what
/// it kept of a version that is there again goes too. A way another request
/// took as well meanwhile ([`compact`]) stays said there.
pub(super) fn said_again(stack: &mut [HistoryVersion], at: usize) {
    let says = steps_of(of_version(stack[at].clone()));
    let others = stack.iter().enumerate().filter(|(index, _)| *index != at);
    let others_say: Vec<VersionStep> = others
        .flat_map(|(_, version)| &version.steps)
        .filter(|step| step.by == VersionAuthor::Ai)
        .filter_map(|step| own(bare(step)).map(|step| *step))
        .collect();
    for (index, version) in stack.iter_mut().enumerate() {
        let said = if index == at { &others_say } else { &says };
        for step in &mut version.steps {
            if step.replaced.is_none() {
                continue;
            }
            let mut kept = steps_of(step.replaced.take());
            kept.retain(|step| !said.contains(step));
            step.replaced = linked(kept.into_iter().map(Box::new));
        }
    }
}

/// The steps of `chain`, each without what it kept in turn.
fn steps_of(chain: Option<Box<VersionStep>>) -> Vec<VersionStep> {
    let mut steps = Vec::new();
    let mut next = chain;
    while let Some(mut step) = next {
        next = step.replaced.take();
        steps.push(*step);
    }
    steps
}

/// What `version` keeps of its steps' requests, in a chain: each AI step
/// as [`own`] keeps it, and what any other step kept.
fn of_version(version: HistoryVersion) -> Option<Box<VersionStep>> {
    linked(version.steps.into_iter().filter_map(|step| match step.by {
        VersionAuthor::Ai => own(step),
        _ => step.replaced,
    }))
}

/// `chains` one after the other, in order.
fn linked(chains: impl Iterator<Item = Box<VersionStep>>) -> Option<Box<VersionStep>> {
    let mut chains: Vec<_> = chains.collect();
    let mut chain = chains.pop()?;
    while let Some(before) = chains.pop() {
        chain = link(before, Some(chain));
    }
    Some(chain)
}

/// `first`'s chain with `rest` after its last step, compacted
/// ([`compact`]).
fn link(mut first: Box<VersionStep>, rest: Option<Box<VersionStep>>) -> Box<VersionStep> {
    let mut end = &mut first.replaced;
    while let Some(next) = end {
        end = &mut next.replaced;
    }
    *end = rest;
    compact_from(first)
}

/// Whether the request of `step` left this computer, or may have: it went
/// to a server, to a provider elsewhere, or to one not recorded with a
/// request that was (History's line counts that as gone out).
fn left_this_computer(step: &VersionStep) -> bool {
    step.server.is_some()
        || step
            .provider
            .as_deref()
            .map_or(step.request.is_some(), |provider| {
                !crate::failed_request::runs_on_this_computer(provider)
            })
}

/// `step` without its texts where it is the dictation's own or one History
/// or the redo added whose request left this computer, with what it kept
/// in turn; else only what it kept.
fn own(step: VersionStep) -> Option<Box<VersionStep>> {
    if step.added_later && !left_this_computer(&step) {
        return step.replaced;
    }
    Some(Box::new(VersionStep {
        instruction: None,
        request: step.request.map(|request| SentRequest {
            system: None,
            user: String::new(),
            context_entry_ids: request.context_entry_ids,
        }),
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

    /// The providers along the chain of steps `step` keeps
    /// (`VersionStep::replaced`), the nearest first.
    fn providers_kept(step: &VersionStep) -> Vec<Option<String>> {
        let mut providers = Vec::new();
        let mut next = step.replaced.as_deref();
        while let Some(kept) = next {
            providers.push(kept.provider.clone());
            next = kept.replaced.as_deref();
        }
        providers
    }

    fn asked(provider: &str, at: i64) -> VersionStep {
        let mut step = VersionStep::new(VersionAuthor::Ai, Some(at));
        step.provider = Some(provider.into());
        step.added_later = true;
        step
    }

    fn local_own_step() -> VersionStep {
        let mut step = own_step();
        step.provider = Some(crate::settings::LOCAL_MODEL_PROVIDER_ID.into());
        step
    }

    #[test]
    fn a_step_history_added_that_went_out_stays_kept() {
        let mut later = own_step();
        later.added_later = true;
        let replaced = redo(later).replaced.expect("kept");
        assert_eq!(replaced.provider.as_deref(), Some("anthropic"));
        assert!(replaced.added_later);
        assert_eq!(replaced.instruction, None);
    }

    #[test]
    fn twice_again_keeps_every_request_that_went_out() {
        // Local, then again with Anthropic, then again local.
        let local = crate::settings::LOCAL_MODEL_PROVIDER_ID;
        let mut versions = vec![
            HistoryVersion::transcribed("raw", Some(1)),
            HistoryVersion::made_of("Clean.", local_own_step()),
        ];
        for (provider, text) in [("anthropic", "Other."), (local, "Third.")] {
            versions = apply_post_processing(
                &versions,
                PostProcessTarget::InPlaceOfAiTop,
                text,
                asked(provider, 9),
            )
            .expect("in place");
        }
        assert_eq!(texts(&versions), vec!["raw", "Third."]);
        assert_eq!(
            providers_kept(&versions[1].steps[0]),
            vec![Some("anthropic".to_string()), Some(local.to_string())]
        );
        // A stack started anew keeps them too.
        let kept = of_the_stack(&versions).expect("kept");
        assert_eq!(kept.provider.as_deref(), Some("anthropic"));
    }

    #[test]
    fn the_same_text_back_keeps_its_request() {
        // History's wand: the provider gives the transcription's text back.
        let bare = vec![HistoryVersion::transcribed("raw", Some(1))];
        let applied = apply_post_processing(
            &bare,
            PostProcessTarget::OnTop,
            " raw ",
            asked("anthropic", 9),
        )
        .expect("the request is kept");
        assert_eq!(texts(&applied), vec!["raw"]);
        assert_eq!(
            providers_kept(&applied[0].steps[0]),
            vec![Some("anthropic".to_string())]
        );
        assert_eq!(applied[0].steps[0].by, VersionAuthor::Transcription);
    }

    #[test]
    fn the_redo_that_gives_the_transcriptions_text_keeps_both_requests() {
        let versions = vec![
            HistoryVersion::transcribed("raw", Some(1)),
            HistoryVersion::made_of("Clean.", own_step()),
        ];
        let applied = apply_post_processing(
            &versions,
            PostProcessTarget::InPlaceOfAiTop,
            "raw",
            asked("openai", 9),
        )
        .expect("replaced");
        assert_eq!(texts(&applied), vec!["raw"]);
        assert_eq!(
            providers_kept(&applied[0].steps[0]),
            vec![Some("openai".to_string()), Some("anthropic".to_string())]
        );
    }

    #[test]
    fn deleting_the_post_processed_version_keeps_where_its_request_went() {
        let versions = vec![
            HistoryVersion::transcribed("raw", Some(1)),
            HistoryVersion::made_of("Clean.", local_own_step()),
        ];
        let left = delete_version(&versions, 1).expect("deleted");
        assert_eq!(texts(&left), vec!["raw"]);
        let kept = left[0].steps[0].replaced.as_deref().expect("kept");
        assert_eq!(
            kept.provider.as_deref(),
            Some(crate::settings::LOCAL_MODEL_PROVIDER_ID)
        );
        assert!(!kept.added_later, "the dictation's own");
        // Never a text of the dictation.
        assert_eq!(kept.instruction, None);
        // A version without a request of its own leaves the stack as it was.
        let edited = vec![
            HistoryVersion::transcribed("raw", Some(1)),
            v("mine", VersionAuthor::User),
        ];
        assert_eq!(delete_version(&edited, 1).expect("deleted"), edited[..1]);
    }

    // ---- A chain without end (`compact`) --------------------------------

    /// The steps along the chain `step` keeps, the nearest first.
    fn chain_of(step: &VersionStep) -> Vec<VersionStep> {
        let mut steps = Vec::new();
        let mut next = step.replaced.as_deref();
        while let Some(kept) = next {
            steps.push(VersionStep {
                replaced: None,
                ..kept.clone()
            });
            next = kept.replaced.as_deref();
        }
        steps
    }

    fn on_server(name: &str, at: i64) -> VersionStep {
        let mut step = VersionStep::new(VersionAuthor::Ai, Some(at));
        step.server = Some(StepServer::ran(Some(name.into())));
        step.added_later = true;
        step
    }

    #[test]
    fn two_hundred_post_processings_that_give_the_text_back_keep_each_way_once() {
        // History's wand 200 times: in turn with Anthropic and with the
        // model of each kind of server, each giving the text back.
        let ways = |at: i64| {
            let mut ways = vec![asked("anthropic", at)];
            ways.extend(
                crate::sent_recording::tests::SERVERS
                    .iter()
                    .map(|name| on_server(name, at)),
            );
            ways
        };
        let mut versions = vec![HistoryVersion::transcribed("raw", Some(1))];
        let mut sizes = Vec::new();
        for round in 0..200 {
            for (offset, step) in ways(10 + round * 10).into_iter().enumerate() {
                let step = VersionStep {
                    at: step.at.map(|at| at + offset as i64),
                    ..step
                };
                if let Some(applied) =
                    apply_post_processing(&versions, PostProcessTarget::OnTop, "raw", step)
                {
                    versions = applied;
                }
            }
            sizes.push(stored_json(&versions).expect("json").len());
        }
        assert_eq!(texts(&versions), vec!["raw"]);
        let kept = chain_of(&versions[0].steps[0]);
        // Each way once, with the first time it went.
        let firsts: Vec<_> = ways(10)
            .into_iter()
            .enumerate()
            .map(|(offset, step)| VersionStep {
                at: step.at.map(|at| at + offset as i64),
                ..step
            })
            .collect();
        assert_eq!(kept.len(), firsts.len(), "{kept:?}");
        for first in &firsts {
            assert!(kept.contains(first), "{first:?} in {kept:?}");
        }
        // The stored stack stops growing after the first round.
        assert_eq!(sizes[199], sizes[0], "{} → {}", sizes[0], sizes[199]);
        // And reads back as it was stored.
        let json = stored_json(&versions).expect("json");
        let read = StackColumns {
            transcription: "raw",
            versions: Some(&json),
            ..Default::default()
        }
        .versions();
        assert_eq!(read, versions);
    }

    #[test]
    fn a_step_kept_again_with_other_earlier_dictations_keeps_them_all() {
        let with_context = |at: i64, ids: Vec<i64>| {
            let mut step = asked("anthropic", at);
            step.request = Some(SentRequest {
                system: None,
                user: String::new(),
                context_entry_ids: ids,
            });
            step
        };
        let mut versions = vec![HistoryVersion::transcribed("raw", Some(1))];
        for (at, ids) in [(5, vec![3]), (6, vec![3, 4]), (7, vec![2])] {
            versions = apply_post_processing(
                &versions,
                PostProcessTarget::OnTop,
                "raw",
                with_context(at, ids),
            )
            .expect("kept");
        }
        assert_eq!(
            chain_of(&versions[0].steps[0]),
            vec![with_context(5, vec![2, 3, 4])]
        );
    }

    #[test]
    fn deleting_versions_keeps_each_way_once() {
        let mut versions = vec![HistoryVersion::transcribed("raw", Some(1))];
        for round in 0..200 {
            let text = format!("Clean {round}.");
            versions.push(HistoryVersion::made_of(
                &text,
                on_server("trooper-frankfurt", 10 + round),
            ));
            versions = delete_version(&versions, 1).expect("deleted");
        }
        assert_eq!(
            chain_of(&versions[0].steps[0]),
            vec![on_server("trooper-frankfurt", 10)]
        );
    }
}
