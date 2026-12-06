//! DanyWhere: what a dictation's History entry keeps of its making and
//! delivery (V6 of the sidecar note
//! `qa/2026-12-06_0515_verlauf-angaben-einheitlich.md`; user, 2026-12-06):
//! the profile it ended with, its end, why its post-processing failed, and
//! how and where its text went, word for word.

use super::*;
use danywhere_core::dictation_record::{
    DeliveryWay, DictationRecord, RecordedDelivery, RecordedEnd,
};
use danywhere_core::history_versions::StepProfile;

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
    }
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
        (Err("Enigo said no".to_string()), DeliveryWay::Failed),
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
