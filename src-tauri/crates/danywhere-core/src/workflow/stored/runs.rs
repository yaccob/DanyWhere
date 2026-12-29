//! Which workflow runs for a layer's values, the stored one or the lists',
//! and what its ends do then.

use super::{beside_lists_of, body, checksum, from_lists_of, lists_make, lossless, made_from};
use crate::append_text::KeyPlatform;
use crate::profiles::ProfileValues;
use crate::settings::{AppSettings, KeyboardImplementation};
use crate::workflow::checks::{self, check, CheckContext};
use crate::workflow::complete::{as_it_runs, is_marked, whole};
use crate::workflow::edit::{self, noted_origins};
use crate::workflow::from_lists::{from_lists, Made, Origin};
use crate::workflow::model::{Defaults, Stored, Workflow};
use crate::workflow::numbers::same_but_for_numbers;
use crate::workflow::runnable::Runnable;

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
/// hold time `hold_ms`: the stored one, with the entries of the lists its
/// exits stand for ([`edit::origins_of`]), else what the lists make.
///
/// - One the lists say all of runs where it is noted as made from these
///   very values, this system and this library, and is what they make in
///   this build, whatever its circles' numbers (else it is stale, and [`super::settle`] makes it anew).
/// - One they can't say (a person changed it, W10) runs where it was
///   changed beside these lists ([`beside_lists_of`]), it can be read
///   ([`checks::Problem::stops_all`]) and the app can carry out every exit
///   that runs ([`edit::nameable`]). It is given as it is drawn; a box that
///   doesn't run ([`runnable`]) keeps nothing else from running. It runs with whichever library and on whichever system
///   it is read: the fallback while another app holds the keys (macOS
///   Secure Input) reads it with Tauri's library, a switch of the library
///   or the settings of another computer with theirs. A key that library
///   doesn't take isn't registered (`registration::library_takes`), and the
///   picture draws its box grey; the lists never step in for it, since they
///   still have the keys the person took away.
pub fn runs(
    values: &ProfileValues,
    hold_ms: u64,
    platform: KeyPlatform,
    library: KeyboardImplementation,
) -> (Made, Source) {
    let made = lists_make(values, hold_ms, platform, library);
    let Some(stored) = &values.workflow else {
        return (made, Source::Lists);
    };
    let theirs = if lossless(stored) {
        made_from(stored, &checksum(values, hold_ms, platform, library))
    } else {
        beside_lists_of(stored, values, hold_ms)
    };
    if !theirs {
        return (made, Source::Lists);
    }
    let Ok(workflow) = Workflow::from_json(stored) else {
        return (made, Source::Lists);
    };
    let workflow = whole(&body(&workflow));
    if lossless(stored) {
        if same_but_for_numbers(&workflow, &made.workflow) {
            return (Made { workflow, ..made }, Source::Stored);
        }
        log::info!("The stored workflow is not what the lists make in this build; the lists' runs");
        return (made, Source::Lists);
    }
    match runs_as_stored(&workflow, values, hold_ms, platform, library) {
        Ok(own) => (own, Source::Stored),
        Err(why) => {
            log::warn!(
                "The stored workflow doesn't run, the lists' does: {}",
                why.log
            );
            (made, Source::Lists)
        }
    }
}

/// Which boxes of `workflow`, one [`runs`] gives, run: the one place that works
/// it out, for the run, the keys registered and the picture. An older one that
/// couldn't be made complete runs as it always did: every end of such a file
/// leaves its key down at rest.
pub fn runnable(workflow: &Workflow) -> Runnable {
    let whole = as_it_runs(workflow);
    match is_marked(&whole) {
        true => Runnable::of(&whole),
        false => Runnable::default(),
    }
}

/// `made` without the boxes that run nowhere, and where the others do.
pub fn what_runs(mut made: Made) -> (Made, Runnable) {
    let runnable = leave_out_the_others(&mut made.workflow);
    (made, runnable)
}

/// Takes the boxes that run nowhere out of `workflow`, and those no other one
/// leads to any more; where the others run.
fn leave_out_the_others(workflow: &mut Workflow) -> Runnable {
    let runnable = runnable(workflow);
    let exits = &mut workflow.exits;
    exits.retain(|exit| runnable.runs_somewhere(exit));
    let reached = checks::phases_of(workflow);
    let exits = &mut workflow.exits;
    exits.retain(|exit| reached.contains_key(&exit.from));
    runnable
}

/// Why a workflow a person changed doesn't run.
struct NotRun {
    /// The code the page has a sentence for.
    code: String,
    log: String,
}

/// `workflow`, one a person changed beside the lists of `values`, with the
/// entries its exits stand for ([`lists_read_by`]), where it runs
/// ([`runs`]).
fn runs_as_stored(
    workflow: &Workflow,
    values: &ProfileValues,
    hold_ms: u64,
    platform: KeyPlatform,
    library: KeyboardImplementation,
) -> Result<Made, NotRun> {
    if noted_origins(workflow).is_none() {
        return Err(NotRun {
            code: "previous-stands-for-nothing".to_string(),
            log: "it doesn't say what its exits stand for".to_string(),
        });
    }
    let mut context = CheckContext::new(platform, library);
    context.never_post_processes =
        values.post_process_mode == crate::settings::PostProcessMode::Never;
    let problems = check(workflow, &context);
    let unread = problems.iter().filter(|problem| problem.stops_all());
    let found: Vec<&str> = unread.map(|problem| problem.code()).collect();
    if !found.is_empty() {
        return Err(NotRun {
            code: format!("breaks:{}", found.join(",")),
            log: format!("it has errors: {found:?}"),
        });
    }
    // What a box that never runs says nobody has to carry out.
    let mut running = workflow.clone();
    leave_out_the_others(&mut running);
    let lists = lists_read_by(&running, values, hold_ms, platform, library);
    if let Err(code) = edit::carried_out(&running, &lists, context.never_post_processes) {
        return Err(NotRun {
            log: format!("it says what its end doesn't carry out ({code})"),
            code,
        });
    }
    edit::nameable(&running, &lists).map_err(|unnamed| NotRun {
        code: "previous-stands-for-nothing".to_string(),
        log: format!(
            "its exit {} stands for nothing the app can carry out",
            unnamed.exit
        ),
    })?;
    Ok(Made {
        origins: edit::origins_of(workflow, &lists),
        left_out: lists.left_out,
        workflow: workflow.clone(),
    })
}

/// Why the workflow `values` hold, one a person changed, doesn't run for
/// them ([`runs`]), as a code; `None` where it runs, or is the lists'.
pub fn why_not(
    values: &ProfileValues,
    hold_ms: u64,
    platform: KeyPlatform,
    library: KeyboardImplementation,
) -> Option<String> {
    let stored = values.workflow.as_ref()?;
    if lossless(stored) || runs(values, hold_ms, platform, library).1 == Source::Stored {
        return None;
    }
    let Ok(workflow) = Workflow::from_json(stored) else {
        return Some("previous-of-a-newer-version".to_string());
    };
    match runs_as_stored(&whole(&body(&workflow)), values, hold_ms, platform, library) {
        Err(why) => Some(why.code),
        Ok(_) => Some("previous-comes-back-otherwise".to_string()),
    }
}

/// The lists' workflow by which `workflow`, one a person changed beside the
/// lists of `values`, is read: which entry an exit stands for, which steps
/// an end can carry out, which exit differs. The one the lists make here,
/// with the system's shortcuts where no keyboard library is; where it was
/// changed on another system or with another library, whose lists make
/// other circles (only handy-keys on macOS records secretly first) or name
/// a key after the text otherwise (⌘, Win), the one they make there: what
/// was carried out where it was changed is carried out everywhere.
pub fn lists_read_by(
    workflow: &Workflow,
    values: &ProfileValues,
    hold_ms: u64,
    platform: KeyPlatform,
    library: KeyboardImplementation,
) -> Made {
    readers(workflow, values, hold_ms, platform, library).made
}

/// The lists' workflow of [`lists_read_by`], with the system and the library
/// it was made for.
pub(super) struct Reader {
    pub made: Made,
    pub platform: KeyPlatform,
    pub library: KeyboardImplementation,
}

/// [`lists_read_by`] with where the lists make it so.
pub(super) fn readers(
    workflow: &Workflow,
    values: &ProfileValues,
    hold_ms: u64,
    platform: KeyPlatform,
    library: KeyboardImplementation,
) -> Reader {
    use KeyboardImplementation::{HandyKeys, Tauri};
    let library = match library {
        KeyboardImplementation::None => Tauri,
        library => library,
    };
    let never = values.post_process_mode == crate::settings::PostProcessMode::Never;
    let reads = |reader: &Reader| {
        let lists = &reader.made;
        edit::carried_out(workflow, lists, never).is_ok() && edit::nameable(workflow, lists).is_ok()
    };
    let made_for = |(platform, library)| Reader {
        made: from_lists(values, hold_ms, platform, library),
        platform,
        library,
    };
    let here = made_for((platform, library));
    // One that notes no entries is read by its exits' ids, which other
    // lists give to other exits.
    if reads(&here) || noted_origins(workflow).is_none() {
        return here;
    }
    [
        (KeyPlatform::Macos, HandyKeys),
        (KeyPlatform::Macos, Tauri),
        (KeyPlatform::Windows, Tauri),
        (KeyPlatform::Linux, Tauri),
    ]
    .into_iter()
    .map(made_for)
    .find(reads)
    .unwrap_or(here)
}

/// [`lists_read_by`] for the workflow a layer stores: where a person changed
/// it, else the one its lists make with `library`.
pub fn lists_beside(
    stored: Option<&serde_json::Value>,
    values: &ProfileValues,
    hold_ms: u64,
    platform: KeyPlatform,
    library: KeyboardImplementation,
) -> Made {
    match stored
        .filter(|stored| !lossless(stored))
        .map(Workflow::from_json)
    {
        Some(Ok(workflow)) => lists_read_by(&body(&workflow), values, hold_ms, platform, library),
        _ => from_lists(values, hold_ms, platform, library),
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
/// `end-steps-differ`). An end no exit stands for (the overlay's button,
/// "Copy Last Transcript" during a recording) reads the exit of the end it
/// takes instead, changed or not ([`super::no_exit`]); "Insert" where no key
/// ends the recording (`EndChoice::AsSpoken`) has steps of its own in every
/// workflow.
pub fn end_steps(
    values: &ProfileValues,
    choice: &crate::end_keys::EndChoice,
    spoken: bool,
    hold_ms: u64,
    platform: KeyPlatform,
    library: KeyboardImplementation,
) -> Option<crate::end_steps::ExitSteps> {
    if *choice == crate::end_keys::EndChoice::AsSpoken {
        return Some(super::no_exit::as_spoken());
    }
    // Cheap first: only a stored workflow the lists can't say is looked at.
    let stored = values.workflow.as_ref()?;
    if from_lists_of(stored).is_none_or(|note| note.lossless) {
        return None;
    }
    let (made, source) = runs(values, hold_ms, platform, library);
    if source != Source::Stored {
        return None;
    }
    let (made, _) = what_runs(made);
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

/// The defaults of the workflow that runs for a dictation with `values`
/// over the stored `settings` on this system: whether earlier dictations go
/// along and the rule for the pieces where an exit says nothing itself.
/// Those of a workflow a person changed where it runs (the defaults' for a
/// profile that follows it, [`super::followed`]), else the factory's, which
/// every workflow the lists make has.
pub fn defaults_for(settings: &AppSettings, values: &ProfileValues) -> Defaults {
    let values = super::followed(settings, values.clone());
    // Cheap first: only defaults a person changed need the workflow's
    // checks, which say whether it runs.
    let changed = values
        .workflow
        .as_ref()
        .filter(|stored| from_lists_of(stored).is_some_and(|note| !note.lossless))
        .and_then(|stored| Workflow::from_json(stored).ok())
        .is_some_and(|workflow| workflow.defaults != Defaults::factory());
    if !changed {
        return Defaults::factory();
    }
    let library = settings.keyboard_implementation;
    let platform = KeyPlatform::current();
    match runs(&values, settings.hold_threshold_ms, platform, library) {
        (made, Source::Stored) => made.workflow.defaults,
        (_, Source::Lists) => Defaults::factory(),
    }
}

/// [`defaults_for`] in the workflow `kept` that a recording followed until
/// its end, as [`end_steps_in`] reads its steps.
pub fn defaults_in(kept: &crate::workflow::Kept) -> Defaults {
    if kept.runs {
        kept.made.workflow.defaults.clone()
    } else {
        Defaults::factory()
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
    if *choice == crate::end_keys::EndChoice::AsSpoken {
        return Some(super::no_exit::as_spoken());
    }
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

/// The ends the boxes of the workflow `kept` on the key `combination` make of
/// a recording, each once, with whether out of a circle where the spoken
/// instruction is recorded.
pub fn ends_by_key(
    kept: &crate::workflow::Kept,
    combination: &str,
) -> Vec<(crate::end_keys::EndChoice, bool)> {
    let phases = checks::phases_of(&kept.made.workflow);
    let mut ends = Vec::new();
    for exit in &kept.made.workflow.exits {
        let on_it = |keys: &str| crate::key_sides::same_press(keys, combination);
        let Some(Origin::Ends(end)) = kept.made.origins.get(&exit.id) else {
            continue;
        };
        let end = (end.clone(), edit::read_as(end, phases.get(&exit.from)).1);
        if exit.keys.as_deref().is_some_and(on_it) && !ends.contains(&end) {
            ends.push(end);
        }
    }
    ends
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
    if let Some(steps) = super::no_exit::steps_for(made, values, choice, spoken) {
        return Some(steps);
    }
    let lists = lists_read_by(&made.workflow, values, hold_ms, platform, library);
    let phases = checks::phases_of(&made.workflow);
    let listed_phases = checks::phases_of(&lists.workflow);
    // The end as it reads: an instruction shortcut's end always after its
    // spoken instruction, any other after one where `spoken` says so.
    let spoken = spoken || matches!(choice, crate::end_keys::EndChoice::Instruction(_));
    let read = edit::read_as(choice, spoken.then_some(&checks::Phase::Instruction));
    let stands_for = |exit: &crate::workflow::model::Exit| match made.origins.get(&exit.id) {
        Some(Origin::Ends(end)) => edit::read_as(end, phases.get(&exit.from)) == read,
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
            steps: edit::as_carried_out(&exit.steps).to_vec(),
            pieces: exit.pieces.clone(),
        })
}
