//! A salvaged store is no new installation: where neither copy of its end
//! or hold shortcuts can be read, they take the lists an installation from
//! before the simple workflow holds (`end_keys::variant_b_end_keys_on`,
//! `start_keys::variant_b_hold_keys_on`), never the one combination of a
//! new installation, which would send a tapped dictation to the provider.

use super::super::super::*;
use super::as_json;
use crate::end_keys::{variant_b_end_keys_on, FactoryEndNames};
use crate::profiles::ProfileValues;
use crate::start_keys::variant_b_hold_keys_on;
use serde_json::{json, Value};

fn mac() -> SystemFacts {
    SystemFacts {
        platform: Some(KeyPlatform::Macos),
        ..SystemFacts::default()
    }
}

/// An installation of before on macOS that never changed its shortcuts.
fn older_store() -> (AppSettings, Value) {
    let facts = mac();
    let mut s = get_default_settings_for(&facts);
    s.onboarding_completed = true;
    s.end_keys = variant_b_end_keys_on(
        KeyPlatform::Macos,
        &FactoryEndNames::for_locale(&s.app_language),
    );
    s.hold_keys = variant_b_hold_keys_on(KeyPlatform::Macos);
    s.default_values = Some(ProfileValues::from_settings(&s));
    let (s, _) = loaded_with(&facts, Some(as_json(&s)));
    let json = as_json(&s);
    (s, json)
}

#[test]
fn unreadable_lists_take_the_lists_of_before() {
    let (older, mut store) = older_store();
    for field in ["end_keys", "hold_keys"] {
        store[field] = json!(4711);
        store["default_values"][field] = json!(4711);
    }
    let (loaded, _) = loaded_with(&mac(), Some(store));
    assert_eq!(json!(loaded.end_keys), json!(older.end_keys));
    assert_eq!(json!(loaded.hold_keys), json!(older.hold_keys));
}

#[test]
fn an_unreadable_entry_takes_its_value_of_before() {
    let (older, mut store) = older_store();
    for (field, id) in [("end_keys", "direct_enter"), ("hold_keys", "hold_no_space")] {
        for copy in [None, Some("default_values")] {
            let list = match copy {
                Some(key) => &mut store[key][field],
                None => &mut store[field],
            };
            let entry = list
                .as_array_mut()
                .expect("a list")
                .iter_mut()
                .find(|entry| entry["id"] == id)
                .unwrap_or_else(|| panic!("{id}"));
            entry["post_processes"] = json!("future-step-4711");
        }
    }
    let (loaded, _) = loaded_with(&mac(), Some(store));
    assert_eq!(json!(loaded.end_keys), json!(older.end_keys));
    assert_eq!(json!(loaded.hold_keys), json!(older.hold_keys));
}
