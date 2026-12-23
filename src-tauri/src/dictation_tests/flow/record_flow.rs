//! DanyWhere: what a dictation's History entry keeps of its making and
//! delivery (V6 of the sidecar note
//! `qa/2026-12-06_0515_verlauf-angaben-einheitlich.md`; user, 2026-12-06):
//! the profile it ended with, its end, why its post-processing failed, and
//! how and where its text went, word for word.

use super::input_method_flow::with_input_method;
use super::*;
use danywhere_core::dictation_record::{
    DeliveryWay, DictationRecord, RecordedDelivery, RecordedEnd,
};
use danywhere_core::failed_request::{FailedRequest, Reached};
use danywhere_core::history_versions::StepProfile;
use danywhere_core::insertion::testing::inserted;

/// The application in front in these tests.
const FRONT: &str = "iTerm2";

/// The entry's record, its delivery's time checked and set to 0.
fn record_of(ports: &FakePorts) -> DictationRecord {
    let entries = ports.entries();
    assert_eq!(entries.len(), 1);
    let mut record = entries[0]
        .dictation
        .clone()
        .expect("the dictation keeps a record");
    if let Some(delivered) = record.delivered.as_mut() {
        assert!(delivered.at > 1_700_000_000, "{}", delivered.at);
        delivered.at = 0;
    }
    record
}

/// What `snapshot`'s dictation keeps of its making: the default profile by
/// its name, and its end.
fn made_by(snapshot: &DictationSnapshot) -> DictationRecord {
    let name = snapshot
        .settings
        .profiles
        .iter()
        .find(|profile| profile.id == snapshot.profile_id)
        .map(|profile| profile.name.clone())
        .unwrap_or_default();
    DictationRecord {
        profile: Some(StepProfile {
            id: snapshot.profile_id.clone(),
            name,
        }),
        end: Some(RecordedEnd::of(&snapshot.end)),
        post_process_failure: None,
        delivered: None,
        failed_requests: Vec::new(),
        server_needed: None,
        failed_step: None,
        not_transcribed: false,
    }
}

/// Heard as nothing, its transcription ended all the same: neither its
/// entry nor the note beside its recording calls it never transcribed, as
/// they call a pause no model heard (`own_sound_flow`).
#[test]
fn a_dictation_heard_as_nothing_was_transcribed() {
    let ports = FakePorts::new(Script {
        transcription: Ok(String::new()),
        ..Script::default()
    });
    finish(&ports, snapshot_with(get_default_settings()));
    assert!(!record_of(&ports).not_transcribed);
    let notes = ports.notes_kept();
    assert!(!notes.is_empty());
    assert!(notes.iter().all(|(note, _)| !note.not_transcribed));
}

fn delivered(way: DeliveryWay, text: &str, append_text: &str) -> RecordedDelivery {
    RecordedDelivery {
        way,
        paste_method: None,
        app_name: None,
        text: text.to_string(),
        append_text: append_text.to_string(),
        at: 0,
    }
}

/// In every state the entry keeps its profile and end, and how its text
/// went: pasted into the application in front with the paste method,
/// waiting for the service, or on the clipboard.
#[test]
fn a_dictation_keeps_its_profile_its_end_and_how_its_text_went() {
    for access in ACCESS {
        let ports = FakePorts::new(access.script(Script {
            app_in_front: Some(FRONT.to_string()),
            ..Script::default()
        }));
        let snapshot = snapshot_with(access.settings(with_end(
            get_default_settings(),
            PLAIN,
            " (sent)",
            false,
        )));
        let expected_made = made_by(&snapshot);
        assert_eq!(
            expected_made.profile.as_ref().unwrap().id,
            DEFAULT_PROFILE_ID
        );
        assert_eq!(expected_made.end.as_ref().unwrap().id, PLAIN);
        let paste_method = snapshot.values.paste_method;
        finish(&ports, snapshot);

        let way = match access {
            Access::With => RecordedDelivery {
                paste_method: Some(paste_method),
                app_name: Some(FRONT.to_string()),
                ..delivered(DeliveryWay::Pasted, "hello", " (sent)")
            },
            Access::WithoutForService => delivered(DeliveryWay::Kept, "hello", " (sent)"),
            Access::WithoutOnClipboard => delivered(DeliveryWay::Clipboard, "hello", " (sent)"),
        };
        assert_eq!(
            record_of(&ports),
            DictationRecord {
                delivered: Some(way),
                ..expected_made
            },
            "{access:?}"
        );
    }
}

/// The text as it went in, after the user's hook, while the entry keeps
/// the text as transcribed.
#[test]
fn the_delivery_keeps_the_text_after_the_hook() {
    let ports = FakePorts::new(Script {
        app_in_front: Some(FRONT.to_string()),
        hook: Some(|text| format!("{text}, hooked")),
        ..Script::default()
    });
    let snapshot = snapshot_with(get_default_settings());
    finish(&ports, snapshot);
    let entry = &ports.entries()[0];
    assert_eq!(entry.transcription_text, "hello");
    let delivered = record_of(&ports).delivered.expect("delivered");
    assert_eq!(delivered.way, DeliveryWay::Pasted);
    assert_eq!(delivered.text, "hello, hooked");
}

/// A post-processing asked for that failed keeps its reason, as its
/// notice names it; the transcript still went in.
#[test]
fn a_failed_post_processing_keeps_its_reason() {
    let snapshot = snapshot_of(post_process_settings(&no_server()), None, post_processing());
    let ports = FakePorts::new(Script::default());
    finish(&ports, snapshot);
    let record = record_of(&ports);
    let detail: serde_json::Value = serde_json::from_str(
        record
            .post_process_failure
            .as_deref()
            .expect("the failure is kept"),
    )
    .unwrap();
    assert_eq!(detail["reason"], "unreachable");
    assert_eq!(record.end.unwrap().id, POST_PROCESS_ID);
    assert_eq!(record.delivered.unwrap().text, "hello");
}

/// DanyWhere: a dictation whose post-processing failed keeps that step as
/// its last failed one, with the profile it ran in, what it tried to send and
/// that nothing reached anybody; one that wasn't asked for keeps none.
#[test]
fn a_failed_post_processing_keeps_its_step() {
    let snapshot = snapshot_of(post_process_settings(&no_server()), None, post_processing());
    let ports = FakePorts::new(Script::default());
    finish(&ports, snapshot);
    let step = record_of(&ports).failed_step.expect("the failed step");
    assert_eq!(step.reached, danywhere_core::failed_request::Reached::No);
    assert_eq!(step.step.provider.as_deref(), Some("openai"));
    assert!(step.step.profile.is_some(), "{:?}", step.step);
    assert!(!step.step.added_later);
    assert!(step.step.took_ms.is_some());
    let request = step.step.request.expect("the request it tried");
    assert!(request.user.contains("hello"), "{}", request.user);
    assert!(step.failure.contains("unreachable"), "{}", step.failure);

    let ports = FakePorts::new(Script::default());
    finish(&ports, snapshot_with(get_default_settings()));
    assert_eq!(record_of(&ports).failed_step, None);
}

/// DanyWhere: the request a failed post-processing kept: whom it was for
/// and how far it got.
fn failed_request_of(record: &DictationRecord) -> FailedRequest {
    assert_eq!(record.failed_requests.len(), 1, "{record:?}");
    let request = record.failed_requests[0].clone();
    assert!(request.at > 1_700_000_000, "{}", request.at);
    assert!(!request.from_history && !request.inferred);
    request
}

/// How far the dictation's request to the profile's provider got, when the
/// provider answered `responses` in turn.
fn reached_with(base_url: &str) -> (DictationRecord, Option<Reached>) {
    let snapshot = snapshot_of(post_process_settings(base_url), None, post_processing());
    let ports = FakePorts::new(Script::default());
    finish(&ports, snapshot);
    let record = record_of(&ports);
    let request = failed_request_of(&record);
    assert_eq!(request.server, None);
    let reached = request.provider.as_ref().map(|provider| {
        assert_eq!(provider.id, "openai");
        assert_eq!(provider.model.as_deref(), Some("model"));
        assert!(!provider.through_server);
        provider.reached
    });
    (record, reached)
}

/// A provider that takes each request and closes the connection without an
/// answer (`llm_test_server::http_server_answering`: only a request below
/// its own path).
fn breaking_provider() -> String {
    danywhere_core::llm_test_server::http_server_answering(|_| None)
}

/// DanyWhere: a post-processing that the provider refused, limited, failed
/// or answered without a usable text keeps that the provider got the
/// dictation, from the flow's outcome to the entry's record; History's
/// line "Sent" said "nothing" for each of them.
#[test]
fn a_failed_post_processing_keeps_that_its_request_reached_the_provider() {
    const REFUSED: &str = r#"{"error":{"message":"Incorrect API key provided"}}"#;
    const LIMITED: &str = r#"{"error":{"message":"Rate limit reached for requests"}}"#;
    const EMPTY: &str = r#"{"choices":[{"message":{"content":""}}]}"#;
    const NO_TEXT: &str = r#"{"choices":[{"message":{"content":"lorem ipsum"}}]}"#;
    for (case, responses) in [
        ("401", vec![("401 Unauthorized", REFUSED)]),
        ("403", vec![("403 Forbidden", REFUSED)]),
        ("429", vec![("429 Too Many Requests", LIMITED); 3]),
        ("503", vec![("503 Service Unavailable", "{}"); 3]),
        ("empty", vec![("200 OK", EMPTY)]),
        ("no text", vec![("200 OK", NO_TEXT)]),
    ] {
        let (url, _requests) = llm_server(responses);
        let (record, reached) = reached_with(&url);
        assert!(record.post_process_failure.is_some(), "{case}");
        assert_eq!(reached, Some(Reached::Yes), "{case}");
    }
}

/// DanyWhere: a connection that broke on the way may have taken the
/// dictation to the provider; one that was never made took nothing.
#[test]
fn a_broken_connection_may_have_reached_the_provider_and_none_did_not() {
    let (_, reached) = reached_with(&breaking_provider());
    assert_eq!(reached, Some(Reached::Maybe));
    let (record, reached) = reached_with(&no_server());
    assert_eq!(reached, Some(Reached::No));
    assert!(!record.failed_requests[0].left_this_computer());
}

/// DanyWhere: a provider that takes the request and never answers: when
/// the time limit ends the post-processing, the request may have reached
/// it.
#[test]
fn a_request_without_an_answer_in_time_may_have_reached_the_provider() {
    let url = danywhere_core::llm_test_server::http_server_answering(|_| {
        Some(danywhere_core::llm_test_server::Reply::silent_for(
            Duration::from_secs(30),
        ))
    });
    let mut settings = post_process_settings(&url);
    settings.post_process_timeout_secs = 1;
    let snapshot = snapshot_of(settings, None, post_processing());
    let ports = FakePorts::new(Script::default());
    finish(&ports, snapshot);
    let record = record_of(&ports);
    let detail: serde_json::Value =
        serde_json::from_str(record.post_process_failure.as_deref().unwrap()).unwrap();
    assert_eq!(detail["reason"], "timeout");
    let request = failed_request_of(&record);
    assert_eq!(request.provider.unwrap().reached, Reached::Maybe);
}

/// DanyWhere: a post-processing that never began keeps that nobody got
/// anything, so History's "Sent: nothing" stays true.
#[test]
fn a_post_processing_that_never_began_keeps_that_nothing_went() {
    let mut settings = post_process_settings(&no_server());
    settings
        .post_process_prompt_order
        .iter_mut()
        .for_each(|entry| entry.active = false);
    let snapshot = snapshot_of(settings, None, post_processing());
    let ports = FakePorts::new(Script::default());
    finish(&ports, snapshot);
    let record = record_of(&ports);
    let request = failed_request_of(&record);
    assert!(!request.left_this_computer(), "{request:?}");
}

/// DanyWhere: a post-processing that gave its text keeps no failed request:
/// its step names whom it went to.
#[test]
fn a_post_processed_dictation_keeps_no_failed_request() {
    let (url, _requests) = llm_server(vec![("200 OK", POLISHED)]);
    let snapshot = snapshot_of(post_process_settings(&url), None, post_processing());
    let ports = FakePorts::new(Script::default());
    finish(&ports, snapshot);
    assert_eq!(record_of(&ports).failed_requests, vec![]);
}

/// A post-processing that worked keeps no failure.
#[test]
fn a_post_processed_dictation_keeps_no_failure_and_delivers_the_result() {
    let (url, _requests) = llm_server(vec![("200 OK", POLISHED)]);
    let snapshot = snapshot_of(post_process_settings(&url), None, post_processing());
    let ports = FakePorts::new(Script::default());
    finish(&ports, snapshot);
    let record = record_of(&ports);
    assert_eq!(record.post_process_failure, None);
    assert_eq!(record.delivered.unwrap().text, "polished");
}

/// Through DanyWhere's input method, with the application it went into.
#[test]
fn through_the_input_method_the_record_says_so() {
    let access = Access::WithoutForService;
    let ports = FakePorts::new(access.script(Script {
        app_in_front: Some(FRONT.to_string()),
        ..with_input_method(Script::default(), inserted())
    }));
    finish(&ports, snapshot_with(pasting_with_keys(access, " (sent)")));
    assert_eq!(
        record_of(&ports).delivered,
        Some(RecordedDelivery {
            app_name: Some(FRONT.to_string()),
            ..delivered(DeliveryWay::InputMethod, "hello", " (sent)")
        })
    );
}

/// The "Insert Last Dictation" service took it where it waited.
#[test]
fn the_service_that_waited_for_it_is_kept_as_its_way() {
    let access = Access::WithoutForService;
    let ports = FakePorts::new(access.script(Script {
        app_in_front: Some(FRONT.to_string()),
        call_waiting: true,
        service_takes: true,
        ..Script::default()
    }));
    finish(
        &ports,
        snapshot_with(access.settings(with_end(get_default_settings(), PLAIN, " (sent)", false))),
    );
    assert_eq!(
        record_of(&ports).delivered,
        Some(RecordedDelivery {
            app_name: Some(FRONT.to_string()),
            ..delivered(DeliveryWay::Service, "hello", " (sent)")
        })
    );
}

/// "Copy Last Transcript" during the dictation: copied, not inserted.
#[test]
fn copy_last_transcript_is_kept_as_copied() {
    let ports = FakePorts::new(Script {
        app_in_front: Some(FRONT.to_string()),
        copy_requested: true,
        clipboard_reason: Some(ClipboardReason::CopyLast),
        ..Script::default()
    });
    finish(&ports, snapshot_with(get_default_settings()));
    let delivered = record_of(&ports).delivered.expect("delivered");
    assert_eq!(delivered.way, DeliveryWay::Copied);
    assert_eq!(delivered.app_name, None);
}

/// A paste that failed, or one the application in front blocked.
#[test]
fn a_failed_or_blocked_paste_is_kept_as_such() {
    for (paste, way) in [
        (Err("Enigo said no".into()), DeliveryWay::Failed),
        (Ok(PasteOutcome::Blocked), DeliveryWay::Blocked),
    ] {
        let ports = FakePorts::new(Script {
            app_in_front: Some(FRONT.to_string()),
            paste,
            ..Script::default()
        });
        finish(&ports, snapshot_with(get_default_settings()));
        let delivered = record_of(&ports).delivered.expect("delivered");
        assert_eq!(delivered.way, way);
        assert_eq!(delivered.app_name.as_deref(), Some(FRONT));
    }
}

/// The events stay the flow's: the record changes none of them.
#[test]
fn keeping_the_record_adds_no_event() {
    let ports = FakePorts::new(Script {
        app_in_front: Some(FRONT.to_string()),
        ..Script::default()
    });
    let snapshot = snapshot_with(get_default_settings());
    let values = snapshot.values.clone();
    let append_text = snapshot.end.append_text.clone();
    finish(&ports, snapshot);
    assert_eq!(
        after(&ports.take_events(), &Event::SpawnPaste),
        [
            Access::With.delivered("hello", &values, &append_text),
            typed_end(Access::With),
        ]
        .concat()
    );
}
