//! From the key press: the real coordinator thread ending recordings
//! through the flow (`FlowRunner` in `flow.rs`).

use super::*;

#[test]
fn two_presses_of_the_shortcut_dictate_and_deliver() {
    for access in ACCESS {
        let ports = FakePorts::new(access.script(Script::default()));
        let settings = access.settings(with_end(get_default_settings(), PLAIN, " (sent)", false));
        let coordinator = coordinator_with(&ports, settings);
        toggle_press(&coordinator);
        // Longer than the coordinator's debounce, so the second press counts.
        std::thread::sleep(Duration::from_millis(60));
        toggle_press(&coordinator);
        ports.expect_finished(Duration::from_secs(10), &format!("{access:?}"));

        let events = ports.take_events();
        assert_eq!(events[..4], stop_events(false)[..], "{access:?}");
        assert!(events.contains(&Event::Remember {
            entry_id: 1,
            profile_id: DEFAULT_PROFILE_ID.to_string(),
            end_id: PLAIN.to_string(),
        }));
        // Pasted only with Accessibility; on the clipboard only where
        // there is no service to wait for.
        assert_eq!(
            events.iter().any(|event| matches!(
                event,
                Event::Paste { text, append_text, .. } if text == "hello" && append_text == " (sent)"
            )),
            access == Access::With,
            "{access:?}"
        );
        assert_eq!(
            events.contains(&Event::LeftOnClipboard("hello (sent)".to_string())),
            access == Access::WithoutOnClipboard,
            "{access:?}"
        );
        assert_eq!(
            events[events.len() - 3..],
            [
                Event::Overlay(access.after_dictation()),
                Event::Complete(TranscriptionOutcome::Typed, SAMPLES),
                Event::Finished,
            ],
            "{access:?}"
        );
    }
}

#[test]
fn a_dictation_that_does_not_finish_in_time_says_how_far_it_came() {
    says_how_far_it_came(Script::default());
}

#[test]
fn a_dictation_that_does_not_finish_in_time_says_how_far_it_came_on_a_slow_machine() {
    // As on a busy Windows runner: the way from the recording's end to the
    // provider takes longer than the test once waited for (500 ms), here
    // because the transcription is held back for 600 ms. The message must
    // still name the post-processing the dictation waits in.
    let gate = Gate::default();
    let opener = {
        let gate = gate.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(600));
            gate.open();
        })
    };
    says_how_far_it_came(Script {
        hold_transcription: Some(gate),
        ..Script::default()
    });
    opener.join().expect("the gate's opener");
}

/// A test that waits in vain names what happened by then and what the
/// provider's servers saw, so a failure on a busy machine says where the
/// time went. Here the provider takes the request and never answers, so
/// the dictation waits for it.
///
/// The message is asked for only once the request reached the provider,
/// however long the way there took: a wait of a fixed time found the
/// dictation still transcribing on a busy machine. The provider's time
/// limit is a minute, so the dictation doesn't end by itself while the
/// test looks; it ends once the provider goes.
fn says_how_far_it_came(script: Script) {
    let silent = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let provider = format!("http://{}", silent.local_addr().unwrap());
    let mut settings = with_two_ends(post_process_settings(&provider));
    settings.post_process_timeout_secs = 60;
    settings
        .end_keys
        .iter_mut()
        .find(|end| end.id == POST_PROCESS_ID)
        .expect("a default end shortcut")
        .post_processes = true;
    let ports = FakePorts::new(script);
    let coordinator = coordinator_with(&ports, settings);
    toggle_press(&coordinator);
    second_end_press(&coordinator);
    let request = accept_within(&silent, Duration::from_secs(60), &ports);
    let failure = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        ports.expect_finished(Duration::from_millis(100), "the test's own words");
    }))
    .expect_err("no dictation finished");
    let message = failure
        .downcast_ref::<String>()
        .cloned()
        .unwrap_or_default();
    assert!(
        message.starts_with("the test's own words: no dictation finished within"),
        "{message}"
    );
    assert!(message.contains("StopRecording"), "{message}");
    assert!(message.contains("told the coordinator:"), "{message}");
    // Each thread of the dictation, with the port call it waits in: here
    // the flow's, in the post-processing that waits for the provider.
    assert!(message.contains("threads:\n"), "{message}");
    assert!(
        message.contains("in post_process's future (since "),
        "{message}"
    );
    assert!(
        message.contains("provider's servers:\nno provider's server started on this thread"),
        "{message}"
    );
    // Let go of the dictation.
    drop(request);
    drop(silent);
    ports.expect_finished(Duration::from_secs(10), "after the provider went");
}

/// The connection the dictation's request opened at `provider`, kept open
/// and never answered. Fails the test where none came within `limit`,
/// with what the dictation did by then.
fn accept_within(
    provider: &std::net::TcpListener,
    limit: Duration,
    ports: &FakePorts,
) -> std::net::TcpStream {
    provider
        .set_nonblocking(true)
        .expect("a provider that doesn't block");
    let waited = Instant::now();
    loop {
        match provider.accept() {
            Ok((connection, _)) => return connection,
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                if waited.elapsed() > limit {
                    ports.expect_finished(Duration::ZERO, "no request reached the provider");
                    panic!("no request reached the provider within {limit:?}");
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            Err(error) => panic!("the provider's accept failed: {error}"),
        }
    }
}

#[test]
fn an_end_shortcuts_prompt_goes_to_the_post_processing_as_its_instruction() {
    // Stage 1 of the workflows (user, 2026-12-11, 271 a and 272 a): ⌃E ends
    // and post-processes with "Auf Englisch" of the library, in a spoken
    // instruction's place, beside the profile's prompts.
    let (url, requests) = llm_server(vec![("200 OK", POLISHED)]);
    let ports = FakePorts::new(Script::default());
    let mut settings = with_two_ends(post_process_settings(&url));
    settings
        .post_process_prompts
        .push(danywhere_core::settings::LLMPrompt {
            id: "prompt_1797000000001".to_string(),
            name: "Auf Englisch".to_string(),
            prompt: "Translate into English.".to_string(),
        });
    let end = settings
        .end_keys
        .iter_mut()
        .find(|end| end.id == POST_PROCESS_ID)
        .expect("a default end shortcut");
    end.post_processes = true;
    end.prompt_id = "prompt_1797000000001".to_string();
    let coordinator = coordinator_with(&ports, settings);
    toggle_press(&coordinator);
    second_end_press(&coordinator);
    ports.expect_finished(Duration::from_secs(10), "");

    let events = ports.take_events();
    assert!(
        events.contains(&Event::SpokenInstruction(
            "Translate into English.".to_string()
        )),
        "{events:?}"
    );
    let request = requests
        .recv_timeout(Duration::from_secs(5))
        .unwrap()
        .to_string();
    assert!(request.contains("Translate into English."), "{request}");
    assert!(request.contains("hello"), "{request}");
    // History keeps what was spoken: nothing.
    assert_eq!(
        ports.entries()[0].post_processed_text.as_deref(),
        Some("polished")
    );
}

#[test]
fn a_profile_that_always_post_processes_post_processes_an_end_shortcuts_dictation() {
    let (url, requests) = llm_server(vec![("200 OK", POLISHED)]);
    let ports = FakePorts::new(Script::default());
    let mut settings = with_end(
        with_two_ends(post_process_settings(&url)),
        POST_PROCESS_ID,
        " (sent)",
        false,
    );
    settings.post_process_mode = danywhere_core::settings::PostProcessMode::Always;
    let coordinator = coordinator_with(&ports, settings);
    toggle_press(&coordinator);
    second_end_press(&coordinator);
    ports.expect_finished(Duration::from_secs(10), "");

    let events = ports.take_events();
    assert!(events.contains(&Event::PostProcess {
        post_process: true,
        with_window: false,
    }));
    assert!(events.iter().any(|event| matches!(
        event,
        Event::Paste { text, append_text, .. } if text == "polished" && append_text == " (sent)"
    )));
    assert!(requests
        .recv_timeout(Duration::from_secs(5))
        .unwrap()
        .to_string()
        .contains("hello"));
    assert_eq!(
        ports.entries()[0].post_processed_text.as_deref(),
        Some("polished")
    );
}

#[test]
fn never_post_processing_no_shortcut_post_processes() {
    // Post-processing is set up but the profile never post-processes:
    // neither an end shortcut nor the toggle from outside
    // (`--toggle-post-process`, as after an instruction key) sends the
    // text to the provider.
    let (url, requests) = llm_server(vec![("200 OK", POLISHED), ("200 OK", POLISHED)]);
    let mut settings = with_end(
        with_end(
            with_two_ends(post_process_settings(&url)),
            POST_PROCESS_ID,
            " (sent)",
            false,
        ),
        danywhere_core::end_keys::PLAIN_ID,
        " (sent)",
        false,
    );
    settings.post_process_mode = danywhere_core::settings::PostProcessMode::Never;
    // `--toggle-post-process` ends as a press of the first start
    // shortcut (`start_keys::remote_toggle`): the end with its
    // combination, which appends the same.
    let (remote_binding, remote_end) =
        danywhere_core::start_keys::remote_toggle(&ProfileValues::from_settings(&settings), true)
            .expect("a start shortcut");
    assert!(remote_end.after_instruction_key());

    let ports = FakePorts::new(Script::default());
    let coordinator = coordinator_with(&ports, settings.clone());
    toggle_press(&coordinator);
    second_end_press(&coordinator);
    ports.expect_finished(Duration::from_secs(10), "");
    let by_end_key = ports.take_events();

    let ports = FakePorts::new(Script::default());
    let coordinator = coordinator_with(&ports, settings);
    coordinator.send_external_input(&remote_binding, "--toggle-post-process", remote_end.clone());
    // Longer than the coordinator's debounce, so the second one counts.
    std::thread::sleep(Duration::from_millis(60));
    coordinator.send_external_input(&remote_binding, "--toggle-post-process", remote_end);
    ports.expect_finished(Duration::from_secs(10), "");
    let toggled = ports.take_events();

    for (case, events) in [("end shortcut", by_end_key), ("toggled", toggled)] {
        assert!(
            events.contains(&Event::PostProcess {
                post_process: false,
                with_window: false,
            }),
            "{case}: {events:#?}"
        );
        assert!(
            events.iter().any(|event| matches!(
                event,
                Event::Paste { text, append_text, .. } if text == "hello" && append_text == " (sent)"
            )),
            "{case}: {events:#?}"
        );
        assert!(
            !events.iter().any(|event| matches!(event, Event::Raise(_))),
            "{case}: {events:#?}"
        );
    }
    assert!(
        requests.try_recv().is_err(),
        "a request went to the provider"
    );
}

#[test]
fn a_refused_effort_is_a_warning_unless_post_processing_failed() {
    assert_eq!(pasted_dictation_notice(None, false, None), None);
    assert_eq!(
        pasted_dictation_notice(None, false, Some("claude-sonnet-4-6")),
        Some(
            Notice::new(
                NoticeCode::PostProcessEffortRefused,
                NoticeSource::Dictation
            )
            .with_detail("claude-sonnet-4-6".to_string())
        )
    );
    // DanyWhere: the failure's notice names its reason.
    let failure = PostProcessFailure::new(
        &post_process_settings(&no_server()),
        FailureReason::Unreachable,
    );
    assert_eq!(
        pasted_dictation_notice(Some(&failure), false, Some("claude-sonnet-4-6")),
        Some(post_process_failed("unreachable"))
    );
}
