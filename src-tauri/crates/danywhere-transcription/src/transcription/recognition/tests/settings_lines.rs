//! The two switches and what the settings say under them.

use super::*;

#[test]
fn the_settings_line_is_told_why_sharplight_would_not_take_a_model() {
    let test = setup(true);
    assert_eq!(test.manager.sharplight_unavailable(&id(ULTRA)), None);
    assert_eq!(
        test.manager.sharplight_unavailable(&id(OTHER)),
        Some(Unavailable::OtherModel)
    );
    test.host.not_prepared();
    assert_eq!(
        test.manager.sharplight_unavailable(&id(ULTRA)),
        Some(Unavailable::NotPrepared)
    );
    test.host.prepared_now();
    test.runs.fail();
    assert_eq!(
        test.manager.sharplight_unavailable(&id(ULTRA)),
        Some(Unavailable::Failing)
    );

    // An app without the helper's recognition has no helper.
    let data = tempfile::tempdir().unwrap();
    let (without, _fakes) = manager(data.path());
    assert_eq!(
        without.sharplight_unavailable(&id(ULTRA)),
        Some(Unavailable::NoHelper)
    );
    assert_eq!(without.holding_engine(), None);
}

#[test]
fn the_settings_line_is_about_the_loaded_model_or_else_the_selected_one() {
    let test = setup(true);
    assert_eq!(
        test.manager.recognition_state(&id(OTHER)),
        RecognitionState {
            model_id: id(OTHER),
            unavailable: Some(Unavailable::OtherModel),
            whisper_unavailable: Some(Unavailable::OtherModel),
            holding: None,
            // The tests' computer is a Mac with Apple silicon.
            tried_here: true,
        }
    );

    test.manager.load_model(&id(ULTRA)).unwrap();
    assert_eq!(
        test.manager.recognition_state(&id(OTHER)),
        RecognitionState {
            model_id: id(ULTRA),
            unavailable: None,
            // The table's model waits for the other switch.
            whisper_unavailable: Some(Unavailable::OtherModel),
            holding: Some(Engine::Sharplight),
            tried_here: true,
        }
    );

    // The frontend reads the names in snake case.
    assert_eq!(
        serde_json::to_value(test.manager.recognition_state(&id(OTHER))).unwrap(),
        serde_json::json!({
            "model_id": id(ULTRA),
            "unavailable": null,
            "whisper_unavailable": "other_model",
            "holding": "sharplight",
            "tried_here": true,
        })
    );

    // About Whisper, selected and not loaded, each row says its own.
    let test = setup(false);
    assert_eq!(
        test.manager.recognition_state(&id(TURBO)),
        RecognitionState {
            model_id: id(TURBO),
            unavailable: Some(Unavailable::OtherModel),
            whisper_unavailable: None,
            holding: None,
            tried_here: true,
        }
    );
}

#[test]
fn the_settings_lines_are_told_whether_sharplight_has_run_on_this_kind_of_computer() {
    let test = setup(true);
    assert!(test.manager.recognition_state(&id(ULTRA)).tried_here);
    // DanyWhere: tried on Windows and Linux, on x64 and ARM64, too
    // (357 c); elsewhere
    // nobody has tried it yet, whatever the settings say.
    for (os, arch, tried) in [
        ("macos", "x86_64", false),
        ("windows", "x86_64", true),
        ("windows", "aarch64", true),
        ("linux", "x86_64", true),
        ("linux", "aarch64", true),
    ] {
        test.host.on(os, arch);
        assert_eq!(
            test.manager.recognition_state(&id(TURBO)).tried_here,
            tried,
            "{os} {arch}"
        );
    }

    // An app without the helper's recognition has tried nothing.
    let data = tempfile::tempdir().unwrap();
    let (without, _fakes) = manager(data.path());
    assert!(!without.recognition_state(&id(ULTRA)).tried_here);
}

#[test]
fn with_whispers_setting_sharplight_holds_whisper_and_its_runs_carry_the_word_lists() {
    let test = setup_with(settings_with_switches(TURBO, false, true));
    test.runs.answer_load(Ok(loaded_by_todays_helper(false)));
    test.manager.load_model(&id(TURBO)).unwrap();

    assert_eq!(test.manager.holding_engine(), Some(Engine::Sharplight));
    assert_eq!(
        test.runs.loads(),
        vec![LoadRequest {
            model: test.file(TURBO),
            cpu_only: false,
            live: false
        }]
    );
    assert!(test.worker.loads().is_empty(), "{:?}", test.worker.loads());

    assert_eq!(test.dictate(2).unwrap(), RecordingRuns::TEXT);
    assert_eq!(
        test.runs.runs(),
        vec![(
            2 * SECOND,
            RunRequest {
                language: Some("de".to_string()),
                vocabulary: words(),
                translate: false,
                retry_failed: true,
            }
        )]
    );
    assert!(test.worker.runs().is_empty(), "{:?}", test.worker.runs());
}

#[test]
fn each_setting_hands_over_its_own_models_and_no_others() {
    // What holds the model whose id begins with `prefix` once it is
    // loaded with the two settings as said.
    let holder = |prefix: &str, measured: bool, whisper: bool| {
        let test = setup_with(settings_with_switches(prefix, measured, whisper));
        if prefix == OTHER {
            test.other();
        }
        test.manager.load_model(&id(prefix)).unwrap();
        test.manager.holding_engine()
    };
    // Whisper's setting alone: Whisper, and not the table's model.
    assert_eq!(holder(SMALL, false, true), Some(Engine::Sharplight));
    assert_eq!(holder(ULTRA, false, true), Some(Engine::Worker));
    assert_eq!(holder(UNIFIED, false, true), Some(Engine::Worker));
    // The other setting alone leaves Whisper where it was.
    assert_eq!(holder(TURBO, true, false), Some(Engine::Worker));
    assert_eq!(holder(ULTRA, true, false), Some(Engine::Sharplight));
    assert_eq!(holder(CANARY, true, false), Some(Engine::Sharplight));
    assert_eq!(holder(UNIFIED, true, false), Some(Engine::Sharplight));
    // Both: each model by its own setting; a model of neither stays.
    assert_eq!(holder(TURBO, true, true), Some(Engine::Sharplight));
    assert_eq!(holder(ULTRA, true, true), Some(Engine::Sharplight));
    assert_eq!(holder(OTHER, true, true), Some(Engine::Worker));
    // Neither: everything as it always was.
    assert_eq!(holder(TURBO, false, false), Some(Engine::Worker));
}

#[test]
fn whispers_line_is_told_why_sharplight_would_not_take_a_model() {
    let test = setup(false);
    assert_eq!(test.manager.whisper_unavailable(&id(TURBO)), None);
    assert_eq!(test.manager.whisper_unavailable(&id(SMALL)), None);
    for other in [ULTRA, NEMOTRON, UNIFIED, OTHER] {
        assert_eq!(
            test.manager.whisper_unavailable(&id(other)),
            Some(Unavailable::OtherModel),
            "{other}"
        );
    }
    test.host.not_prepared();
    assert_eq!(
        test.manager.whisper_unavailable(&id(TURBO)),
        Some(Unavailable::NotPrepared)
    );
    test.host.prepared_now();
    test.runs.fail();
    assert_eq!(
        test.manager.whisper_unavailable(&id(TURBO)),
        Some(Unavailable::Failing)
    );

    // An app without the helper's recognition has no helper.
    let data = tempfile::tempdir().unwrap();
    let (without, _fakes) = manager(data.path());
    assert_eq!(
        without.whisper_unavailable(&id(TURBO)),
        Some(Unavailable::NoHelper)
    );
}
