use super::*;
use crate::settings::get_default_settings;

/// The start shortcut ids of `values`, for tests.
fn start_ids(values: &ProfileValues) -> Vec<&str> {
    values
        .start_keys
        .iter()
        .map(|key| key.id.as_str())
        .collect()
}

const MAC: KeyPlatform = KeyPlatform::Macos;

fn start(id: &str, shortcut: &str) -> StartKey {
    StartKey {
        id: id.to_string(),
        shortcut: shortcut.to_string(),
    }
}

// ---- Storing a list (the commands' core) ---------------------------------

#[test]
fn storing_start_keys_refuses_to_leave_none_and_keeps_the_old_list() {
    let mut settings = get_default_settings();
    settings.hold_keys.clear();
    let before = settings.start_keys.clone();
    assert_eq!(
        set_start_keys(&mut settings, Vec::new(), MAC),
        Err("start-key-last".to_string())
    );
    assert_eq!(settings.start_keys, before);
}

#[test]
fn storing_start_keys_holds_them_to_an_end_only_on_linux() {
    let mut settings = get_default_settings();
    let mine = vec![start("mine", "f15")];
    assert_eq!(
        set_start_keys(&mut settings.clone(), mine.clone(), KeyPlatform::Linux),
        Err("start-key-cannot-end:mine".to_string())
    );
    assert_eq!(set_start_keys(&mut settings, mine.clone(), MAC), Ok(()));
    assert_eq!(settings.start_keys, mine);
}

#[test]
fn storing_hold_keys_refuses_an_invalid_combination() {
    let mut settings = get_default_settings();
    let before = settings.hold_keys.clone();
    let result = set_hold_keys(&mut settings, vec![key("mine", "ctrl+nokey")], MAC);
    assert!(result.is_err(), "{result:?}");
    assert_eq!(settings.hold_keys, before);
}

fn key(id: &str, shortcut: &str) -> EndKey {
    EndKey {
        id: id.to_string(),
        name: String::new(),
        shortcut: shortcut.to_string(),
        append_text: String::new(),
        send_context: false,
        post_processes: false,
        prompt_id: String::new(),
        send_collected_context: true,
    }
}

fn values(starts: Vec<StartKey>, holds: Vec<EndKey>, ends: Vec<EndKey>) -> ProfileValues {
    ProfileValues {
        start_keys: starts,
        hold_keys: holds,
        end_keys: ends,
        ..ProfileValues::default()
    }
}

/// ⌃Space start, hold and end; ⌃⇧Space holds; ↩ ends.
fn usual() -> ProfileValues {
    values(
        vec![start("s", "ctrl+space")],
        vec![key("h1", "ctrl+space"), key("h2", "ctrl+shift+space")],
        vec![key("e1", "ctrl+space"), key("e2", "return")],
    )
}

fn binding_ids(bindings: &[ShortcutBinding]) -> Vec<(&str, &str)> {
    bindings
        .iter()
        .map(|b| (b.id.as_str(), b.current_binding.as_str()))
        .collect()
}

// ---- Out of the box ----------------------------------------------------

#[test]
fn variant_b_had_one_start_and_two_hold_shortcuts_on_macos_and_windows() {
    for platform in [MAC, KeyPlatform::Windows] {
        assert_eq!(
            factory_start_keys_on(platform),
            vec![start(FACTORY_START_ID, "ctrl+space")],
            "{platform:?}"
        );
        let holds = variant_b_hold_keys_on(platform);
        let ids: Vec<(&str, &str)> = holds
            .iter()
            .map(|h| (h.id.as_str(), h.shortcut.as_str()))
            .collect();
        assert_eq!(
            ids,
            [
                (HOLD_SPACE_ID, "ctrl+space"),
                (HOLD_NO_SPACE_ID, "ctrl+shift+space")
            ],
            "{platform:?}"
        );
        assert!(holds.iter().all(|h| h.name.is_empty()), "{platform:?}");
    }
}

#[test]
fn in_variant_b_on_macos_the_first_hold_shortcut_appends_a_space_the_second_nothing() {
    let holds = variant_b_hold_keys_on(MAC);
    assert_eq!(holds.len(), 2);
    assert_eq!(
        (holds[0].append_text.as_str(), holds[0].send_context),
        (" ", true)
    );
    assert_eq!(
        (holds[1].append_text.as_str(), holds[1].send_context),
        ("", true)
    );
    for platform in [KeyPlatform::Windows, KeyPlatform::Linux] {
        let holds = variant_b_hold_keys_on(platform);
        assert_eq!(holds.len(), 2, "{platform:?}");
        assert!(
            holds
                .iter()
                .all(|h| h.append_text.is_empty() && !h.send_context),
            "{platform:?}"
        );
    }
}

#[test]
fn on_linux_the_factory_shortcuts_add_alt() {
    assert_eq!(
        factory_start_keys_on(KeyPlatform::Linux),
        vec![start(FACTORY_START_ID, "ctrl+alt+space")]
    );
    let holds = factory_hold_keys_on(KeyPlatform::Linux);
    let keys: Vec<&str> = holds.iter().map(|h| h.shortcut.as_str()).collect();
    assert_eq!(keys, ["ctrl+alt+space", "ctrl+alt+shift+space"]);
}

#[test]
fn a_new_installation_has_this_systems_factory_lists_and_no_start_bindings() {
    let settings = get_default_settings();
    assert_eq!(
        settings.start_keys,
        factory_start_keys_on(KeyPlatform::current())
    );
    assert_eq!(
        settings.hold_keys,
        factory_hold_keys_on(KeyPlatform::current())
    );
    for legacy in LEGACY_START_BINDINGS {
        assert!(!settings.bindings.contains_key(legacy), "{legacy}");
    }
}

#[test]
fn the_factory_lists_are_valid_and_collide_with_nothing() {
    let settings = get_default_settings();
    let values = ProfileValues::from_settings(&settings);
    assert!(!values.start_keys.is_empty() && !values.hold_keys.is_empty());
    assert_eq!(validate_start_keys(&values.start_keys), Ok(()));
    assert_eq!(validate_hold_keys(&values.hold_keys), Ok(()));
    for key in &values.start_keys {
        assert_eq!(
            check_combination(&key.shortcut, KeyList::Start, &values),
            Ok(())
        );
    }
    for key in &values.hold_keys {
        assert_eq!(
            check_combination(&key.shortcut, KeyList::Hold, &values),
            Ok(())
        );
    }
    for end in &values.end_keys {
        assert_eq!(
            check_combination(&end.shortcut, KeyList::End, &values),
            Ok(()),
            "{}",
            end.shortcut
        );
    }
}

// ---- Registering -------------------------------------------------------

#[test]
fn start_and_hold_shortcuts_have_binding_ids_of_their_own() {
    assert_eq!(start_binding_id("start"), "start_key:start");
    assert_eq!(hold_binding_id("hold_post"), "hold_key:hold_post");
    assert_eq!(start_id_of("start_key:start"), Some("start"));
    assert_eq!(hold_id_of("hold_key:hold_post"), Some("hold_post"));
    assert!(is_dictation_binding("start_key:x"));
    assert!(is_dictation_binding("hold_key:x"));
    assert!(!is_dictation_binding("cancel"));
    assert!(!is_dictation_binding("end_key:x"));
}

#[test]
fn a_combination_in_both_lists_is_registered_once_as_the_start_shortcut() {
    let v = usual();
    assert_eq!(
        binding_ids(&bindings_to_register(&v.start_keys, &v.hold_keys)),
        [
            ("start_key:s", "ctrl+space"),
            ("hold_key:h2", "ctrl+shift+space")
        ]
    );
}

#[test]
fn hold_shortcuts_alone_are_registered_under_their_own_ids() {
    let v = usual();
    assert_eq!(
        binding_ids(&bindings_to_register(&[], &v.hold_keys)),
        [
            ("hold_key:h1", "ctrl+space"),
            ("hold_key:h2", "ctrl+shift+space")
        ]
    );
}

// ---- What a press is ---------------------------------------------------

fn roles(start: Option<&str>, hold: Option<&str>, end: Option<&str>) -> Roles {
    Roles {
        start: start.map(str::to_string),
        hold: hold.map(str::to_string),
        end: end.map(str::to_string),
        instruction: None,
        way_out: false,
    }
}

#[test]
fn a_combination_has_the_roles_of_the_lists_it_is_in() {
    let v = usual();
    assert_eq!(
        roles_of(&v, "start_key:s", true),
        roles(Some("s"), Some("h1"), Some("e1"))
    );
    assert_eq!(
        roles_of(&v, "hold_key:h2", true),
        roles(None, Some("h2"), None)
    );
}

#[test]
fn a_shortcut_the_profile_no_longer_has_has_no_roles() {
    let v = usual();
    assert_eq!(roles_of(&v, "start_key:gone", true), Roles::default());
    assert_eq!(roles_of(&v, "cancel", true), Roles::default());
}

// ---- Remote control and services --------------------------------------

#[test]
fn remote_control_toggles_as_the_first_start_shortcut_else_the_first_hold_shortcut() {
    let mut v = usual();
    assert_eq!(
        remote_toggle(&v, false),
        Some(("start_key:s".to_string(), EndChoice::Start("s".to_string())))
    );
    v.start_keys.clear();
    assert_eq!(
        remote_toggle(&v, false),
        Some(("hold_key:h1".to_string(), EndChoice::Held("h1".to_string())))
    );
}

#[test]
fn the_services_stand_for_the_first_start_and_hold_shortcut_of_its_own() {
    let mut v = usual();
    let id = |b: Option<ShortcutBinding>| b.map(|b| (b.id, b.current_binding));
    assert_eq!(
        id(service_binding(&v, false)),
        Some(("start_key:s".to_string(), "ctrl+space".to_string()))
    );
    assert_eq!(
        id(service_binding(&v, true)),
        Some(("hold_key:h2".to_string(), "ctrl+shift+space".to_string()))
    );
    assert_eq!(service_end(&v, false), Some(EndChoice::Start("s".into())));
    assert_eq!(
        service_end(&v, true),
        Some(EndChoice::Start("s".into()).with_instruction_key())
    );
    assert_eq!(
        service_start_binding(&v, true).as_deref(),
        Some("hold_key:h2")
    );
    // Without a hold shortcut of its own the post-processing service has
    // no key.
    v.hold_keys[1].shortcut = "ctrl+space".to_string();
    v.hold_keys.remove(0);
    assert_eq!(service_binding(&v, true), None);
}

#[test]
fn a_recording_ends_as_a_press_of_its_own_key() {
    assert_eq!(
        end_as_press("start_key:s"),
        Some(EndChoice::Start("s".into()))
    );
    assert_eq!(
        end_as_press("hold_key:h"),
        Some(EndChoice::Held("h".into()))
    );
    assert_eq!(end_as_press("cancel"), None);
}

// ---- Checking ----------------------------------------------------------

#[test]
fn every_start_and_hold_shortcut_needs_a_combination() {
    assert_eq!(
        validate_start_keys(&[start("a", "ctrl+space"), start("b", " ")]),
        Err("start-key-needs-shortcut:b".to_string())
    );
    assert_eq!(
        validate_hold_keys(&[key("h", "")]),
        Err("hold-key-needs-shortcut:h".to_string())
    );
}

#[test]
fn a_list_takes_a_combination_once() {
    assert_eq!(
        validate_start_keys(&[start("a", "ctrl+space"), start("b", "ctrl_left+space")]),
        Err("start-key-shortcut-twice:ctrl_left+space".to_string())
    );
    assert_eq!(
        validate_hold_keys(&[key("a", "f13"), key("b", "F13")]),
        Err("hold-key-shortcut-twice:F13".to_string())
    );
    assert!(validate_start_keys(&[start("l", "ctrl_left+x"), start("r", "ctrl_right+x")]).is_ok());
}

#[test]
fn a_list_needs_ids_once() {
    assert!(validate_start_keys(&[start("", "f13")]).is_err());
    assert!(validate_start_keys(&[start("a", "f13"), start("a", "f14")]).is_err());
    assert!(validate_hold_keys(&[key("a", "f13"), key("a", "f14")]).is_err());
    assert!(
        validate_start_keys(&[]).is_ok(),
        "a hold shortcut may start"
    );
}

#[test]
fn another_shortcuts_combination_is_a_conflict() {
    // With the whole app's shortcuts beside the profile's (`app_keys`).
    let v = crate::app_keys::values_to_check(&get_default_settings());
    for id in ["cancel", "paste_last_transcript", "cycle_profile"] {
        let taken = v.bindings[id].current_binding.clone();
        for list in [KeyList::Start, KeyList::Hold, KeyList::End] {
            assert_eq!(
                check_combination(&taken, list, &v),
                Err(format!("conflict:{id}")),
                "{list:?}"
            );
        }
    }
}

#[test]
fn the_same_combination_in_another_list_is_fine_but_an_overlap_is_not() {
    let v = usual();
    for list in [KeyList::Start, KeyList::Hold, KeyList::End] {
        assert_eq!(check_combination("ctrl+space", list, &v), Ok(()));
    }
    assert_eq!(
        check_combination("ctrl_left+space", KeyList::End, &v),
        Err("conflict:start_key:s".to_string())
    );
    assert_eq!(
        check_combination("ctrl_left+shift+space", KeyList::Start, &v),
        Err("conflict:hold_key:h2".to_string())
    );
    let mut only_end = v.clone();
    only_end.start_keys.clear();
    only_end.hold_keys.clear();
    assert_eq!(
        check_combination("ctrl_left+space", KeyList::Hold, &only_end),
        Err("conflict:end_key:e1".to_string())
    );
}

#[test]
fn another_shortcut_may_not_take_a_start_or_hold_shortcuts_combination() {
    let v = usual();
    assert_eq!(
        check_binding_against_keys("ctrl+space", &v),
        Err("conflict:start_key:s".to_string())
    );
    assert_eq!(
        check_binding_against_keys("ctrl+shift+space", &v),
        Err("conflict:hold_key:h2".to_string())
    );
    assert_eq!(check_binding_against_keys("return", &v), Ok(()));
}

#[test]
fn another_shortcut_may_not_take_an_instruction_keys_combination() {
    // Review finding 8 (2026-11-26): "Cycle Word List" on ⇥ would
    // swallow the instruction key, or the other way round.
    let mut v = usual();
    v.instruction_keys = vec![key("tab", "tab"), key("send", "ctrl+return")];
    assert_eq!(
        check_binding_against_keys("tab", &v),
        Err("conflict:instruction_key:tab".to_string())
    );
    assert_eq!(
        check_binding_against_keys("ctrl_left+return", &v),
        Err("conflict:instruction_key:send".to_string()),
        "overlapping it only partly too"
    );
    assert_eq!(check_binding_against_keys("shift+tab", &v), Ok(()));
}

// ---- There is always a way to start ------------------------------------

#[test]
fn a_layer_keeps_a_start_or_a_hold_shortcut() {
    let before = usual();
    let mut no_start = before.clone();
    no_start.start_keys.clear();
    assert!(still_starts(&before, &no_start, false).is_ok());
    let mut nothing = no_start.clone();
    nothing.hold_keys.clear();
    assert_eq!(
        still_starts(&before, &nothing, false),
        Err("start-key-last".to_string())
    );
    // A layer that couldn't start before isn't blocked by it.
    assert!(still_starts(&nothing, &nothing, false).is_ok());
}

#[test]
fn on_linux_every_start_shortcut_needs_an_end_with_its_combination() {
    let before = usual();
    assert!(still_starts(&before, &before, true).is_ok());
    let mut added = before.clone();
    added.start_keys.push(start("f", "f13"));
    assert_eq!(
        still_starts(&before, &added, true),
        Err("start-key-cannot-end:f".to_string())
    );
    assert!(still_starts(&before, &added, false).is_ok(), "elsewhere");
    let mut moved = before.clone();
    moved.end_keys[0].shortcut = "f14".to_string();
    assert_eq!(
        still_starts(&before, &moved, true),
        Err("start-key-cannot-end:s".to_string())
    );
    // One that couldn't end before isn't held to it.
    assert!(still_starts(&added, &added, true).is_ok());
}

#[test]
fn the_layers_are_checked_one_by_one() {
    let before = crate::end_keys::with_builtin_ends(get_default_settings());
    let mut after = before.clone();
    let mut defaults = ProfileValues::from_settings(&after);
    defaults.start_keys.clear();
    defaults.hold_keys.clear();
    after.default_values = Some(defaults);
    let mut was = before.clone();
    was.default_values = Some(ProfileValues::from_settings(&before));
    assert_eq!(
        check_layers(&was, &after),
        Err("start-key-last".to_string())
    );
}

// ---- Through the layers (`profile_layers`) -----------------------------

use crate::profile_layers::{remove_entry, set_entry, set_value, Scope};

/// A new installation's settings with a profile "work" that follows
/// the defaults.
fn layered() -> AppSettings {
    let mut s = get_default_settings();
    crate::profiles::ensure_profiles(&mut s);
    let work = crate::profiles::profile_for_test(&s, "work", "Arbeit", |_| {});
    s.profiles.push(work);
    s
}

fn defaults_of(s: &AppSettings) -> ProfileValues {
    crate::profiles::default_values(s)
}

#[test]
fn the_last_way_to_start_cannot_go_from_a_layer() {
    let mut s = layered();
    for hold in defaults_of(&s).hold_keys {
        remove_entry(&mut s, &Scope::Defaults, "hold_keys", &hold.id).expect("a start remains");
    }
    assert!(defaults_of(&s).hold_keys.is_empty());
    assert_eq!(
        remove_entry(&mut s, &Scope::Defaults, "start_keys", FACTORY_START_ID),
        Err("start-key-last".to_string())
    );
    // Switching it off in the profile, which follows the defaults.
    let work = Scope::Profile {
        id: "work".to_string(),
    };
    assert_eq!(
        remove_entry(&mut s, &work, "start_keys", FACTORY_START_ID),
        Err("start-key-last".to_string())
    );
    assert_eq!(
        set_value(
            &mut s,
            &Scope::Defaults,
            "start_keys",
            serde_json::json!([])
        ),
        Err("start-key-last".to_string())
    );
    assert_eq!(defaults_of(&s).start_keys.len(), 1);
}

#[test]
fn the_layers_check_start_and_hold_shortcuts_as_their_commands_do() {
    let mut s = layered();
    let twice = serde_json::json!([
        { "id": "a", "shortcut": "f13" },
        { "id": "b", "shortcut": "f13" }
    ]);
    assert_eq!(
        set_value(&mut s, &Scope::Defaults, "start_keys", twice),
        Err("start-key-shortcut-twice:f13".to_string())
    );
    // One of the whole app's shortcuts (`app_keys`).
    let paste = s.bindings["paste_last_transcript"].current_binding.clone();
    assert_eq!(
        set_entry(
            &mut s,
            &Scope::Defaults,
            "hold_keys",
            "x",
            serde_json::json!({ "id": "x", "shortcut": paste })
        ),
        Err("conflict:paste_last_transcript".to_string())
    );
    // Another shortcut on a start shortcut's combination.
    let mut cancel = defaults_of(&s).bindings["cancel"].clone();
    cancel.current_binding = defaults_of(&s).start_keys[0].shortcut.clone();
    assert_eq!(
        set_entry(
            &mut s,
            &Scope::Defaults,
            "bindings",
            "cancel",
            serde_json::to_value(cancel).unwrap()
        ),
        Err(format!("conflict:start_key:{FACTORY_START_ID}"))
    );
    // Accepted entries are entries of their own in a profile (not on
    // Linux, where F15 would need an end shortcut of its own).
    if crate::settings::system_platform() == KeyPlatform::Linux {
        return;
    }
    let work = Scope::Profile {
        id: "work".to_string(),
    };
    set_entry(
        &mut s,
        &work,
        "start_keys",
        "mine",
        serde_json::json!({ "id": "mine", "shortcut": "f15" }),
    )
    .expect("a free combination");
    let profile = s.profiles.iter().find(|p| p.id == "work").unwrap();
    assert!(profile.own_entries["start_keys"].own.contains("mine"));
    assert!(defaults_of(&s).start_keys.iter().all(|k| k.id != "mine"));
}

#[test]
fn the_start_ids_helper_lists_in_order() {
    assert_eq!(start_ids(&usual()), ["s"]);
}

// ---- How a recording ends ----------------------------------------------

use crate::end_keys::{fallback_end, find_end, resolve};

/// [`usual`] with the second hold shortcut pressing Enter and sending
/// context.
fn with_send() -> ProfileValues {
    let mut v = usual();
    v.hold_keys[1].append_text = "{Enter}".to_string();
    v.hold_keys[1].send_context = true;
    v
}

#[test]
fn releasing_a_hold_shortcut_ends_with_its_values_under_its_history_id() {
    let v = with_send();
    let end = resolve(&v, &EndChoice::Held("h2".into()), "hold_key:h2");
    assert_eq!(end.id, "hold:h2");
    assert_eq!(end.append_text, "{Enter}");
    assert!(end.send_context);
}

#[test]
fn as_a_start_shortcut_ends_with_its_end_else_its_hold_else_the_first_end() {
    let mut v = usual();
    let start = EndChoice::Start("s".into());
    assert_eq!(resolve(&v, &start, "start_key:s").id, "e1");
    v.end_keys.remove(0);
    assert_eq!(resolve(&v, &start, "start_key:s").id, "hold:h1");
    v.hold_keys.remove(0);
    assert_eq!(resolve(&v, &start, "start_key:s").id, "e2");
    let gone = EndChoice::Start("gone".into());
    assert_eq!(resolve(&usual(), &gone, "start_key:s").id, "e1");
}

#[test]
fn an_end_the_profile_lacks_ends_as_a_press_of_the_recordings_key() {
    let v = usual();
    let gone = EndChoice::Key("gone".into());
    assert_eq!(resolve(&v, &gone, "hold_key:h2").id, "hold:h2");
    assert_eq!(resolve(&v, &gone, "start_key:s").id, "e1");
    // The way out inserts and nothing more, whatever the keys append.
    let only = resolve(&v, &EndChoice::InsertOnly, "start_key:s");
    assert_eq!(only.id, crate::end_keys::INSERT_ONLY_ID);
    assert_eq!(only.append_text, "");
    assert!(!only.post_processes && only.prompt_id.is_empty());
    assert_eq!(
        crate::end_keys::find_end(&v, crate::end_keys::INSERT_ONLY_ID).map(|end| end.id),
        Some(crate::end_keys::INSERT_ONLY_ID.to_string()),
        "redoing it finds its end"
    );
    let gone_hold = EndChoice::Held("gone".into());
    assert_eq!(resolve(&v, &gone_hold, "hold_key:gone").id, "e1");
}

#[test]
fn an_end_is_found_by_its_history_id_also_from_before_hold_shortcuts() {
    let v = with_send();
    assert_eq!(
        find_end(&v, "hold:h2").map(|e| e.append_text),
        Some("{Enter}".into())
    );
    assert_eq!(find_end(&v, "e2").map(|e| e.id), Some("e2".into()));
    assert_eq!(
        find_end(&v, "held:transcribe").map(|e| e.id),
        Some("hold:h1".into())
    );
    assert_eq!(
        find_end(&v, "held:transcribe_with_post_process").map(|e| e.id),
        Some("hold:h2".into())
    );
    assert_eq!(find_end(&v, "held:other"), None);
    assert_eq!(find_end(&v, "hold:gone"), None);
}

#[test]
fn without_a_known_end_a_text_ends_as_the_first_start_shortcut() {
    let mut v = usual();
    assert_eq!(fallback_end(&v).id, "e1");
    v.start_keys.clear();
    assert_eq!(fallback_end(&v).id, "hold:h1");
    v.hold_keys.clear();
    assert_eq!(fallback_end(&v).id, "e1");
}

// ---- Migration -------------------------------------------------------

/// The combinations of the start shortcuts in [`old_store`].
const K1: &str = "ctrl+option+d";
const K2: &str = "ctrl+option+shift+d";

/// The values of a layer as 0.5.0 stored them, with `activation`.
fn old_layer(mut layer: serde_json::Value, activation: &str) -> serde_json::Value {
    let map = layer.as_object_mut().unwrap();
    map.remove("start_keys");
    map.remove("hold_keys");
    let bindings = map["bindings"].as_object_mut().unwrap();
    for (id, keys) in [
        (LEGACY_START_BINDINGS[0], K1),
        (LEGACY_START_BINDINGS[1], K2),
    ] {
        bindings.insert(
            id.to_string(),
            serde_json::json!({
                "id": id, "name": "", "description": "",
                "default_binding": keys, "current_binding": keys
            }),
        );
    }
    map.insert("shortcut_activation".into(), serde_json::json!(activation));
    map.insert(
        "hold_ends".into(),
        serde_json::json!({
            "transcribe": { "append_text": " ", "post_process": false, "send_context": false },
            "transcribe_with_post_process": { "append_text": "\\n", "post_process": true, "send_context": true }
        }),
    );
    layer
}

/// A store of 0.5.0: the flat values and the defaults with `activation`,
/// post-processing `post_process`, and a profile "work" with its own
/// "Toggle" and its own start shortcut.
fn old_store(activation: &str, post_process: bool) -> serde_json::Value {
    let mut settings = get_default_settings();
    settings.post_process_mode = if post_process {
        crate::settings::PostProcessMode::WithInstructionKey
    } else {
        crate::settings::PostProcessMode::Never
    };
    let defaults = serde_json::to_value(ProfileValues::from_settings(&settings)).unwrap();
    let mut stored = old_layer(serde_json::to_value(&settings).unwrap(), activation);
    let map = stored.as_object_mut().unwrap();
    map.insert(
        "default_values".into(),
        old_layer(defaults.clone(), activation),
    );
    map.insert("active_profile_id".into(), serde_json::json!("default"));
    let mut work = old_layer(defaults, "toggle");
    work["bindings"][LEGACY_START_BINDINGS[0]]["current_binding"] = serde_json::json!("f13");
    map.insert(
        "profiles".into(),
        serde_json::json!([{
            "id": "work", "name": "Arbeit", "apps": [],
            "values": work,
            "own": ["shortcut_activation"],
            "own_entries": { "bindings": { "own": ["transcribe"], "off": [] } }
        }]),
    );
    stored
}

fn migrated(stored: &serde_json::Value) -> AppSettings {
    let mut s: AppSettings = serde_json::from_value(stored.clone()).expect("the store loads");
    assert!(crate::end_keys::migrate_on(&mut s, stored, MAC));
    s
}

fn hold(id: &str, shortcut: &str, append: &str, ctx: bool) -> EndKey {
    EndKey {
        append_text: append.to_string(),
        send_context: ctx,
        ..key(id, shortcut)
    }
}

fn old_holds() -> Vec<EndKey> {
    vec![
        hold(HOLD_DIRECT_ID, K1, " ", false),
        hold(HOLD_POST_ID, K2, "\\n", true),
    ]
}

#[test]
fn from_auto_both_start_shortcuts_and_both_hold_ends_carry_over() {
    let s = migrated(&old_store("hold_or_toggle", true));
    let starts = vec![start(FACTORY_START_ID, K1), start(SECOND_START_ID, K2)];
    assert_eq!(s.start_keys, starts);
    assert_eq!(s.hold_keys, old_holds());
    let defaults = s.default_values.as_ref().unwrap();
    assert_eq!(defaults.start_keys, starts);
    assert_eq!(defaults.hold_keys, old_holds());
}

#[test]
fn from_auto_a_second_start_shortcut_that_was_not_taken_does_not_start() {
    let s = migrated(&old_store("hold_or_toggle", false));
    assert_eq!(s.start_keys, vec![start(FACTORY_START_ID, K1)]);
    assert_eq!(s.hold_keys, old_holds());
}

#[test]
fn from_hold_only_hold_shortcuts() {
    let s = migrated(&old_store("push_to_talk", true));
    assert!(s.start_keys.is_empty());
    assert_eq!(s.hold_keys, old_holds());
}

#[test]
fn from_toggle_only_start_shortcuts() {
    let s = migrated(&old_store("toggle", true));
    assert_eq!(
        s.start_keys,
        vec![start(FACTORY_START_ID, K1), start(SECOND_START_ID, K2)]
    );
    assert!(s.hold_keys.is_empty());
}

#[test]
fn handys_push_to_talk_switch_counts_as_hold() {
    let mut stored = old_store("push_to_talk", true);
    let map = stored.as_object_mut().unwrap();
    map.remove("shortcut_activation");
    map.insert("push_to_talk".into(), serde_json::json!(true));
    map.insert("default_values".into(), serde_json::Value::Null);
    map.insert("profiles".into(), serde_json::json!([]));
    let s = migrated(&stored);
    assert!(s.start_keys.is_empty());
    assert_eq!(s.hold_keys, old_holds());
}

#[test]
fn the_old_start_bindings_go_everywhere() {
    let s = migrated(&old_store("hold_or_toggle", true));
    let all = std::iter::once(&s.bindings)
        .chain(s.default_values.iter().map(|v| &v.bindings))
        .chain(s.profiles.iter().map(|p| &p.values.bindings));
    for bindings in all {
        for legacy in LEGACY_START_BINDINGS {
            assert!(!bindings.contains_key(legacy), "{legacy}");
        }
    }
    let work = &s.profiles[0];
    assert!(
        work.own_entries
            .get("bindings")
            .is_none_or(|e| !e.own.contains("transcribe")),
        "{:?}",
        work.own_entries
    );
}

#[test]
fn a_profile_with_its_own_start_values_follows_the_defaults() {
    let s = migrated(&old_store("hold_or_toggle", true));
    let work = &s.profiles[0];
    let defaults = s.default_values.as_ref().unwrap();
    assert_eq!(work.values.start_keys, defaults.start_keys);
    assert_eq!(work.values.hold_keys, defaults.hold_keys);
    assert!(!work.own.contains("shortcut_activation"));
    assert!(!work.own_entries.contains_key("start_keys"));
    assert!(!work.own_entries.contains_key("hold_keys"));
}

#[test]
fn the_step_to_start_and_hold_shortcuts_runs_once() {
    for activation in ["hold_or_toggle", "push_to_talk", "toggle"] {
        let s = migrated(&old_store(activation, true));
        let written = serde_json::to_value(&s).unwrap();
        let mut again: AppSettings = serde_json::from_value(written.clone()).unwrap();
        assert!(
            !crate::end_keys::migrate_on(&mut again, &written, MAC),
            "{activation}"
        );
        assert_eq!(again.start_keys, s.start_keys);
        assert_eq!(again.hold_keys, s.hold_keys);
        assert_eq!(again.profiles, s.profiles);
    }
}

#[test]
fn an_old_profile_file_imports_with_the_defaults_start_and_hold_shortcuts() {
    let mut settings = get_default_settings();
    crate::profiles::ensure_profiles(&mut settings);
    let mut file_values = old_layer(
        serde_json::to_value(ProfileValues::from_settings(&settings)).unwrap(),
        "toggle",
    );
    file_values["bindings"][LEGACY_START_BINDINGS[0]]["current_binding"] = serde_json::json!("f13");
    let file = serde_saphyr::to_string(&serde_json::json!({
        "version": 1,
        "profile": { "id": "w", "name": "W", "values": file_values }
    }))
    .unwrap();
    let mut values: ProfileValues =
        serde_json::from_value(file_values.clone()).expect("the file's values load");
    crate::end_keys::prepare_import_on(&file, &mut values, MAC);
    crate::profile_transfer::prepare_import_values(&file, &mut values, &settings);
    for legacy in LEGACY_START_BINDINGS {
        assert!(!values.bindings.contains_key(legacy), "{legacy}");
    }
    let defaults = crate::profiles::default_values(&settings);
    assert_eq!(values.start_keys, defaults.start_keys);
    assert_eq!(values.hold_keys, defaults.hold_keys);
}

// ---- Variant b (user, 2026-11-26) ----------------------------------------

/// A hold shortcut of variant b: no box, `append` and `ctx`.
fn hold_b(id: &str, shortcut: &str, append: &str, ctx: bool) -> EndKey {
    EndKey {
        id: id.to_string(),
        shortcut: shortcut.to_string(),
        append_text: append.to_string(),
        send_context: ctx,
        ..Default::default()
    }
}

#[test]
fn variant_bs_hold_shortcuts_are_named_by_what_they_append() {
    assert_eq!(
        variant_b_hold_keys_on(MAC),
        vec![
            hold_b(HOLD_SPACE_ID, "ctrl+space", " ", true),
            hold_b(HOLD_NO_SPACE_ID, "ctrl+shift+space", "", true),
        ]
    );
    assert_eq!(
        variant_b_hold_keys_on(KeyPlatform::Windows),
        vec![
            hold_b(HOLD_SPACE_ID, "ctrl+space", "", false),
            hold_b(HOLD_NO_SPACE_ID, "ctrl+shift+space", "", false),
        ]
    );
    assert_eq!(
        variant_b_hold_keys_on(KeyPlatform::Linux),
        vec![
            hold_b(HOLD_SPACE_ID, "ctrl+alt+space", "", false),
            hold_b(HOLD_NO_SPACE_ID, "ctrl+alt+shift+space", "", false),
        ]
    );
}

/// ⌃Space start and hold, ⌃⇧Space hold, an end on ⌃Space, ⇥ instructs.
fn variant_b() -> ProfileValues {
    ProfileValues {
        start_keys: vec![start("s", "ctrl+space")],
        hold_keys: vec![
            hold_b("h1", "ctrl+space", " ", true),
            hold_b("h2", "ctrl+shift+space", "", true),
        ],
        end_keys: vec![hold_b("e1", "ctrl+space", " ", true)],
        instruction_keys: vec![hold_b("tab", "tab", " ", true)],
        ..ProfileValues::default()
    }
}

#[test]
fn remote_post_processing_toggles_as_an_instruction_key_without_an_instruction() {
    let values = variant_b();
    assert_eq!(
        remote_toggle(&values, false),
        Some(("start_key:s".to_string(), EndChoice::Start("s".to_string())))
    );
    assert_eq!(
        remote_toggle(&values, true),
        Some((
            "start_key:s".to_string(),
            EndChoice::Start("s".to_string()).with_instruction_key()
        ))
    );
    let holds_only = ProfileValues {
        start_keys: Vec::new(),
        ..variant_b()
    };
    assert_eq!(
        remote_toggle(&holds_only, true),
        Some((
            "hold_key:h1".to_string(),
            EndChoice::Held("h1".to_string()).with_instruction_key()
        ))
    );
}

#[test]
fn the_post_processing_service_ends_as_an_instruction_key_without_an_instruction() {
    let values = variant_b();
    assert_eq!(
        service_end(&values, true),
        Some(EndChoice::Start("s".to_string()).with_instruction_key())
    );
    assert_eq!(
        service_end(&values, false),
        Some(EndChoice::Start("s".to_string()))
    );
    // Its key: the first hold shortcut with a combination of its own,
    // as the post-processing hold shortcut was out of the box.
    assert_eq!(
        service_start_binding(&values, true).as_deref(),
        Some("hold_key:h2")
    );
}

#[test]
fn a_start_shortcuts_combination_is_an_instruction_key_while_they_are_taken() {
    let mut values = variant_b();
    values.instruction_keys[0].shortcut = "ctrl+shift+space".to_string();
    let taken = roles_of(&values, "hold_key:h2", true);
    assert_eq!(taken.instruction.as_deref(), Some("tab"));
    assert_eq!(taken.hold.as_deref(), Some("h2"));
    assert_eq!(roles_of(&values, "hold_key:h2", false).instruction, None);
    assert_eq!(roles_of(&values, "start_key:s", true).instruction, None);
}

/// Linux (user, 2026-11-28): a new installation's Ctrl+Alt+Shift+Space
/// holds without a recording and instructs during one, as instruction
/// shortcuts are taken there too (`instruction_keys::taken`).
#[test]
fn on_linux_the_second_factory_combination_instructs_during_a_recording() {
    let linux = KeyPlatform::Linux;
    let mut settings = crate::settings::get_default_settings();
    settings.start_keys = factory_start_keys_on(linux);
    settings.hold_keys = factory_hold_keys_on(linux);
    settings.instruction_keys = crate::instruction_keys::factory_instruction_keys_on(linux);
    let values = ProfileValues::from_settings(&settings);
    let taken = crate::instruction_keys::taken(&settings);
    let second = roles_of(&values, &hold_binding_id(HOLD_NO_SPACE_ID), taken);
    assert_eq!(
        second.instruction.as_deref(),
        Some(crate::instruction_keys::LINUX_FACTORY_ID)
    );
    assert_eq!(second.hold.as_deref(), Some(HOLD_NO_SPACE_ID));
    assert_eq!(second.start, None);
    let first = roles_of(&values, &start_binding_id(FACTORY_START_ID), taken);
    assert_eq!(first.instruction, None);
    assert_eq!(first.start.as_deref(), Some(FACTORY_START_ID));
}

// ---- Storing the resets of a backend switch (review 2026-12-05, no. 33) ----

/// A start shortcut, a hold shortcut and a plain binding reset as
/// planned; a hold shortcut changed meanwhile and another writer's field
/// stay as stored.
#[test]
fn planned_resets_change_only_their_shortcuts_and_only_while_unchanged() {
    let mut read = get_default_settings();
    read.start_keys = vec![start("start", "fn+space")];
    read.hold_keys = vec![key("hold", "fn+shift+space"), key("other", "fn+f5")];
    let cycle = read.bindings["cycle_profile"].clone();
    read.bindings
        .get_mut("cycle_profile")
        .unwrap()
        .current_binding = "fn+l".into();

    let mut planned = read.clone();
    planned.start_keys[0].shortcut = "ctrl+space".into();
    planned.hold_keys[0].shortcut = "ctrl+shift+space".into();
    planned.hold_keys[1].shortcut = "ctrl+f5".into();
    planned
        .bindings
        .insert("cycle_profile".into(), cycle.clone());

    let mut stored = read.clone();
    stored.hold_keys[1].shortcut = "alt+f5".into();
    stored.selected_model = "parakeet-tdt-0.6b-v3".into();

    let reset: Vec<String> = vec![
        start_binding_id("start"),
        hold_binding_id("hold"),
        hold_binding_id("other"),
        "cycle_profile".into(),
    ];
    let carried = keep_planned_resets(&mut stored, &read, &planned, &reset);

    assert_eq!(
        carried,
        [
            start_binding_id("start"),
            hold_binding_id("hold"),
            "cycle_profile".to_string()
        ]
    );
    assert_eq!(stored.start_keys[0].shortcut, "ctrl+space");
    assert_eq!(stored.hold_keys[0].shortcut, "ctrl+shift+space");
    assert_eq!(stored.hold_keys[1].shortcut, "alt+f5", "changed meanwhile");
    assert_eq!(
        stored.bindings["cycle_profile"].current_binding,
        cycle.current_binding
    );
    assert_eq!(stored.selected_model, "parakeet-tdt-0.6b-v3");
}
