//! Which workflow runs for a layer's values, the stored one or the lists',
//! and what its ends do then.

use super::{body, changed_checksum, checksum, from_lists_of, lossless, made_from};
use crate::append_text::KeyPlatform;
use crate::profiles::ProfileValues;
use crate::settings::KeyboardImplementation;
use crate::workflow::checks::{check, errors, CheckContext};
use crate::workflow::edit::noted_origins;
use crate::workflow::from_lists::{from_lists, Made, Origin};
use crate::workflow::model::Workflow;

/// Where the workflow that runs came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// The layer's stored workflow, which is what its lists make.
    Stored,
    /// The lists: no stored workflow of these values, or one they can't
    /// say, which doesn't run yet.
    Lists,
}

/// The workflow that runs for `values` on `platform` with `library` and
/// hold time `hold_ms`: the stored one where it is noted as made from
/// these very values (a changed one without the switch of the names' check,
/// [`changed_checksum`]), with the entries of the lists its exits stand for
/// ([`crate::workflow::edit::origins_of`]); else what the lists make. A stored one
/// the lists say all of runs only where it is what they make in this build
/// (else it is stale, and [`super::settle`] makes it anew); one they can't say
/// (a person changed it, W10) runs where no check finds an error in it and
/// the app can carry out every exit ([`crate::workflow::edit::nameable`]).
pub fn runs(
    values: &ProfileValues,
    hold_ms: u64,
    platform: KeyPlatform,
    library: KeyboardImplementation,
) -> (Made, Source) {
    let made = from_lists(values, hold_ms, platform, library);
    let Some(stored) = &values.workflow else {
        return (made, Source::Lists);
    };
    let noted = if lossless(stored) {
        checksum(values, hold_ms, platform, library)
    } else {
        changed_checksum(values, hold_ms, platform, library)
    };
    if !made_from(stored, &noted) {
        return (made, Source::Lists);
    }
    let Ok(workflow) = Workflow::from_json(stored) else {
        return (made, Source::Lists);
    };
    let workflow = body(&workflow);
    if lossless(stored) {
        if workflow == made.workflow {
            return (Made { workflow, ..made }, Source::Stored);
        }
        log::info!("The stored workflow is not what the lists make in this build; the lists' runs");
        return (made, Source::Lists);
    }
    if noted_origins(&workflow).is_none() {
        log::warn!("The stored workflow doesn't say what its exits stand for; the lists' runs");
        return (made, Source::Lists);
    }
    let mut context = CheckContext::new(platform, library);
    context.never_post_processes =
        values.post_process_mode == crate::settings::PostProcessMode::Never;
    let problems = check(&workflow, &context);
    let found = errors(&problems);
    if !found.is_empty() {
        log::warn!(
            "The stored workflow has errors and doesn't run; the lists' runs: {:?}",
            found
                .iter()
                .map(|problem| problem.code())
                .collect::<Vec<_>>()
        );
        return (made, Source::Lists);
    }
    if let Err(exit) = crate::workflow::edit::keys_taken(&workflow, &made, library) {
        log::warn!(
            "The stored workflow's exit {exit} has a key the keyboard library doesn't take; the lists' runs"
        );
        return (made, Source::Lists);
    }
    if let Err(code) = crate::workflow::edit::carried_out(&workflow, &made, context.never_post_processes) {
        log::warn!(
            "The stored workflow says what its end doesn't carry out ({code}); the lists' runs"
        );
        return (made, Source::Lists);
    }
    match crate::workflow::edit::nameable(&workflow, &made) {
        Ok(own) => (own, Source::Stored),
        Err(unnamed) => {
            log::warn!(
                "The stored workflow's exit {} stands for nothing the app can carry out; the lists' runs",
                unnamed.exit
            );
            (made, Source::Lists)
        }
    }
}

/// The steps a dictation's end `choice` takes where `values`' stored
/// workflow was changed (W10) and runs: those of the exit that stands for
/// that end and whose steps or pieces differ from the exit of the same id
/// the lists make, the first in the order of the circles, without the
/// reveal a secret recording's exit begins with; `None` where no such
/// exit differs, the workflow is the lists' or doesn't run, so the end
/// reads its values as it always did (`end_steps::ExitSteps::of_end`).
/// Several exits may stand for one end: out of a text recording (a secret
/// recording's too), and, read with `spoken` (an end after a spoken
/// instruction, an instruction shortcut's always), out of a recording of
/// the spoken instruction as the entry after an instruction key
/// (`edit::read_as`), so a change of one counts only for the ends of its
/// phase; within a phase the run doesn't hand over which one it took, so
/// a change counts for every way to that end there, and a workflow runs
/// only where all those exits take the same steps (`edit::carried_out`,
/// `end-steps-differ`).
pub fn end_steps(
    values: &ProfileValues,
    choice: &crate::end_keys::EndChoice,
    spoken: bool,
    hold_ms: u64,
    platform: KeyPlatform,
    library: KeyboardImplementation,
) -> Option<crate::end_steps::ExitSteps> {
    // Cheap first: only a stored workflow the lists can't say is looked at.
    let stored = values.workflow.as_ref()?;
    if from_lists_of(stored).is_none_or(|note| note.lossless) {
        return None;
    }
    let (made, source) = runs(values, hold_ms, platform, library);
    if source != Source::Stored {
        return None;
    }
    changed_steps(&made, values, choice, spoken, hold_ms, platform, library)
}

/// The workflow `values` hold where a person changed it (the lists can't
/// say it) and it runs; `None` where the lists' workflow runs, which says
/// what the lists say.
pub fn changed_that_runs(
    values: &ProfileValues,
    hold_ms: u64,
    platform: KeyPlatform,
    library: KeyboardImplementation,
) -> Option<Workflow> {
    let stored = values.workflow.as_ref()?;
    if from_lists_of(stored).is_none_or(|note| note.lossless) {
        return None;
    }
    if runs(values, hold_ms, platform, library).1 != Source::Stored {
        return None;
    }
    match Stored::read(stored) {
        Stored::Known(workflow) => Some(workflow),
        _ => None,
    }
}

/// [`end_steps`] in the workflow `kept` that a recording followed until
/// its end ([`crate::workflow::Followed`]), as it was made then: the dictation's end
/// reads the steps of the workflow the run ended in, not one the settings
/// hold since (a change during the recording waits for rest).
pub fn end_steps_in(
    kept: &crate::workflow::Kept,
    choice: &crate::end_keys::EndChoice,
    spoken: bool,
) -> Option<crate::end_steps::ExitSteps> {
    let (hold_ms, platform, library) = kept.made_with?;
    if !kept.runs || kept.made.origins.is_empty() {
        return None;
    }
    let stored = kept.values.workflow.as_ref()?;
    if from_lists_of(stored).is_none_or(|note| note.lossless) {
        return None;
    }
    changed_steps(
        &kept.made,
        &kept.values,
        choice,
        spoken,
        hold_ms,
        platform,
        library,
    )
}

/// Whether the end shortcut `id` ends a recording in the workflow `kept`
/// out of a circle where the spoken instruction is recorded (`spoken`), or
/// out of any other circle.
pub fn ends_out_of(kept: &crate::workflow::Kept, id: &str, spoken: bool) -> bool {
    let key = crate::end_keys::EndChoice::Key(id.to_string());
    let phases = crate::workflow::checks::phases_of(&kept.made.workflow);
    kept.made.workflow.exits.iter().any(|exit| {
        let phase = phases.get(&exit.from);
        let read = |end| crate::workflow::edit::read_as(end, phase);
        match kept.made.origins.get(&exit.id) {
            Some(Origin::Ends(end)) => read(end) == read(&key) && read(end).1 == spoken,
            _ => false,
        }
    })
}

/// The steps of the exit of `made`, the stored workflow that runs, that
/// stands for `choice` and differs from the lists' ([`end_steps`]).
fn changed_steps(
    made: &Made,
    values: &ProfileValues,
    choice: &crate::end_keys::EndChoice,
    spoken: bool,
    hold_ms: u64,
    platform: KeyPlatform,
    library: KeyboardImplementation,
) -> Option<crate::end_steps::ExitSteps> {
    let lists = from_lists(values, hold_ms, platform, library);
    let phases = crate::workflow::checks::phases_of(&made.workflow);
    let listed_phases = crate::workflow::checks::phases_of(&lists.workflow);
    // The end as it reads: an instruction shortcut's end always after its
    // spoken instruction, any other after one where `spoken` says so.
    let spoken = spoken || matches!(choice, crate::end_keys::EndChoice::Instruction(_));
    let read = crate::workflow::edit::read_as(choice, spoken.then_some(&crate::workflow::checks::Phase::Instruction));
    let stands_for = |exit: &crate::workflow::model::Exit| match made.origins.get(&exit.id) {
        Some(Origin::Ends(end)) => crate::workflow::edit::read_as(end, phases.get(&exit.from)) == read,
        _ => false,
    };
    let mut exits: Vec<_> = made
        .workflow
        .exits
        .iter()
        .filter(|exit| stands_for(exit))
        .collect();
    exits.sort_by_key(|exit| exit.from);
    // An exit differs where no exit of the lists for the same entry, out
    // of a circle of the same phase, takes the same steps (the lists'
    // numbers may be others').
    let origin = |exit: &crate::workflow::model::Exit| made.origins.get(&exit.id);
    exits
        .into_iter()
        .find(|exit| {
            !lists.workflow.exits.iter().any(|listed| {
                lists.origins.get(&listed.id) == origin(exit)
                    && listed_phases.get(&listed.from) == phases.get(&exit.from)
                    && listed.steps == exit.steps
                    && listed.pieces == exit.pieces
            })
        })
        .map(|exit| crate::end_steps::ExitSteps {
            steps: crate::workflow::edit::as_carried_out(&exit.steps).to_vec(),
            pieces: exit.pieces.clone(),
        })
}
