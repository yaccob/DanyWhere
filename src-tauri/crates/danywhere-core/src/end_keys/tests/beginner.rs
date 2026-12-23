//! A new installation's workflow (user, 2026-12-16): one combination,
//! pressed twice it post-processes, held it inserts at once; an
//! instruction shortcut during the recording post-processes with the
//! instruction; every other end of before is free.

use super::*;
use crate::dictation_snapshot::{build, DictationSnapshot, SnapshotInputs};
use crate::settings::{get_default_settings_for, SystemFacts};
use crate::start_keys::{hold_binding_id, remote_toggle, roles_for, start_binding_id};

const SYSTEMS: [KeyPlatform; 3] = [KeyPlatform::Macos, KeyPlatform::Windows, KeyPlatform::Linux];

/// A new installation on `platform` once its first setup is finished.
fn new_installation(platform: KeyPlatform) -> AppSettings {
    AppSettings {
        onboarding_completed: true,
        ..get_default_settings_for(&SystemFacts {
            platform: Some(platform),
            ..SystemFacts::default()
        })
    }
}

/// The one combination a new installation dictates with.
fn combination(platform: KeyPlatform) -> &'static str {
    match platform {
        KeyPlatform::Linux => "ctrl+alt+space",
        KeyPlatform::Macos | KeyPlatform::Windows => "ctrl+space",
    }
}

fn snapshot(settings: &AppSettings, end: EndChoice, binding_id: &str) -> DictationSnapshot {
    build(SnapshotInputs {
        stored: settings,
        own_profile: None,
        end: &end,
        binding_id,
        transcribed_with_end_values: false,
        streaming: false,
        session: 1,
        recording_began_ms: 0,
        cancel_generation: 0,
        collected: &crate::context_collection::NoCollection,
    })
}

/// How a recording of the one combination ends: pressed again (the end
/// shortcut with its combination), or held and let go (its hold shortcut),
/// with the binding ids the recording runs under.
fn press_and_hold(settings: &AppSettings, platform: KeyPlatform) -> [(EndChoice, String); 2] {
    let values = ProfileValues::from_settings(settings);
    let roles = roles_for(&values, combination(platform), true);
    let start = roles.start.expect("a start shortcut");
    let end = roles.end.expect("an end shortcut");
    let hold = roles.hold.expect("a hold shortcut");
    [
        (EndChoice::Key(end), start_binding_id(&start)),
        (EndChoice::Held(hold.clone()), hold_binding_id(&hold)),
    ]
}

#[test]
fn a_new_installation_presses_and_holds_one_combination() {
    for platform in SYSTEMS {
        let settings = new_installation(platform);
        let keys = combination(platform);
        let shortcuts = |list: &[EndKey]| -> Vec<String> {
            list.iter().map(|key| key.shortcut.clone()).collect()
        };
        assert_eq!(
            settings
                .start_keys
                .iter()
                .map(|key| key.shortcut.as_str())
                .collect::<Vec<_>>(),
            [keys],
            "{platform:?}"
        );
        // One end, on the start combination: every other end of before is
        // free.
        assert_eq!(shortcuts(&settings.end_keys), [keys], "{platform:?}");
        // Holding the same combination; on Linux the instruction's
        // combination is a hold shortcut too, since nothing else is
        // registered there during a recording (`instruction_keys::taken`).
        let holds = match platform {
            KeyPlatform::Linux => vec![keys.to_string(), "ctrl+alt+shift+space".to_string()],
            _ => vec![keys.to_string()],
        };
        assert_eq!(shortcuts(&settings.hold_keys), holds, "{platform:?}");
        assert_eq!(
            settings.instruction_keys,
            crate::instruction_keys::factory_instruction_keys_on(platform),
            "{platform:?}"
        );
    }
}

#[test]
fn pressed_twice_it_post_processes_held_it_inserts_at_once() {
    for platform in SYSTEMS {
        let settings = new_installation(platform);
        assert_eq!(
            settings.post_process_mode,
            crate::settings::PostProcessMode::WithInstructionKey
        );
        let [(pressed, start), (held, hold)] = press_and_hold(&settings, platform);
        assert!(
            snapshot(&settings, pressed, &start).post_process,
            "{platform:?}: pressed"
        );
        assert!(
            !snapshot(&settings, held, &hold).post_process,
            "{platform:?}: held"
        );
        // Remote control: a command can't be held, so
        // `--toggle-transcription` ends as letting go of the hold does, and
        // `--toggle-post-process` post-processes (user, 2026-12-16).
        let values = ProfileValues::from_settings(&settings);
        let (binding, end) = remote_toggle(&values, false).expect("a start shortcut");
        assert!(
            !snapshot(&settings, end, &binding).post_process,
            "{platform:?}: --toggle-transcription"
        );
        let (binding, end) = remote_toggle(&values, true).expect("a start shortcut");
        assert!(
            snapshot(&settings, end, &binding).post_process,
            "{platform:?}: --toggle-post-process"
        );
    }
}

#[test]
fn an_instruction_post_processes_pressed_and_held() {
    for platform in SYSTEMS {
        let settings = new_installation(platform);
        for (end, binding) in press_and_hold(&settings, platform) {
            let after = snapshot(&settings, end.clone().with_instruction_key(), &binding);
            assert!(after.post_process, "{platform:?}: {end:?}");
        }
        let instruction = &settings.instruction_keys[0];
        let held = snapshot(
            &settings,
            EndChoice::Instruction(instruction.id.clone()),
            &start_binding_id(crate::start_keys::FACTORY_START_ID),
        );
        assert!(held.post_process, "{platform:?}: instruction held");
        // Where nothing is registered during a recording, the instruction's
        // combination reaches DanyWhere as a hold shortcut's.
        if platform == KeyPlatform::Linux {
            let values = ProfileValues::from_settings(&settings);
            let roles = roles_for(&values, &instruction.shortcut, true);
            assert!(
                roles.hold.is_some() && roles.instruction.is_some(),
                "{roles:?}"
            );
            assert_eq!(roles.end, None);
        }
    }
}

#[test]
fn the_text_keeps_the_space_after_it_as_today() {
    for platform in SYSTEMS {
        let settings = new_installation(platform);
        let space = if platform == KeyPlatform::Macos {
            " "
        } else {
            ""
        };
        for (end, binding) in press_and_hold(&settings, platform) {
            let made = snapshot(&settings, end.clone(), &binding);
            assert_eq!(made.end.append_text, space, "{platform:?}: {end:?}");
        }
    }
}

#[test]
fn no_other_end_of_before_is_taken() {
    let mac = new_installation(KeyPlatform::Macos);
    let values = ProfileValues::from_settings(&mac);
    for keys in [
        "ctrl+shift+space",
        "option+return",
        "option+shift+return",
        "return",
        "shift+return",
    ] {
        assert_eq!(
            roles_for(&values, keys, true),
            crate::start_keys::Roles::default(),
            "{keys}"
        );
    }
    let windows = ProfileValues::from_settings(&new_installation(KeyPlatform::Windows));
    assert_eq!(
        roles_for(&windows, "ctrl+shift+space", true),
        crate::start_keys::Roles::default()
    );
}

/// Without post-processing set up, a pressed dictation goes in as dictated:
/// the first one says so, the others don't ask anybody; an instruction
/// still asks, and says it.
#[test]
fn without_a_setup_pressing_says_it_once_and_an_instruction_always() {
    for platform in SYSTEMS {
        let mut settings = new_installation(platform);
        let [(pressed, start), (held, hold)] = press_and_hold(&settings, platform);
        assert!(snapshot(&settings, pressed.clone(), &start).post_process);
        settings.not_set_up_told = true;
        assert!(
            !snapshot(&settings, pressed.clone(), &start).post_process,
            "{platform:?}: pressed after the notice"
        );
        assert!(!snapshot(&settings, held.clone(), &hold).post_process);
        for (end, binding) in [(pressed.clone(), &start), (held, &hold)] {
            let with_instruction = snapshot(&settings, end.clone().with_instruction_key(), binding);
            assert!(with_instruction.post_process, "{platform:?}: {end:?}");
            // An instruction spoken after the cut, too.
            let spoken = snapshot(&settings, end.clone(), binding).with_spoken_instruction(false);
            assert!(spoken.post_process, "{platform:?}: {end:?} spoken");
        }
        // Set up, a press post-processes again.
        settings.post_process_setup.finished = true;
        settings.post_process_provider_id = "custom".to_string();
        settings
            .post_process_models
            .insert("custom".to_string(), "llama".to_string());
        assert_eq!(crate::post_process_setup::missing_reason(&settings), None);
        assert!(snapshot(&settings, pressed, &start).post_process);
    }
}

/// An installation from before on `platform` that never changed its keys,
/// as it stored them: the factory settings of then, with variant b's end
/// and hold shortcuts in the flat values, the defaults and a profile that
/// follows them, and without the field the simple workflow added.
fn stored_before(platform: KeyPlatform) -> serde_json::Value {
    let mut settings = new_installation(platform);
    settings.end_keys = variant_b_end_keys_on(platform, &FactoryEndNames::for_locale("en"));
    settings.hold_keys = crate::start_keys::variant_b_hold_keys_on(platform);
    let values = ProfileValues::from_settings(&settings);
    settings.default_values = Some(values.clone());
    settings.profiles = vec![crate::profiles::Profile::new(
        "profile_1795300000001",
        "Mail",
        values,
    )];
    let mut stored = serde_json::to_value(&settings).unwrap();
    stored.as_object_mut().unwrap().remove("not_set_up_told");
    stored
}

#[test]
fn an_installation_from_before_keeps_its_keys_and_what_they_do() {
    for platform in SYSTEMS {
        let stored = stored_before(platform);
        let facts = SystemFacts {
            platform: Some(platform),
            ..SystemFacts::default()
        };
        let mut settings = crate::settings::loaded_for(&facts, stored.clone());
        let lists = |values: &ProfileValues| {
            (
                values.start_keys.clone(),
                values.hold_keys.clone(),
                values.end_keys.clone(),
                values.instruction_keys.clone(),
            )
        };
        let before: AppSettings = serde_json::from_value(stored).unwrap();
        let kept = lists(&ProfileValues::from_settings(&before));
        assert_eq!(
            lists(&ProfileValues::from_settings(&settings)),
            kept,
            "{platform:?}: in use"
        );
        assert_eq!(
            lists(settings.default_values.as_ref().unwrap()),
            kept,
            "{platform:?}: the defaults"
        );
        assert_eq!(
            lists(&settings.profiles[0].values),
            kept,
            "{platform:?}: a profile"
        );
        assert!(!settings.not_set_up_told);
        // What they do: neither a press nor a release of the start
        // combination post-processes, without post-processing set up nor
        // after the notice was told, and nothing is told.
        for told in [false, true] {
            settings.not_set_up_told = told;
            for (end, binding) in press_and_hold(&settings, platform) {
                let made = snapshot(&settings, end.clone(), &binding);
                assert!(!made.post_process, "{platform:?}: {end:?}");
                assert_ne!(made.end.id, PRESS_ID, "{platform:?}");
            }
        }
    }
}

/// `settings` with post-processing set up through a provider of this
/// computer's.
fn set_up(mut settings: AppSettings) -> AppSettings {
    settings.post_process_setup.finished = true;
    settings.post_process_provider_id = "custom".to_string();
    settings
        .post_process_models
        .insert("custom".to_string(), "llama".to_string());
    assert_eq!(crate::post_process_setup::missing_reason(&settings), None);
    settings
}

/// Once a recording of the one combination counts as tapped, what shows
/// follows the end on that combination: the text and the pieces go to the
/// provider (review of the simple workflow, point 3).
#[test]
fn a_tapped_recording_shows_that_its_text_and_pieces_go() {
    use crate::dictation_start::plan_tapped;
    for platform in SYSTEMS {
        let settings = set_up(new_installation(platform));
        let values = ProfileValues::from_settings(&settings);
        let [(_, start), _] = press_and_hold(&settings, platform);
        let plan = plan_tapped(&settings, &values, &start);
        assert!(plan.post_process, "{platform:?}");
        assert!(plan.sends_collected, "{platform:?}");
        assert_eq!(
            plan.sends_context,
            platform == KeyPlatform::Macos,
            "{platform:?}"
        );
        // Without a setup, once told, it goes in as dictated: nothing goes.
        let mut quiet = new_installation(platform);
        quiet.not_set_up_told = true;
        let plan = plan_tapped(&quiet, &ProfileValues::from_settings(&quiet), &start);
        assert!(!plan.post_process && !plan.sends_collected, "{platform:?}");
    }
}

/// An installation from before: a tapped start combination ends without
/// post-processing there, so nothing changes on the overlay, and remote
/// control ends as it did.
#[test]
fn an_installation_from_before_taps_and_toggles_as_it_did() {
    for platform in SYSTEMS {
        let facts = SystemFacts {
            platform: Some(platform),
            ..SystemFacts::default()
        };
        let settings = set_up(crate::settings::loaded_for(&facts, stored_before(platform)));
        let values = ProfileValues::from_settings(&settings);
        let [(_, start), _] = press_and_hold(&settings, platform);
        let plan = crate::dictation_start::plan_tapped(&settings, &values, &start);
        assert!(!plan.post_process && !plan.sends_collected, "{platform:?}");
        let first = values.start_keys[0].id.clone();
        assert_eq!(
            remote_toggle(&values, false),
            Some((start_binding_id(&first), EndChoice::Start(first.clone()))),
            "{platform:?}"
        );
    }
}

/// Where a person changed the workflow, the overlay's expected end after a
/// tap, the start's plan, the tray's and the footer's lines and `text_goes`
/// read one source, the lists' expected end (`end_keys::expected_end`):
/// the tapped end's post-processing taken out on the page "Workflow", a
/// tapped recording shows what the tray says.
#[test]
fn a_tapped_recording_shows_what_the_tray_says_after_the_workflow_changed() {
    use crate::workflow::edit::Edit;
    use crate::workflow::{Action, On, REST};
    let platform = crate::settings::system_platform();
    // A provider whose address isn't this computer, so `text_goes` names it.
    let mut settings = set_up(new_installation(platform));
    for provider in settings.post_process_providers.iter_mut() {
        if provider.id == "custom" {
            provider.base_url = "https://llm.example.org/v1".to_string();
        }
    }
    let file =
        crate::settings::testing::MemoryFile::holding(serde_json::to_value(settings).unwrap());
    let (_, settings) = crate::settings::update(&file, |_| Ok(())).unwrap();
    let [(_, start), _] = press_and_hold(&settings, platform);

    // The exit of the second tap: rest, press, release, press.
    let combo = combination(platform);
    let workflow = crate::workflow::stored::runs(
        &ProfileValues::from_settings(&settings),
        settings.hold_threshold_ms,
        platform,
        settings.keyboard_implementation,
    )
    .0
    .workflow;
    let from = |circle: u32, on: On| {
        workflow
            .exits
            .iter()
            .find(|exit| {
                exit.from == circle && exit.on == on && exit.keys.as_deref() == Some(combo)
            })
            .unwrap_or_else(|| panic!("an exit of {combo} from {circle}"))
            .clone()
    };
    let pressed = from(REST, On::Press);
    let tapped = from(pressed.to, On::Release);
    let end = from(tapped.to, On::Press);
    let without_post_processing: Vec<_> = end
        .steps
        .iter()
        .filter(|step| {
            !matches!(
                step.action,
                Action::PostProcess | Action::PostProcessWithInstruction
            )
        })
        .cloned()
        .collect();
    crate::settings::update(&file, |settings| {
        crate::workflow::stored::edit_layer(
            settings,
            crate::profiles::DEFAULT_PROFILE_ID,
            &Edit::SetStepsOfEnd {
                exit: end.id.clone(),
                steps: without_post_processing,
            },
            platform,
        )
        .map(|_| ())
        .map_err(|refused| refused.code)
    })
    .unwrap();
    let (settings, _) = crate::settings::update(&file, |_| Ok(())).unwrap();
    let values = ProfileValues::from_settings(&settings);
    assert!(
        crate::workflow::stored::changed_that_runs(
            &crate::workflow::stored::followed(&settings, values.clone()),
            settings.hold_threshold_ms,
            platform,
            settings.keyboard_implementation,
        )
        .is_some(),
        "the changed workflow runs"
    );

    // What the tray, the footer and `text_goes` read.
    let expected = crate::end_keys::expected_end(&values, &start);
    let taken = crate::end_steps::ExitSteps::of_end(&expected, values.post_process_mode)
        .values_in(&values, &crate::workflow::Defaults::factory());
    let tray_post_processes =
        crate::dictation_snapshot::wants_post_processing(&values, false, expected.post_processes)
            && !crate::not_set_up_notice::stays_quiet(&settings, false, &expected.id);
    let tray_goes = crate::words_go::text_goes(
        &settings,
        &crate::words_go::ServerSide::default(),
        crate::words_go::Asked::Now {
            takes_vocabulary: false,
        },
    );

    let plan = crate::dictation_start::plan_tapped(&settings, &values, &start);
    assert_eq!(
        (plan.post_process, plan.sends_collected, plan.sends_context),
        (
            tray_post_processes,
            tray_post_processes && taken.collected_context,
            tray_post_processes && taken.earlier_dictations,
        ),
        "{plan:?}"
    );
    // The tray's and the footer's line: the text goes for post-processing,
    // and not "on request", only where the ordinary end post-processes.
    assert_eq!(
        plan.post_process,
        tray_goes.post_processing.is_some() && !tray_goes.post_processing_on_request,
        "{tray_goes:?}"
    );
}
