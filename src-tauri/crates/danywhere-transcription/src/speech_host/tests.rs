use super::*;

#[test]
fn a_frame_is_its_tag_its_length_and_its_payload() {
    assert_eq!(
        encode_frame(TAG_BEGIN, b"{}"),
        vec![b'B', 2, 0, 0, 0, b'{', b'}']
    );
    assert_eq!(encode_frame(TAG_RESET, &[]), vec![b'X', 0, 0, 0, 0]);
    // The length is little-endian: 0x0102 bytes.
    let frame = encode_frame(TAG_AUDIO, &[7; 258]);
    assert_eq!(frame[..5], [b'A', 2, 1, 0, 0]);
    assert_eq!(frame.len(), 5 + 258);
    assert!(frame[5..].iter().all(|byte| *byte == 7));
}

#[test]
fn audio_goes_out_as_little_endian_floats() {
    assert_eq!(
        audio_payload(&[1.0, -0.5]),
        vec![0x00, 0x00, 0x80, 0x3f, 0x00, 0x00, 0x00, 0xbf]
    );
    assert_eq!(audio_payload(&[0.25; 512]).len(), 512 * 4);
    assert!(audio_payload(&[]).is_empty());
}

fn json(payload: &[u8]) -> serde_json::Value {
    serde_json::from_slice(payload).expect("a JSON payload")
}

#[test]
fn a_load_for_streams_asks_for_the_cpu_when_the_setting_says_so() {
    let model = "/models/Nemotron \"3.5\".gguf";
    for (cpu, provider) in [(false, "auto"), (true, "cpu")] {
        assert_eq!(
            json(&stream_load_payload(Path::new(model), cpu)),
            serde_json::json!({ "model": model, "provider": provider }),
            "cpu: {cpu}"
        );
    }
}

#[test]
fn a_load_names_the_model_and_leaves_the_device_to_the_helper() {
    let payload = load_payload(Path::new("/models/Nemotron \"3.5\".gguf"));
    assert_eq!(
        json(&payload),
        serde_json::json!({ "model": "/models/Nemotron \"3.5\".gguf", "provider": "auto" })
    );
}

#[test]
fn a_stream_begins_with_its_language_or_without_one() {
    let german = StreamRequest {
        language: Some("de".to_string()),
    };
    assert_eq!(
        json(&begin_payload(&german)),
        serde_json::json!({ "language": "de" })
    );
    // No language: the helper leaves it to the model.
    assert_eq!(
        json(&begin_payload(&StreamRequest::default())),
        serde_json::json!({})
    );
}

#[test]
fn a_hello_names_the_protocol_the_helper_speaks() {
    let line = r#"{"event":"hello","t_ms":3.5,"protocol":1,"sharplight":"0.6.1283-alpha+e0e522e3a3","os":"osx-arm64","update_ms":32}"#;
    assert_eq!(
        parse_event(line),
        Some(HostEvent::Hello {
            protocol: 1,
            sharplight: "0.6.1283-alpha+e0e522e3a3".to_string(),
        })
    );
    // Without its protocol a hello is no event: the app can't tell
    // whether it understands the helper.
    assert_eq!(parse_event(r#"{"event":"hello","sharplight":"x"}"#), None);
}

#[test]
fn a_loaded_line_tells_what_the_helper_loaded_and_on_what() {
    let line = r#"{"event":"loaded","t_ms":1834.5,"sharplight":"0.6.1283-alpha+e0e522e3a3","model":"/m/nemotron.gguf","provider":"metal","device":"Apple M1 Pro","recognizer":"FrameSpeechRecognizer","load_ms":812.5,"prepare_ms":1021,"live_ms":240.5,"footprint_mb":1180.5}"#;
    // The numbers are whole or halves, which a float holds exactly.
    assert_eq!(
        parse_event(line),
        Some(HostEvent::Loaded {
            provider: "metal".to_string(),
            device: "Apple M1 Pro".to_string(),
            load_ms: 812.5,
            prepare_ms: 1021.0,
            live_ms: 240.5,
            footprint_mb: 1180.5,
            // An older helper: it says nothing of word lists or
            // translating, and gets neither.
            vocabulary: false,
            translate: false,
            // Nor of its streams' update interval.
            update_ms: None,
            // Nor of a device it passed over.
            passed_over: Vec::new(),
        })
    );
}

#[test]
fn a_loaded_line_names_its_streams_update_interval_where_the_helper_says_it() {
    let loaded = |more: &str| {
        let line = format!(
            r#"{{"event":"loaded","provider":"metal","device":"Apple M6","recognizer":"FrameSpeechRecognizer","load_ms":1,"prepare_ms":1,"live_ms":1,"footprint_mb":1{more}}}"#
        );
        match parse_event(&line) {
            Some(HostEvent::Loaded { update_ms, .. }) => update_ms,
            other => panic!("{line}: {other:?}"),
        }
    };
    assert_eq!(loaded(r#","update_ms":1040"#), Some(1040.0));
    assert_eq!(loaded(r#","update_ms":320"#), Some(320.0));
    assert_eq!(loaded(""), None);
    assert_eq!(loaded(r#","update_ms":"1040""#), None);
}

/// Measured on 2026-12-15 with a full NVIDIA card: the model lay on the
/// CPU, and nothing in the log said why.
#[test]
fn a_loaded_line_names_the_devices_the_helper_passed_over_and_the_log_says_so() {
    let loaded = |more: &str| {
        let line = format!(
            r#"{{"event":"loaded","provider":"cpu","device":"cpu:0 Xeon","recognizer":"FrameSpeechRecognizer","load_ms":1,"prepare_ms":1,"live_ms":1,"footprint_mb":1{more}}}"#
        );
        match parse_event(&line) {
            Some(HostEvent::Loaded { passed_over, .. }) => passed_over_note(&passed_over),
            other => panic!("{line}: {other:?}"),
        }
    };
    assert_eq!(
        loaded(
            r#","passed_over":["vulkan:0 RTX: OutOfMemoryException: 1129 MiB needed, 300 MiB free"]"#
        ),
        "; not on vulkan:0 RTX: OutOfMemoryException: 1129 MiB needed, 300 MiB free"
    );
    assert_eq!(
        loaded(r#","passed_over":["a","b"]"#),
        "; not on a; not on b"
    );
    assert_eq!(loaded(r#","passed_over":[]"#), "");
    assert_eq!(loaded(""), "");
}

#[test]
fn the_ready_line_names_the_streams_update_interval_where_the_helper_said_it() {
    assert_eq!(
        update_note(Some(1040.0)),
        ", its streams update every 1040 ms"
    );
    assert_eq!(
        update_note(Some(320.0)),
        ", its streams update every 320 ms"
    );
    assert_eq!(update_note(None), "");
}

#[test]
fn a_loaded_line_says_whether_the_helper_passes_word_lists_and_translating_on() {
    let loaded = |more: &str| {
        let line = format!(
            r#"{{"event":"loaded","provider":"metal","device":"Apple M1 Pro","recognizer":"EncoderDecoderSpeechRecognizer","load_ms":1,"prepare_ms":1,"live_ms":0,"footprint_mb":1{more}}}"#
        );
        match parse_event(&line) {
            Some(HostEvent::Loaded {
                vocabulary,
                translate,
                ..
            }) => (vocabulary, translate),
            other => panic!("{line}: {other:?}"),
        }
    };
    // Whisper small: the helper passes both on.
    assert_eq!(
        loaded(r#","vocabulary":true,"translate":true"#),
        (true, true)
    );
    // Whisper large-v3-turbo doesn't translate.
    assert_eq!(
        loaded(r#","vocabulary":true,"translate":false"#),
        (true, false)
    );
    assert_eq!(loaded(""), (false, false));
    // Anything but `true` is no promise.
    assert_eq!(
        loaded(r#","vocabulary":"yes","translate":1"#),
        (false, false)
    );
}

#[test]
fn an_update_is_confirmed_or_tentative_text_of_its_stream() {
    let partial = r#"{"event":"update","t_ms":2504.1,"stream":3,"kind":"partial","text":" prüfen wir","end_s":1.92,"received_s":2.24}"#;
    assert_eq!(
        parse_event(partial),
        Some(HostEvent::Update {
            stream: 3,
            update: StreamUpdate::Partial(" prüfen wir".to_string()),
        })
    );
    let confirmed = r#"{"event":"update","t_ms":2824.6,"stream":3,"kind":"final","text":"Heute","end_s":0.96,"received_s":2.56}"#;
    assert_eq!(
        parse_event(confirmed),
        Some(HostEvent::Update {
            stream: 3,
            update: StreamUpdate::Final("Heute".to_string()),
        })
    );
}

#[test]
fn an_error_names_its_stream_or_its_request_when_it_has_one() {
    let of_a_stream =
        r#"{"event":"error","t_ms":1.0,"stream":2,"message":"ArgumentException: no language"}"#;
    assert_eq!(
        parse_event(of_a_stream),
        Some(HostEvent::Error {
            stream: Some(2),
            request: None,
            run: None,
            message: "ArgumentException: no language".to_string(),
        })
    );
    let of_a_load = r#"{"event":"error","t_ms":1.0,"request":"L","message":"InvalidOperationException: no provider loads the model"}"#;
    assert_eq!(
        parse_event(of_a_load),
        Some(HostEvent::Error {
            stream: None,
            request: Some("L".to_string()),
            run: None,
            message: "InvalidOperationException: no provider loads the model".to_string(),
        })
    );
}

#[test]
fn other_events_are_read_and_passed_over() {
    for line in [
        r#"{"event":"begun","t_ms":1.0,"stream":1}"#,
        r#"{"event":"cancelled","t_ms":9.0,"stream":1,"updates":4,"ms":3000,"footprint_mb":1200}"#,
        r#"{"event":"something-new","t_ms":9.0}"#,
    ] {
        assert_eq!(parse_event(line), Some(HostEvent::Other), "{line}");
    }
}

#[test]
fn an_end_tells_its_stream_and_how_long_the_helper_took() {
    assert_eq!(
        parse_event(
            r#"{"event":"end","t_ms":9.0,"stream":3,"updates":0,"ms":212.5,"footprint_mb":1200}"#
        ),
        Some(HostEvent::End {
            stream: 3,
            ms: 212.5
        })
    );
}

#[test]
fn a_line_that_is_no_event_is_not_read() {
    for line in [
        "",
        "Unhandled exception. System.InvalidOperationException",
        r#"{"event":"update","stream":1,"kind":"partial","te"#,
        r#"{"t_ms":1.0}"#,
        r#"["event","hello"]"#,
        // An update without its text, its stream or a known kind.
        r#"{"event":"update","stream":1,"kind":"partial"}"#,
        r#"{"event":"update","kind":"partial","text":"Heute"}"#,
        r#"{"event":"update","stream":1,"kind":"guess","text":"Heute"}"#,
    ] {
        assert_eq!(parse_event(line), None, "{line:?}");
    }
}

// Whole recordings: the frames and the events they add.

#[test]
fn a_load_for_whole_recordings_names_its_device_and_leaves_out_the_live_path() {
    let model = "/models/Parakeet \"Ultra\".gguf";
    // The CPU when the user chose it, else the helper's own choice.
    for (cpu_only, provider) in [(false, "auto"), (true, "cpu")] {
        let request = LoadRequest {
            model: PathBuf::from(model),
            cpu_only,
            live: false,
        };
        assert_eq!(
            json(&run_load_payload(&request)),
            serde_json::json!({ "model": model, "provider": provider, "live": false })
        );
    }
}

#[test]
fn a_load_for_a_model_whose_own_stream_writes_the_text_warms_its_live_path_up() {
    // Nemotron 3.5 streams at the interval the helper was started with.
    let model = "/models/nemotron-3.5-asr-streaming-0.6b-Q8_0.gguf";
    for (cpu_only, provider) in [(false, "auto"), (true, "cpu")] {
        let request = LoadRequest {
            model: PathBuf::from(model),
            cpu_only,
            live: true,
        };
        assert_eq!(
            json(&run_load_payload(&request)),
            serde_json::json!({ "model": model, "provider": provider, "live": true })
        );
    }
}

#[test]
fn a_load_with_its_live_path_asks_for_the_models_own_update_interval() {
    // Parakeet Unified's own stream updates every 1040 ms
    // (`danywhere_core::recognition::OWN_STREAM_UPDATE_MS`).
    let model = "/models/parakeet-unified-en-0.6b-Q8_0.gguf";
    let with_live = LoadRequest {
        model: PathBuf::from(model),
        cpu_only: false,
        live: true,
    };
    assert_eq!(
        json(&run_load_payload(&with_live)),
        serde_json::json!({
            "model": model,
            "provider": "auto",
            "live": true,
            "update_ms": 1040,
        })
    );
    // Without its live path it streams nothing, and asks for nothing.
    let whole = LoadRequest {
        live: false,
        ..with_live
    };
    assert_eq!(
        json(&run_load_payload(&whole)),
        serde_json::json!({ "model": model, "provider": "auto", "live": false })
    );
    // The live preview's process keeps the interval it was started with.
    for payload in [
        load_payload(Path::new(model)),
        stream_load_payload(Path::new(model), true),
    ] {
        assert!(json(&payload).get("update_ms").is_none(), "{payload:?}");
    }
    // Another quantization is the same model, with the same seams.
    let other_numbers = LoadRequest {
        model: PathBuf::from("/models/parakeet-unified-en-0.6b-F32.gguf"),
        cpu_only: false,
        live: true,
    };
    assert_eq!(json(&run_load_payload(&other_numbers))["update_ms"], 1040);
    // A file the catalog doesn't know is no model with an interval.
    let unknown = LoadRequest {
        model: PathBuf::from("/models/mine.gguf"),
        cpu_only: false,
        live: true,
    };
    assert!(json(&run_load_payload(&unknown)).get("update_ms").is_none());
}

#[test]
fn a_run_goes_out_as_its_requests_length_the_request_and_the_floats() {
    // Without a language the request is nine bytes; its length is
    // little-endian, like a frame's.
    let payload = run_payload(1, &RunRequest::default(), &[1.0, -0.5]);
    assert_eq!(payload[..4], [9, 0, 0, 0]);
    assert_eq!(payload[4..13], *b"{\"run\":1}");
    assert_eq!(payload[13..], audio_payload(&[1.0, -0.5])[..]);

    let german = RunRequest {
        language: Some("de".to_string()),
        ..Default::default()
    };
    let payload = run_payload(12, &german, &[0.25; 512]);
    let length = i32::from_le_bytes([payload[0], payload[1], payload[2], payload[3]]) as usize;
    assert_eq!(
        json(&payload[4..4 + length]),
        serde_json::json!({ "run": 12, "language": "de" })
    );
    assert_eq!(payload[4 + length..], audio_payload(&[0.25; 512])[..]);

    // Its frame: the tag, then the whole payload's length.
    let frame = encode_frame(TAG_RUN, &payload);
    assert_eq!(frame[0], b'R');
    assert_eq!(frame[1..5], (payload.len() as i32).to_le_bytes());
    assert_eq!(frame.len(), 5 + payload.len());
}

/// The JSON object at the head of a run's payload.
fn run_head(payload: &[u8]) -> serde_json::Value {
    let length = i32::from_le_bytes([payload[0], payload[1], payload[2], payload[3]]) as usize;
    json(&payload[4..4 + length])
}

#[test]
fn a_run_carries_its_word_lists_and_what_else_it_asks_for() {
    let terms = || vec!["Okonkwo".to_string(), "Brehmer, Aylin".to_string()];
    let everything = RunRequest {
        language: Some("de".to_string()),
        vocabulary: terms(),
        translate: true,
        retry_failed: true,
        only_there: false,
    };
    let payload = run_payload(3, &everything, &[0.25; 64]);
    assert_eq!(
        run_head(&payload),
        serde_json::json!({
            "run": 3,
            "language": "de",
            // A list, in its order: the helper makes the prompt of it
            // and drops the last terms of a list that is too long.
            "vocabulary": ["Okonkwo", "Brehmer, Aylin"],
            "translate": true,
            "retry": true,
        })
    );
    // The samples follow the request, wherever it ends.
    let length = i32::from_le_bytes([payload[0], payload[1], payload[2], payload[3]]) as usize;
    assert_eq!(payload[4 + length..], audio_payload(&[0.25; 64])[..]);
}

#[test]
fn a_run_names_only_what_it_asks_for() {
    // What a run doesn't ask for is left out, so that a helper from
    // before these wishes reads the request it always read.
    let words_only = RunRequest {
        vocabulary: vec!["Okonkwo".to_string()],
        ..Default::default()
    };
    assert_eq!(
        run_head(&run_payload(4, &words_only, &[0.0; 8])),
        serde_json::json!({ "run": 4, "vocabulary": ["Okonkwo"] })
    );
    let translating = RunRequest {
        translate: true,
        ..Default::default()
    };
    assert_eq!(
        run_head(&run_payload(5, &translating, &[0.0; 8])),
        serde_json::json!({ "run": 5, "translate": true })
    );
    let trying_again = RunRequest {
        language: Some("en".to_string()),
        retry_failed: true,
        ..Default::default()
    };
    assert_eq!(
        run_head(&run_payload(6, &trying_again, &[0.0; 8])),
        serde_json::json!({ "run": 6, "language": "en", "retry": true })
    );
}

#[test]
fn a_transcript_is_a_runs_text_with_the_language_the_model_found_or_without_one() {
    let detected = r#"{"event":"transcript","t_ms":2504.1,"run":4,"text":" Heute prüfen wir.","language":"de","ms":123.5,"footprint_mb":1180.5}"#;
    assert_eq!(
        parse_event(detected),
        Some(HostEvent::Transcript {
            run: 4,
            // As the helper wrote it, its leading space included.
            text: " Heute prüfen wir.".to_string(),
            language: Some("de".to_string()),
            last: None,
        })
    );
    // A recording without speech: an empty text is a text. The model
    // reports no language, or the request named one.
    let silent = r#"{"event":"transcript","t_ms":9.0,"run":1,"text":"","ms":12}"#;
    assert_eq!(
        parse_event(silent),
        Some(HostEvent::Transcript {
            run: 1,
            text: String::new(),
            language: None,
            last: None,
        })
    );
}

/// DanyWhere: the last piece of a text of several, for
/// `danywhere_core::made_up_ending`; one that can't be read is none.
#[test]
fn a_transcript_says_where_its_last_piece_begins() {
    let last_of = |last: &str| {
        let line = format!(
            r#"{{"event":"transcript","run":4,"text":"Bis morgen. Vielen Dank.","ms":12,"last":{last}}}"#
        );
        match parse_event(&line) {
            Some(HostEvent::Transcript { text, last, .. }) => {
                assert_eq!(text, "Bis morgen. Vielen Dank.");
                last
            }
            other => panic!("{other:?}"),
        }
    };
    assert_eq!(
        last_of(r#"{"text":" Vielen Dank.","start_ms":60000}"#),
        Some(LastPiece {
            text: " Vielen Dank.".to_string(),
            start_ms: 60_000,
        })
    );
    for unreadable in [
        "null",
        "7",
        r#"{"text":"Vielen Dank."}"#,
        r#"{"start_ms":3}"#,
    ] {
        assert_eq!(last_of(unreadable), None, "{unreadable}");
    }
}

#[test]
fn an_error_of_a_run_names_the_run_when_the_helper_could_read_its_number() {
    let failed = |run| {
        Some(HostEvent::Error {
            stream: None,
            request: Some("R".to_string()),
            run,
            message: "it failed".to_string(),
        })
    };
    let of_a_run = r#"{"event":"error","request":"R","run":2,"message":"it failed"}"#;
    assert_eq!(parse_event(of_a_run), failed(Some(2)));
    let unread = r#"{"event":"error","request":"R","message":"it failed"}"#;
    assert_eq!(parse_event(unread), failed(None));
}

#[test]
fn a_language_line_names_every_language_with_its_probability() {
    let line = r#"{"event":"language","t_ms":80.5,"run":2,"languages":[{"code":"de","p":0.75},{"code":"en","p":0.25}],"ms":12.5}"#;
    assert_eq!(
        parse_event(line),
        Some(HostEvent::Language {
            run: 2,
            languages: vec![("de".to_string(), 0.75), ("en".to_string(), 0.25)],
        })
    );
    // Without its number, its languages or a language's values it is
    // no event.
    for line in [
        r#"{"event":"language","languages":[{"code":"de","p":1}]}"#,
        r#"{"event":"language","run":1}"#,
        r#"{"event":"language","run":1,"languages":[{"code":"de"}]}"#,
        r#"{"event":"language","run":1,"languages":[{"p":1}]}"#,
    ] {
        assert_eq!(parse_event(line), None, "{line}");
    }
}

#[test]
fn a_transcript_without_its_text_or_its_run_is_no_event() {
    for line in [
        r#"{"event":"transcript","run":1,"language":"de"}"#,
        r#"{"event":"transcript","text":"Heute"}"#,
        // A run or a text of another kind is none.
        r#"{"event":"transcript","run":"1","text":"Heute"}"#,
        r#"{"event":"transcript","run":1,"text":7}"#,
    ] {
        assert_eq!(parse_event(line), None, "{line}");
    }
}

// The engine without its helper: it loads nothing, and after two tries
// it says so, so that no further dictation waits for it.

#[test]
fn without_its_program_the_engine_loads_nothing_and_gives_up_after_two_tries() {
    let engine = HostEngine::new(PathBuf::from("/no/such/danywhere-live-host"), None);
    let model = Path::new("/no/such/model.gguf");
    assert!(!engine.load(model));
    assert!(!engine.failing(), "one failed start may be chance");
    assert!(engine
        .begin_stream(&StreamRequest::default(), Box::new(|_| {}))
        .is_none());
    assert!(!engine.load(model));
    assert!(engine.failing());
}

#[test]
fn letting_go_of_nothing_is_no_failure() {
    let engine = HostEngine::new(PathBuf::from("/no/such/danywhere-live-host"), None);
    engine.unload();
    engine.unload();
    assert!(!engine.failing());
}

/// The engine with a helper that is a shell script: what the real
/// processes do, without Sharplight or a model.
#[cfg(unix)]
pub(crate) mod with_a_process {
    use super::super::*;
    use std::os::unix::fs::PermissionsExt;
    use std::time::Duration;

    pub(crate) const MODEL: &str = "/models/preview.gguf";

    /// Prints the engine's warnings, so that a test that fails shows
    /// them. Why a helper didn't start is told nowhere else: the engine
    /// logs the system's error (`Speech host: couldn't start …`) and
    /// answers only that nothing loaded.
    struct PrintedWarnings;

    impl log::Log for PrintedWarnings {
        fn enabled(&self, _: &log::Metadata) -> bool {
            true
        }

        fn log(&self, record: &log::Record) {
            println!("{}: {}", record.level(), record.args());
        }

        fn flush(&self) {}
    }

    /// Has the warnings printed from now on, in every test of this
    /// program: a program has one logger.
    fn print_the_warnings() {
        static PRINTED: PrintedWarnings = PrintedWarnings;
        if log::set_logger(&PRINTED).is_ok() {
            log::set_max_level(log::LevelFilter::Warn);
        }
    }

    /// A helper that runs `script` after its shebang.
    pub(crate) fn helper(folder: &Path, script: &str) -> PathBuf {
        let path = folder.join("danywhere-live-host");
        print_the_warnings();
        danywhere_core::test_program::write(&path, &format!("#!/bin/sh\n{script}\n"));
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path
    }

    /// Waits until `done`, five seconds at most; whether it came.
    pub(crate) fn wait_until(done: impl Fn() -> bool) -> bool {
        let limit = Instant::now() + Duration::from_secs(30);
        while !done() {
            if Instant::now() > limit {
                return false;
            }
            thread::sleep(Duration::from_millis(5));
        }
        true
    }

    pub(crate) const HELLO: &str = r#"echo '{"event":"hello","protocol":1,"sharplight":"fake"}'"#;
    pub(crate) const LOADED: &str = r#"echo '{"event":"loaded","provider":"cpu","device":"fake","load_ms":1,"prepare_ms":1,"live_ms":1,"footprint_mb":1}'"#;

    /// The bytes of the load frame for [`MODEL`] and of a begin frame's
    /// head: a script that reads so many has seen a stream begin.
    pub(crate) fn until_a_stream_begins() -> usize {
        encode_frame(TAG_LOAD, &load_payload(Path::new(MODEL))).len() + 5
    }

    #[test]
    fn a_load_for_streams_follows_the_setting_at_each_load() {
        let folder = tempfile::tempdir().unwrap();
        let frames = folder.path().join("frames");
        let script = format!("{HELLO}\n{LOADED}\ncat > '{}'", frames.display());
        let cpu = Arc::new(std::sync::atomic::AtomicBool::new(true));
        let engine = HostEngine::new(helper(folder.path(), &script), None).streams_on_cpu_when({
            let cpu = Arc::clone(&cpu);
            move || cpu.load(std::sync::atomic::Ordering::SeqCst)
        });
        assert!(engine.load(Path::new(MODEL)));
        let written =
            || String::from_utf8_lossy(&std::fs::read(&frames).unwrap_or_default()).into_owned();
        assert!(
            wait_until(|| written().contains(r#""provider":"cpu""#)),
            "the load frame: {:?}",
            written()
        );
        assert!(
            !written().contains(r#""provider":"auto""#),
            "{:?}",
            written()
        );
    }

    #[test]
    fn a_stream_gets_the_helpers_updates_and_none_after_it_ended() {
        let folder = tempfile::tempdir().unwrap();
        let script = format!(
            "{HELLO}\n{LOADED}\nhead -c {} > /dev/null\n\
             echo '{{\"event\":\"update\",\"stream\":1,\"kind\":\"partial\",\"text\":\"Heute\"}}'\n\
             echo '{{\"event\":\"update\",\"stream\":1,\"kind\":\"final\",\"text\":\"Heute\"}}'\n\
             echo '{{\"event\":\"update\",\"stream\":7,\"kind\":\"final\",\"text\":\" fremd\"}}'\n\
             cat > /dev/null",
            until_a_stream_begins()
        );
        let engine = HostEngine::new(helper(folder.path(), &script), None);
        assert!(engine.load(Path::new(MODEL)));
        let got = Arc::new(Mutex::new(Vec::new()));
        let sink = {
            let got = Arc::clone(&got);
            Box::new(move |update: StreamUpdate| got.lock().unwrap().push(update))
        };
        let mut stream = engine
            .begin_stream(&StreamRequest::default(), sink)
            .expect("a stream begins in the running helper");
        stream.feed(&[0.25; 512]);
        assert!(
            wait_until(|| got.lock().unwrap().len() == 2),
            "got {:?}",
            got.lock().unwrap()
        );
        // The update of stream 7 belongs to no stream of this engine.
        assert_eq!(
            *got.lock().unwrap(),
            vec![
                StreamUpdate::Partial("Heute".to_string()),
                StreamUpdate::Final("Heute".to_string()),
            ]
        );
        drop(stream);
        assert!(!engine.failing());
    }

    // Warming the held model up again (`SpeechEngine::rewarm`): a second
    // of silence in a stream of its own, which ends instead of being
    // dropped, so that the helper decodes it; never beside a stream.

    /// A helper that says it runs and has loaded, then keeps every
    /// byte it is sent in the file `<helper>.frames`.
    pub(crate) fn keeps_frames(folder: &Path) -> PathBuf {
        helper(folder, &format!("{HELLO}\n{LOADED}\ncat > \"$0.frames\""))
    }

    /// The whole frames `helper` has kept so far, each with its tag
    /// and its payload.
    pub(crate) fn kept(helper: &Path) -> Vec<(u8, Vec<u8>)> {
        let bytes = std::fs::read(format!("{}.frames", helper.display())).unwrap_or_default();
        let mut frames = Vec::new();
        let mut at = 0;
        while at + 5 <= bytes.len() {
            let length =
                i32::from_le_bytes([bytes[at + 1], bytes[at + 2], bytes[at + 3], bytes[at + 4]])
                    as usize;
            if at + 5 + length > bytes.len() {
                break;
            }
            frames.push((bytes[at], bytes[at + 5..at + 5 + length].to_vec()));
            at += 5 + length;
        }
        frames
    }

    /// The tags of the frames `helper` has kept, in order.
    pub(crate) fn tags(helper: &Path) -> String {
        kept(helper).iter().map(|(tag, _)| *tag as char).collect()
    }

    /// The bytes of a rewarm's frames.
    fn rewarm_bytes() -> usize {
        encode_frame(TAG_BEGIN, &begin_payload(&StreamRequest::default())).len()
            + encode_frame(TAG_AUDIO, &audio_payload(&[0.0; REWARM_SAMPLES])).len()
            + encode_frame(TAG_END, &[]).len()
    }

    #[test]
    fn without_a_process_nothing_is_warmed_up_again_and_none_starts() {
        let folder = tempfile::tempdir().unwrap();
        let engine = HostEngine::new(keeps_frames(folder.path()), None);
        assert_eq!(engine.rewarm(), Rewarm::NotLoaded);
        assert_eq!(lock(&engine.host).started, 0);
    }

    #[test]
    fn warming_up_again_sends_a_second_of_silence_as_a_stream_that_ends() {
        let folder = tempfile::tempdir().unwrap();
        let helper = keeps_frames(folder.path());
        let engine = HostEngine::new(helper.clone(), None);
        assert!(engine.load(Path::new(MODEL)));
        assert_eq!(engine.rewarm(), Rewarm::Asked);
        assert!(
            wait_until(|| tags(&helper) == "LBAE"),
            "kept {:?}",
            tags(&helper)
        );
        let frames = kept(&helper);
        assert_eq!(frames[1].1, b"{}", "no language: nothing is shown");
        assert_eq!(frames[2].1.len(), 16_000 * 4, "one second at 16 kHz");
        assert!(frames[2].1.iter().all(|byte| *byte == 0), "of silence");
        assert!(frames[3].1.is_empty());
    }

    #[test]
    fn warming_up_again_never_cuts_into_a_running_stream() {
        let folder = tempfile::tempdir().unwrap();
        let helper = keeps_frames(folder.path());
        let engine = HostEngine::new(helper.clone(), None);
        assert!(engine.load(Path::new(MODEL)));
        let request = StreamRequest {
            language: Some("de".to_string()),
        };
        let mut stream = engine
            .begin_stream(&request, Box::new(|_| {}))
            .expect("a stream begins in the running helper");
        stream.feed(&[0.25; 512]);
        assert_eq!(engine.rewarm(), Rewarm::Streaming);
        drop(stream);
        assert_eq!(engine.rewarm(), Rewarm::Asked);
        // The stream as it was, then the rewarm after its reset.
        assert!(
            wait_until(|| tags(&helper) == "LBAXBAE"),
            "kept {:?}",
            tags(&helper)
        );
    }

    #[test]
    fn a_stream_begun_after_a_rewarm_gets_its_updates_and_not_the_rewarms() {
        let folder = tempfile::tempdir().unwrap();
        // The helper counts the rewarm's stream as its first.
        let script = format!(
            "{HELLO}\n{LOADED}\nhead -c {} > /dev/null\n\
             echo '{{\"event\":\"update\",\"stream\":1,\"kind\":\"partial\",\"text\":\"still\"}}'\n\
             echo '{{\"event\":\"update\",\"stream\":2,\"kind\":\"partial\",\"text\":\"Heute\"}}'\n\
             cat > /dev/null",
            until_a_stream_begins() + rewarm_bytes()
        );
        let engine = HostEngine::new(helper(folder.path(), &script), None);
        assert!(engine.load(Path::new(MODEL)));
        assert_eq!(engine.rewarm(), Rewarm::Asked);
        let got = Arc::new(Mutex::new(Vec::new()));
        let sink = {
            let got = Arc::clone(&got);
            Box::new(move |update: StreamUpdate| got.lock().unwrap().push(update))
        };
        let _stream = engine
            .begin_stream(&StreamRequest::default(), sink)
            .expect("a stream begins in the running helper");
        assert!(
            wait_until(|| !got.lock().unwrap().is_empty()),
            "the stream's update came"
        );
        assert_eq!(
            *got.lock().unwrap(),
            vec![StreamUpdate::Partial("Heute".to_string())]
        );
    }

    #[test]
    fn asked_again_while_the_helper_still_warms_up_nothing_more_is_sent() {
        let folder = tempfile::tempdir().unwrap();
        let helper = keeps_frames(folder.path());
        let engine = HostEngine::new(helper.clone(), None);
        assert!(engine.load(Path::new(MODEL)));
        assert_eq!(engine.rewarm(), Rewarm::Asked);
        assert_eq!(engine.rewarm(), Rewarm::Asked);
        assert!(
            wait_until(|| tags(&helper) == "LBAE"),
            "kept {:?}",
            tags(&helper)
        );
        thread::sleep(Duration::from_millis(100));
        assert_eq!(tags(&helper), "LBAE");
    }

    #[test]
    fn once_the_helper_says_a_rewarm_has_ended_the_next_one_is_sent() {
        let folder = tempfile::tempdir().unwrap();
        // It reads the load and the first rewarm, says that stream has
        // ended and keeps what comes after.
        let script = format!(
            "{HELLO}\n{LOADED}\nhead -c {} > /dev/null\n\
             echo '{{\"event\":\"end\",\"stream\":1,\"updates\":0,\"ms\":12.5,\"footprint_mb\":1}}'\n\
             cat > \"$0.frames\"",
            encode_frame(TAG_LOAD, &load_payload(Path::new(MODEL))).len() + rewarm_bytes()
        );
        let helper = helper(folder.path(), &script);
        let engine = HostEngine::new(helper.clone(), None);
        assert!(engine.load(Path::new(MODEL)));
        assert_eq!(engine.rewarm(), Rewarm::Asked);
        assert!(
            wait_until(|| lock(&engine.rewarming).is_none()),
            "the helper said the stream has ended"
        );
        assert_eq!(engine.rewarm(), Rewarm::Asked);
        assert!(
            wait_until(|| tags(&helper) == "BAE"),
            "kept {:?}",
            tags(&helper)
        );
    }

    #[test]
    fn a_helper_that_ends_before_it_loaded_counts_as_a_failed_start() {
        let folder = tempfile::tempdir().unwrap();
        let engine = HostEngine::new(helper(folder.path(), &format!("{HELLO}\nexit 1")), None);
        let model = Path::new(MODEL);
        assert!(engine.load(model), "the process starts");
        assert!(
            wait_until(|| lock(&engine.health).own_device.failures() == 1),
            "its end before loading is one failure"
        );
        assert!(!engine.failing());
        // The next dictation starts it again; it ends again. Right after
        // its output closed, the system may not have the process's end
        // yet; `load` replaces it all the same.
        assert!(engine.load(model));
        let started = lock(&engine.host).started;
        assert!(
            wait_until(|| engine.failing()),
            "processes started: {started}, failures: {}, the process counts as running now: {:?}",
            lock(&engine.health).own_device.failures(),
            lock(&engine.host)
                .running
                .as_mut()
                .map(|running| matches!(running.child.try_wait(), Ok(None)))
        );
    }

    #[test]
    fn a_helper_whose_output_closed_is_replaced_before_its_process_has_ended() {
        let folder = tempfile::tempdir().unwrap();
        // It closes its output and stays: what a helper that ends looks
        // like in the moment between the end of its output and the
        // system having the end of its process.
        let engine = HostEngine::new(
            helper(folder.path(), &format!("{HELLO}\nexec >&-\nread rest")),
            None,
        );
        let model = Path::new(MODEL);
        assert!(engine.load(model), "the process starts");
        assert!(
            wait_until(|| lock(&engine.health).own_device.failures() == 1),
            "the end of its output before loading is one failure"
        );
        // Nothing is read from it any more, so the next dictation gets a
        // new process, whether the old one has ended yet or not.
        assert!(engine.load(model));
        assert_eq!(
            lock(&engine.host).started,
            2,
            "the next load starts the helper again"
        );
    }

    #[test]
    fn a_helper_that_cannot_load_its_model_counts_once_and_is_replaced() {
        let folder = tempfile::tempdir().unwrap();
        let script = format!(
            "{HELLO}\n\
             echo '{{\"event\":\"error\",\"request\":\"L\",\"message\":\"no provider loads the model\"}}'\n\
             cat > /dev/null"
        );
        let engine = HostEngine::new(helper(folder.path(), &script), None);
        let model = Path::new(MODEL);
        assert!(engine.load(model));
        assert!(wait_until(
            || lock(&engine.health).own_device.failures() == 1
        ));
        assert_eq!(lock(&engine.host).started, 1);
        // The broken process is replaced, and its end isn't counted a
        // second time.
        assert!(engine.load(model));
        assert_eq!(lock(&engine.host).started, 2);
        assert!(wait_until(|| engine.failing()));
        assert_eq!(lock(&engine.health).own_device.failures(), 2);
    }

    #[test]
    fn a_helper_that_loads_clears_the_failures_before_it() {
        let folder = tempfile::tempdir().unwrap();
        let engine = HostEngine::new(
            helper(
                folder.path(),
                &format!("{HELLO}\n{LOADED}\ncat > /dev/null"),
            ),
            None,
        );
        lock(&engine.health).own_device.failed(Instant::now());
        assert!(engine.load(Path::new(MODEL)));
        assert!(wait_until(
            || lock(&engine.health).own_device.failures() == 0
        ));
        // Asked again for the same model, it keeps its process.
        assert!(engine.load(Path::new(MODEL)));
        assert_eq!(lock(&engine.host).started, 1);
    }

    #[test]
    fn letting_the_model_go_ends_the_process_and_is_no_failure() {
        let folder = tempfile::tempdir().unwrap();
        // It never loads: ended by the engine itself, that is no failed
        // start.
        let engine = HostEngine::new(
            helper(folder.path(), &format!("{HELLO}\ncat > /dev/null")),
            None,
        );
        assert!(engine.load(Path::new(MODEL)));
        engine.unload();
        assert!(lock(&engine.host).running.is_none());
        assert!(engine
            .begin_stream(&StreamRequest::default(), Box::new(|_| {}))
            .is_none());
        thread::sleep(Duration::from_millis(100));
        assert_eq!(lock(&engine.health).own_device.failures(), 0);
        // The next load starts a new process.
        assert!(engine.load(Path::new(MODEL)));
        assert_eq!(lock(&engine.host).started, 2);
    }

    #[test]
    fn a_helper_that_speaks_another_protocol_is_not_used() {
        let folder = tempfile::tempdir().unwrap();
        let script = r#"echo '{"event":"hello","protocol":2,"sharplight":"later"}'
cat > /dev/null"#;
        let engine = HostEngine::new(helper(folder.path(), script), None);
        assert!(engine.load(Path::new(MODEL)));
        assert!(wait_until(
            || lock(&engine.health).own_device.failures() == 1
        ));
        assert!(engine.load(Path::new(MODEL)));
        assert!(wait_until(|| engine.failing()));
    }

    #[test]
    fn another_model_gets_a_process_of_its_own() {
        let folder = tempfile::tempdir().unwrap();
        let engine = HostEngine::new(
            helper(
                folder.path(),
                &format!("{HELLO}\n{LOADED}\ncat > /dev/null"),
            ),
            None,
        );
        assert!(engine.load(Path::new(MODEL)));
        assert!(engine.load(Path::new("/models/another.gguf")));
        assert_eq!(lock(&engine.host).started, 2);
        thread::sleep(Duration::from_millis(100));
        assert!(!engine.failing(), "the first one was ended on purpose");
    }
}
