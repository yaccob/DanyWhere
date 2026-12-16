use super::*;
use crate::append_text::KeyPlatform;
use crate::profile_layers::Scope;
use crate::profiles::{profile_for_test, Profile};
use crate::settings::testing::MemoryFile;
use crate::settings::{get_default_settings, get_default_settings_for, SystemFacts};
use crate::surface::testing::SurfaceCall;
use serde_json::{json, Value};

const WORK: &str = "profile_1795300000001";
const HOME: &str = "profile_1795300000002";

/// The modifier of the general shortcuts on this system.
fn modifier() -> &'static str {
    match crate::settings::system_platform() {
        KeyPlatform::Macos => "ctrl",
        _ => "alt",
    }
}

fn keys(id: &str, keys: &str) -> ShortcutBinding {
    let mut binding = get_default_settings()
        .bindings
        .get(id)
        .cloned()
        .unwrap_or_else(|| ShortcutBinding {
            id: id.to_string(),
            name: id.to_string(),
            description: String::new(),
            default_binding: String::new(),
            current_binding: String::new(),
        });
    binding.current_binding = keys.to_string();
    binding
}

/// The settings as a build before the whole app's shortcuts stored them:
/// the defaults, two profiles "Work" and "Home", and every layer holding
/// the whole app's shortcuts, "Switch Word List" among them, as `layer`
/// changes them (`None`: the defaults).
fn old_store(change: impl Fn(Option<&str>, &mut HashMap<String, ShortcutBinding>)) -> Value {
    let mut settings = get_default_settings();
    profiles::ensure_profiles(&mut settings);
    settings
        .profiles
        .push(profile_for_test(&settings, WORK, "Work", |_| {}));
    settings
        .profiles
        .push(profile_for_test(&settings, HOME, "Home", |_| {}));
    let mut stored = serde_json::to_value(&settings).expect("serializes");
    let old_bindings = |layer: Option<&str>| {
        let mut bindings = settings.bindings.clone();
        bindings.remove(CYCLE_PROFILE_BINDING);
        bindings.insert(
            RETIRED_CYCLE_WORD_LIST.to_string(),
            ShortcutBinding {
                id: RETIRED_CYCLE_WORD_LIST.to_string(),
                name: "Switch Word List".to_string(),
                description: "Switches on the next additional word list.".to_string(),
                default_binding: format!("{}+shift+l", modifier()),
                current_binding: format!("{}+shift+l", modifier()),
            },
        );
        change(layer, &mut bindings);
        serde_json::to_value(bindings).expect("serializes")
    };
    stored["bindings"] = old_bindings(None);
    stored["default_values"]["bindings"] = old_bindings(None);
    for (index, id) in [WORK, HOME].into_iter().enumerate() {
        stored["profiles"][index]["values"]["bindings"] = old_bindings(Some(id));
    }
    stored
}

/// `stored` with profile `id` holding its shortcut `binding` as its own.
fn own(stored: &mut Value, id: &str, binding: &str) {
    let profile = stored["profiles"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|profile| profile["id"] == id)
        .unwrap();
    let held = &mut profile["own_entries"]["bindings"];
    if held.is_null() {
        *held = json!({ "own": [], "off": [] });
    }
    held["own"].as_array_mut().unwrap().push(json!(binding));
}

/// `stored` with profile `id` in use: the flat values hold its shortcuts.
fn in_use(stored: &mut Value, id: &str) {
    stored["active_profile_id"] = json!(id);
    let profile = stored["profiles"]
        .as_array()
        .unwrap()
        .iter()
        .find(|profile| profile["id"] == id)
        .unwrap()
        .clone();
    stored["bindings"] = profile["values"]["bindings"].clone();
    for list in ["start_keys", "hold_keys", "end_keys", "instruction_keys"] {
        stored[list] = profile["values"][list].clone();
    }
}

fn read(stored: Value) -> AppSettings {
    crate::settings::load(&MemoryFile::holding(stored))
}

fn profile<'a>(settings: &'a AppSettings, id: &str) -> &'a Profile {
    settings.profiles.iter().find(|p| p.id == id).unwrap()
}

fn current(settings: &AppSettings, id: &str) -> String {
    settings.bindings[id].current_binding.clone()
}

// ---- 1: kept for the whole app, once --------------------------------------

#[test]
fn the_whole_apps_shortcuts_are_kept_once_and_in_no_profile() {
    let settings = read(old_store(|_, _| {}));
    for id in APP_BINDINGS {
        assert!(
            settings.bindings.contains_key(id),
            "{id} in the flat values"
        );
        assert!(
            !profiles::default_values(&settings)
                .bindings
                .contains_key(id),
            "{id} in the defaults"
        );
        for profile in &settings.profiles {
            assert!(
                !profile.values.bindings.contains_key(id),
                "{id} in {}",
                profile.name
            );
        }
    }
    assert!(!settings.bindings.contains_key(RETIRED_CYCLE_WORD_LIST));
    // Cancel stays a profile's shortcut.
    assert!(profile(&settings, WORK)
        .values
        .bindings
        .contains_key("cancel"));
    assert!(profiles::default_values(&settings)
        .bindings
        .contains_key("cancel"));
}

#[test]
fn a_new_installation_keeps_them_for_the_whole_app_too() {
    let mut settings = get_default_settings();
    profiles::ensure_profiles(&mut settings);
    for id in APP_BINDINGS {
        assert!(settings.bindings.contains_key(id), "{id}");
        assert!(!profiles::default_values(&settings)
            .bindings
            .contains_key(id));
    }
    assert!(!ProfileValues::from_settings(&settings)
        .bindings
        .keys()
        .any(|id| is_app_binding(id)));
}

#[test]
fn a_profile_switch_by_hand_or_by_application_keeps_them() {
    let mut stored = old_store(|_, _| {});
    // Home dictates for Terminal.
    stored["profiles"][1]["apps"] = json!(["Terminal"]);
    stored["profile_auto_by_app"] = json!(true);
    let mut settings = read(stored);
    settings
        .bindings
        .get_mut(PASTE_LAST_BINDING)
        .unwrap()
        .current_binding = "f13".to_string();
    // The flat change stays where it is, and goes into no layer.
    crate::profile_layers::route_flat(&mut settings);
    assert!(!profiles::default_values(&settings)
        .bindings
        .contains_key(PASTE_LAST_BINDING));
    let before: Vec<_> = APP_BINDINGS
        .iter()
        .map(|id| settings.bindings[*id].clone())
        .collect();
    let app_keys_of = |settings: &AppSettings| -> Vec<ShortcutBinding> {
        APP_BINDINGS
            .iter()
            .map(|id| settings.bindings[*id].clone())
            .collect()
    };
    profiles::switch_to(&mut settings, WORK, false).expect("switched");
    assert_eq!(app_keys_of(&settings), before);
    assert_eq!(
        app_keys_of(&crate::app_profiles::settings_now(
            &settings,
            Some("Terminal")
        )),
        before
    );
    profiles::switch_to(&mut settings, DEFAULT_PROFILE_ID, false).expect("switched");
    assert_eq!(app_keys_of(&settings), before);
    assert_eq!(current(&settings, PASTE_LAST_BINDING), "f13");
}

#[test]
fn a_profile_or_the_defaults_cant_take_one_of_them() {
    let mut settings = read(old_store(|_, _| {}));
    let entry = serde_json::to_value(keys(PASTE_LAST_BINDING, "f13")).unwrap();
    for scope in [
        Scope::Defaults,
        Scope::Profile {
            id: WORK.to_string(),
        },
    ] {
        let result = crate::profile_layers::set_entry(
            &mut settings,
            &scope,
            "bindings",
            PASTE_LAST_BINDING,
            entry.clone(),
        );
        assert_eq!(
            result,
            Err(format!("app-key:{PASTE_LAST_BINDING}")),
            "{scope:?}"
        );
    }
    assert!(!profile(&settings, WORK)
        .values
        .bindings
        .contains_key(PASTE_LAST_BINDING));
}

// ---- 2: Switch Profile instead of Switch Word List ------------------------

#[test]
fn switch_profile_has_the_factory_combination_switch_word_list_had() {
    for platform in [KeyPlatform::Macos, KeyPlatform::Windows, KeyPlatform::Linux] {
        let settings = get_default_settings_for(&SystemFacts {
            platform: Some(platform),
            selection_on_request: Some(true),
            ..SystemFacts::default()
        });
        let modifier = if platform == KeyPlatform::Macos {
            "ctrl"
        } else {
            "alt"
        };
        let cycle = &settings.bindings[CYCLE_PROFILE_BINDING];
        assert_eq!(cycle.default_binding, format!("{modifier}+shift+l"));
        assert_eq!(cycle.current_binding, format!("{modifier}+shift+l"));
        assert!(!settings.bindings.contains_key(RETIRED_CYCLE_WORD_LIST));
        // The others keep theirs.
        for (id, keys) in [
            (PASTE_LAST_BINDING, format!("{modifier}+shift+v")),
            (crate::context_keys::COPY_LAST_BINDING, String::new()),
            (
                crate::app_profiles::TOGGLE_BINDING,
                format!("{modifier}+shift+a"),
            ),
            (
                crate::context_keys::ADD_BINDING,
                format!("{modifier}+shift+c"),
            ),
            (
                crate::context_keys::REMOVE_NEWEST_BINDING,
                format!("{modifier}+shift+backspace"),
            ),
            (crate::context_keys::REMOVE_ALL_BINDING, String::new()),
        ] {
            assert_eq!(settings.bindings[id].default_binding, keys, "{id}");
        }
    }
}

fn with_profiles(ids: &[&str]) -> AppSettings {
    let mut settings = get_default_settings();
    profiles::ensure_profiles(&mut settings);
    for id in ids {
        settings
            .profiles
            .push(profile_for_test(&settings, id, id, |_| {}));
    }
    settings
}

#[test]
fn the_next_profile_follows_the_settings_order_and_wraps_around() {
    let mut settings = with_profiles(&[WORK, HOME]);
    let mut seen = Vec::new();
    for _ in 0..4 {
        let next = next_profile(&settings).expect("a next one");
        seen.push(next.clone());
        settings.active_profile_id = next;
    }
    assert_eq!(seen, [WORK, HOME, DEFAULT_PROFILE_ID, WORK]);
    // An id that names nothing counts as the defaults.
    settings.active_profile_id = "gone".to_string();
    assert_eq!(next_profile(&settings).as_deref(), Some(WORK));
}

#[test]
fn with_one_profile_only_there_is_no_next_one() {
    assert_eq!(next_profile(&with_profiles(&[])), None);
}

#[test]
fn switch_profile_does_what_the_menu_bar_does_and_names_the_profile() {
    let settings = with_profiles(&[WORK, HOME]);
    let app = crate::fake_app::FakeApp::with(&settings);
    switch_to_next(&app);
    assert_eq!(app.settings().active_profile_id, WORK);
    assert!(app.surface.take().iter().any(
        |call| matches!(call, SurfaceCall::ProfileNotice(profile, _) if profile.name == WORK)
    ));
    // Also while the profile follows the application.
    let mut auto = app.settings();
    auto.profile_auto_by_app = true;
    auto.profiles[1].apps = vec!["Terminal".to_string()];
    let app = crate::fake_app::FakeApp::with(&auto);
    switch_to_next(&app);
    assert_eq!(app.settings().active_profile_id, HOME);
}

#[test]
fn switch_profile_is_refused_while_a_dictation_runs_as_in_the_menu_bar() {
    let settings = with_profiles(&[WORK]);
    let app = crate::fake_app::FakeApp::with(&settings);
    app.surface
        .set_phase(crate::tray_state::TrayIconState::Recording);
    switch_to_next(&app);
    assert_eq!(app.settings().active_profile_id, DEFAULT_PROFILE_ID);
    let mut tray = app.settings();
    assert!(profiles::switch_to(&mut tray, WORK, true).is_err());
}

#[test]
fn with_one_profile_only_the_overlay_says_so() {
    let app = crate::fake_app::FakeApp::with(&with_profiles(&[]));
    switch_to_next(&app);
    assert_eq!(app.settings().active_profile_id, DEFAULT_PROFILE_ID);
    assert!(app
        .surface
        .take()
        .iter()
        .any(|call| matches!(call, SurfaceCall::OneProfileNotice(_))));
    // Not over a dictation's overlay.
    app.surface.set_session_showing(true);
    switch_to_next(&app);
    assert!(app.surface.take().is_empty());
}

#[test]
fn which_word_list_is_active_stays_a_profile_value() {
    assert!(profiles::value_names()
        .iter()
        .any(|name| name == "active_word_list_id"));
}

// ---- 5: taking over what is stored ----------------------------------------

#[test]
fn the_keys_of_the_defaults_count() {
    let mut stored = old_store(|layer, bindings| {
        let given = match layer {
            None => "f13",
            Some(_) => "f14",
        };
        bindings.insert(PASTE_LAST_BINDING.into(), keys(PASTE_LAST_BINDING, given));
    });
    own(&mut stored, WORK, PASTE_LAST_BINDING);
    own(&mut stored, HOME, PASTE_LAST_BINDING);
    in_use(&mut stored, WORK);
    let settings = read(stored);
    assert_eq!(current(&settings, PASTE_LAST_BINDING), "f13");
}

#[test]
fn without_the_defaults_keys_those_of_the_profile_in_use_count() {
    let mut stored = old_store(|layer, bindings| match layer {
        None => {
            bindings.remove(PASTE_LAST_BINDING);
        }
        Some(WORK) => {
            bindings.insert(PASTE_LAST_BINDING.into(), keys(PASTE_LAST_BINDING, "f14"));
        }
        Some(_) => {
            bindings.insert(PASTE_LAST_BINDING.into(), keys(PASTE_LAST_BINDING, "f15"));
        }
    });
    own(&mut stored, WORK, PASTE_LAST_BINDING);
    own(&mut stored, HOME, PASTE_LAST_BINDING);
    in_use(&mut stored, HOME);
    let settings = read(stored);
    assert_eq!(current(&settings, PASTE_LAST_BINDING), "f15");
}

#[test]
fn else_those_of_the_first_profile_that_has_some() {
    let mut stored = old_store(|layer, bindings| match layer {
        None | Some(WORK) => {
            bindings.remove(PASTE_LAST_BINDING);
        }
        Some(_) => {
            bindings.insert(PASTE_LAST_BINDING.into(), keys(PASTE_LAST_BINDING, "f15"));
        }
    });
    own(&mut stored, HOME, PASTE_LAST_BINDING);
    let settings = read(stored);
    assert_eq!(current(&settings, PASTE_LAST_BINDING), "f15");
}

#[test]
fn a_profile_with_keys_of_its_own_for_each_is_named_in_the_log_and_keeps_the_rest() {
    crate::log_capture::start();
    let mut stored = old_store(|layer, bindings| {
        if layer == Some(WORK) {
            for (n, id) in APP_BINDINGS.iter().enumerate() {
                let id = if *id == CYCLE_PROFILE_BINDING {
                    RETIRED_CYCLE_WORD_LIST
                } else {
                    id
                };
                bindings.insert(id.into(), keys(id, &format!("f{}", 13 + n)));
            }
        }
    });
    for id in APP_BINDINGS {
        let id = if id == CYCLE_PROFILE_BINDING {
            RETIRED_CYCLE_WORD_LIST
        } else {
            id
        };
        own(&mut stored, WORK, id);
    }
    // Something else of Work's own, which stays.
    stored["profiles"][0]["values"]["selected_language"] = json!("fr");
    stored["profiles"][0]["own"] = json!(["selected_language"]);
    let before: AppSettings = serde_json::from_value(stored.clone()).unwrap();
    let defaults_have = |id: &str| {
        let id = if id == CYCLE_PROFILE_BINDING {
            RETIRED_CYCLE_WORD_LIST
        } else {
            id
        };
        !before.default_values.as_ref().unwrap().bindings[id]
            .current_binding
            .is_empty()
    };
    let settings = read(stored);
    let lines = crate::log_capture::mine();
    for (n, id) in APP_BINDINGS.iter().enumerate() {
        let theirs = format!("f{}", 13 + n);
        if !defaults_have(id) {
            // The defaults have none: Work's own count, and Home, which
            // had none, is named.
            assert_eq!(current(&settings, id), theirs, "{id}");
            let line = format!(
                "Profile \"Home\" had none for {id}; the whole app's shortcut has {theirs} now"
            );
            assert!(lines.contains(&line), "{line} in {lines:#?}");
            continue;
        }
        let line = format!("Profile \"Work\" had {theirs} for {id}; the whole app's shortcut has ");
        assert!(
            lines.iter().any(|logged| logged.starts_with(&line)),
            "{line} in {lines:#?}"
        );
        // The defaults' keys count.
        assert_ne!(current(&settings, id), theirs, "{id}");
        let home = format!("Profile \"Home\" had none for {id}");
        assert!(!lines.iter().any(|line| line.starts_with(&home)), "{home}");
    }
    let work = profile(&settings, WORK);
    let old_work = before.profiles.iter().find(|p| p.id == WORK).unwrap();
    assert_eq!(work.values.selected_language, "fr");
    assert_eq!(work.own, old_work.own);
    let mut old_values = old_work.values.clone();
    old_values.bindings.retain(|id, _| !kept_out(id));
    assert_eq!(work.values.bindings, old_values.bindings);
    assert!(!work.own_entries.contains_key("bindings"));
}

#[test]
fn two_profiles_that_differ_end_with_the_same_keys() {
    let mut stored = old_store(|layer, bindings| match layer {
        Some(WORK) => {
            bindings.insert(
                crate::context_keys::ADD_BINDING.into(),
                keys(crate::context_keys::ADD_BINDING, "f13"),
            );
        }
        Some(_) => {
            bindings.insert(
                crate::context_keys::ADD_BINDING.into(),
                keys(crate::context_keys::ADD_BINDING, "f14"),
            );
        }
        None => {}
    });
    own(&mut stored, WORK, crate::context_keys::ADD_BINDING);
    own(&mut stored, HOME, crate::context_keys::ADD_BINDING);
    in_use(&mut stored, WORK);
    let settings = read(stored);
    // The defaults' combination, the factory's. Where no selection can be
    // read they have none (`context_keys`), and the profile in use counts.
    let mut expected = get_default_settings().bindings[crate::context_keys::ADD_BINDING]
        .current_binding
        .clone();
    if expected.is_empty() {
        expected = "f13".to_string();
    }
    for id in [WORK, HOME, DEFAULT_PROFILE_ID] {
        let now = crate::app_profiles::with_values(
            &settings,
            profiles::values_of(&settings, id).as_ref(),
        );
        assert_eq!(
            current(&now, crate::context_keys::ADD_BINDING),
            expected,
            "{id}"
        );
    }
}

#[test]
fn switch_word_lists_keys_become_switch_profiles_also_changed_or_removed() {
    for keys_given in ["f19", ""] {
        let stored = old_store(|_, bindings| {
            bindings
                .get_mut(RETIRED_CYCLE_WORD_LIST)
                .unwrap()
                .current_binding = keys_given.to_string();
        });
        let settings = read(stored);
        let cycle = &settings.bindings[CYCLE_PROFILE_BINDING];
        assert_eq!(cycle.current_binding, keys_given);
        assert_eq!(cycle.name, "Switch Profile");
        assert_eq!(cycle.default_binding, format!("{}+shift+l", modifier()));
    }
}

#[test]
fn switch_word_list_switched_off_in_every_profile_stays_without_keys() {
    let mut stored = old_store(|layer, bindings| {
        if layer.is_some() {
            bindings.remove(RETIRED_CYCLE_WORD_LIST);
        }
    });
    // The defaults have none either (an old store's defaults without it).
    stored["default_values"]["bindings"]
        .as_object_mut()
        .unwrap()
        .remove(RETIRED_CYCLE_WORD_LIST);
    stored["bindings"]
        .as_object_mut()
        .unwrap()
        .remove(RETIRED_CYCLE_WORD_LIST);
    for index in 0..2 {
        stored["profiles"][index]["own_entries"]["bindings"] =
            json!({ "own": [], "off": [RETIRED_CYCLE_WORD_LIST] });
    }
    let settings = read(stored);
    assert_eq!(current(&settings, CYCLE_PROFILE_BINDING), "");
}

#[test]
fn a_second_read_changes_nothing() {
    let mut stored = old_store(|layer, bindings| {
        if layer == Some(HOME) {
            bindings.insert(PASTE_LAST_BINDING.into(), keys(PASTE_LAST_BINDING, "f14"));
        }
    });
    own(&mut stored, HOME, PASTE_LAST_BINDING);
    let file = MemoryFile::holding(stored);
    let first = crate::settings::load(&file);
    let written = file.writes();
    let after_first = file.stored();
    let second = crate::settings::load(&file);
    assert_eq!(file.writes(), written, "the second read wrote");
    assert_eq!(file.stored(), after_first);
    assert_eq!(
        serde_json::to_value(&first).unwrap(),
        serde_json::to_value(&second).unwrap()
    );
    // And the step itself, run twice, changes nothing the second time.
    let mut again = second.clone();
    assert!(!migrate(
        &mut again,
        &serde_json::to_value(&second).unwrap(),
        &get_default_settings().bindings,
    ));
}

#[test]
fn an_older_danywhere_that_wrote_the_store_again_changes_nothing_of_switch_profile() {
    let settings = read(old_store(|_, _| {}));
    let mut stored = serde_json::to_value(&settings).unwrap();
    // An older build: its shortcuts back in the flat values, the defaults
    // and every profile, "Switch Profile" kept in the flat values.
    stored["bindings"]["cycle_profile"]["current_binding"] = json!("f20");
    let old = old_store(|_, _| {});
    for (id, binding) in old["bindings"].as_object().unwrap() {
        if id != CYCLE_PROFILE_BINDING {
            stored["default_values"]["bindings"][id] = binding.clone();
            stored["profiles"][0]["values"]["bindings"][id] = binding.clone();
            stored["profiles"][1]["values"]["bindings"][id] = binding.clone();
        }
    }
    let settings = read(stored);
    assert_eq!(current(&settings, CYCLE_PROFILE_BINDING), "f20");
    assert!(!settings.bindings.contains_key(RETIRED_CYCLE_WORD_LIST));
    assert!(!profile(&settings, WORK)
        .values
        .bindings
        .contains_key(RETIRED_CYCLE_WORD_LIST));
}

#[test]
fn an_older_danywhere_reads_the_store_as_a_whole() {
    // The settings model is the same: an older build reads every field,
    // and a profile without these shortcuts reads as one with its
    // `bindings` as they are.
    let settings = read(old_store(|_, _| {}));
    let stored = serde_json::to_value(&settings).unwrap();
    let back: AppSettings = serde_json::from_value(stored).expect("reads as a whole");
    assert_eq!(back.profiles.len(), 2);
}

#[test]
fn a_profile_file_exported_before_opens_without_them_with_a_line_in_the_log() {
    crate::log_capture::start();
    let mut values = ProfileValues::default();
    values
        .bindings
        .insert(PASTE_LAST_BINDING.into(), keys(PASTE_LAST_BINDING, "f13"));
    values.bindings.insert(
        RETIRED_CYCLE_WORD_LIST.into(),
        keys(RETIRED_CYCLE_WORD_LIST, "f14"),
    );
    let cancel = values.bindings["cancel"].clone();
    assert!(leave_out_of_import(&mut values, "Work"));
    assert!(!values.bindings.contains_key(PASTE_LAST_BINDING));
    assert!(!values.bindings.contains_key(RETIRED_CYCLE_WORD_LIST));
    assert_eq!(values.bindings["cancel"], cancel);
    let lines = crate::log_capture::mine();
    for (id, keys) in [
        (PASTE_LAST_BINDING, "f13"),
        (RETIRED_CYCLE_WORD_LIST, "f14"),
    ] {
        let line = format!("Profile file \"Work\": its keys for {id} ({keys}) are left out");
        assert!(lines.iter().any(|l| l.starts_with(&line)), "{line}");
    }
    assert!(!leave_out_of_import(&mut values, "Work"));
}

// ---- 6: conflicts, in both places -----------------------------------------

#[test]
fn a_profiles_shortcut_on_the_keys_of_one_of_them_is_refused() {
    let mut settings = read(old_store(|_, _| {}));
    let paste = current(&settings, PASTE_LAST_BINDING);
    let mut start = settings.start_keys[0].clone();
    start.shortcut = paste;
    let result = crate::profile_layers::set_entry(
        &mut settings,
        &Scope::Profile {
            id: WORK.to_string(),
        },
        "start_keys",
        &start.id,
        serde_json::to_value(&start).unwrap(),
    );
    assert_eq!(result, Err(format!("conflict:{PASTE_LAST_BINDING}")));
}

#[test]
fn one_of_them_on_the_keys_of_any_profiles_shortcut_is_refused() {
    let mut stored = old_store(|_, _| {});
    // Home's start shortcut is F16.
    stored["profiles"][1]["values"]["start_keys"][0]["shortcut"] = json!("f16");
    stored["profiles"][1]["own_entries"]["start_keys"] =
        json!({ "own": [stored["profiles"][1]["values"]["start_keys"][0]["id"]], "off": [] });
    let settings = read(stored);
    let start_id = profile(&settings, HOME).values.start_keys[0].id.clone();
    assert_eq!(
        check(&settings, PASTE_LAST_BINDING, "f16"),
        Err(format!("conflict:start_key:{start_id}@{HOME}"))
    );
    // Another of the whole app's.
    let toggle = current(&settings, crate::app_profiles::TOGGLE_BINDING);
    assert_eq!(
        check(&settings, PASTE_LAST_BINDING, &toggle),
        Err(format!("conflict:{}", crate::app_profiles::TOGGLE_BINDING))
    );
    // Its own keys and free ones are fine, and so is none.
    let own = current(&settings, PASTE_LAST_BINDING);
    assert_eq!(check(&settings, PASTE_LAST_BINDING, &own), Ok(()));
    assert_eq!(check(&settings, PASTE_LAST_BINDING, "f17"), Ok(()));
    assert_eq!(check(&settings, PASTE_LAST_BINDING, ""), Ok(()));
}

// ---- The keys that count when they move --------------------------------

#[test]
fn an_empty_combination_in_the_defaults_leaves_the_profile_in_uses_own() {
    let stored = || {
        let mut stored = old_store(|layer, bindings| {
            let given = match layer {
                None => "",
                Some(WORK) => "f14",
                Some(_) => "f15",
            };
            bindings.insert(PASTE_LAST_BINDING.into(), keys(PASTE_LAST_BINDING, given));
        });
        own(&mut stored, WORK, PASTE_LAST_BINDING);
        own(&mut stored, HOME, PASTE_LAST_BINDING);
        stored
    };
    let mut home = stored();
    in_use(&mut home, HOME);
    assert_eq!(current(&read(home), PASTE_LAST_BINDING), "f15");
    // With the defaults in use, the first profile that has some.
    assert_eq!(current(&read(stored()), PASTE_LAST_BINDING), "f14");
}

/// `stored` with a start shortcut on `keys` of profile `id`'s own.
fn own_start_key(stored: &mut Value, id: &str, keys: &str) {
    let index = if id == WORK { 0 } else { 1 };
    let profile = &mut stored["profiles"][index];
    let mut start = profile["values"]["start_keys"][0].clone();
    start["id"] = json!("start_1795307930035");
    start["shortcut"] = json!(keys);
    profile["values"]["start_keys"]
        .as_array_mut()
        .unwrap()
        .push(start);
    profile["own_entries"]["start_keys"] = json!({ "own": ["start_1795307930035"], "off": [] });
}

#[test]
fn a_start_shortcut_on_the_defaults_keys_keeps_its_meaning() {
    // The defaults have "Paste Last" on the factory's keys; "Work", in
    // use, has it on F13 and a start shortcut on the factory's keys.
    let factory = get_default_settings().bindings[PASTE_LAST_BINDING]
        .current_binding
        .clone();
    let mut stored = old_store(|layer, bindings| {
        if layer == Some(WORK) {
            bindings.insert(PASTE_LAST_BINDING.into(), keys(PASTE_LAST_BINDING, "f13"));
        }
    });
    own(&mut stored, WORK, PASTE_LAST_BINDING);
    own_start_key(&mut stored, WORK, &factory);
    in_use(&mut stored, WORK);
    let settings = read(stored);
    assert!(profile(&settings, WORK)
        .values
        .start_keys
        .iter()
        .any(|key| key.shortcut == factory));
    // The profile in use's own keys are free, and count.
    assert_eq!(current(&settings, PASTE_LAST_BINDING), "f13");
}

#[test]
fn where_every_combination_is_a_dictations_the_whole_apps_shortcut_has_none() {
    let factory = get_default_settings().bindings[PASTE_LAST_BINDING]
        .current_binding
        .clone();
    let mut stored = old_store(|layer, bindings| {
        if layer == Some(WORK) {
            bindings.insert(PASTE_LAST_BINDING.into(), keys(PASTE_LAST_BINDING, "f13"));
        }
    });
    own(&mut stored, WORK, PASTE_LAST_BINDING);
    own_start_key(&mut stored, HOME, "f13");
    // The factory's keys are an end shortcut's in "Work".
    let mut end = stored["profiles"][0]["values"]["end_keys"][0].clone();
    end["id"] = json!("end_1795307930035");
    end["shortcut"] = json!(factory);
    stored["profiles"][0]["values"]["end_keys"]
        .as_array_mut()
        .unwrap()
        .push(end);
    stored["profiles"][0]["own_entries"]["end_keys"] =
        json!({ "own": ["end_1795307930035"], "off": [] });
    in_use(&mut stored, WORK);
    let settings = read(stored);
    assert_eq!(current(&settings, PASTE_LAST_BINDING), "");
    assert!(
        profile(&settings, WORK)
            .values
            .end_keys
            .iter()
            .any(|end| end.shortcut == factory),
        "{:?}",
        profile(&settings, WORK).values.end_keys
    );
}

#[test]
fn reading_again_changes_nothing_with_sides_told_apart_from_one_of_them() {
    // The defaults in use start on the left Ctrl with ⇧V, "Paste Last"
    // has the right one; "Home" has a start shortcut of its own on the
    // left Ctrl too.
    let mut settings = get_default_settings();
    profiles::ensure_profiles(&mut settings);
    settings
        .bindings
        .get_mut(PASTE_LAST_BINDING)
        .unwrap()
        .current_binding = "ctrl_right+shift+v".to_string();
    settings.start_keys[0].shortcut = "ctrl_left+shift+v".to_string();
    settings.default_values.as_mut().unwrap().start_keys[0].shortcut =
        "ctrl_left+shift+v".to_string();
    settings
        .profiles
        .push(profile_for_test(&settings, HOME, "Home", |values| {
            values.start_keys[0].id = "start_1795307930035".to_string();
        }));
    let file = MemoryFile::holding(serde_json::to_value(&settings).unwrap());
    let first = crate::settings::load(&file);
    let writes = file.writes();
    let second = crate::settings::load(&file);
    assert_eq!(file.writes(), writes, "written again on the second read");
    assert_eq!(
        serde_json::to_value(&first).unwrap(),
        serde_json::to_value(&second).unwrap()
    );
    for s in [&first, &second] {
        assert_eq!(s.start_keys[0].shortcut, "ctrl_left+shift+v");
        assert_eq!(
            s.default_values.as_ref().unwrap().start_keys[0].shortcut,
            "ctrl_left+shift+v"
        );
        assert_eq!(
            profile(s, HOME).values.start_keys[0].shortcut,
            "ctrl_left+shift+v"
        );
        assert_eq!(current(s, PASTE_LAST_BINDING), "ctrl_right+shift+v");
    }
}

#[test]
fn one_of_them_on_an_end_shortcuts_keys_is_refused_and_the_layer_named() {
    let mut stored = old_store(|_, _| {});
    let mut end = stored["profiles"][1]["values"]["end_keys"][0].clone();
    end["id"] = json!("end_1795307930035");
    end["shortcut"] = json!("f16");
    stored["profiles"][1]["values"]["end_keys"]
        .as_array_mut()
        .unwrap()
        .push(end);
    stored["profiles"][1]["own_entries"]["end_keys"] =
        json!({ "own": ["end_1795307930035"], "off": [] });
    let settings = read(stored);
    assert_eq!(
        check(&settings, PASTE_LAST_BINDING, "f16"),
        Err(format!("conflict:end_key:end_1795307930035@{HOME}"))
    );
    // The factory's start shortcut has one id in every layer: the
    // refusal names the defaults.
    let start = &profiles::default_values(&settings).start_keys[0];
    assert_eq!(
        check(&settings, PASTE_LAST_BINDING, &start.shortcut),
        Err(format!(
            "conflict:start_key:{}@{DEFAULT_PROFILE_ID}",
            start.id
        ))
    );
}

#[test]
fn an_imported_profiles_dictation_shortcut_on_one_of_their_keys_is_left_out_and_named() {
    let mut settings = get_default_settings();
    profiles::ensure_profiles(&mut settings);
    let paste = current(&settings, PASTE_LAST_BINDING);
    let mut values = profiles::default_values(&settings);
    let mut start = values.start_keys[0].clone();
    start.id = "start_1795307930035".to_string();
    start.shortcut = paste.clone();
    values.start_keys.push(start);
    let mut end = values.end_keys[0].clone();
    end.id = "end_1795307930035".to_string();
    end.name = "Senden".to_string();
    end.shortcut = paste.clone();
    values.end_keys.push(end);
    let imported = Profile::new("profile_1795300000009", "Mitgebracht", values);
    let result = crate::profile_transfer::apply_import(
        &mut settings,
        imported,
        None,
        crate::profile_transfer::KeyConflictChoice::Keep,
        "Standard",
        1_795_300_000_009,
    );
    let profile = result.profile.clone().expect("imported");
    for shortcut in profile
        .values
        .start_keys
        .iter()
        .map(|key| &key.shortcut)
        .chain(profile.values.end_keys.iter().map(|end| &end.shortcut))
    {
        assert!(
            !crate::key_sides::same_press(shortcut, &paste),
            "{shortcut} still in the profile"
        );
    }
    assert!(!profile.values.end_keys.is_empty());
    assert_eq!(current(&settings, PASTE_LAST_BINDING), paste);
    // The import says which it left out.
    let said = serde_json::to_value(&result).unwrap();
    assert_eq!(
        said["left_out_keys"],
        json!([
            { "list": "start", "shortcut": paste, "name": "", "app_binding": PASTE_LAST_BINDING },
            { "list": "end", "shortcut": paste, "name": "Senden", "app_binding": PASTE_LAST_BINDING },
        ])
    );
}

#[test]
fn two_presses_of_switch_profile_one_right_after_the_other_are_two_steps() {
    let settings = with_profiles(&[WORK, HOME]);
    let app = crate::fake_app::FakeApp::with(&settings);
    // A store a first read already wrote back: a read that migrates reads
    // again under the lock, which would hide the race.
    let _ = crate::settings_access::read(&app);
    // The other press goes from the defaults to "Work" right as this one
    // reads the settings.
    app.file.change_at_next_read(|stored| {
        stored["active_profile_id"] = json!(WORK);
    });
    switch_to_next(&app);
    assert_eq!(app.settings().active_profile_id, HOME);
}

// ---- Two of them moving, and an import's rare cases -----------------------

#[test]
fn a_fallback_never_takes_the_keys_another_one_has_of_its_own() {
    // "Work", in use, starts with F13; the defaults have "Paste Last" on
    // F13 and "End Without Inserting" on the factory keys of "Paste Last".
    let paste_factory = get_default_settings().bindings[PASTE_LAST_BINDING]
        .current_binding
        .clone();
    let copy = crate::context_keys::COPY_LAST_BINDING;
    // Every layer has them so, as 0.10.1 let them (it checked one layer).
    let mut stored = old_store(|_, bindings| {
        bindings.insert(PASTE_LAST_BINDING.into(), keys(PASTE_LAST_BINDING, "f13"));
        bindings.insert(copy.into(), keys(copy, &paste_factory));
    });
    own_start_key(&mut stored, WORK, "f13");
    in_use(&mut stored, WORK);
    let settings = read(stored);
    // Its own keys were free of every dictation's shortcut: they stay.
    assert_eq!(current(&settings, copy), paste_factory);
    // "Paste Last"'s own keys start a dictation in "Work", its factory's
    // are "End Without Inserting"'s: none.
    assert_eq!(current(&settings, PASTE_LAST_BINDING), "");
    assert!(profile(&settings, WORK)
        .values
        .start_keys
        .iter()
        .any(|key| key.shortcut == "f13"));
}

#[test]
fn every_ones_key_that_counts_goes_before_the_keys_of_the_profiles() {
    // "Work", in use, starts with "Paste Last"'s factory keys and has
    // "Paste Last" on F13; the defaults have "End Without Inserting" on F13.
    let paste_factory = get_default_settings().bindings[PASTE_LAST_BINDING]
        .current_binding
        .clone();
    let copy = crate::context_keys::COPY_LAST_BINDING;
    let mut stored = old_store(|layer, bindings| match layer {
        Some(WORK) => {
            bindings.insert(PASTE_LAST_BINDING.into(), keys(PASTE_LAST_BINDING, "f13"));
            bindings.insert(copy.into(), keys(copy, ""));
        }
        _ => {
            bindings.insert(copy.into(), keys(copy, "f13"));
        }
    });
    own(&mut stored, WORK, PASTE_LAST_BINDING);
    own(&mut stored, WORK, copy);
    own_start_key(&mut stored, WORK, &paste_factory);
    in_use(&mut stored, WORK);
    let settings = read(stored);
    // Its own keys count and are free: they stay.
    assert_eq!(current(&settings, copy), "f13");
    // "Paste Last"'s keys that count start a dictation in "Work", those of
    // "Work" are "End Without Inserting"'s: none.
    assert_eq!(current(&settings, PASTE_LAST_BINDING), "");
}

#[test]
fn three_of_them_each_one_key_further_on_in_a_profile_keep_their_own() {
    // The defaults: "Paste Last" on F16, where "Work" starts, "End Without
    // Inserting" on F13, "Switch Profile" on F14; "Work" has each one key
    // further on: F13, F14, F15.
    let copy = crate::context_keys::COPY_LAST_BINDING;
    let ranks = [
        (PASTE_LAST_BINDING, "f16", "f13"),
        (copy, "f13", "f14"),
        (CYCLE_PROFILE_BINDING, "f14", "f15"),
    ];
    let mut stored = old_store(|layer, bindings| {
        for (id, counts, in_work) in ranks {
            let keys_here = if layer == Some(WORK) { in_work } else { counts };
            bindings.insert(id.into(), keys(id, keys_here));
        }
        bindings.remove(RETIRED_CYCLE_WORD_LIST);
    });
    for (id, _, _) in ranks {
        own(&mut stored, WORK, id);
    }
    own_start_key(&mut stored, WORK, "f16");
    in_use(&mut stored, WORK);
    let settings = read(stored);
    assert_eq!(current(&settings, copy), "f13");
    assert_eq!(current(&settings, CYCLE_PROFILE_BINDING), "f14");
    // F13 is taken by the one it counts for: "Paste Last" falls back to
    // its factory keys, which are free.
    assert_eq!(
        current(&settings, PASTE_LAST_BINDING),
        get_default_settings().bindings[PASTE_LAST_BINDING].current_binding
    );
}

/// The default settings with one of the whole app's shortcuts on F13, and
/// a profile to import made of the defaults' values, `change`d.
fn importing(
    app_binding: &str,
    change: impl FnOnce(&mut ProfileValues),
) -> (AppSettings, crate::profile_transfer::ImportResult) {
    importing_into(get_default_settings(), app_binding, change)
}

/// [`importing`] into `settings`, such as a new installation's of another
/// system.
fn importing_into(
    mut settings: AppSettings,
    app_binding: &str,
    change: impl FnOnce(&mut ProfileValues),
) -> (AppSettings, crate::profile_transfer::ImportResult) {
    profiles::ensure_profiles(&mut settings);
    settings
        .bindings
        .get_mut(app_binding)
        .unwrap()
        .current_binding = "f13".to_string();
    let mut values = profiles::default_values(&settings);
    change(&mut values);
    let imported = Profile::new("profile_1795300000009", "Mitgebracht", values);
    let result = crate::profile_transfer::apply_import(
        &mut settings,
        imported,
        None,
        crate::profile_transfer::KeyConflictChoice::Keep,
        "Standard",
        1_795_300_000_009,
    );
    (settings, result)
}

#[test]
fn an_imported_profile_never_arrives_without_a_key_that_starts_a_dictation() {
    let copy = crate::context_keys::COPY_LAST_BINDING;
    let (settings, result) = importing(copy, |values| {
        values.start_keys[0].shortcut = "f13".to_string();
        values.start_keys.truncate(1);
        values.hold_keys.truncate(1);
        values.hold_keys[0].shortcut = "f13".to_string();
        values.end_keys.truncate(1);
        values.end_keys[0].shortcut = "f13".to_string();
    });
    let profile = result.profile.expect("imported");
    let defaults = profiles::default_values(&settings);
    assert!(
        !profile.values.start_keys.is_empty() || !profile.values.hold_keys.is_empty(),
        "nothing starts a dictation"
    );
    assert_eq!(profile.values.start_keys, defaults.start_keys);
    assert_eq!(profile.values.hold_keys, defaults.hold_keys);
    assert!(!profile.values.end_keys.is_empty());
    for key in profile
        .values
        .start_keys
        .iter()
        .map(|key| &key.shortcut)
        .chain(profile.values.hold_keys.iter().map(|key| &key.shortcut))
        .chain(profile.values.end_keys.iter().map(|key| &key.shortcut))
    {
        assert!(!crate::key_sides::same_press(key, "f13"), "{key}");
    }
    assert_eq!(result.left_out_keys.len(), 3);
}

#[test]
fn an_imported_profile_with_a_start_key_left_keeps_its_own_lists() {
    let copy = crate::context_keys::COPY_LAST_BINDING;
    let (_, result) = importing(copy, |values| {
        values.hold_keys.truncate(1);
        values.hold_keys[0].shortcut = "f13".to_string();
    });
    let profile = result.profile.expect("imported");
    // Its start shortcut is still there: nothing is added.
    assert_eq!(profile.values.hold_keys, vec![]);
    assert_eq!(profile.values.start_keys.len(), 1);
}

#[test]
fn a_replacement_end_key_is_none_of_the_imported_profiles_own_keys() {
    let copy = crate::context_keys::COPY_LAST_BINDING;
    let defaults_end = profiles::default_values(&get_default_settings()).end_keys;
    let taken = defaults_end
        .iter()
        .find(|end| !end.shortcut.trim().is_empty())
        .unwrap()
        .shortcut
        .clone();
    let (_, result) = importing(copy, |values| {
        values.end_keys.truncate(1);
        values.end_keys[0].shortcut = "f13".to_string();
        let mut instruction = values.end_keys[0].clone();
        instruction.id = "instruction_1795307930035".to_string();
        instruction.shortcut = taken.clone();
        values.instruction_keys = vec![instruction];
    });
    let profile = result.profile.expect("imported");
    // The defaults' end shortcuts take its place only where they are free
    // (on Linux the defaults have that one alone, and the profile none).
    for end in &profile.values.end_keys {
        assert!(
            !crate::key_sides::same_press(&end.shortcut, &taken),
            "the end shortcut {} has the instruction shortcut's keys",
            end.shortcut
        );
    }
    assert_eq!(profile.values.instruction_keys[0].shortcut, taken);
    assert_eq!(result.left_out_keys.len(), 1);
    assert_eq!(result.left_out_keys[0].list, "end");
}

#[test]
fn an_imported_profiles_cancel_on_one_of_their_keys_is_left_out_and_named() {
    let copy = crate::context_keys::COPY_LAST_BINDING;
    let (settings, result) = importing(copy, |values| {
        values.bindings.get_mut("cancel").unwrap().current_binding = "f13".to_string();
    });
    let profile = result.profile.clone().expect("imported");
    let cancel = &profile.values.bindings["cancel"].current_binding;
    assert!(!crate::key_sides::same_press(cancel, "f13"), "{cancel}");
    // The defaults' Cancel, which is free.
    assert_eq!(
        cancel,
        &profiles::default_values(&settings).bindings["cancel"].current_binding
    );
    assert_eq!(
        serde_json::to_value(&result.left_out_keys).unwrap(),
        json!([{ "list": "cancel", "shortcut": "f13", "name": "", "app_binding": copy }])
    );
}

#[test]
fn an_imported_profiles_cancel_gets_none_where_the_defaults_is_taken() {
    let copy = crate::context_keys::COPY_LAST_BINDING;
    let (_, result) = importing(copy, |values| {
        values.bindings.get_mut("cancel").unwrap().current_binding = "f13".to_string();
        // The defaults' Escape is an end shortcut of the file's.
        let mut end = values.end_keys[0].clone();
        end.id = "end_1795307930035".to_string();
        end.shortcut = "escape".to_string();
        values.end_keys.push(end);
    });
    let profile = result.profile.expect("imported");
    assert_eq!(profile.values.bindings["cancel"].current_binding, "");
}

#[test]
fn the_factory_keys_of_one_of_them_only_where_they_are_free_everywhere() {
    let mut settings = get_default_settings();
    profiles::ensure_profiles(&mut settings);
    let factory = get_default_settings().bindings[CYCLE_PROFILE_BINDING]
        .current_binding
        .clone();
    assert_eq!(
        factory_where_free(&settings, CYCLE_PROFILE_BINDING),
        factory
    );
    settings
        .profiles
        .push(profile_for_test(&settings, WORK, "Work", |values| {
            values.start_keys[0].id = "start_1795307930035".to_string();
            values.start_keys[0].shortcut = factory.clone();
        }));
    assert_eq!(factory_where_free(&settings, CYCLE_PROFILE_BINDING), "");
}

mod table;
