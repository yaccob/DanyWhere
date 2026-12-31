//! DanyWhere: settings that a version with transcribe.cpp stored. The
//! switches between transcribe.cpp and Sharplight are gone, and so are the
//! marks of their one-time changes; whatever a store says about them, its
//! owner dictates on this computer, through the speech helper.

use std::sync::Mutex;

use danywhere_core::settings::{self, SettingsFile};
use serde_json::{json, Value};

use super::*;

/// A settings file in memory.
struct Store(Mutex<Value>);

impl SettingsFile for Store {
    fn read(&self) -> Option<Value> {
        Some(self.0.lock().unwrap().clone())
    }

    fn write(&self, value: Value) {
        *self.0.lock().unwrap() = value;
    }
}

/// The switches and marks an older version stored: what 0.9.9 wrote, then
/// 0.9.10 and what `main` wrote until transcribe.cpp was gone, as they came
/// out of the box, with both switches switched off and with one of them off.
fn older_stores() -> Vec<(&'static str, Value)> {
    vec![
        ("none of them, before there were any", json!({})),
        (
            "0.9.9 on Windows and Linux",
            json!({
                "recognition_through_sharplight": false,
                "whisper_through_sharplight": false,
            }),
        ),
        (
            "0.9.10 out of the box",
            json!({
                "recognition_through_sharplight": true,
                "whisper_through_sharplight": false,
                "recognition_stage_c_applied": true,
            }),
        ),
        (
            "0.9.10, switched off by hand",
            json!({
                "recognition_through_sharplight": false,
                "whisper_through_sharplight": false,
                "recognition_stage_c_applied": true,
            }),
        ),
        (
            "main out of the box",
            json!({
                "recognition_through_sharplight": true,
                "whisper_through_sharplight": true,
                "recognition_stage_c_applied": true,
                "whisper_on_applied": true,
            }),
        ),
        (
            "main, both switched off by hand",
            json!({
                "recognition_through_sharplight": false,
                "whisper_through_sharplight": false,
                "recognition_stage_c_applied": true,
                "whisper_on_applied": true,
            }),
        ),
        (
            "main, Whisper alone switched off by hand",
            json!({
                "recognition_through_sharplight": true,
                "whisper_through_sharplight": false,
                "recognition_stage_c_applied": true,
                "whisper_on_applied": true,
            }),
        ),
        (
            "main, Sharplight switched off with Whisper's switch left on",
            json!({
                "recognition_through_sharplight": false,
                "whisper_through_sharplight": true,
                "recognition_stage_c_applied": true,
                "whisper_on_applied": true,
            }),
        ),
        (
            "the trial worker and a card of one's own",
            json!({
                "recognition_through_sharplight": false,
                "speech_worker_in_rust": true,
                "vad_backend": "silero",
                "transcribe_accelerator": "gpu",
                "transcribe_gpu_device": 1,
                "settings_schema_version": 4,
            }),
        ),
    ]
}

/// The settings the app has after its start with a store that holds
/// `switches` beside [`settings`] with the model of `prefix`.
fn started_with(prefix: &str, switches: &Value) -> AppSettings {
    let mut mine = settings();
    mine.selected_model = id(prefix);
    let mut stored = serde_json::to_value(&mine).unwrap();
    for (key, value) in switches.as_object().unwrap() {
        stored[key] = value.clone();
    }
    let store = Store(Mutex::new(stored));
    settings::load(&store)
}

#[test]
fn whatever_an_older_store_says_its_owner_dictates_through_the_helper() {
    for (store, switches) in older_stores() {
        for prefix in [ULTRA, TURBO] {
            let settings = started_with(prefix, &switches);
            assert_eq!(
                settings.selected_model,
                id(prefix),
                "{store}: the model stays chosen"
            );
            let test = setup_with(settings);

            test.manager
                .load_model(&test.settings.selected_model)
                .unwrap_or_else(|error| panic!("{store}, {prefix}: {error}"));

            assert_eq!(
                test.manager.holding_engine(),
                Some(Engine::Sharplight),
                "{store}, {prefix}"
            );
            assert_eq!(
                test.dictate(2).unwrap(),
                RecordingRuns::TEXT,
                "{store}, {prefix}"
            );
        }
    }
}

/// Whoever had Sharplight switched off has nothing prepared for the GPU: the
/// first dictation after the update runs on the CPU instead of waiting.
#[test]
fn the_first_dictation_after_transcribe_cpp_does_not_wait_for_the_gpu() {
    for (store, switches) in older_stores() {
        let test = setup_with(started_with(TURBO, &switches));
        test.host.prepared_as(Preparation::Pending);

        test.manager.load_model(&id(TURBO)).unwrap();

        let loads = test.runs.loads();
        assert_eq!(loads.len(), 1, "{store}");
        assert!(loads[0].cpu_only, "{store}: the CPU runs it until then");
        assert_eq!(test.dictate(2).unwrap(), RecordingRuns::TEXT, "{store}");
    }
}

/// No model chosen by hand and no server in use at the update: a server set
/// up afterwards, which offers the model, gets no sound.
#[test]
fn a_server_set_up_after_the_update_gets_no_sound_unasked() {
    let older = json!({
        "server_model_switch_due": true,
        "speech_model_places_known": false,
    });
    let mut settings = started_with(ULTRA, &older);
    // The app has an access key to ask with, be a server in use or not.
    danywhere_core::server_model_choice::places_from_before(&mut settings, true, &|_| true);
    settings.server_address = "speech.home.test:7311".to_string();
    settings.server_access_key = settings::Secret::new("made-up");
    let with = with_server_and(settings);
    with.server_is_there();

    let model = &with.test.settings.selected_model;
    with.test.manager.load_model(model).unwrap();
    let text = with.test.dictate(2).unwrap();

    assert_eq!(with.remote.runs().len(), 0, "runs at the server");
    assert_eq!(text, RecordingRuns::TEXT);
}
