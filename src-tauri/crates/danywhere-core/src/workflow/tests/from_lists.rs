//! The workflow of the factory's lists, before and after the simple
//! workflow of 2026-12-16, on all three systems, and what it does.

use super::super::run::{step, Event, Position};
use super::super::*;
use super::{every_context, passing};
use crate::append_text::KeyPlatform;
use crate::end_keys::{variant_b_end_keys_on, FactoryEndNames};
use crate::profiles::ProfileValues;
use crate::settings::{KeyboardImplementation, PostProcessMode, SystemFacts};
use crate::start_keys::variant_b_hold_keys_on;

/// A new installation's values on `platform`.
fn factory(platform: KeyPlatform) -> ProfileValues {
    let facts = SystemFacts {
        platform: Some(platform),
        ..SystemFacts::default()
    };
    ProfileValues::from_settings(&crate::settings::get_default_settings_for(&facts))
}

/// The factory's values on `platform` from variant b until 2026-12-16.
fn factory_before_the_simple_workflow(platform: KeyPlatform) -> ProfileValues {
    let mut values = factory(platform);
    values.end_keys = variant_b_end_keys_on(platform, &FactoryEndNames::default());
    values.hold_keys = variant_b_hold_keys_on(platform);
    values
}

const PLATFORMS: [KeyPlatform; 3] = [KeyPlatform::Macos, KeyPlatform::Windows, KeyPlatform::Linux];

#[test]
fn the_factory_s_lists_before_and_after_the_simple_workflow_pass_every_check() {
    for platform in PLATFORMS {
        for context in every_context()
            .into_iter()
            .filter(|context| context.platform == platform)
        {
            for mode in [
                PostProcessMode::Never,
                PostProcessMode::WithInstructionKey,
                PostProcessMode::Always,
            ] {
                let mut before = factory_before_the_simple_workflow(platform);
                let mut after = factory(platform);
                before.post_process_mode = mode;
                after.post_process_mode = mode;
                passing(&before, context.clone(), "before");
                passing(&after, context.clone(), "after");
            }
        }
    }
}

/// An event of [`walk`]: a press, a release, a key held for the hold
/// time, a command.
#[derive(Debug, Clone, Copy)]
enum Ev<'a> {
    Press(&'a str),
    Release(&'a str),
    Long(&'a str),
    Command(&'a str),
}

/// Where the events take the run from rest, 10 ms apart but for a key held
/// for the hold time, with the steps of the last event.
fn walk_to(workflow: &Workflow, events: &[Ev]) -> (Vec<Action>, Position) {
    let mut position = Position::rest();
    let mut now = 0;
    let mut last = Vec::new();
    for event in events {
        now += 10;
        let event = match *event {
            Ev::Press(keys) => Event::Press(keys),
            Ev::Release(keys) => Event::Release(keys),
            Ev::Command(name) => Event::Command(name),
            Ev::Long(keys) => {
                assert!(
                    position.held.iter().any(|held| held.keys == keys),
                    "{keys} is held for the hold time"
                );
                now += 300;
                Event::Tick
            }
        };
        let ran = step(workflow, &position, event, now);
        assert_eq!(ran.refused, None);
        last = ran
            .taken
            .last()
            .map(|exit| exit.steps.iter().map(|step| step.action.clone()).collect())
            .unwrap_or_default();
        position = ran.position;
    }
    (last, position)
}

/// The steps the events take, one after the other, from rest; the last
/// event's steps and the circle it ends in.
fn walk(workflow: &Workflow, events: &[Ev]) -> (Vec<Action>, u32) {
    let (last, position) = walk_to(workflow, events);
    (last, position.circle)
}

fn on(platform: KeyPlatform, values: &ProfileValues) -> Workflow {
    let library = KeyboardImplementation::factory_on(platform);
    from_lists(values, 300, platform, library).workflow
}

#[test]
fn out_of_the_box_tapped_twice_post_processes_and_held_inserts() {
    use Action::*;
    let w = on(KeyPlatform::Macos, &factory(KeyPlatform::Macos));
    let (started, _) = walk(&w, &[Ev::Press("ctrl+space")]);
    assert_eq!(started, vec![StartRecording]);
    let tapped_twice = walk(
        &w,
        &[
            Ev::Press("ctrl+space"),
            Ev::Release("ctrl+space"),
            Ev::Press("ctrl+space"),
        ],
    );
    assert_eq!(
        tapped_twice,
        (
            vec![
                StopRecording,
                Recognize,
                PostProcess,
                History,
                Insert,
                TypeText,
                AppendTyped
            ],
            REST
        )
    );
    let held = walk(
        &w,
        &[
            Ev::Press("ctrl+space"),
            Ev::Long("ctrl+space"),
            Ev::Release("ctrl+space"),
        ],
    );
    assert_eq!(
        held,
        (
            vec![
                StopRecording,
                Recognize,
                History,
                Insert,
                TypeText,
                AppendTyped
            ],
            REST
        )
    );
}

#[test]
fn the_end_s_values_go_into_its_steps() {
    let w = on(KeyPlatform::Macos, &factory(KeyPlatform::Macos));
    let free = walk_to(&w, &[Ev::Press("ctrl+space"), Ev::Release("ctrl+space")]).1;
    let ran = step(&w, &free, Event::Press("ctrl+space"), 10_000);
    let exit = ran.taken[0];
    let steps = &exit.steps;
    // macOS's factory end sends earlier dictations, which the workflow's
    // defaults don't, and appends a space.
    assert_eq!(steps[2].earlier_dictations, Some(true));
    assert_eq!(steps[5].text.as_deref(), Some(" "));
    assert_eq!(exit.pieces, None);
}

#[test]
fn an_end_without_the_collected_context_says_so_at_its_exit() {
    let mut values = factory(KeyPlatform::Windows);
    values.end_keys[0].send_collected_context = false;
    values.end_keys[0].prompt_id = "mail_reply".to_string();
    let w = on(KeyPlatform::Windows, &values);
    let free = walk_to(&w, &[Ev::Press("ctrl+space"), Ev::Release("ctrl+space")]).1;
    let ran = step(&w, &free, Event::Press("ctrl+space"), 10_000);
    let exit = ran.taken[0];
    let steps = &exit.steps;
    assert_eq!(steps[2].prompt_id.as_deref(), Some("mail_reply"));
    let context = exit.pieces.as_ref().unwrap().context.as_ref().unwrap();
    assert_eq!(context.along, Some(false));
    assert_eq!(context.after, None);
}

#[test]
fn on_linux_the_second_combination_goes_on_to_the_instruction() {
    use Action::*;
    let w = on(KeyPlatform::Linux, &factory(KeyPlatform::Linux));
    let (steps, circle) = walk(
        &w,
        &[
            Ev::Press("ctrl+alt+space"),
            Ev::Release("ctrl+alt+space"),
            Ev::Press("ctrl+alt+shift+space"),
        ],
    );
    assert_eq!(steps, vec![StopRecording, Recognize, StartInstruction]);
    let (sent, _) = walk(
        &w,
        &[
            Ev::Press("ctrl+alt+space"),
            Ev::Release("ctrl+alt+space"),
            Ev::Press("ctrl+alt+shift+space"),
            Ev::Release("ctrl+alt+shift+space"),
            Ev::Press("ctrl+alt+space"),
        ],
    );
    assert_ne!(circle, REST);
    assert_eq!(
        sent,
        vec![
            StopRecording,
            Recognize,
            PostProcessWithInstruction,
            History,
            Insert,
            AppendTyped
        ]
    );
}

#[test]
fn a_hold_shortcut_alone_passes_its_short_press_on_only_on_macos_with_handy_keys() {
    use Action::*;
    let mut values = factory(KeyPlatform::Macos);
    values.hold_keys[0].shortcut = "f5".to_string();
    let mac = on(KeyPlatform::Macos, &values);
    assert_eq!(walk(&mac, &[Ev::Press("f5")]).0, vec![StartSecret]);
    assert_eq!(
        walk(&mac, &[Ev::Press("f5"), Ev::Release("f5")]).0,
        vec![DiscardRecording, PassKey]
    );
    assert_eq!(
        walk(&mac, &[Ev::Press("f5"), Ev::Long("f5")]).0,
        vec![RevealRecording]
    );
    let tauri = from_lists(
        &values,
        300,
        KeyPlatform::Macos,
        KeyboardImplementation::Tauri,
    )
    .workflow;
    // F5 alone takes the key from typing there, so it isn't registered;
    // its exit stays for another computer, and the checks say so.
    let f5 = tauri
        .exits_from(REST)
        .find(|exit| exit.keys.as_deref() == Some("f5"))
        .expect("F5's exit stays");
    assert!(registration::registered_in(
        &tauri,
        REST,
        KeyPlatform::Macos,
        KeyboardImplementation::Tauri
    )
    .iter()
    .all(|registered| registered.exit != f5.id));
    let context = CheckContext::new(KeyPlatform::Macos, KeyboardImplementation::Tauri);
    let problems = check(&tauri, &context);
    assert!(problems.contains(&Problem::NotOnThisSystem {
        exit: f5.id.clone()
    }));
    assert_eq!(errors(&problems), Vec::<&Problem>::new());
    values.hold_keys[0].shortcut = "ctrl+f5".to_string();
    let tauri = from_lists(
        &values,
        300,
        KeyPlatform::Macos,
        KeyboardImplementation::Tauri,
    )
    .workflow;
    assert_eq!(
        walk(&tauri, &[Ev::Press("ctrl+f5")]).0,
        vec![StartRecording]
    );
    assert_eq!(
        walk(&tauri, &[Ev::Press("ctrl+f5"), Ev::Release("ctrl+f5")]),
        (vec![DiscardRecording], REST)
    );
}

#[test]
fn commands_start_and_end_as_remote_control_does() {
    use Action::*;
    let w = on(KeyPlatform::Macos, &factory(KeyPlatform::Macos));
    let toggled = walk(&w, &[Ev::Command(TOGGLE), Ev::Command(TOGGLE)]);
    // As letting go of the hold on the start combination: inserting at once.
    assert_eq!(
        toggled,
        (
            vec![
                StopRecording,
                Recognize,
                History,
                Insert,
                TypeText,
                AppendTyped
            ],
            REST
        )
    );
    let post = walk(
        &w,
        &[
            Ev::Command(TOGGLE_POST_PROCESS),
            Ev::Command(TOGGLE_POST_PROCESS),
        ],
    );
    assert_eq!(post.0[2], PostProcess);
}

#[test]
fn without_built_in_shortcuts_only_the_commands_are_left() {
    let w = from_lists(
        &factory(KeyPlatform::Linux),
        300,
        KeyPlatform::Linux,
        KeyboardImplementation::None,
    )
    .workflow;
    assert!(w.exits.iter().all(|exit| exit.on == On::Command));
    assert_eq!(w.circle_numbers().len(), 2);
}

#[test]
fn never_post_processing_takes_no_instruction_key() {
    let mut values = factory(KeyPlatform::Macos);
    values.post_process_mode = PostProcessMode::Never;
    let w = on(KeyPlatform::Macos, &values);
    assert!(w
        .exits
        .iter()
        .flat_map(|exit| &exit.steps)
        .all(|step| !matches!(
            step.action,
            Action::StartInstruction | Action::PostProcess | Action::PostProcessWithInstruction
        )));
}

#[test]
fn the_hold_time_is_the_workflow_s() {
    let w = from_lists(
        &factory(KeyPlatform::Macos),
        450,
        KeyPlatform::Macos,
        KeyboardImplementation::HandyKeys,
    )
    .workflow;
    assert_eq!(w.hold_ms, 450);
    assert!(w.exits.iter().all(|exit| exit.ms.is_none()));
}

#[test]
fn what_the_lists_leave_out_says_why() {
    let mut twice = factory(KeyPlatform::Macos);
    twice.end_keys.push(crate::end_keys::EndKey {
        id: "again".to_string(),
        shortcut: "ctrl+space".to_string(),
        ..Default::default()
    });
    let mut overlap = factory(KeyPlatform::Macos);
    overlap.end_keys[0].shortcut = "ctrl_left+space".to_string();
    let mut unreadable = factory(KeyPlatform::Macos);
    unreadable.hold_keys[0].shortcut = "ctrl+banana".to_string();
    for (values, reason) in [
        (twice, "end-key-shortcut-twice:ctrl+space"),
        (overlap, "keys-overlap:ctrl+space:ctrl_left+space"),
        (unreadable, "hold-key-unreadable:ctrl+banana"),
    ] {
        let made = passing(&values, super::on_macos(), reason);
        let reasons: Vec<String> = made.left_out.iter().map(ToString::to_string).collect();
        assert_eq!(reasons, vec![reason.to_string()]);
    }
}

#[test]
fn an_instruction_key_on_an_end_s_combination_is_no_problem() {
    // The start and hold shortcut's press is the instruction then, as the
    // coordinator takes it (`start_keys::roles_for`).
    let mut values = factory(KeyPlatform::Macos);
    values.instruction_keys[0].shortcut = "ctrl+space".to_string();
    let w = passing(&values, super::on_macos(), "instruction on the end").workflow;
    let (steps, _) = walk(
        &w,
        &[
            Ev::Press("ctrl+space"),
            Ev::Release("ctrl+space"),
            Ev::Press("ctrl+space"),
        ],
    );
    assert_eq!(
        steps,
        vec![
            Action::StopRecording,
            Action::Recognize,
            Action::StartInstruction
        ]
    );
}

#[test]
fn an_entry_without_keys_registers_nothing_and_is_no_problem() {
    let mut values = factory(KeyPlatform::Macos);
    values.end_keys.push(crate::end_keys::EndKey {
        id: "empty".to_string(),
        ..Default::default()
    });
    values.end_keys.push(crate::end_keys::EndKey {
        id: "empty_too".to_string(),
        ..Default::default()
    });
    let made = passing(&values, super::on_macos(), "empty entries");
    assert_eq!(made.left_out, vec![]);
}

#[test]
fn the_defaults_and_each_profile_have_a_workflow() {
    let mut settings = crate::settings::get_default_settings_for(&SystemFacts {
        platform: Some(KeyPlatform::Macos),
        ..SystemFacts::default()
    });
    crate::profiles::ensure_profiles(&mut settings);
    let work =
        crate::profiles::profile_for_test(&settings, "profile_1795300000001", "Work", |values| {
            values.post_process_mode = PostProcessMode::Never;
        });
    settings.profiles.push(work);
    let workflows = for_settings(&settings, KeyPlatform::Macos);
    let defaults = workflows.defaults.workflow;
    assert!(!workflows.profiles.is_empty());
    let (id, work) = workflows.profiles.last().unwrap();
    assert_eq!(id, "profile_1795300000001");
    assert_ne!(&work.workflow, &defaults);
}

#[test]
fn a_combination_twice_in_a_list_is_left_to_the_first_as_today() {
    // Second review 3: a profile's own end ⇧↩, which the defaults got
    // later too, stands twice in the profile's list; today the one
    // registered first takes the press. The same for every list.
    for platform in [KeyPlatform::Macos, KeyPlatform::Windows] {
        let mut values = factory(platform);
        let twice = |id: &str, shortcut: &str| crate::end_keys::EndKey {
            id: id.to_string(),
            shortcut: shortcut.to_string(),
            ..crate::end_keys::EndKey::default()
        };
        values.end_keys.push(twice("own", "shift+return"));
        values.end_keys.push(twice("later", "shift+return"));
        values.hold_keys.push(twice("hold_a", "ctrl+f9"));
        values.hold_keys.push(twice("hold_b", "ctrl+f9"));
        values.instruction_keys.push(twice("ins_a", "ctrl+f10"));
        values.instruction_keys.push(twice("ins_b", "ctrl+f10"));
        values.start_keys.push(crate::start_keys::StartKey {
            id: "again".to_string(),
            shortcut: values.start_keys[0].shortcut.clone(),
        });
        values.end_keys.push(twice("unreadable", "ctrl+banana"));
        let made = passing(
            &values,
            CheckContext::new(platform, KeyboardImplementation::HandyKeys),
            "twice",
        );
        let reasons: Vec<String> = made.left_out.iter().map(ToString::to_string).collect();
        assert_eq!(
            reasons,
            [
                "start-key-shortcut-twice:ctrl+space",
                "hold-key-shortcut-twice:ctrl+f9",
                "end-key-shortcut-twice:shift+return",
                "end-key-unreadable:ctrl+banana",
                "instruction-key-shortcut-twice:ctrl+f10",
            ],
            "{platform:?}"
        );
        // The first ⇧↩ ends with its values.
        let (steps, circle) = walk(
            &made.workflow,
            &[
                Ev::Press("ctrl+space"),
                Ev::Release("ctrl+space"),
                Ev::Press("shift+return"),
            ],
        );
        assert_eq!(circle, REST, "{platform:?}");
        assert!(steps.contains(&Action::Insert));
    }
}
