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

/// Where nothing says that DanyWhere was here before, a missing limit takes
/// the default where the rest of the file reads, and deletes nothing where
/// something else in it is damaged.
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

/// Every choice of the limits a file lacks, the others chosen.
#[test]
fn each_missing_limit_deletes_nothing_beside_what_an_earlier_run_left() {
    let chosen = [json!("mb_100"), json!("days3"), json!("days_7")];
    let defaults = [json!("mb_500"), json!("preserve_limit"), json!("forever")];
    for earlier_run in [true, false] {
        for missing in 1..8 {
            let mut stored = stored_with("sound_theme", json!("marimba"));
            let mut expected = chosen.clone();
            for (index, name) in LIMITS.into_iter().enumerate() {
                if missing & (1 << index) == 0 {
                    stored[name] = chosen[index].clone();
                    continue;
                }
                stored.as_object_mut().unwrap().remove(name);
                expected[index] = if earlier_run {
                    unlimited()[index].clone()
                } else {
                    defaults[index].clone()
                };
            }
            let file = Beside {
                file: MemoryFile::holding(stored),
                earlier_run,
            };
            let case = format!("{missing:03b}, earlier run: {earlier_run}");
            assert_eq!(limits(&load(&file)), json!(expected), "{case}");
            assert_eq!(limits(&load(&file)), json!(expected), "{case}, again");
            let written = file.read().unwrap();
            for (name, limit) in LIMITS.into_iter().zip(&expected) {
                if earlier_run {
                    assert_eq!(&written[name], limit, "{case}: {name} as stored");
                }
            }
        }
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

/// A file beside what an earlier run left, or where nothing did.
struct Beside {
    file: MemoryFile,
    earlier_run: bool,
}

impl SettingsFile for Beside {
    fn read(&self) -> Option<Value> {
        self.file.read()
    }

    fn write(&self, value: Value) {
        self.file.write(value);
    }

    fn earlier_run(&self) -> bool {
        self.earlier_run
    }
}

#[test]
fn a_file_that_holds_nothing_deletes_nothing_except_a_new_installations() {
    for earlier_run in [true, false] {
        let file = Beside {
            file: MemoryFile::default(),
            earlier_run,
        };
        let expected = if earlier_run {
            unlimited()
        } else {
            json!(["mb_500", "preserve_limit", "forever"])
        };
        assert_eq!(limits(&load(&file)), expected, "{earlier_run}");
        // The same where a change comes before any read.
        let file = Beside {
            file: MemoryFile::default(),
            earlier_run,
        };
        update(&file, |settings| {
            settings.autostart_enabled = true;
            Ok(())
        })
        .unwrap();
        assert_eq!(limits(&load(&file)), expected, "{earlier_run}, changed");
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
    load(&Beside {
        file: MemoryFile::default(),
        earlier_run: true,
    });
    let log = crate::log_capture::mine()[before..].join("\n");
    assert!(log.contains("recording_storage_limit"), "{log}");
}
