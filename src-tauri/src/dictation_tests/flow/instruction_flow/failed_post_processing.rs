//! DanyWhere: a dictation that ends without text because its
//! post-processing failed: a spoken instruction alone ("write a short
//! thank-you note") whose post-processing ran out of time, found no credit,
//! had its key refused or wasn't set up. It used to end in silence, the
//! overlay just gone; now the failure's notice says why, as after any other
//! dictation whose post-processing failed (`PostProcessFailed`), and the
//! dictation counts as failed.

use super::*;
use danywhere_core::post_process_job::JobDone;
use danywhere_core::post_process_place::testing::FakeServer;
use danywhere_core::post_process_place::{ServerJobError, ServerPostProcessing};
use danywhere_core::server_protocol::{OfferedLlm, PostProcessOffer};

/// What the instruction alone is heard as.
const THANKS: &str = "write a short thank-you note";

/// Every reason a post-processing fails for, but the two that
/// `missing_selection::got_nothing_back` takes (an empty or implausible
/// reply, which keep `InstructionGaveNoText`). [`tested`] has a `match`
/// without a wildcard: a new reason doesn't build until it says whether it
/// belongs here, and then it goes into this list.
fn reasons() -> Vec<FailureReason> {
    vec![
        FailureReason::NotSetUp,
        FailureReason::NoProvider,
        FailureReason::NoModel,
        FailureReason::NoPrompt,
        FailureReason::NoApiKey,
        FailureReason::NoSignIn,
        FailureReason::KeyRefused,
        FailureReason::NoCredit,
        FailureReason::FreeDailyLimit,
        FailureReason::KeyLimit,
        FailureReason::FreeBusy,
        FailureReason::PlanLimit,
        FailureReason::PlanNotEligible,
        FailureReason::SignInExpired,
        FailureReason::RateLimited,
        FailureReason::ModelNotFound,
        FailureReason::Unreachable,
        FailureReason::Timeout,
        FailureReason::Status(503),
        FailureReason::Truncated,
        FailureReason::TooLongForLocalModel,
        FailureReason::Unavailable,
        FailureReason::LocalModelMissing,
        FailureReason::TooLittleMemory,
        FailureReason::ServerDidNotPostProcess,
        FailureReason::other("connection reset by peer"),
        FailureReason::Unknown,
    ]
}

/// Whether `reason` is one [`reasons`] lists: every reason but the two of
/// `got_nothing_back`, and the one only History's wand meets.
fn tested(reason: &FailureReason) -> bool {
    match reason {
        FailureReason::NotSetUp
        | FailureReason::NoProvider
        | FailureReason::NoModel
        | FailureReason::NoPrompt
        | FailureReason::NoApiKey
        | FailureReason::NoSignIn
        | FailureReason::KeyRefused
        | FailureReason::NoCredit
        | FailureReason::FreeDailyLimit
        | FailureReason::KeyLimit
        | FailureReason::FreeBusy
        | FailureReason::PlanLimit
        | FailureReason::PlanNotEligible
        | FailureReason::SignInExpired
        | FailureReason::RateLimited
        | FailureReason::ModelNotFound
        | FailureReason::Unreachable
        | FailureReason::Timeout
        | FailureReason::Status(_)
        | FailureReason::Truncated
        | FailureReason::TooLongForLocalModel
        | FailureReason::Unavailable
        | FailureReason::LocalModelMissing
        | FailureReason::TooLittleMemory
        | FailureReason::ServerDidNotPostProcess
        | FailureReason::Other(_)
        | FailureReason::Unknown => true,
        FailureReason::EmptyReply | FailureReason::ImplausibleReply => false,
        // History's wand alone: a dictation never fails so.
        FailureReason::ProfileGone => false,
    }
}

/// The notice of `failure`.
fn failed(failure: &PostProcessFailure) -> Notice {
    failure.notice(NoticeCode::PostProcessFailed, NoticeSource::Dictation)
}

/// Speaks [`THANKS`] alone, with nothing dictated before the cut, through
/// `ports` and ends it with `settings`; its events from the end on. A mail
/// collected as context is what it works on: without anything to work on
/// nothing would go out (`nothing_back::nothing_to_work_on`).
fn instruction_alone(ports: &FakePorts, settings: AppSettings) -> Vec<Event> {
    let slot = slot();
    cut(ports, slot);
    ports.take_events();
    let settings = with_end(settings, PLAIN, "", false);
    let mut snapshot = snapshot_of(settings, None, EndChoice::Key(PLAIN.to_string()));
    snapshot.collected = vec![danywhere_core::collected_context::ContextPiece {
        text: "Danke für die Einladung am Freitag.".to_string(),
        app: Some("Mail".to_string()),
    }];
    end(ports, slot, snapshot);
    ports.take_events()
}

/// The ports of an instruction alone, as [`instruction_alone`] speaks it,
/// with `extra`'s failure, server, cancel and recording fault.
fn speaking_alone(extra: Script) -> FakePorts {
    FakePorts::new(Script {
        post_process_fails: extra.post_process_fails,
        server_session: extra.server_session,
        cancel_at: extra.cancel_at,
        recording_fault: extra.recording_fault,
        ..script(tone(0), tone(SAID), THANKS)
    })
}

/// Asserts that an instruction alone ended with `expected` and nothing
/// else: nothing inserted, the tray idle, the notice where the overlay was,
/// failed, and History keeps the instruction with the failure's reason.
fn ends_with_the_failure(ports: &FakePorts, events: &[Event], expected: &Notice, case: &str) {
    let raised: Vec<&Event> = events
        .iter()
        .filter(|event| matches!(event, Event::Raise(_) | Event::RaiseWithoutOverlay(_)))
        .collect();
    assert_eq!(
        raised,
        [&Event::Raise(expected.clone())],
        "{case}: exactly one notice: {events:#?}"
    );
    assert!(
        !events
            .iter()
            .any(|event| matches!(event, Event::SpawnPaste | Event::Paste { .. })),
        "{case}: nothing inserted: {events:#?}"
    );
    assert_eq!(
        events[events.len() - 3..],
        [
            Event::Raise(expected.clone()),
            Event::Complete(TranscriptionOutcome::Failed, SAID),
            Event::Finished,
        ],
        "{case}: the notice takes the overlay's place, nothing after it: {events:#?}"
    );
    let entries = ports.entries();
    assert_eq!(entries.len(), 1, "{case}");
    let entry = &entries[0];
    assert_eq!(entry.transcription_text, "", "{case}");
    assert_eq!(entry.post_processed_text, None, "{case}");
    assert_eq!(entry.spoken_instruction.as_deref(), Some(THANKS), "{case}");
    assert!(entry.spoken_instruction_file.is_some(), "{case}");
    assert_eq!(
        entry
            .dictation
            .as_ref()
            .and_then(|record| record.post_process_failure.clone()),
        Some(expected.detail.clone().unwrap_or_else(|| "{}".to_string())),
        "{case}: the entry keeps why"
    );
}

#[test]
fn every_listed_reason_is_one_the_notice_is_for() {
    let listed = reasons();
    assert!(listed.iter().all(tested));
    assert_eq!(
        listed.len(),
        27,
        "every reason but the two of got_nothing_back"
    );
}

#[test]
fn an_instruction_alone_whose_post_processing_fails_says_why() {
    for reason in reasons() {
        let case = format!("{reason:?}");
        let settings = post_process_settings(&no_server());
        let failure = PostProcessFailure::new(&settings, reason.clone());
        let ports = speaking_alone(Script {
            post_process_fails: Some(failure.clone()),
            ..Script::default()
        });
        let events = instruction_alone(&ports, settings);
        let expected = failed(&failure);
        // The detail names the reason; one not known has none.
        let detail = expected
            .detail
            .as_deref()
            .map(|detail| serde_json::from_str::<serde_json::Value>(detail).unwrap());
        assert_eq!(
            detail.as_ref().map(|detail| detail["reason"].clone()),
            reason.name().map(serde_json::Value::from),
            "{case}"
        );
        ends_with_the_failure(&ports, &events, &expected, &case);
    }
}

/// A provider that takes every request and never answers.
fn silent_provider() -> String {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        let mut held = Vec::new();
        for stream in listener.incoming() {
            held.push(stream);
        }
    });
    format!("http://{address}")
}

/// How long [`an_instruction_alone_that_runs_out_of_time_says_so_with_the_seconds`]
/// waits for the dictation to end: far past its limit of 5 s, so that a
/// busy machine has all the time it needs, and well short of Handy's fixed
/// 60 s, so that a limit taken from anywhere but the settings fails, as one
/// that isn't kept at all does.
const LIMIT_KEPT_WITHIN: Duration = Duration::from_secs(30);

#[test]
fn an_instruction_alone_that_runs_out_of_time_says_so_with_the_seconds() {
    // For real: the provider takes the request and never answers, so only
    // the limit ends the post-processing.
    let mut settings = post_process_settings(&silent_provider());
    settings.post_process_timeout_secs = 5;
    let ports = speaking_alone(Script::default());
    let started = Instant::now();
    // On a thread of its own: a limit that isn't kept fails the test
    // rather than holding it forever.
    let (done, ended) = std::sync::mpsc::channel();
    let dictating = ports.clone();
    std::thread::spawn(move || {
        let _ = done.send(instruction_alone(&dictating, settings));
    });
    let events = ended
        .recv_timeout(LIMIT_KEPT_WITHIN)
        .expect("the post-processing's limit of 5 s ends the dictation");
    let took = started.elapsed();
    // The seconds come from the limit that ran out.
    let expected = post_process_failed_with(serde_json::json!({
        "reason": "timeout",
        "providerId": "openai",
        "provider": "OpenAI",
        "model": "model",
        "seconds": 5,
    }));
    ends_with_the_failure(&ports, &events, &expected, "timeout");
    // Not before the time is up. How long after it depends on how busy the
    // machine is, which this test doesn't measure.
    assert!(took >= Duration::from_secs(5), "{took:?}");
}

fn post_process_failed_with(detail: serde_json::Value) -> Notice {
    notice(NoticeCode::PostProcessFailed).with_detail(detail.to_string())
}

/// The server's own model the tests' servers post-process with.
const OWN_MODEL: &str = "gemma-4-12b";

/// Settings in which a server of `kind` is to post-process with
/// [`OWN_MODEL`], and the profile's provider can't be reached.
fn server_settings(kind: danywhere_core::sharplight_server::ServerKind) -> AppSettings {
    let mut settings = post_process_settings(&no_server());
    settings.server_kind = kind;
    settings.server_address = "wss://server.example:8443".to_string();
    settings.sharplight_address = "https://sharplight.example/v1".to_string();
    settings.server_post_processing = ServerPostProcessing::Model {
        id: OWN_MODEL.to_string(),
    };
    settings
}

/// A server with an open session that offers [`OWN_MODEL`] and answers
/// `answer`.
fn server_answering(answer: Result<JobDone, ServerJobError>) -> FakeServer {
    let server = FakeServer::default();
    server.connected(
        "trooper-frankfurt",
        PostProcessOffer {
            models: vec![OfferedLlm {
                id: OWN_MODEL.to_string(),
            }],
            ..Default::default()
        },
    );
    server.answers(answer);
    server
}

#[test]
fn an_instruction_alone_a_server_did_not_post_process_says_why() {
    use danywhere_core::sharplight_server::ServerKind;
    for kind in [ServerKind::Danywhere, ServerKind::Sharplight] {
        // The server ran it, and the model's account has no credit.
        let server = server_answering(Err(ServerJobError::Failed(FailureReason::NoCredit)));
        let ports = speaking_alone(Script {
            server_session: Some(server.clone()),
            ..Script::default()
        });
        let events = instruction_alone(&ports, server_settings(kind));
        assert_eq!(server.ran().len(), 1, "{kind:?}");
        ends_with_the_failure(
            &ports,
            &events,
            &post_process_failed_with(serde_json::json!({
                "reason": "no-credit",
                "model": OWN_MODEL,
            })),
            &format!("{kind:?}, no credit"),
        );

        // It ran out of the job's time, which the detail names.
        let server = server_answering(Err(ServerJobError::TimedOut));
        let ports = speaking_alone(Script {
            server_session: Some(server.clone()),
            ..Script::default()
        });
        let events = instruction_alone(&ports, server_settings(kind));
        let limit = server.ran()[0].2.as_secs();
        ends_with_the_failure(
            &ports,
            &events,
            &post_process_failed_with(serde_json::json!({
                "reason": "timeout",
                "model": OWN_MODEL,
                "seconds": limit,
            })),
            &format!("{kind:?}, timeout"),
        );

        // No session: nothing was post-processed, and nothing went to the
        // profile's provider.
        let ports = speaking_alone(Script {
            server_session: Some(FakeServer::default()),
            ..Script::default()
        });
        let events = instruction_alone(&ports, server_settings(kind));
        ends_with_the_failure(
            &ports,
            &events,
            &post_process_failed_with(serde_json::json!({"reason": "server-did-not-post-process"})),
            &format!("{kind:?}, no session"),
        );
    }
}

/// DanyWhere: no text may be lost (`llm_request::read_answer`): what a
/// server's model answered that couldn't be used without losing text fails
/// the post-processing as any failure of that reason does, and History keeps it
/// where it came back to this computer (a Sharplight server's chat model,
/// which the app asks through the flow).
#[test]
fn an_answer_a_server_s_model_gave_that_would_lose_text_is_kept_in_history() {
    use danywhere_core::post_process_place::UnusableAnswer;
    use danywhere_core::sharplight_server::ServerKind;
    const CAME: &str = r#"{"parts":["Danke.","Und tschüss."]}"#;
    for kind in [ServerKind::Danywhere, ServerKind::Sharplight] {
        let run = |answer| {
            let server = server_answering(Err(answer));
            let ports = speaking_alone(Script {
                server_session: Some(server.clone()),
                ..Script::default()
            });
            let events = instruction_alone(&ports, server_settings(kind));
            assert_eq!(server.ran().len(), 1, "{kind:?}");
            (ports, events)
        };
        // It ends as a post-processing that failed for that reason does.
        let (_, failed) = run(ServerJobError::Failed(FailureReason::ImplausibleReply));
        let (ports, events) = run(ServerJobError::Unusable {
            reason: FailureReason::ImplausibleReply,
            answer: UnusableAnswer::new(CAME),
        });
        assert_eq!(events, failed, "{kind:?}");
        assert!(
            !events
                .iter()
                .any(|event| matches!(event, Event::SpawnPaste | Event::Paste { .. })),
            "{kind:?}: nothing inserted: {events:#?}"
        );
        let requests = ports.entries()[0]
            .dictation
            .as_ref()
            .map(|record| record.failed_requests.clone())
            .unwrap_or_default();
        assert_eq!(requests.len(), 1, "{kind:?}: {requests:?}");
        assert_eq!(requests[0].answer.as_deref(), Some(CAME), "{kind:?}");
        assert!(!format!("{requests:?}").contains("tschüss"), "{kind:?}");
    }
}

#[test]
fn a_recording_that_broke_off_and_a_failed_post_processing_say_why_no_text_came() {
    // The instruction was heard and post-processed; that failed. The text
    // would have come without the broken recording, so the failure is why
    // none came.
    let settings = post_process_settings(&no_server());
    let failure = PostProcessFailure::new(&settings, FailureReason::NoCredit);
    let ports = speaking_alone(Script {
        post_process_fails: Some(failure.clone()),
        recording_fault: Some(
            danywhere_core::dictation_flow::ports::RecordingFault::MicrophoneLost,
        ),
        ..Script::default()
    });
    let events = instruction_alone(&ports, settings);
    ends_with_the_failure(&ports, &events, &failed(&failure), "broken recording");
}

#[test]
fn a_cancel_after_a_failed_post_processing_still_says_nothing() {
    let settings = post_process_settings(&no_server());
    let failure = PostProcessFailure::new(&settings, FailureReason::NoCredit);
    let ports = speaking_alone(Script {
        post_process_fails: Some(failure),
        cancel_at: Some(CancelAt::AfterPostProcessing),
        ..Script::default()
    });
    let events = instruction_alone(&ports, settings);
    assert!(
        !events
            .iter()
            .any(|event| matches!(event, Event::Raise(_) | Event::RaiseWithoutOverlay(_))),
        "{events:#?}"
    );
    assert_eq!(
        events[events.len() - 2..],
        [Event::Overlay(Overlay::Hide), Event::Finished,]
    );
    assert!(ports.entries().is_empty());
}

#[test]
fn a_dictated_text_the_hook_empties_after_a_failed_post_processing_says_why() {
    // The post-processing failed, so the transcript goes on; the user's
    // hook makes nothing of it. Without the notice the failure would go
    // unsaid.
    let settings = post_process_settings(&no_server());
    let failure = PostProcessFailure::new(&settings, FailureReason::KeyRefused);
    let ports = FakePorts::new(Script {
        post_process_fails: Some(failure.clone()),
        hook: Some(|_| String::new()),
        ..Script::default()
    });
    finish(&ports, snapshot_of(settings, None, post_processing()));
    let events = ports.take_events();
    assert_eq!(
        after(&events, &Event::Hook("hello".to_string())),
        [
            Event::Raise(failed(&failure)),
            Event::Complete(TranscriptionOutcome::Failed, SAMPLES),
            Event::Finished,
        ]
    );
}

#[test]
fn a_dictated_text_the_hook_empties_without_a_failure_still_ends_quietly() {
    let ports = FakePorts::new(Script {
        hook: Some(|_| String::new()),
        ..Script::default()
    });
    finish(&ports, snapshot_with(get_default_settings()));
    let events = ports.take_events();
    assert_eq!(
        after(&events, &Event::Hook("hello".to_string())),
        [
            Event::Overlay(Overlay::Hide),
            Event::Complete(TranscriptionOutcome::Empty, SAMPLES),
            Event::Finished,
        ]
    );
}
