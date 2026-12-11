//! DanyWhere: a dictation whose speech model has no files on this computer,
//! and that the server in use didn't take or didn't run
//! (`danywhere_core::server_dictation`; user, 2026-12-11): its end says why,
//! as the link and the sign-in tell it then, instead of "Transcription
//! Failed", and History keeps its recording for "Transcribe Again".

use super::*;
use danywhere_core::server_dictation::ServerNeeded;

#[test]
fn a_dictation_the_server_did_not_take_says_why_and_keeps_its_recording() {
    for reason in ServerNeeded::ALL {
        let ports = FakePorts::new(Script {
            needs_server: Some(reason),
            ..Script::default()
        });
        let snapshot = snapshot_with(get_default_settings());
        let model = snapshot.settings.selected_model.clone();
        finish(&ports, snapshot);
        assert_eq!(
            after(&ports.take_events(), &Event::StopRecording),
            vec![
                Event::Transcribe {
                    samples: SAMPLES,
                    load_end_model: false,
                },
                // Saved with its recording (an entry without a text is
                // kept only with one), for "Transcribe Again".
                Event::HistoryAdded(1),
                Event::WhyServerNeeded(model.clone()),
                Event::Raise(
                    notice(NoticeCode::ServerNeededForDictation)
                        .with_detail(reason.id().to_string())
                ),
                Event::Tray(TrayIconState::Idle),
                Event::Complete(TranscriptionOutcome::Failed, SAMPLES),
                Event::Finished,
            ],
            "{reason:?}"
        );
        let entries = ports.entries();
        assert_eq!(entries.len(), 1, "{reason:?}");
        assert_eq!(entries[0].transcription_text, "", "{reason:?}");
    }
}

#[test]
fn any_other_failed_transcription_still_says_transcription_failed_and_asks_no_server() {
    let ports = FakePorts::new(Script {
        transcription: Err("the model crashed".to_string()),
        ..Script::default()
    });
    finish(&ports, snapshot_with(get_default_settings()));
    let events = ports.take_events();
    assert!(
        !events
            .iter()
            .any(|event| matches!(event, Event::WhyServerNeeded(_))),
        "{events:?}"
    );
    assert!(
        events.contains(&Event::Raise(
            notice(NoticeCode::TranscriptionFailed).with_detail("the model crashed".to_string())
        )),
        "{events:?}"
    );
}
