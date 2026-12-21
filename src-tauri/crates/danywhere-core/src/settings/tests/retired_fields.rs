//! Settings an older version stored and this one no longer has: a file
//! that still holds one loads as it did, with every other value kept, and
//! the app writes it no more.

use super::super::testing::MemoryFile;
use super::super::*;

/// The switch "Experimental Features" went in 0.2.0 (its settings are on
/// the page Debug since); its field `experimental_enabled` stayed in the
/// settings until it went too.
const EXPERIMENTAL: &str = "experimental_enabled";

/// The factory settings as a file holds them, changed in a few values so
/// that a value lost on the way shows, and with the retired switch on.
fn store_with_the_experimental_switch() -> serde_json::Value {
    let mut stored = serde_json::to_value(get_default_settings()).unwrap();
    let map = stored.as_object_mut().unwrap();
    map.insert(EXPERIMENTAL.into(), serde_json::json!(true));
    map.insert("debug_mode".into(), serde_json::json!(true));
    map.insert("history_limit".into(), serde_json::json!(42));
    map.insert("app_language".into(), serde_json::json!("de"));
    map.insert("lazy_stream_close".into(), serde_json::json!(true));
    stored
}

#[test]
fn a_file_with_the_experimental_switch_still_loads_with_every_other_value() {
    let stored = store_with_the_experimental_switch();
    let file = MemoryFile::holding(stored.clone());
    let settings = load(&file);

    assert!(settings.debug_mode);
    assert_eq!(settings.history_limit, 42);
    assert_eq!(settings.app_language, "de");
    assert!(settings.lazy_stream_close);

    // Everything else loads as from the same file without the switch.
    let mut without = stored;
    without.as_object_mut().unwrap().remove(EXPERIMENTAL);
    let plain = load(&MemoryFile::holding(without));
    let written = |settings: &AppSettings| {
        let mut value = serde_json::to_value(settings).unwrap();
        value.as_object_mut().unwrap().remove(EXPERIMENTAL);
        value
    };
    assert_eq!(written(&settings), written(&plain));
}

#[test]
fn the_settings_have_no_experimental_switch_any_more() {
    let factory = serde_json::to_value(get_default_settings()).unwrap();
    assert!(
        factory.get(EXPERIMENTAL).is_none(),
        "the factory settings write {EXPERIMENTAL}"
    );

    let file = MemoryFile::holding(store_with_the_experimental_switch());
    let settings = load(&file);
    let written = serde_json::to_value(&settings).unwrap();
    assert!(
        written.get(EXPERIMENTAL).is_none(),
        "a loaded file writes {EXPERIMENTAL} back"
    );
}
