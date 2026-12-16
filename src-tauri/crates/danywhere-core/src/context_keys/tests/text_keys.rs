//! "Add to Text" on T: ⌃⇧T on macOS out of the box, and a store of a build
//! in between, which gave it ⌃⇧X, moves to ⌃⇧T once where it still has the
//! combination it came with and ⌃⇧T is free. Windows and Linux keep
//! Alt+Shift+X.

use super::*;

const MAC: KeyPlatform = KeyPlatform::Macos;
const EARLIER: &str = "ctrl+shift+x";
const NOW: &str = "ctrl+shift+t";

fn mac() -> SystemFacts {
    facts_on(MAC)
}

/// A store a build in between wrote on macOS: "Add to Text" with ⌃⇧X as
/// its factory combination, changed by `change` first.
fn store_between(change: impl FnOnce(&mut AppSettings)) -> serde_json::Value {
    let mut s = get_default_settings_for(&mac());
    crate::profiles::ensure_profiles(&mut s);
    let text = s.bindings.get_mut(ADD_TEXT_BINDING).expect("add to text");
    text.default_binding = EARLIER.to_string();
    text.current_binding = EARLIER.to_string();
    change(&mut s);
    let json = serde_json::to_value(&s).expect("serializes");
    assert_eq!(
        json["bindings"][ADD_TEXT_BINDING]["default_binding"],
        EARLIER
    );
    json
}

fn read_on_mac(stored: serde_json::Value) -> AppSettings {
    crate::settings::loaded_for(&mac(), stored)
}

/// "Add to Text"'s keys and its factory keys.
fn text_of(s: &AppSettings) -> (String, String) {
    let text = &s.bindings[ADD_TEXT_BINDING];
    (text.current_binding.clone(), text.default_binding.clone())
}

fn pair(current: &str, default: &str) -> (String, String) {
    (current.to_string(), default.to_string())
}

/// A second start with what the first one read changes nothing.
fn second_start_changes_nothing(s: &AppSettings) {
    let once = serde_json::to_value(s).expect("serializes");
    let twice = serde_json::to_value(read_on_mac(once.clone())).expect("serializes");
    assert_eq!(
        once["bindings"], twice["bindings"],
        "the second start changed the shortcuts"
    );
    assert_eq!(once["default_values"], twice["default_values"]);
    assert_eq!(once["profiles"], twice["profiles"]);
}

/// The defaults' values and the flat ones changed by `change`.
fn defaults_changed(s: &mut AppSettings, change: impl FnOnce(&mut ProfileValues)) {
    let mut values = crate::profiles::default_values(s);
    change(&mut values);
    values.apply_to(s);
    s.default_values = Some(values);
}

/// One more profile, "Arbeit", whose `field` differs from the defaults
/// by `change`.
fn profile_changed(s: &mut AppSettings, field: &str, change: impl FnOnce(&mut ProfileValues)) {
    let defaults = crate::profiles::default_values(s);
    let mut values = defaults.clone();
    change(&mut values);
    let mut work = Profile::new(PROFILE, "Arbeit", values);
    crate::profile_layers::own_where_different(&mut work, &defaults, field);
    s.profiles.push(work);
}

#[test]
fn a_new_installation_on_macos_adds_to_text_with_ctrl_shift_t() {
    let s = get_default_settings_for(&mac());
    assert_eq!(text_of(&s), pair(NOW, NOW));
    assert_eq!(factory_add_text_keys(MAC), NOW);
}

#[test]
fn windows_and_linux_keep_alt_shift_x() {
    for platform in [KeyPlatform::Windows, KeyPlatform::Linux] {
        assert_eq!(factory_add_text_keys(platform), "alt+shift+x");
        let s = get_default_settings_for(&facts_on(platform));
        assert_eq!(text_of(&s), pair("alt+shift+x", "alt+shift+x"));
        // A store of theirs isn't touched.
        let stored = serde_json::to_value(&s).expect("serializes");
        let read = crate::settings::loaded_for(&facts_on(platform), stored);
        assert_eq!(text_of(&read), pair("alt+shift+x", "alt+shift+x"));
    }
}

#[test]
fn no_other_shortcut_has_ctrl_shift_t_out_of_the_box_on_macos() {
    let mut s = get_default_settings_for(&mac());
    crate::profiles::ensure_profiles(&mut s);
    let values = crate::app_keys::values_to_check(&s);
    assert!(free_in(NOW, &values, &[ADD_TEXT_BINDING]));
    // Nor does a store of a released version get it taken.
    let stored = old_store_on(&mac(), |_| {}, |_| {});
    let read = read_on_mac(stored);
    assert_eq!(text_of(&read), pair(NOW, NOW));
}

#[test]
fn a_store_between_with_ctrl_shift_x_as_it_came_gets_ctrl_shift_t() {
    let s = read_on_mac(store_between(|_| {}));
    assert_eq!(text_of(&s), pair(NOW, NOW));
    for values in s
        .default_values
        .iter()
        .chain(s.profiles.iter().map(|p| &p.values))
    {
        assert!(!values.bindings.contains_key(ADD_TEXT_BINDING));
    }
    second_start_changes_nothing(&s);
}

#[test]
fn a_combination_of_the_persons_own_stays() {
    let s = read_on_mac(store_between(|s| {
        s.bindings
            .get_mut(ADD_TEXT_BINDING)
            .unwrap()
            .current_binding = "ctrl+alt+y".to_string();
    }));
    assert_eq!(text_of(&s), pair("ctrl+alt+y", NOW));
    second_start_changes_nothing(&s);
}

#[test]
fn an_empty_combination_stays_empty() {
    let s = read_on_mac(store_between(|s| {
        s.bindings
            .get_mut(ADD_TEXT_BINDING)
            .unwrap()
            .current_binding = String::new();
    }));
    assert_eq!(text_of(&s), pair("", NOW));
    second_start_changes_nothing(&s);
}

#[test]
fn ctrl_shift_t_on_a_shortcut_of_the_whole_app_keeps_ctrl_shift_x() {
    let s = read_on_mac(store_between(|s| {
        s.bindings
            .get_mut(COPY_LAST_BINDING)
            .unwrap()
            .current_binding = NOW.to_string();
    }));
    assert_eq!(text_of(&s), pair(EARLIER, NOW));
    assert_eq!(s.bindings[COPY_LAST_BINDING].current_binding, NOW);
    second_start_changes_nothing(&s);
}

#[test]
fn ctrl_shift_t_on_a_start_shortcut_of_the_defaults_keeps_ctrl_shift_x() {
    let s = read_on_mac(store_between(|s| {
        defaults_changed(s, |values| values.start_keys[0].shortcut = NOW.to_string());
    }));
    assert_eq!(text_of(&s), pair(EARLIER, NOW));
    let defaults = s.default_values.as_ref().expect("defaults");
    assert_eq!(defaults.start_keys[0].shortcut, NOW);
    second_start_changes_nothing(&s);
}

#[test]
fn ctrl_shift_t_on_an_end_shortcut_of_one_profile_keeps_ctrl_shift_x() {
    let s = read_on_mac(store_between(|s| {
        profile_changed(s, "end_keys", |values| {
            let mut end = values.end_keys[0].clone();
            end.id = "end_1795307930035".to_string();
            end.shortcut = NOW.to_string();
            values.end_keys.push(end);
        });
    }));
    assert_eq!(text_of(&s), pair(EARLIER, NOW));
    let work = s
        .profiles
        .iter()
        .find(|p| p.id == PROFILE)
        .expect("profile");
    assert!(work.values.end_keys.iter().any(|end| end.shortcut == NOW));
    second_start_changes_nothing(&s);
}

#[test]
fn a_store_of_a_released_version_gets_ctrl_shift_t_unless_it_is_taken() {
    let stored = serde_json::to_value({
        let mut s = get_default_settings_for(&mac());
        crate::profiles::ensure_profiles(&mut s);
        s.bindings.remove(ADD_TEXT_BINDING);
        s
    })
    .expect("serializes");
    let s = read_on_mac(stored);
    assert_eq!(text_of(&s), pair(NOW, NOW));
    second_start_changes_nothing(&s);

    let stored = serde_json::to_value({
        let mut s = get_default_settings_for(&mac());
        crate::profiles::ensure_profiles(&mut s);
        s.bindings.remove(ADD_TEXT_BINDING);
        profile_changed(&mut s, "start_keys", |values| {
            values.start_keys[0].shortcut = NOW.to_string()
        });
        s
    })
    .expect("serializes");
    let s = read_on_mac(stored);
    assert_eq!(text_of(&s), pair("", NOW));
    second_start_changes_nothing(&s);
}
