//! The workflow a profile's file brings along (`profile_transfer`): the
//! imported profile runs the one a person changed there, so that it does
//! here what the exported one did. It comes in as it is drawn, also with a box
//! that doesn't run; one with something only another version knows, or that
//! post-processes where the profile never does, isn't taken, since it would run
//! unasked with that version or that choice. What its steps may do is decided
//! before (`profile_import_steps`).

use serde_json::Value;

use super::{
    as_changed, body, changed_form, check_names, lists_own, lossless, on_keys_beside, put_layer,
    runs, shortcuts_beside, stored_form, switch_own, Making,
};
use crate::append_text::KeyPlatform;
use crate::settings::{AppSettings, PostProcessMode};
use crate::workflow::checks::{faults, CheckContext, POST_PROCESS_NEVER};
use crate::workflow::complete::{circles_of, COMPLETE};
use crate::workflow::edit::of_end::{ended_as, ENDED_AS};
use crate::workflow::edit::{HOLD_MS_MAX, HOLD_MS_MIN, LIKE, STANDS_FOR};
use crate::workflow::model::{Action, Stored, Workflow, OTHER_KEY};
use crate::workflow::numbers::drawn::{keep_known, DRAWN};

/// Why a file's workflow isn't the imported profile's.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq, specta::Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum WorkflowNotTaken {
    /// A newer DanyWhere wrote it, or it can't be read.
    Unreadable,
    /// One of its keys is that of a whole app's shortcut here or of the
    /// profile's own cancel: the keys and that shortcut's binding id.
    KeyTaken { keys: String, binding: String },
    /// It doesn't run here ([`runs::why_not`]), or has a box that would run
    /// unasked later; the code is for the log.
    DoesNotRun { code: String },
}

/// What became of a file's workflow.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Taken {
    /// The file brings none of its own: the profile's lists make it, or it
    /// follows the defaults here.
    AsHere,
    /// The profile holds the file's as its own.
    Own,
    /// It isn't taken and nothing of it is kept; the lists make one.
    Not(WorkflowNotTaken),
}

/// Gives profile `id`, just imported, whose values still hold the workflow
/// of its file, that workflow. `own`: whether the exported profile held it
/// as its own; `None` for a file from before that was noted, where one a
/// person changed counts as such.
///
/// - One a person changed is held as such, noted beside the lists here.
/// - One the lists say all of is what they make here, with the numbers its
///   circles have in the file. A profile that held it as its own does so here
///   too, also where its lists equal the defaults': as one the lists make
///   where its switch of the names' check keeps it its own, else as one a
///   person changed.
/// - A profile that followed the defaults there follows them here, as far
///   as its lists do.
pub fn take(
    settings: &mut AppSettings,
    id: &str,
    own: Option<bool>,
    platform: KeyPlatform,
) -> Taken {
    let making = Making::of(settings, platform);
    let defaults = crate::profiles::default_values(settings);
    let changed_here = defaults.workflow.is_some_and(|stored| !lossless(&stored));
    let Some(profile) = settings.profiles.iter_mut().find(|p| p.id == id) else {
        return Taken::AsHere;
    };
    let file = profile.values.workflow.take();
    // With another switch of the names' check alone it would take a copy of
    // the defaults' changed workflow (`settle`).
    let by_its_switch = switch_own(profile, defaults.word_list_llm_check);
    let follows = !lists_own(profile) && (changed_here || !by_its_switch);
    let mut values = profile.values.clone();
    let Some(stored) = file.as_ref().filter(|stored| !lossless(stored)) else {
        // The lists make it here, but for the numbers of its circles.
        let made = making.made_after(&values, file.as_ref());
        if own != Some(true) || !follows {
            if file.is_some() && lists_own(profile) {
                let stored = stored_form(&made.workflow, &making.checksum(&values), true);
                profile.values.workflow = Some(stored);
            }
            return Taken::AsHere;
        }
        let ours = match by_its_switch {
            true => stored_form(&made.workflow, &making.checksum(&values), true),
            false => as_changed(&values, &made, &making),
        };
        put_layer(settings, id, ours, true);
        return Taken::Own;
    };
    if own == Some(false) {
        let_go(settings, id, stored);
        return Taken::AsHere;
    }
    let taken = readable(stored, values.word_list_llm_check, platform).and_then(|workflow| {
        let beside = shortcuts_beside(settings, &values);
        if let Some((binding, _, keys)) = on_keys_beside(&workflow, &beside).first() {
            return Err(WorkflowNotTaken::KeyTaken {
                keys: keys.to_string(),
                binding: binding.to_string(),
            });
        }
        let mut context = CheckContext::new(platform, making.library);
        context.never_post_processes = values.post_process_mode == PostProcessMode::Never;
        let later = |code: &&str| code.starts_with("unknown-") || *code == POST_PROCESS_NEVER;
        if let Some(code) = faults(&workflow, &context).into_values().find(later) {
            let code = code.to_string();
            return Err(WorkflowNotTaken::DoesNotRun { code });
        }
        let ours = changed_form(&workflow, &making.changed_checksum(&values), &values);
        values.workflow = Some(ours.clone());
        match runs::why_not(&values, making.hold_ms, platform, making.library) {
            Some(code) => Err(WorkflowNotTaken::DoesNotRun { code }),
            None => Ok(ours),
        }
    });
    match taken {
        Ok(ours) => {
            put_layer(settings, id, ours, true);
            Taken::Own
        }
        Err(why) => {
            log::warn!("The imported profile {id} doesn't get its file's workflow: {why:?}");
            let_go(settings, id, stored);
            Taken::Not(why)
        }
    }
}

/// The changed workflow `stored` of a file as it can run here: the names'
/// check as its steps say it (`switch` is the profile's), its key presses
/// by their names on `platform`, as those of the lists
/// (`end_keys::prepare_import`), its hold times within what the page takes,
/// no key handed on but one it waits for, and no field this version doesn't
/// know.
fn readable(
    stored: &Value,
    switch: bool,
    platform: KeyPlatform,
) -> Result<Workflow, WorkflowNotTaken> {
    let Stored::Known(workflow) = Stored::read(&check_names::moved_in(stored.clone(), switch))
    else {
        return Err(WorkflowNotTaken::Unreadable);
    };
    let mut workflow = body(&workflow);
    known_fields(&mut workflow);
    let refused = |code: &str| {
        Err(WorkflowNotTaken::DoesNotRun {
            code: code.to_string(),
        })
    };
    let times = workflow.exits.iter().filter_map(|exit| exit.ms);
    if !times
        .chain([workflow.hold_ms])
        .all(|ms| (HOLD_MS_MIN..=HOLD_MS_MAX).contains(&ms))
    {
        return refused("hold-time-out-of-range");
    }
    let mut steps = workflow.exits.iter().flat_map(|exit| &exit.steps);
    let waits_for = |key: &str| {
        let mut keys = workflow.exits.iter().filter_map(|exit| exit.keys.as_ref());
        key == OTHER_KEY || keys.any(|keys| crate::key_sides::identical_press(keys, key))
    };
    if steps
        .any(|step| step.action == Action::PassKey && !step.key.as_deref().is_some_and(waits_for))
    {
        return refused("passes-another-key");
    }
    for step in workflow.exits.iter_mut().flat_map(|exit| &mut exit.steps) {
        if step.action != Action::SendKey {
            continue;
        }
        if let Some(key) = &mut step.key {
            let here = crate::append_text::localize(&format!("{{{key}}}"), platform);
            *key = here.trim_matches(['{', '}']).to_string();
        }
    }
    Ok(workflow)
}

/// Leaves in `workflow` the fields this version knows: what another one
/// wrote beside them would come in unnamed.
fn known_fields(workflow: &mut Workflow) {
    workflow.extra.retain(|name, value| {
        name == STANDS_FOR || name == DRAWN || name == COMPLETE && circles_of(value).is_some()
    });
    keep_known(workflow);
    let of_exits = workflow.exits.iter_mut().filter_map(|e| e.pieces.as_mut());
    for pieces in of_exits.chain([&mut workflow.defaults.pieces]) {
        pieces.extra.clear();
        let rules = [&mut pieces.text, &mut pieces.context];
        rules
            .into_iter()
            .flatten()
            .for_each(|rule| rule.extra.clear());
    }
    workflow.defaults.extra.clear();
    for exit in &mut workflow.exits {
        let ended = ended_as(exit).is_some();
        exit.extra
            .retain(|name, _| name == LIKE || ended && name == ENDED_AS);
        exit.steps.iter_mut().for_each(|step| step.extra.clear());
    }
}

/// Whether `stored`, a file's workflow, is the one the defaults here run.
pub fn is_the_defaults(settings: &AppSettings, stored: &Value) -> bool {
    let defaults = crate::profiles::default_values(settings).workflow;
    defaults.is_some_and(|theirs| super::same_workflow(&theirs, stored))
}

/// The switch of the names' check of a profile that doesn't get its file's
/// workflow `stored`: an end the person took the check from there doesn't
/// get it from the lists here.
pub fn switch_without(stored: &Value, switch: bool) -> bool {
    check_names::switch_after(stored, switch)
}

/// Lets go of `stored`, which profile `id` doesn't get: the lists make its
/// workflow, and there is nothing to restore.
fn let_go(settings: &mut AppSettings, id: &str, stored: &Value) {
    let Some(profile) = settings.profiles.iter_mut().find(|p| p.id == id) else {
        return;
    };
    let switch = switch_without(stored, profile.values.word_list_llm_check);
    if switch != profile.values.word_list_llm_check {
        // Its own also where the defaults here say the same today
        // (`profile_import_steps::keep_out`).
        profile.values.word_list_llm_check = switch;
        profile.own.insert(check_names::CHECK_SWITCH.to_string());
    }
}
