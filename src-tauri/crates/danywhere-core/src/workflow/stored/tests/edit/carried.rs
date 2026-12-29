//! An end's steps decide nothing the app doesn't carry out: what may be
//! taken away or added, and what stays refused with its code.

use super::*;
use crate::workflow::{TOGGLE, TOGGLE_POST_PROCESS};

/// An exit of layer `id` that ends a recording as an end shortcut does
/// and whose steps hold `action`, or lack it where `holds` is false.
fn end_exit_with(
    settings: &AppSettings,
    id: &str,
    action: Action,
    holds: bool,
) -> Option<crate::workflow::Exit> {
    let values = layer(settings, id);
    let lists = from_lists(
        &values,
        settings.hold_threshold_ms,
        platform(),
        settings.keyboard_implementation,
    );
    lists.workflow.exits.into_iter().find(|exit| {
        matches!(lists.origins.get(&exit.id), Some(Origin::Ends(_)))
            && exit.steps.iter().any(|step| step.action == action) == holds
            && exit.steps.iter().any(|step| step.action == Action::Insert)
    })
}

/// Whether `step` takes the text somewhere or follows it there.
fn delivers(step: &Step) -> bool {
    matches!(
        step.action,
        Action::Insert | Action::Clipboard | Action::TypeText | Action::SendKey
    )
}

/// Layer `id`'s exit `exit` with `steps` instead: refused with the code
/// that the app doesn't carry them out, and nothing stored.
fn refused_steps(settings: &mut AppSettings, id: &str, exit: &str, steps: Vec<Step>) {
    refused_steps_with(settings, id, exit, steps, "steps-not-carried-out");
}

/// Layer `id`'s exit `exit`, and the exits of the same end in its phase
/// ([`alike`]), with `steps` instead: stored, the workflow that runs then
/// a person's with the exit's steps as given.
fn taken_steps(settings: &mut AppSettings, id: &str, exit: &str, steps: Vec<Step>) {
    let edit = alike(settings, id, platform(), exit, &steps);
    edit_layer(settings, id, &edit, platform()).unwrap();
    let (made, source) = what_runs(settings, id);
    assert_eq!(source, Source::Stored);
    let now = made
        .workflow
        .exits
        .iter()
        .find(|other| other.id == exit)
        .unwrap();
    assert_eq!(now.steps, steps);
}

/// [`refused_steps`] with the code `kind`.
fn refused_steps_with(
    settings: &mut AppSettings,
    id: &str,
    exit: &str,
    steps: Vec<Step>,
    kind: &str,
) {
    let before = serde_json::to_value(&*settings).unwrap();
    let refused = edit_layer(
        settings,
        id,
        &Edit::SetSteps {
            exit: exit.to_string(),
            steps,
        },
        platform(),
    )
    .unwrap_err();
    assert_eq!(refused.code, format!("{kind}:{exit}"));
    assert_eq!(serde_json::to_value(&*settings).unwrap(), before);
}

#[test]
fn an_end_s_post_processing_step_taken_away_or_added_runs_and_elsewhere_is_refused() {
    let settings = three_profiles();
    // The profile that always post-processes: its ends have the step.
    let always =
        if layer(&settings, NEVER).post_process_mode == crate::settings::PostProcessMode::Always {
            NEVER
        } else {
            DEFAULT_PROFILE_ID
        };
    let mut found = 0;
    for (id, holds) in [(always, true), (DEFAULT_PROFILE_ID, false), (WORK, false)] {
        let Some(exit) = end_exit_with(&settings, id, Action::PostProcess, holds) else {
            continue;
        };
        found += 1;
        let steps: Vec<Step> = if holds {
            exit.steps
                .iter()
                .filter(|step| step.action != Action::PostProcess)
                .cloned()
                .collect()
        } else {
            let mut steps = exit.steps.clone();
            let at = steps
                .iter()
                .position(|step| step.action == Action::Recognize)
                .unwrap();
            steps.insert(at + 1, Step::of(Action::PostProcess));
            steps
        };
        let mut changed = settings.clone();
        let never =
            layer(&settings, id).post_process_mode == crate::settings::PostProcessMode::Never;
        if never {
            // A profile that never post-processes sends nothing, whatever
            // an exit says: refused.
            assert!(!holds);
            refused_steps_with(&mut changed, id, &exit.id, steps, "post-process-never");
            continue;
        }
        taken_steps(&mut changed, id, &exit.id, steps);
        if !holds {
            // Right before the text goes in, after History: refused.
            let mut late = exit.steps.clone();
            let at = late
                .iter()
                .position(|step| step.action == Action::Insert)
                .unwrap();
            late.insert(at, Step::of(Action::PostProcess));
            let mut changed = settings.clone();
            refused_steps_with(&mut changed, id, &exit.id, late, "post-process-place");
        }
    }
    assert!(found >= 2, "{found}");
}

#[test]
fn an_end_s_delivery_changes_as_far_as_the_end_carries_it_out() {
    let settings = three_profiles();
    let exit = end_exit_with(&settings, WORK, Action::Insert, true).unwrap();
    // Kept in History only: nothing inserted, typed or pressed.
    let without: Vec<Step> = exit
        .steps
        .iter()
        .filter(|step| !delivers(step))
        .cloned()
        .collect();
    // Another key after the text.
    let mut other_key = exit.steps.clone();
    other_key.push(Step::with_key(Action::SendKey, "Tab"));
    // A text typed after it.
    let mut typed = exit.steps.clone();
    typed.push(Step::type_text("!"));
    for steps in [without, other_key, typed] {
        let mut changed = settings.clone();
        taken_steps(&mut changed, WORK, &exit.id, steps);
    }
    // Inserted before the entry is kept: refused.
    let mut early = exit.steps.clone();
    let at = early
        .iter()
        .position(|step| step.action == Action::Insert)
        .unwrap();
    let insert = early.remove(at);
    let history = early
        .iter()
        .position(|step| step.action == Action::History)
        .unwrap();
    early.insert(history, insert);
    let mut changed = settings.clone();
    refused_steps(&mut changed, WORK, &exit.id, early);
}

#[test]
fn a_stored_end_whose_steps_the_app_doesnt_carry_out_doesnt_run() {
    let mut settings = three_profiles();
    let exit = end_exit_with(&settings, WORK, Action::Insert, true).unwrap();
    // As a file could hold it: the same workflow with that end inserting
    // its text before the entry is kept, noting its entries.
    let values = layer(&settings, WORK);
    let lists = from_lists(
        &values,
        settings.hold_threshold_ms,
        platform(),
        settings.keyboard_implementation,
    );
    let mut changed = crate::workflow::edit::with_origins(&lists.workflow, &lists);
    for other in changed.exits.iter_mut().filter(|other| other.id == exit.id) {
        // The text inserted before its entry is kept.
        let at = other
            .steps
            .iter()
            .position(|step| step.action == Action::Insert)
            .unwrap();
        let insert = other.steps.remove(at);
        let history = other
            .steps
            .iter()
            .position(|step| step.action == Action::History)
            .unwrap();
        other.steps.insert(history, insert);
    }
    assert_eq!(
        crate::workflow::edit::carried_out(&changed, &lists, false),
        Err(format!("steps-not-carried-out:{}", exit.id))
    );
    let sha256 = sha_of(&settings, &values, platform());
    let profile = settings
        .profiles
        .iter_mut()
        .find(|profile| profile.id == WORK)
        .unwrap();
    profile.values.workflow = Some(stored_form(&changed, &sha256, false));
    assert_eq!(what_runs(&settings, WORK).1, Source::Lists);
}

/// Each reason a delivery isn't run has a code of its own, which the page says
/// in a sentence of its own (user, 2026-12-29, who read a wrong one).
#[test]
fn a_delivery_the_app_doesnt_run_says_which_of_the_reasons_it_is() {
    let settings = three_profiles();
    let exit = end_exit_with(&settings, WORK, Action::Insert, true).unwrap();
    let lists = from_lists(
        &layer(&settings, WORK),
        settings.hold_threshold_ms,
        platform(),
        settings.keyboard_implementation,
    );
    let enter = || Step::with_key(Action::SendKey, "Enter");
    let insert = || Step::of(Action::Insert);
    let clipboard = || Step::of(Action::Clipboard);
    let unknown = Step::with_key(Action::SendKey, "Hyper+Q");
    let cases = [
        (vec![insert(), unknown], "key-not-pressed"),
        (vec![clipboard(), enter()], "key-without-insert"),
        (vec![enter()], "key-without-insert"),
        (vec![insert(), clipboard()], "two-deliveries"),
        (vec![insert(), insert()], "two-deliveries"),
    ];
    for (delivery, code) in cases {
        let mut changed = crate::workflow::edit::with_origins(&lists.workflow, &lists);
        let its = changed.exits.iter_mut().find(|other| other.id == exit.id);
        let its = its.unwrap();
        its.steps.retain(|step| !delivers(step));
        its.steps.extend(delivery.iter().cloned());
        assert_eq!(
            crate::workflow::edit::carried_out(&changed, &lists, false),
            Err(format!("{code}:{}", exit.id)),
            "{delivery:?}"
        );
    }
}

// ---- the commands from outside: an end reads the exits of its entry in
// ---- the phase it ends in, a secret recording's among a text recording's

/// The factory's lists on macOS with the hold shortcut alone on F5, whose
/// recording begins secret (a tap passes the key on): the commands from
/// outside end recordings of every phase.
fn macos_factory() -> AppSettings {
    let mac = KeyPlatform::Macos;
    let mut settings = crate::settings::loaded_for(&facts(mac), json!({}));
    settings.keyboard_implementation = KeyboardImplementation::factory_on(mac);
    let defaults = settings.default_values.as_mut().unwrap();
    defaults.start_keys = crate::start_keys::factory_start_keys_on(mac);
    defaults.hold_keys = crate::start_keys::factory_hold_keys_on(mac);
    defaults.hold_keys[0].shortcut = "f5".to_string();
    defaults.end_keys = crate::end_keys::factory_end_keys_on(mac);
    defaults.instruction_keys = crate::instruction_keys::factory_instruction_keys_on(mac);
    defaults.post_process_mode = crate::settings::PostProcessMode::WithInstructionKey;
    defaults.workflow = None;
    settle(&mut settings, mac, None);
    settings
}

/// The exits of the defaults' lists for the command `name` that end a
/// recording out of a circle of `phase`, with the end each stands for.
fn command_ends(
    settings: &AppSettings,
    name: &str,
    phase: crate::workflow::checks::Phase,
) -> Vec<(crate::workflow::Exit, crate::end_keys::EndChoice)> {
    let lists = from_lists(
        &layer(settings, DEFAULT_PROFILE_ID),
        settings.hold_threshold_ms,
        KeyPlatform::Macos,
        settings.keyboard_implementation,
    );
    let phases = crate::workflow::checks::phases_of(&lists.workflow);
    let ends: Vec<_> = lists
        .workflow
        .exits
        .iter()
        .filter(|exit| {
            exit.on == On::Command
                && exit.keys.as_deref() == Some(name)
                && phases.get(&exit.from) == Some(&phase)
        })
        .filter_map(|exit| match lists.origins.get(&exit.id) {
            Some(Origin::Ends(end)) => Some((exit.clone(), end.clone())),
            _ => None,
        })
        .collect();
    assert!(!ends.is_empty(), "no exit of {name} out of {phase:?}");
    ends
}

/// `steps` with Enter right after the text is inserted.
fn with_enter(steps: &[Step]) -> Vec<Step> {
    let mut steps = steps.to_vec();
    let inserted = steps
        .iter()
        .position(|step| step.action == Action::Insert)
        .expect("an end that inserts");
    steps.insert(inserted + 1, Step::with_key(Action::SendKey, "Enter"));
    steps
}

fn presses_enter(steps: &[Step]) -> bool {
    steps
        .iter()
        .any(|step| step.action == Action::SendKey && step.key.as_deref() == Some("Enter"))
}

/// Enter added to `exits` alone, a command's, in one change: refused with the
/// first of them, and nothing stored. A command ends a recording by the entry
/// of the lists it shares with others, so an end of the same entry would carry
/// Enter out through an exit that doesn't say it.
/// Where it is taken, the test names what an end through `reads` in a
/// text recording (`spoken`: after a spoken instruction) then carries out.
fn enter_only_at_refused(
    settings: &mut AppSettings,
    exits: &[crate::workflow::Exit],
    reads: &crate::end_keys::EndChoice,
    spoken: bool,
) {
    let before = serde_json::to_value(&*settings).unwrap();
    let edit = Edit::Several {
        edits: exits
            .iter()
            .map(|exit| Edit::SetSteps {
                exit: exit.id.clone(),
                steps: with_enter(&exit.steps),
            })
            .collect(),
    };
    match edit_layer(settings, DEFAULT_PROFILE_ID, &edit, KeyPlatform::Macos) {
        Ok(_) => {
            let carried = end_steps(
                &layer(settings, DEFAULT_PROFILE_ID),
                reads,
                spoken,
                settings.hold_threshold_ms,
                KeyPlatform::Macos,
                settings.keyboard_implementation,
            );
            panic!(
                "taken; an end through {reads:?} presses Enter: {}",
                carried.is_some_and(|carried| presses_enter(&carried.steps))
            );
        }
        Err(refused) => {
            let first = &exits[0].id;
            assert_eq!(refused.code, format!("command-actions:{first}"));
            assert_eq!(serde_json::to_value(&*settings).unwrap(), before);
        }
    }
}

#[test]
fn enter_at_a_command_s_end_of_a_secret_recording_alone_is_refused() {
    use crate::workflow::checks::Phase;
    let mut settings = macos_factory();
    let secret = command_ends(&settings, TOGGLE, Phase::Secret);
    let (_, in_text) = command_ends(&settings, TOGGLE, Phase::Text).remove(0);
    let exits: Vec<_> = secret.into_iter().map(|(exit, _)| exit).collect();
    enter_only_at_refused(&mut settings, &exits, &in_text, false);
}

#[test]
fn enter_at_the_toggle_of_an_instruction_recording_alone_is_refused() {
    // `--toggle-post-process` in a text recording and `--toggle-transcription`
    // in a recording of the spoken instruction end through one entry after
    // an instruction key.
    use crate::workflow::checks::Phase;
    let mut settings = macos_factory();
    let instruction = command_ends(&settings, TOGGLE, Phase::Instruction);
    let (_, post_in_text) = command_ends(&settings, TOGGLE_POST_PROCESS, Phase::Text).remove(0);
    let exits: Vec<_> = instruction.into_iter().map(|(exit, _)| exit).collect();
    enter_only_at_refused(&mut settings, &exits, &post_in_text, false);
}

#[test]
fn enter_at_the_post_processing_toggle_of_one_phase_alone_is_refused() {
    use crate::workflow::checks::Phase;
    let (_, toggle_end) = command_ends(&macos_factory(), TOGGLE, Phase::Text).remove(0);
    // Its exits out of a text recording alone: a toggle in an instruction
    // recording would press Enter.
    let mut settings = macos_factory();
    let text: Vec<_> = command_ends(&settings, TOGGLE_POST_PROCESS, Phase::Text)
        .into_iter()
        .map(|(exit, _)| exit)
        .collect();
    enter_only_at_refused(
        &mut settings,
        &text,
        &toggle_end.clone().with_instruction_key(),
        true,
    );
    // Its exits out of an instruction recording alone: the same toggle in a
    // text recording would.
    let mut settings = macos_factory();
    let instruction: Vec<_> = command_ends(&settings, TOGGLE_POST_PROCESS, Phase::Instruction)
        .into_iter()
        .map(|(exit, _)| exit)
        .collect();
    let (_, post_in_text) = command_ends(&settings, TOGGLE_POST_PROCESS, Phase::Text).remove(0);
    enter_only_at_refused(&mut settings, &instruction, &post_in_text, false);
}

#[test]
fn a_command_s_ends_of_one_entry_and_phase_take_enter_together_and_carry_it_out() {
    // A secret recording's end among a text recording's: the secret one
    // shows the recording first and is otherwise alike.
    use crate::workflow::checks::Phase;
    let mut settings = macos_factory();
    let mut exits: Vec<_> = command_ends(&settings, TOGGLE, Phase::Secret);
    exits.extend(command_ends(&settings, TOGGLE, Phase::Text));
    let choice = exits.last().unwrap().1.clone();
    let edit = Edit::Several {
        edits: exits
            .iter()
            .map(|(exit, _)| Edit::SetSteps {
                exit: exit.id.clone(),
                steps: with_enter(&exit.steps),
            })
            .collect(),
    };
    edit_layer(&mut settings, DEFAULT_PROFILE_ID, &edit, KeyPlatform::Macos).unwrap();
    let carried = end_steps(
        &layer(&settings, DEFAULT_PROFILE_ID),
        &choice,
        false,
        settings.hold_threshold_ms,
        KeyPlatform::Macos,
        settings.keyboard_implementation,
    )
    .expect("the changed steps");
    assert!(presses_enter(&carried.steps));
    assert_ne!(
        carried.steps.first().map(|step| &step.action),
        Some(&Action::RevealRecording)
    );
    // After a spoken instruction the same command reads its exits in the
    // instruction's circles, which nobody changed.
    assert_eq!(
        end_steps(
            &layer(&settings, DEFAULT_PROFILE_ID),
            &choice.clone().with_instruction_key(),
            true,
            settings.hold_threshold_ms,
            KeyPlatform::Macos,
            settings.keyboard_implementation,
        ),
        None
    );
}
