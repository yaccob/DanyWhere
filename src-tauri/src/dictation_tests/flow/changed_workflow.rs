//! DanyWhere: settings whose workflow a person changed on the page
//! "Workflow" (`stored::edit_layer`), for the tests of what a dictation then
//! does: each layer holds its workflow as the app holds it.

use super::*;
use danywhere_core::append_text::KeyPlatform;
use danywhere_core::settings::PostProcessMode;
use danywhere_core::workflow::edit::Edit;
use danywhere_core::workflow::{
    from_lists, stored, Action, Exit, On, Origin, PiecesOverride, RuleOverride, Step, Workflow,
};

/// `settings` as the app holds them, each layer with its workflow.
pub(super) fn as_held(mut settings: AppSettings) -> AppSettings {
    settings.default_values = Some(ProfileValues::from_settings(&settings));
    ensure_profiles(&mut settings);
    stored::settle(&mut settings, KeyPlatform::current(), None);
    settings
}

/// `settings` with `edit` made on the page in layer `layer`.
pub(super) fn edited(mut settings: AppSettings, layer: &str, edit: Edit) -> AppSettings {
    stored::edit_layer(&mut settings, layer, &edit, KeyPlatform::current())
        .expect("the page takes the change");
    stored::settle(&mut settings, KeyPlatform::current(), None);
    settings
}

/// `settings` as held, with the defaults' workflow changed on the page:
/// `change` gives the edits of each exit that ends a recording, by a key or
/// by a command from outside.
pub(super) fn changed(
    settings: AppSettings,
    change: impl Fn(&Exit) -> Option<Edit>,
) -> AppSettings {
    changed_with(settings, Vec::new(), change)
}

/// [`changed`] with `edits` beside those of the exits.
pub(super) fn changed_with(
    settings: AppSettings,
    mut edits: Vec<Edit>,
    change: impl Fn(&Exit) -> Option<Edit>,
) -> AppSettings {
    let settings = as_held(settings);
    let made = from_lists(
        &ProfileValues::from_settings(&settings),
        settings.hold_threshold_ms,
        KeyPlatform::current(),
        settings.keyboard_implementation,
    );
    let held = settings.default_values.as_ref().unwrap();
    let workflow = Workflow::from_json(held.workflow.as_ref().unwrap()).unwrap();
    let of_exits: Vec<Edit> = workflow
        .exits
        .iter()
        .filter(|exit| matches!(made.origins.get(&exit.id), Some(Origin::Ends(_))))
        .filter_map(change)
        .collect();
    assert!(!of_exits.is_empty(), "the change finds no exit");
    edits.extend(of_exits);
    edited(settings, DEFAULT_PROFILE_ID, Edit::Several { edits })
}

/// The exit without its post-processing step, where it has one.
pub(super) fn without_post_processing(exit: &Exit) -> Option<Edit> {
    let steps: Vec<Step> = exit
        .steps
        .iter()
        .filter(|step| !post_processes(step))
        .cloned()
        .collect();
    (steps != exit.steps).then(|| Edit::SetSteps {
        exit: exit.id.clone(),
        steps,
    })
}

/// The exit gone where a press ends a recording by it, as every box of an end
/// shortcut is; one a hold shortcut's release takes without its
/// post-processing; a command's as it is, since the page can't change it.
pub(super) fn without_end_boxes(exit: &Exit) -> Option<Edit> {
    match exit.on {
        On::Press => Some(Edit::RemoveExit {
            exit: exit.id.clone(),
        }),
        On::Release => without_post_processing_of_end(exit),
        _ => None,
    }
}

/// [`without_post_processing`] at every exit of the same end.
fn without_post_processing_of_end(exit: &Exit) -> Option<Edit> {
    match without_post_processing(exit)? {
        Edit::SetSteps { exit, steps } => Some(Edit::SetStepsOfEnd { exit, steps }),
        other => Some(other),
    }
}

pub(super) fn post_processes(step: &Step) -> bool {
    matches!(
        step.action,
        Action::PostProcess | Action::PostProcessWithInstruction
    )
}

/// The collected context goes along (`along`) or stays behind.
pub(super) fn context(along: bool) -> PiecesOverride {
    PiecesOverride {
        context: Some(RuleOverride {
            along: Some(along),
            ..RuleOverride::default()
        }),
        ..PiecesOverride::default()
    }
}

/// The exit says itself whether the collected context goes along.
pub(super) fn exit_context(exit: &Exit, along: bool) -> Option<Edit> {
    Some(Edit::SetPieces {
        exit: exit.id.clone(),
        pieces: Some(context(along)),
    })
}

/// The exit leaving the collected context behind.
pub(super) fn without_context(exit: &Exit) -> Option<Edit> {
    exit_context(exit, false)
}

/// Settings that post-process at `url` in `mode`, with the two built-in
/// ends, neither of which asks for post-processing.
pub(super) fn in_mode(url: &str, mode: PostProcessMode) -> AppSettings {
    AppSettings {
        post_process_mode: mode,
        ..post_process_settings(url)
    }
}

/// [`in_mode`] with the factory's keys: one combination, whose tap
/// post-processes on request and whose hold inserts as spoken.
pub(super) fn factory_keys(url: &str, mode: PostProcessMode) -> AppSettings {
    let factory = danywhere_core::settings::get_default_settings();
    AppSettings {
        start_keys: factory.start_keys,
        end_keys: factory.end_keys,
        hold_keys: factory.hold_keys,
        instruction_keys: factory.instruction_keys,
        onboarding_completed: true,
        ..in_mode(url, mode)
    }
}
