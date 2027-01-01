//! The workflow's tests: its file form, the checks, the run, the lists it
//! is built from, sequences of keys through it, and the user's keys as a
//! witness from outside.

pub(crate) mod by_hand;
mod by_state;
pub(super) mod by_way;
mod checks;
mod commands;
mod decide;
mod diagram;
mod drawn_templates;
mod ends;
mod file_form;
mod from_lists;
pub(crate) mod ignored_presses;
mod kept;
mod keys_at;
pub(crate) mod many_keys;
pub(crate) mod random_lists;
mod registration;
mod roles;
mod run;
pub(crate) mod sequences;
mod settings_files;
mod several_keys;
pub(crate) mod step_values;
pub(crate) mod users_keys;
mod view;

use super::*;
use crate::end_steps::append_typed;

/// An exit for a test.
pub(super) fn exit(
    id: &str,
    from: u32,
    on: On,
    keys: Option<&str>,
    to: u32,
    steps: Vec<Step>,
) -> Exit {
    Exit {
        id: id.to_string(),
        from,
        on,
        keys: keys.map(str::to_string),
        more_keys: Vec::new(),
        ms: None,
        to,
        steps,
        pieces: None,
        extra: Default::default(),
    }
}

/// The steps of an end that inserts the text.
pub(super) fn ending() -> Vec<Step> {
    [
        Action::StopRecording,
        Action::Recognize,
        Action::History,
        Action::Insert,
    ]
    .into_iter()
    .map(Step::of)
    .collect()
}

/// The steps of `steps`, an end's the lists make, before what it types or
/// presses last itself, and that step; after it comes only what was typed
/// meanwhile.
pub(super) fn own_last(steps: &[Step]) -> (&[Step], &Step) {
    let [before @ .., own, typed] = steps else {
        panic!("{steps:?}");
    };
    assert_eq!(typed.action, Action::AppendTyped);
    (before, own)
}

/// `made`, what `lists` make, as a settings file has it whose "Forward Typed
/// Keys" was off: a person's own, no end of which appends what was typed
/// meanwhile (`stored::typed_meanwhile`).
pub(crate) fn switched_off(made: &Workflow, lists: &Made) -> Workflow {
    let mut own = edit::with_origins(made, lists);
    for exit in &mut own.exits {
        append_typed(&mut exit.steps, false);
    }
    // What is expected is made as the program makes it: that it has the
    // step nowhere is said apart from that.
    let mut steps = own.exits.iter().flat_map(|exit| &exit.steps);
    assert!(steps.all(|step| step.action != Action::AppendTyped));
    own
}

/// macOS with handy-keys, where every action can run.
pub(super) fn on_macos() -> CheckContext {
    CheckContext::new(
        crate::append_text::KeyPlatform::Macos,
        crate::settings::KeyboardImplementation::HandyKeys,
    )
}

/// Every system with every keyboard library.
pub(super) fn every_context() -> Vec<CheckContext> {
    use crate::append_text::KeyPlatform::{Linux, Macos, Windows};
    use crate::settings::KeyboardImplementation::{HandyKeys, None, Tauri};
    [Macos, Windows, Linux]
        .into_iter()
        .flat_map(|platform| {
            [HandyKeys, Tauri, None]
                .into_iter()
                .map(move |library| CheckContext::new(platform, library))
        })
        .collect()
}

/// The workflow `values` make in `context` with 300 ms, which has to run
/// there: no check finds an error, and a hint only that a key isn't
/// registered on this system.
pub(super) fn passing(
    values: &crate::profiles::ProfileValues,
    context: CheckContext,
    what: &str,
) -> Made {
    let made = from_lists(values, 300, context.platform, context.library);
    let problems: Vec<Problem> = check(&made.workflow, &context)
        .into_iter()
        .filter(|problem| !matches!(problem, Problem::NotOnThisSystem { .. }))
        .collect();
    assert!(
        problems.is_empty(),
        "{what} on {context:?}: {problems:?}\n{}",
        serde_json::to_string_pretty(&made.workflow.to_json()).unwrap()
    );
    made
}
