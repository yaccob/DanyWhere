use super::*;
use crate::settings::{get_default_settings_for, SystemFacts};

const SYSTEMS: [KeyPlatform; 3] = [KeyPlatform::Macos, KeyPlatform::Windows, KeyPlatform::Linux];

/// The combination the tests choose in the exercise, free on every system.
const CHOSEN: &str = "ctrl+alt+k";

/// A new installation's settings on `platform`.
fn factory_on(platform: KeyPlatform) -> AppSettings {
    get_default_settings_for(&SystemFacts {
        platform: Some(platform),
        ..SystemFacts::default()
    })
}

/// The settings of an installation from before 2026-12-16 on `platform`
/// that never changed its keys: the end and hold shortcuts of variant b.
fn variant_b_on(platform: KeyPlatform) -> AppSettings {
    let mut settings = factory_on(platform);
    settings.end_keys = crate::end_keys::variant_b_end_keys_on(
        platform,
        &crate::end_keys::FactoryEndNames::default(),
    );
    settings.hold_keys = variant_b_hold_keys_on(platform);
    settings
}

/// The start, hold, end and instruction shortcuts of `settings` as (id,
/// combination), list by list.
fn lists(settings: &AppSettings) -> [Vec<(String, String)>; 4] {
    let ends = |list: &[EndKey]| {
        list.iter()
            .map(|key| (key.id.clone(), key.shortcut.clone()))
            .collect()
    };
    [
        settings
            .start_keys
            .iter()
            .map(|key| (key.id.clone(), key.shortcut.clone()))
            .collect(),
        ends(&settings.hold_keys),
        ends(&settings.end_keys),
        ends(&settings.instruction_keys),
    ]
}

/// `list` with `from`'s combination replaced by `to`.
fn replaced(list: &[(String, String)], from: &str, to: &str) -> Vec<(String, String)> {
    list.iter()
        .map(|(id, shortcut)| {
            let shortcut = if shortcut == from { to } else { shortcut };
            (id.clone(), shortcut.to_string())
        })
        .collect()
}

/// Factory settings, and those of variant b, another shortcut chosen: the
/// start shortcut, the hold shortcut on its keys and the end shortcut on
/// its keys hold the new one; every other entry stays.
#[test]
fn the_factory_end_on_the_start_keys_takes_the_chosen_keys_on_every_system() {
    let both = SYSTEMS.into_iter().flat_map(|platform| {
        [
            (platform, factory_on(platform)),
            (platform, variant_b_on(platform)),
        ]
    });
    for (platform, mut settings) in both {
        let [starts, holds, ends, instructions] = lists(&settings);
        let (old, _) = factory_combinations_on(platform);

        assert_eq!(
            practice_change(&mut settings, CHOSEN, platform),
            Ok(()),
            "{platform:?}"
        );

        let [new_starts, new_holds, new_ends, new_instructions] = lists(&settings);
        assert_eq!(new_starts, replaced(&starts, old, CHOSEN), "{platform:?}");
        assert_eq!(new_holds, replaced(&holds, old, CHOSEN), "{platform:?}");
        assert_eq!(new_ends, replaced(&ends, old, CHOSEN), "{platform:?}");
        assert_ne!(new_ends, ends, "{platform:?}: an end took the keys");
        assert_eq!(new_instructions, instructions, "{platform:?}");
    }
}

/// A combination another end, instruction, hold or app shortcut has is
/// refused with the conflict the settings name, and nothing changes.
#[test]
fn keys_another_shortcut_has_are_refused_and_nothing_changes() {
    let mac = KeyPlatform::Macos;
    let windows = KeyPlatform::Windows;
    let linux = KeyPlatform::Linux;
    let some_binding = |settings: &AppSettings| {
        let mut ids: Vec<&String> = settings
            .bindings
            .iter()
            .filter(|(_, binding)| !binding.current_binding.trim().is_empty())
            .map(|(id, _)| id)
            .collect();
        ids.sort();
        let id = ids[0].clone();
        (settings.bindings[&id].current_binding.clone(), id)
    };
    let mac_binding = some_binding(&factory_on(mac));
    let cases: Vec<(KeyPlatform, String, String)> = vec![
        // Another end shortcut's.
        (mac, "return".into(), "conflict:end_key:direct_enter".into()),
        (
            windows,
            "ctrl+shift+space".into(),
            "conflict:hold_key:hold_no_space".into(),
        ),
        // An instruction shortcut's.
        (
            mac,
            "tab".into(),
            format!(
                "conflict:instruction_key:{}",
                crate::instruction_keys::FACTORY_ID
            ),
        ),
        (
            windows,
            "tab".into(),
            format!(
                "conflict:instruction_key:{}",
                crate::instruction_keys::FACTORY_ID
            ),
        ),
        // The second hold shortcut's, which Linux' instruction shortcut shares.
        (
            linux,
            "ctrl+alt+shift+space".into(),
            "conflict:hold_key:hold_no_space".into(),
        ),
        // An app shortcut's.
        (mac, mac_binding.0, format!("conflict:{}", mac_binding.1)),
    ];
    for (platform, keys, conflict) in cases {
        let mut settings = variant_b_on(platform);
        let before = lists(&settings);
        assert_eq!(
            practice_change(&mut settings, &keys, platform),
            Err(conflict),
            "{platform:?} {keys}"
        );
        assert_eq!(lists(&settings), before, "{platform:?} {keys}");
    }
}

/// Keys that overlap another end shortcut's only partly (one side of a
/// modifier) are refused as well.
#[test]
fn keys_that_overlap_another_end_are_refused_too() {
    let mac = KeyPlatform::Macos;
    let mut settings = variant_b_on(mac);
    let before = lists(&settings);
    assert_eq!(
        practice_change(&mut settings, "shift_left+return", mac),
        Err("conflict:end_key:direct_shift_enter".to_string())
    );
    assert_eq!(lists(&settings), before);
}

/// Changed twice, or back to the first keys: the lists are as if only the
/// last choice had been made.
#[test]
fn only_the_last_choice_counts() {
    for platform in SYSTEMS {
        let (factory, _) = factory_combinations_on(platform);

        let mut once = factory_on(platform);
        practice_change(&mut once, "ctrl+alt+j", platform).unwrap();
        let mut twice = factory_on(platform);
        practice_change(&mut twice, CHOSEN, platform).unwrap();
        practice_change(&mut twice, "ctrl+alt+j", platform).unwrap();
        assert_eq!(lists(&twice), lists(&once), "{platform:?}");

        let mut back = factory_on(platform);
        practice_change(&mut back, CHOSEN, platform).unwrap();
        practice_change(&mut back, factory, platform).unwrap();
        assert_eq!(lists(&back), lists(&factory_on(platform)), "{platform:?}");
    }
}

/// A person whose end shortcuts never had the start shortcut's keys: the
/// start and hold shortcuts change, the end shortcuts stay.
#[test]
fn ends_on_other_keys_stay() {
    for platform in SYSTEMS {
        let mut settings = factory_on(platform);
        let (old, _) = factory_combinations_on(platform);
        for end in settings.end_keys.iter_mut() {
            if identical_press(&end.shortcut, old) {
                end.shortcut = "f9".to_string();
            }
        }
        let [starts, holds, ends, _] = lists(&settings);

        assert_eq!(
            practice_change(&mut settings, CHOSEN, platform),
            Ok(()),
            "{platform:?}"
        );

        let [new_starts, new_holds, new_ends, _] = lists(&settings);
        assert_eq!(new_starts, replaced(&starts, old, CHOSEN), "{platform:?}");
        assert_eq!(new_holds, replaced(&holds, old, CHOSEN), "{platform:?}");
        assert_eq!(new_ends, ends, "{platform:?}");
    }
}

/// The practised keys are the first start shortcut's, else the first hold
/// shortcut's; without either nothing changes.
#[test]
fn without_a_start_shortcut_the_first_hold_shortcut_is_practised() {
    let mac = KeyPlatform::Macos;
    let mut settings = factory_on(mac);
    settings.start_keys.clear();
    assert_eq!(
        practised(&ProfileValues::from_settings(&settings)),
        Some("ctrl+space")
    );
    let [_, holds, ends, _] = lists(&settings);
    practice_change(&mut settings, CHOSEN, mac).unwrap();
    let [starts, new_holds, new_ends, _] = lists(&settings);
    assert!(starts.is_empty());
    assert_eq!(new_holds, replaced(&holds, "ctrl+space", CHOSEN));
    assert_eq!(new_ends, replaced(&ends, "ctrl+space", CHOSEN));

    settings.hold_keys.clear();
    let before = lists(&settings);
    assert_eq!(practised(&ProfileValues::from_settings(&settings)), None);
    assert_eq!(practice_change(&mut settings, CHOSEN, mac), Ok(()));
    assert_eq!(lists(&settings), before);
}

/// The system as the onboarding's tests set it: the keys another program
/// has.
struct Taken(&'static [&'static str]);

impl crate::key_choice::KeysTaken for Taken {
    fn taken_elsewhere(&self, combination: &str) -> bool {
        self.0.contains(&combination)
    }
}

/// Keys chosen in the onboarding that can't work here are refused with the
/// reason the field names, and the keys set before stay; keys that work
/// change the lists as before.
#[test]
fn keys_that_can_t_work_here_are_refused_and_the_old_ones_stay() {
    use KeyPlatform::{Linux, Macos, Windows};
    let tauri = crate::settings::KeyboardImplementation::Tauri;
    for (platform, tauri_listens, keys, taken, refusal) in [
        (
            Windows,
            false,
            "ctrl+fn+k",
            &[][..],
            "key-choice:fn_not_reported",
        ),
        (Windows, false, "f8", &[], "key-choice:needs_modifier_here"),
        (
            Linux,
            true,
            "f8",
            &[],
            "key-choice:needs_modifier_on_system_shortcuts",
        ),
        (
            Macos,
            true,
            "f8",
            &[],
            "key-choice:needs_modifier_on_system_shortcuts",
        ),
        (Linux, true, CHOSEN, &[CHOSEN], "key-choice:taken_elsewhere"),
        (Macos, true, CHOSEN, &[CHOSEN], "key-choice:taken_elsewhere"),
    ] {
        let mut settings = factory_on(platform);
        if tauri_listens {
            settings.keyboard_implementation = tauri;
        }
        let before = lists(&settings);
        assert_eq!(
            practice_choice(&mut settings, keys, platform, &Taken(taken)),
            Err(refusal.to_string()),
            "{platform:?} {keys}"
        );
        assert_eq!(lists(&settings), before, "{platform:?} {keys}");
    }
    for platform in SYSTEMS {
        let mut settings = factory_on(platform);
        assert_eq!(
            practice_choice(&mut settings, CHOSEN, platform, &Taken(&[])),
            Ok(()),
            "{platform:?}"
        );
        let [starts, _, _, _] = lists(&settings);
        assert_eq!(starts[0].1, CHOSEN, "{platform:?}");
    }
    // With DanyWhere's own reading of the keyboard on macOS, a key without
    // a modifier is taken, and no program is asked.
    let mut mac = factory_on(Macos);
    assert_eq!(
        practice_choice(&mut mac, "f8", Macos, &Taken(&["f8"])),
        Ok(())
    );
}

/// The same with a new installation's lists (one end, one hold shortcut on
/// the start combination; Linux a second on the instruction's): an
/// instruction, Linux' second hold and an app shortcut still refuse their
/// keys, and keys an end of before had are free now and taken.
#[test]
fn a_new_installation_refuses_what_its_own_shortcuts_have() {
    let mac = KeyPlatform::Macos;
    let windows = KeyPlatform::Windows;
    let linux = KeyPlatform::Linux;
    let instruction = format!(
        "conflict:instruction_key:{}",
        crate::instruction_keys::FACTORY_ID
    );
    let app_binding = |settings: &AppSettings| {
        let mut ids: Vec<&String> = settings
            .bindings
            .iter()
            .filter(|(_, binding)| !binding.current_binding.trim().is_empty())
            .map(|(id, _)| id)
            .collect();
        ids.sort();
        let id = ids[0].clone();
        (settings.bindings[&id].current_binding.clone(), id)
    };
    let mut cases: Vec<(KeyPlatform, String, String)> = vec![
        (mac, "tab".into(), instruction.clone()),
        (windows, "tab".into(), instruction),
        (
            linux,
            "ctrl+alt+shift+space".into(),
            "conflict:hold_key:hold_no_space".into(),
        ),
    ];
    for platform in SYSTEMS {
        let (keys, id) = app_binding(&factory_on(platform));
        cases.push((platform, keys, format!("conflict:{id}")));
    }
    for (platform, keys, conflict) in cases {
        let mut settings = factory_on(platform);
        let before = lists(&settings);
        assert_eq!(
            practice_change(&mut settings, &keys, platform),
            Err(conflict),
            "{platform:?} {keys}"
        );
        assert_eq!(lists(&settings), before, "{platform:?} {keys}");
    }
    // ↩ and ⌃⇧Space were ends and a hold shortcut of before.
    for (platform, keys) in [(mac, "return"), (windows, "ctrl+shift+space")] {
        let mut settings = factory_on(platform);
        assert_eq!(
            practice_change(&mut settings, keys, platform),
            Ok(()),
            "{platform:?} {keys}"
        );
        let [starts, holds, ends, _] = lists(&settings);
        for list in [starts, holds, ends] {
            assert_eq!(list[0].1, keys, "{platform:?}");
        }
    }
}

/// The system as asked before the settings' lock: every question noted.
struct Asked(std::cell::RefCell<Vec<String>>, &'static [&'static str]);

impl crate::key_choice::KeysTaken for Asked {
    fn taken_elsewhere(&self, combination: &str) -> bool {
        self.0.borrow_mut().push(combination.to_string());
        self.1.contains(&combination)
    }
}

/// The practised keys are asked of the system before the lock only where
/// the rule asks it: keys a rule turns down, the space bar alone, are never
/// registered for a moment; keys another program has are refused through
/// that answer under the lock.
#[test]
fn the_system_is_asked_before_the_lock_only_where_the_rule_asks_it() {
    use KeyPlatform::{Linux, Windows};
    let tauri = crate::settings::KeyboardImplementation::Tauri;
    for (platform, keys, asked) in [
        (Linux, "space", false),
        (Linux, " space ", false),
        (Windows, CHOSEN, false),
        (Linux, CHOSEN, true),
    ] {
        let mut settings = factory_on(platform);
        settings.keyboard_implementation = tauri;
        let system = Asked(Default::default(), &[CHOSEN]);
        let answer = practice_keys_asked(&settings, keys, platform, &system);
        let questions = system.0.borrow().clone();
        assert_eq!(questions.len(), usize::from(asked), "{platform:?} {keys:?}");
        let chosen = practice_choice(&mut settings, keys, platform, &answer);
        if asked {
            assert_eq!(chosen, Err("key-choice:taken_elsewhere".to_string()));
        }
    }
    // Without a start or hold shortcut there is nothing to practise, and
    // nobody is asked.
    let mut settings = factory_on(Linux);
    settings.keyboard_implementation = tauri;
    settings.start_keys.clear();
    settings.hold_keys.clear();
    let system = Asked(Default::default(), &[]);
    let _ = practice_keys_asked(&settings, CHOSEN, Linux, &system);
    assert!(system.0.borrow().is_empty());
}

/// The workflow the defaults run, with where it comes from.
fn defaults_running(
    settings: &AppSettings,
) -> (crate::workflow::Workflow, crate::workflow::stored::Source) {
    let values = crate::workflow::stored::followed(
        settings,
        settings.default_values.clone().expect("defaults"),
    );
    let (made, source) = crate::workflow::stored::runs(
        &values,
        settings.hold_threshold_ms,
        crate::settings::system_platform(),
        settings.keyboard_implementation,
    );
    let workflow = match source {
        crate::workflow::stored::Source::Stored => {
            match crate::workflow::Stored::read(values.workflow.as_ref().unwrap()) {
                crate::workflow::Stored::Known(workflow) => workflow,
                other => panic!("{other:?}"),
            }
        }
        crate::workflow::stored::Source::Lists => made.workflow,
    };
    (workflow, source)
}

/// The keys of the exits of `workflow` that leave rest on a press.
fn pressed_at_rest(workflow: &crate::workflow::Workflow) -> Vec<String> {
    let mut keys: Vec<String> = workflow
        .exits
        .iter()
        .filter(|exit| exit.from == crate::workflow::REST && exit.on == crate::workflow::On::Press)
        .filter_map(|exit| exit.keys.clone())
        .collect();
    keys.sort();
    keys.dedup();
    keys
}

/// A workflow a person changed (here a template, with ⌃⇧I besides) runs on
/// after the onboarding changed the practised keys, with the chosen keys
/// in place of the old ones in every exit, and ⌃⇧I still there.
#[test]
fn a_changed_workflow_follows_the_practised_keys() {
    use crate::workflow::templates::{Template, INSTRUCTION_FROM_REST};
    let platform = crate::settings::system_platform();
    let (first, _) = factory_combinations_on(platform);
    let file = crate::settings::testing::MemoryFile::holding(serde_json::json!({}));
    crate::settings::update(&file, |settings| {
        crate::workflow::stored::apply_template(
            settings,
            crate::profiles::DEFAULT_PROFILE_ID,
            Template::OneKeyAsSpoken,
            platform,
        )
        .map(|_| ())
        .map_err(|refused| refused.code)
    })
    .unwrap();
    let (_, before) = crate::settings::update(&file, |_| Ok(())).unwrap();
    let (workflow, source) = defaults_running(&before);
    assert_eq!(source, crate::workflow::stored::Source::Stored);
    assert!(pressed_at_rest(&workflow).contains(&first.to_string()));

    let (_, after) = crate::settings::update(&file, |settings| {
        practice_change(settings, CHOSEN, platform)
    })
    .unwrap();
    let (workflow, source) = defaults_running(&after);
    assert_eq!(
        source,
        crate::workflow::stored::Source::Stored,
        "the template still runs"
    );
    let at_rest = pressed_at_rest(&workflow);
    assert!(at_rest.contains(&CHOSEN.to_string()), "{at_rest:?}");
    assert!(
        at_rest.contains(&INSTRUCTION_FROM_REST.to_string()),
        "{at_rest:?}"
    );
    assert!(
        workflow
            .exits
            .iter()
            .all(|exit| exit.keys.as_deref() != Some(first)),
        "no exit keeps {first}"
    );
    assert_eq!(
        practised(&crate::profiles::ProfileValues::from_settings(&after)),
        Some(CHOSEN)
    );
}

/// Keys an exit of the changed workflow has besides (⌃⇧I of a template)
/// are refused as the page refuses them, and nothing changes.
#[test]
fn keys_the_changed_workflow_has_besides_are_refused() {
    use crate::workflow::templates::{Template, INSTRUCTION_FROM_REST};
    let platform = crate::settings::system_platform();
    let file = crate::settings::testing::MemoryFile::holding(serde_json::json!({}));
    crate::settings::update(&file, |settings| {
        crate::workflow::stored::apply_template(
            settings,
            crate::profiles::DEFAULT_PROFILE_ID,
            Template::SeparateKeys,
            platform,
        )
        .map(|_| ())
        .map_err(|refused| refused.code)
    })
    .unwrap();
    let (before, _) = crate::settings::update(&file, |_| Ok(())).unwrap();
    let refused = crate::settings::update(&file, |settings| {
        practice_change(settings, INSTRUCTION_FROM_REST, platform)
    });
    assert!(refused.is_err(), "{refused:?}");
    let (now, _) = crate::settings::update(&file, |_| Ok(())).unwrap();
    assert_eq!(
        serde_json::to_value(&now).unwrap(),
        serde_json::to_value(&before).unwrap()
    );
}
