//! A server set in the settings comes first: what it holds and runs, what
//! comes back to this computer, and what History says of either.

use super::*;
use danywhere_core::server_sign::Holder;
use danywhere_core::speech_server::ServerDown;

/// What the transcription of `seconds` of audio says of the server.
fn servers_part(test: &Setup, seconds: usize) -> Option<StepServer> {
    test.manager
        .transcribe_batch(vec![0.0; seconds * SECOND], &test.settings)
        .unwrap()
        .server
}

/// The name the server of the tests gives while a session is open.
fn named() -> Option<String> {
    Some(SERVER_NAME.to_string())
}

#[test]
fn a_server_that_offers_the_model_holds_it_and_this_computer_loads_nothing() {
    let with = with_server();
    with.server_is_there();

    with.test.manager.load_model(&id(ULTRA)).unwrap();

    assert_eq!(
        with.remote.loads(),
        vec![LoadRequest {
            model: with.test.file(ULTRA),
            cpu_only: false,
            live: false
        }]
    );
    let test = &with.test;
    assert!(test.runs.loads().is_empty(), "{:?}", test.runs.loads());
    assert!(test.manager.is_model_loaded());
    assert_eq!(test.manager.holding_engine(), Some(Engine::Server));
    assert_eq!(test.manager.current_backend().as_deref(), Some("server"));
    // The server runs its pieces with Sharplight too.
    assert_eq!(test.manager.piece_limits(), PieceLimits::SHARPLIGHT);

    assert_eq!(test.dictate(2).unwrap(), SERVER_TEXT);
    assert_eq!(
        with.remote.runs(),
        vec![(
            2 * SECOND,
            RunRequest {
                language: Some("de".to_string()),
                ..Default::default()
            }
        )]
    );
    assert!(test.runs.runs().is_empty(), "{:?}", test.runs.runs());
    assert_eq!(
        test.journal(),
        vec!["the server is asked", "the server runs"]
    );
    // Nothing failed: the only word about the server is that an older
    // notice of it, if there was one, has ended.
    assert_eq!(
        with.server_notices(),
        vec![NoticeCall::Clear(
            NoticeSource::Model,
            Some(NoticeCode::ServerDidNotTranscribe)
        )]
    );
}

#[test]
fn without_a_server_set_the_server_is_asked_nothing() {
    let with = with_server();

    with.test.manager.load_model(&id(ULTRA)).unwrap();
    assert_eq!(with.test.dictate(2).unwrap(), RecordingRuns::TEXT);

    assert!(with.remote.loads().is_empty(), "{:?}", with.remote.loads());
    assert!(with.remote.runs().is_empty(), "{:?}", with.remote.runs());
    assert_eq!(with.test.manager.holding_engine(), Some(Engine::Sharplight));
    assert_eq!(
        with.test.journal(),
        vec!["Sharplight loads", "Sharplight runs"]
    );
    assert_eq!(with.server_notices(), Vec::new());
}

#[test]
fn a_server_that_is_there_and_does_not_take_the_model_leaves_it_here_without_a_word() {
    let with = with_server();
    with.link
        .connected(vec![offered("another-model", false, true)]);
    with.remote
        .answer_load(Err("the server doesn't offer the model".to_string().into()));

    with.test.manager.load_model(&id(ULTRA)).unwrap();

    assert_eq!(with.remote.loads().len(), 1);
    assert_eq!(with.test.manager.holding_engine(), Some(Engine::Sharplight));
    assert_eq!(with.test.dictate(2).unwrap(), RecordingRuns::TEXT);
    assert!(with.remote.runs().is_empty(), "{:?}", with.remote.runs());
    // Nothing failed, so nothing is said.
    assert_eq!(with.server_notices(), Vec::new());
}

#[test]
fn a_server_without_a_session_when_the_model_loads_leaves_it_here_and_a_notice_says_so() {
    let with = with_server();
    with.link.set();
    with.remote
        .answer_load(Err("no session with the server".to_string().into()));

    with.test.manager.load_model(&id(ULTRA)).unwrap();

    assert_eq!(with.test.manager.holding_engine(), Some(Engine::Sharplight));
    assert_eq!(with.test.dictate(2).unwrap(), RecordingRuns::TEXT);
    assert_eq!(with.server_notices(), vec![said_so()]);
}

#[test]
fn a_run_the_server_fails_is_run_here_with_the_same_audio_and_a_notice_says_so() {
    let with = with_server();
    with.server_is_there();
    with.test.manager.load_model(&id(ULTRA)).unwrap();
    with.server_notices();
    with.remote.answer_run(Err(RunError::Failed(
        "the connection to the server was lost".to_string(),
    )));

    // The dictation gets its text all the same, from this computer.
    assert_eq!(with.test.dictate(3).unwrap(), RecordingRuns::TEXT);

    let test = &with.test;
    assert_eq!(with.remote.runs().len(), 1);
    assert_eq!(with.remote.unloads(), 1);
    assert_eq!(test.runs.loads()[0].model, test.file(ULTRA));
    assert_eq!(
        test.runs.runs(),
        vec![(
            3 * SECOND,
            RunRequest {
                language: Some("de".to_string()),
                ..Default::default()
            }
        )]
    );
    assert_eq!(
        test.journal(),
        vec![
            "the server is asked",
            "the server runs",
            "the server lets go",
            "Sharplight loads",
            "Sharplight runs"
        ]
    );
    assert_eq!(test.manager.holding_engine(), Some(Engine::Sharplight));
    assert!(test.manager.is_model_loaded());
    assert_eq!(with.server_notices(), vec![said_so()]);

    // Until the model is loaded again, the server is not asked, and
    // nothing more is said.
    assert_eq!(test.dictate(1).unwrap(), RecordingRuns::TEXT);
    assert_eq!(with.remote.runs().len(), 1);
    assert_eq!(with.server_notices(), Vec::new());
}

#[test]
fn a_cancelled_run_stays_cancelled_and_the_model_stays_the_servers() {
    let with = with_server();
    with.server_is_there();
    with.test.manager.load_model(&id(ULTRA)).unwrap();
    with.server_notices();
    with.remote.answer_run(Err(RunError::Cancelled));

    let result = with.test.dictate(2);

    assert!(cancelled(&result), "{result:?}");
    let test = &with.test;
    assert_eq!(test.manager.holding_engine(), Some(Engine::Server));
    assert_eq!(with.server_notices(), Vec::new());
    assert_eq!(test.dictate(2).unwrap(), SERVER_TEXT);
}

#[test]
fn a_cancel_reaches_the_servers_run() {
    let with = with_server();
    with.server_is_there();
    with.test.manager.load_model(&id(ULTRA)).unwrap();

    with.test.manager.cancel_transcription();

    assert_eq!(with.remote.cancels(), 1);
}

#[test]
fn a_failure_after_a_cancel_is_a_cancel_and_this_computer_is_not_asked() {
    let with = with_server();
    with.server_is_there();
    with.test.manager.load_model(&id(ULTRA)).unwrap();
    with.server_notices();
    let manager = with.test.manager.clone();
    *lock(&with.engine.during_run) = Some(Box::new(move || manager.cancel_transcription()));
    with.remote
        .answer_run(Err(RunError::Failed("the wait was ended".to_string())));

    let result = with.test.dictate(2);

    assert!(cancelled(&result), "{result:?}");
    let test = &with.test;
    assert_eq!(test.manager.holding_engine(), Some(Engine::Server));
    assert_eq!(with.server_notices(), Vec::new());
}

#[test]
fn unloading_lets_the_server_go_of_the_model() {
    let with = with_server();
    with.server_is_there();
    with.test.manager.load_model(&id(ULTRA)).unwrap();

    with.test.manager.unload_model().unwrap();

    assert_eq!(with.remote.unloads(), 1);
    assert!(!with.test.manager.is_model_loaded());
    assert_eq!(with.test.manager.holding_engine(), None);
}

#[test]
fn a_load_this_computer_takes_ends_what_the_server_held() {
    let with = with_server();
    with.server_is_there();
    with.test.manager.load_model(&id(ULTRA)).unwrap();
    assert_eq!(with.test.manager.holding_engine(), Some(Engine::Server));

    // Nemotron is none of the server's models.
    with.remote
        .answer_load(Err("the server doesn't offer the model".to_string().into()));
    with.test.manager.load_model(&id(NEMOTRON)).unwrap();

    assert_eq!(with.remote.unloads(), 1);
    assert_eq!(with.test.manager.holding_engine(), Some(Engine::Sharplight));
    assert_eq!(with.test.runs.loads().len(), 1);
    assert_eq!(with.test.runs.loads()[0].model, with.test.file(NEMOTRON));
}

#[test]
fn once_the_server_has_a_session_again_the_model_goes_back_to_it_at_its_next_use() {
    let with = with_server();
    with.link.set();
    with.remote
        .answer_load(Err("no session with the server".to_string().into()));
    let manager = &with.test.manager;
    manager.load_model(&id(ULTRA)).unwrap();
    assert_eq!(manager.holding_engine(), Some(Engine::Sharplight));
    assert_eq!(with.server_notices(), vec![said_so()]);
    // Nothing is due while the server is away.
    assert!(!manager.initiate_model_load(&id(ULTRA), true));

    // The link has its session, and the app says so.
    with.server_is_there();
    manager.server_session_opened();

    // The next dictation's start loads the model again, in the server.
    assert!(manager.initiate_model_load(&id(ULTRA), true));
    assert!(wait_until(
        || manager.holding_engine() == Some(Engine::Server)
    ));
    assert_eq!(with.test.runs.unloads(), 1);
    assert_eq!(with.test.dictate(2).unwrap(), SERVER_TEXT);
    // The notice has ended.
    assert_eq!(
        with.server_notices(),
        vec![NoticeCall::Clear(
            NoticeSource::Model,
            Some(NoticeCode::ServerDidNotTranscribe)
        )]
    );
}

/// A Sharplight server's link that reaches the server again: a model this
/// computer holds because a run didn't reach the server goes back to it at
/// its next use.
#[test]
fn a_server_reached_again_takes_back_a_model_a_run_did_not_reach_it_with() {
    let with = with_server();
    with.server_is_there();
    let manager = &with.test.manager;
    manager.load_model(&id(ULTRA)).unwrap();
    with.remote.answer_run(Err(RunError::Unreachable {
        reason: "the connection could not be made".to_string(),
        sent: false,
    }));
    assert_eq!(with.test.dictate(2).unwrap(), RecordingRuns::TEXT);
    assert_eq!(manager.holding_engine(), Some(Engine::Sharplight));
    assert!(!manager.initiate_model_load(&id(ULTRA), true));

    manager.server_reached_again();

    assert!(wait_until(|| manager.initiate_model_load(&id(ULTRA), true)));
    assert!(wait_until(
        || manager.holding_engine() == Some(Engine::Server)
    ));
    assert_eq!(with.test.dictate(2).unwrap(), SERVER_TEXT);
}

/// The same for a model this computer loaded because the server wasn't
/// reached when it was loaded.
#[test]
fn a_server_reached_again_takes_back_a_model_loaded_here_while_it_was_away() {
    let with = with_server();
    with.link.down_for(ServerDown::Unreachable);
    with.remote
        .answer_load(Err("no Sharplight server answers".to_string().into()));
    let manager = &with.test.manager;
    manager.load_model(&id(ULTRA)).unwrap();
    assert_eq!(manager.holding_engine(), Some(Engine::Sharplight));

    with.server_is_there();
    manager.server_reached_again();

    assert!(wait_until(|| manager.initiate_model_load(&id(ULTRA), true)));
    assert!(wait_until(
        || manager.holding_engine() == Some(Engine::Server)
    ));
}

/// A model the server failed a run of stays here when the link reaches the
/// server again: it answered, and failed all the same.
#[test]
fn a_server_reached_again_leaves_a_model_it_failed_a_run_of_here() {
    let with = with_server();
    with.server_is_there();
    let manager = &with.test.manager;
    manager.load_model(&id(ULTRA)).unwrap();
    with.remote
        .answer_run(Err(RunError::Failed("the server answered 500".to_string())));
    assert_eq!(with.test.dictate(2).unwrap(), RecordingRuns::TEXT);
    assert_eq!(manager.holding_engine(), Some(Engine::Sharplight));

    manager.server_reached_again();
    std::thread::sleep(Duration::from_millis(200));

    assert!(!manager.initiate_model_load(&id(ULTRA), true));
    assert_eq!(manager.holding_engine(), Some(Engine::Sharplight));
}

#[test]
fn a_session_that_opens_changes_nothing_for_a_model_the_server_does_not_take() {
    let with = with_server();
    let manager = &with.test.manager;
    // No server is set.
    manager.load_model(&id(ULTRA)).unwrap();
    manager.server_session_opened();
    assert!(!manager.initiate_model_load(&id(ULTRA), true));

    // A server is there, with other models.
    with.link
        .connected(vec![offered("another-model", false, true)]);
    manager.server_session_opened();
    assert!(!manager.initiate_model_load(&id(ULTRA), true));

    // And one that holds the model already has nothing to take back.
    with.server_is_there();
    manager.server_session_opened();
    assert!(manager.initiate_model_load(&id(ULTRA), true));
    assert!(wait_until(
        || manager.holding_engine() == Some(Engine::Server)
    ));
    manager.server_session_opened();
    assert!(!manager.initiate_model_load(&id(ULTRA), true));
}

#[test]
fn a_text_the_server_wrote_says_so_with_the_servers_name() {
    let with = with_server();
    with.server_is_there();
    with.test.manager.load_model(&id(ULTRA)).unwrap();

    assert_eq!(servers_part(&with.test, 2), Some(StepServer::ran(named())));
    // A long recording whose every piece the server ran says the same.
    assert_eq!(
        servers_part(&with.test, 100),
        Some(StepServer::ran(named()))
    );
    assert!(with.remote.runs().len() >= 5, "{:?}", with.remote.runs());
}

#[test]
fn without_a_server_set_a_text_says_nothing_of_one() {
    // A server's recognition that no settings name.
    let with = with_server();
    with.test.manager.load_model(&id(ULTRA)).unwrap();
    assert_eq!(servers_part(&with.test, 2), None);
    // And an app that has none.
    let test = setup();
    test.manager.load_model(&id(ULTRA)).unwrap();
    assert_eq!(servers_part(&test, 2), None);
}

#[test]
fn a_text_written_here_for_lack_of_a_session_says_the_server_was_not_reached() {
    let with = with_server();
    with.link.set();
    with.remote
        .answer_load(Err("no session with the server".to_string().into()));
    with.test.manager.load_model(&id(ULTRA)).unwrap();

    // No session ever told the server's name.
    assert_eq!(
        servers_part(&with.test, 2),
        Some(StepServer::here(None, ServerPart::Unreachable, false))
    );
}

#[test]
fn a_text_written_here_because_the_server_does_not_offer_the_model_says_so() {
    let with = with_server();
    with.link
        .connected(vec![offered("another-model", false, true)]);
    with.remote
        .answer_load(Err("the server doesn't offer the model".to_string().into()));
    with.test.manager.load_model(&id(ULTRA)).unwrap();

    assert_eq!(
        servers_part(&with.test, 2),
        Some(StepServer::here(named(), ServerPart::NotOffered, false))
    );
}

#[test]
fn a_run_the_server_fails_says_so_and_that_the_server_got_the_audio() {
    let with = with_server();
    with.server_is_there();
    with.test.manager.load_model(&id(ULTRA)).unwrap();
    // The server had the run and gave no text for it.
    with.remote.answer_run(Err(RunError::Failed(
        "the server ran nothing (EngineFailed)".to_string(),
    )));
    // The session went after it: the name is the one the server gave
    // when it took the model.
    with.link.gone();

    assert_eq!(
        servers_part(&with.test, 3),
        Some(StepServer::here(named(), ServerPart::Failed, true))
    );
    // Until the model is loaded again this computer writes for that
    // reason, and the server gets nothing.
    assert_eq!(
        servers_part(&with.test, 1),
        Some(StepServer::here(named(), ServerPart::Failed, false))
    );
    assert_eq!(with.remote.runs().len(), 1);
}

// Found in Dev on 2026-12-08: the session went after the server had
// taken the model, the next dictation found none within three seconds,
// and History said "the server couldn't do it" and "sent to the
// server" of audio that never left this computer.
#[test]
fn a_run_that_finds_no_session_says_the_server_was_not_reached_and_got_nothing() {
    let with = with_server();
    with.server_is_there();
    with.test.manager.load_model(&id(ULTRA)).unwrap();
    with.server_notices();
    // The session is gone, and the run waited for a new one in vain.
    with.link.gone();
    with.remote.answer_run(Err(RunError::Unreachable {
        reason: "no session with the server within three seconds".to_string(),
        sent: false,
    }));

    // The name is the one the server gave when it took the model.
    assert_eq!(
        servers_part(&with.test, 3),
        Some(StepServer::here(named(), ServerPart::Unreachable, false))
    );
    // This computer wrote the text, and the notice says so.
    assert_eq!(with.test.runs.runs().len(), 1);
    assert_eq!(with.test.runs.runs()[0].0, 3 * SECOND);
    assert_eq!(with.server_notices(), vec![said_so()]);
    // Until the model is loaded again this computer writes for that
    // reason, and the server gets nothing.
    assert_eq!(
        servers_part(&with.test, 1),
        Some(StepServer::here(named(), ServerPart::Unreachable, false))
    );
    assert_eq!(with.remote.runs().len(), 1);
}

#[test]
fn a_run_whose_connection_went_after_its_audio_says_not_reached_and_sent() {
    let with = with_server();
    with.server_is_there();
    with.test.manager.load_model(&id(ULTRA)).unwrap();
    // The audio went out, then the connection went, and no new session
    // answered in time.
    with.remote.answer_run(Err(RunError::Unreachable {
        reason: "no answer within three seconds after the connection to the server was lost"
            .to_string(),
        sent: true,
    }));
    with.link.gone();

    assert_eq!(
        servers_part(&with.test, 3),
        Some(StepServer::here(named(), ServerPart::Unreachable, true))
    );
    // The text after it never left this computer.
    assert_eq!(
        servers_part(&with.test, 1),
        Some(StepServer::here(named(), ServerPart::Unreachable, false))
    );
    assert_eq!(with.remote.runs().len(), 1);
}

#[test]
fn a_long_recording_the_server_fails_midway_says_it_failed_and_got_audio() {
    let with = with_server();
    with.server_is_there();
    with.test.manager.load_model(&id(ULTRA)).unwrap();
    // The first piece is the server's; it fails the second.
    with.remote.answer_run(Ok(RunText {
        text: "the first piece".to_string(),
        language: None,
    }));
    with.remote
        .answer_run(Err(RunError::Failed("the server ran nothing".to_string())));

    assert_eq!(
        servers_part(&with.test, 100),
        Some(StepServer::here(named(), ServerPart::Failed, true))
    );
    assert_eq!(with.remote.runs().len(), 2);
    assert!(with.test.runs.runs().len() >= 3);
}

#[test]
fn a_server_set_or_taken_away_after_the_load_counts_as_it_is_now() {
    let with = with_server();
    with.test.manager.load_model(&id(ULTRA)).unwrap();
    assert_eq!(servers_part(&with.test, 1), None);

    // Set since, and not reached.
    with.link.set();
    assert_eq!(
        servers_part(&with.test, 1),
        Some(StepServer::here(None, ServerPart::Unreachable, false))
    );
    // Reached, with other models.
    with.link
        .connected(vec![offered("another-model", false, true)]);
    assert_eq!(
        servers_part(&with.test, 1),
        Some(StepServer::here(named(), ServerPart::NotOffered, false))
    );
    // Taken away again: nothing is said, as before there were servers.
    with.link.off();
    assert_eq!(servers_part(&with.test, 1), None);
}

#[test]
fn a_server_taken_away_after_it_failed_a_run_is_said_nothing_of_any_more() {
    let with = with_server();
    with.server_is_there();
    with.test.manager.load_model(&id(ULTRA)).unwrap();
    with.remote
        .answer_run(Err(RunError::Failed("the server ran nothing".to_string())));
    assert_eq!(
        servers_part(&with.test, 2),
        Some(StepServer::here(named(), ServerPart::Failed, true))
    );

    with.link.off();
    assert_eq!(servers_part(&with.test, 2), None);
}

/// What the overlay's sign is asked with (`danywhere_core::server_sign`):
/// who holds the model, and whether this computer could take it back.
#[test]
fn the_holder_is_the_server_while_it_holds_the_model_and_this_computer_once_it_takes_it_back() {
    let with = with_server();
    let manager = &with.test.manager;
    assert_eq!(manager.holder(), Holder::Nobody);
    with.server_is_there();
    manager.load_model(&id(ULTRA)).unwrap();
    assert_eq!(
        manager.holder(),
        Holder::Server {
            model_id: id(ULTRA),
            name: named(),
            runs_here: true
        }
    );

    // The link finds the server away while the person speaks.
    with.link.down_for(ServerDown::Unreachable);
    with.surface.take();
    manager.server_not_reached();

    assert!(wait_until(|| manager.holder() == here(ULTRA)));
    // The tray and the overlay's sign look again once this computer holds
    // it.
    assert!(wait_until(|| looked_again(&with)));
}

/// The holder names the model it holds, so the sign of a dictation with
/// another model (a profile's own) isn't taken from the previous
/// dictation's.
#[test]
fn the_holder_names_the_model_it_holds() {
    let with = with_server();
    with.server_is_there();
    let manager = &with.test.manager;
    manager.load_model(&id(ULTRA)).unwrap();
    assert_eq!(manager.holder().model_id(), Some(id(ULTRA).as_str()));

    manager.load_model(&id(CANARY)).unwrap();
    assert_eq!(manager.holder().model_id(), Some(id(CANARY).as_str()));
}

/// The server is reached again while this computer holds the model it
/// took back: the model goes back at its next use, so the holder reads as
/// a load to come, which the place's rule says the server takes.
#[test]
fn the_holder_reads_as_a_load_to_come_once_the_model_is_to_go_back_to_the_server() {
    let with = with_server();
    with.server_is_there();
    let manager = &with.test.manager;
    manager.load_model(&id(ULTRA)).unwrap();
    with.link.down_for(ServerDown::Unreachable);
    manager.server_not_reached();
    assert!(wait_until(|| manager.holder() == here(ULTRA)));

    with.server_is_there();
    manager.server_reached_again();

    assert!(wait_until(|| manager.holder() == Holder::Loading));
    // The next use loads it, and the server holds it.
    assert!(manager.initiate_model_load(&id(ULTRA), false));
    assert!(wait_until(|| matches!(
        manager.holder(),
        Holder::Server { .. }
    )));
}

/// What of a dictation's audio went to the server, as runs end: a text, a
/// run the server failed and one whose audio was out when the connection
/// went count; one that no session took doesn't. Each dictation begins
/// with nothing sent.
#[test]
fn a_run_that_handed_the_server_its_audio_is_noted_until_the_next_dictation() {
    for (answer, went_out) in [
        (Ok(()), true),
        (
            Err(RunError::Failed("the server ran nothing".to_string())),
            true,
        ),
        (Err(RunError::TimedOut("no answer".to_string())), true),
        (
            Err(RunError::Unreachable {
                reason: "the connection went".to_string(),
                sent: true,
            }),
            true,
        ),
        (
            Err(RunError::Unreachable {
                reason: "no session".to_string(),
                sent: false,
            }),
            false,
        ),
    ] {
        let with = with_server();
        with.server_is_there();
        let manager = &with.test.manager;
        manager.load_model(&id(ULTRA)).unwrap();
        manager.dictation_begins();
        if let Err(error) = answer.clone() {
            with.remote.answer_run(Err(error));
        }
        with.surface.take();

        with.test.dictate(2).unwrap();

        let sent = manager.audio_sent();
        assert_eq!(sent.is_some(), went_out, "{answer:?}");
        if went_out {
            assert_eq!(sent.and_then(|sent| sent.name), named(), "{answer:?}");
        }
        // Once this computer took the dictation over, the overlay's sign
        // looks again; a text from the server leaves its cloud as it was.
        assert_eq!(looked_again(&with), answer.is_err(), "{answer:?}");
        manager.dictation_begins();
        assert_eq!(manager.audio_sent(), None);
    }
}

/// This computer holds `model`.
fn here(model: &str) -> Holder {
    Holder::Here {
        model_id: id(model),
    }
}

/// Whether the manager asked the tray to look again since the last look.
fn looked_again(with: &WithServer) -> bool {
    with.surface
        .take()
        .contains(&danywhere_core::surface::testing::SurfaceCall::RefreshTray)
}

/// The same once a run the server fails is run here.
#[test]
fn the_holder_is_this_computer_once_it_runs_what_the_server_failed_and_the_tray_looks_again() {
    let with = with_server();
    with.server_is_there();
    let manager = &with.test.manager;
    manager.load_model(&id(ULTRA)).unwrap();
    with.surface.take();
    with.remote
        .answer_run(Err(RunError::Failed("the server ran nothing".to_string())));

    assert_eq!(with.test.dictate(2).unwrap(), RecordingRuns::TEXT);

    assert_eq!(manager.holder(), here(ULTRA));
    assert!(looked_again(&with));
}

/// A model without files here stays the server's when the server isn't
/// reached: the recording waits in History.
#[test]
fn the_holder_of_a_model_without_files_stays_the_server_when_it_is_not_reached() {
    let with = with_server_missing(settings(), &[ULTRA]);
    let manager = &with.test.manager;
    with.server_is_there();
    manager.load_model(&id(ULTRA)).unwrap();
    let held = Holder::Server {
        model_id: id(ULTRA),
        name: named(),
        runs_here: false,
    };
    assert_eq!(manager.holder(), held);

    with.link.down_for(ServerDown::Unreachable);
    manager.server_not_reached();

    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(manager.holder(), held);
}

/// The connection went while the server had a run's audio: the link names
/// no server any more, and what went out keeps the name of the server that
/// held the model, as the overlay's sign says it.
#[test]
fn audio_that_went_out_before_the_connection_went_keeps_the_servers_name() {
    let with = with_server();
    with.server_is_there();
    let manager = &with.test.manager;
    manager.load_model(&id(ULTRA)).unwrap();
    manager.dictation_begins();
    with.remote.answer_run(Err(RunError::Unreachable {
        reason: "the connection went".to_string(),
        sent: true,
    }));
    with.link.down_for(ServerDown::Unreachable);

    let _ = with.test.dictate(2);

    assert_eq!(manager.audio_sent().and_then(|sent| sent.name), named());
}
