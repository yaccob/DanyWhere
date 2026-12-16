//! A new installation's workflow (user, 2026-12-16): one combination,
//! pressed twice it post-processes, held it inserts at once; an
//! instruction shortcut during the recording post-processes with the
//! instruction; every other end of before is free.

use super::*;
use crate::dictation_snapshot::{build, DictationSnapshot, SnapshotInputs};
use crate::settings::{get_default_settings_for, SystemFacts};
use crate::start_keys::{hold_binding_id, remote_toggle, roles_for, start_binding_id};

const SYSTEMS: [KeyPlatform; 3] = [KeyPlatform::Macos, KeyPlatform::Windows, KeyPlatform::Linux];

fn new_installation(platform: KeyPlatform) -> AppSettings {
    get_default_settings_for(&SystemFacts {
        platform: Some(platform),
        ..SystemFacts::default()
    })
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
        // Remote control (Wayland's desktop shortcut) ends as a press.
        let values = ProfileValues::from_settings(&settings);
        let (binding, end) = remote_toggle(&values, false).expect("a start shortcut");
        assert!(
            snapshot(&settings, end, &binding).post_process,
            "{platform:?}: remote control"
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
            assert!(roles.hold.is_some() && roles.instruction.is_some(), "{roles:?}");
            assert_eq!(roles.end, None);
        }
    }
}

#[test]
fn the_text_keeps_the_space_after_it_as_today() {
    for platform in SYSTEMS {
        let settings = new_installation(platform);
        let space = if platform == KeyPlatform::Macos { " " } else { "" };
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
