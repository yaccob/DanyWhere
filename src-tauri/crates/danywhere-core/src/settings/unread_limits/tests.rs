use super::*;
use crate::settings::migrations::loaded;
use crate::settings::testing::MemoryFile;
use crate::settings::{get_default_settings, load, update, SettingsFile};
use serde_json::json;

fn limits(settings: &AppSettings) -> Value {
    json!([
        settings.recording_storage_limit,
        settings.recording_retention_period,
        settings.history_keep_for,
    ])
}

fn unlimited() -> Value {
    json!(["unlimited", "never", "forever"])
}

/// The factory's settings as stored, with `name` holding `value`.
fn stored_with(name: &str, value: Value) -> Value {
    let mut stored = serde_json::to_value(get_default_settings()).unwrap();
    stored[name] = value;
    stored
}

#[test]
fn each_limit_that_cant_be_read_deletes_nothing_and_the_others_stay() {
    for (index, name) in LIMITS.into_iter().enumerate() {
        for value in [json!("days_14"), json!(7), json!(null), json!({ "a": 1 })] {
            let mut expected = json!(["mb_100", "days3", "days_7"]);
            let mut stored = stored_with(name, value.clone());
            for (other, limit) in LIMITS.into_iter().zip(expected.as_array().unwrap()) {
                if other != name {
                    stored[other] = limit.clone();
                }
            }
            expected[index] = unlimited()[index].clone();
            let (settings, changed) = loaded(Some(stored));
            assert_eq!(limits(&settings), expected, "{name} {value}");
            assert!(changed, "{name} {value}: written back");
        }
    }
}

/// A missing limit takes the default where the rest of the file reads, and
/// deletes nothing where something else in it is damaged.
#[test]
fn a_missing_limit_takes_the_default_only_in_a_file_that_reads() {
    for (theme, expected) in [
        (
            stored_with("a", json!(0))["sound_theme"].take(),
            json!(["mb_500", "preserve_limit", "forever"]),
        ),
        (json!(5), unlimited()),
    ] {
        let mut stored = stored_with("sound_theme", theme.clone());
        for name in LIMITS {
            stored.as_object_mut().unwrap().remove(name);
        }
        let (settings, _) = loaded(Some(stored));
        assert_eq!(limits(&settings), expected, "{theme}");
    }
}

/// Beside other damage a readable limit stays the person's.
#[test]
fn a_readable_limit_stays_beside_damage() {
    let mut stored = stored_with("sound_theme", json!(5));
    stored["recording_storage_limit"] = json!("mb_100");
    stored["history_keep_for"] = json!("days_7");
    let (settings, _) = loaded(Some(stored));
    assert_eq!(limits(&settings)[0], json!("mb_100"));
    assert_eq!(limits(&settings)[2], json!("days_7"));
}

#[test]
fn settings_that_are_no_object_delete_nothing() {
    for stored in [json!("text"), json!(null), json!(["a"]), json!(3)] {
        let (settings, _) = loaded(Some(stored.clone()));
        assert_eq!(limits(&settings), unlimited(), "{stored}");
    }
}

/// A file no settings could be read from holds none; a new installation's
/// holds none either and gets the defaults.
struct NoneRead {
    file: MemoryFile,
    unreadable: bool,
}

impl SettingsFile for NoneRead {
    fn read(&self) -> Option<Value> {
        self.file.read()
    }

    fn write(&self, value: Value) {
        self.file.write(value);
    }

    fn was_unreadable(&self) -> bool {
        self.unreadable
    }
}

#[test]
fn an_unreadable_file_deletes_nothing_and_a_new_one_has_the_defaults() {
    for unreadable in [true, false] {
        let file = NoneRead {
            file: MemoryFile::default(),
            unreadable,
        };
        let expected = if unreadable {
            unlimited()
        } else {
            json!(["mb_500", "preserve_limit", "forever"])
        };
        assert_eq!(limits(&load(&file)), expected, "{unreadable}");
        // The same where a change comes before any read.
        let file = NoneRead {
            file: MemoryFile::default(),
            unreadable,
        };
        update(&file, |settings| {
            settings.autostart_enabled = true;
            Ok(())
        })
        .unwrap();
        assert_eq!(limits(&load(&file)), expected, "{unreadable}, changed");
        // A choice made then holds.
        update(&file, |settings| {
            settings.recording_storage_limit = RecordingStorageLimit::Mb100;
            Ok(())
        })
        .unwrap();
        assert_eq!(
            load(&file).recording_storage_limit,
            RecordingStorageLimit::Mb100
        );
    }
}

/// The log names the setting and why, never the value.
#[test]
fn the_log_names_the_unread_setting_and_not_its_value() {
    crate::log_capture::start();
    let lines_of = |stored: Value| {
        let before = crate::log_capture::mine().len();
        loaded(Some(stored));
        let lines = crate::log_capture::mine();
        lines[before..].join("\n")
    };
    for name in LIMITS {
        let log = lines_of(stored_with(name, json!("made-up-value")));
        assert!(
            log.contains(&format!(
                "The setting '{name}' can't be read, so it deletes"
            )),
            "{log}"
        );
        assert!(!log.contains("made-up-value"), "{log}");
    }
    let log = lines_of(stored_with("sound_theme", json!(5)));
    assert!(!log.contains("deletes nothing"), "{log}");
    let before = crate::log_capture::mine().len();
    load(&NoneRead {
        file: MemoryFile::default(),
        unreadable: true,
    });
    let log = crate::log_capture::mine()[before..].join("\n");
    assert!(log.contains("recording_storage_limit"), "{log}");
}
