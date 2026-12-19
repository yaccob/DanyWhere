//! DanyWhere: a dictation whose recording broke off before the user ended
//! it (`RecordingFault`; review of 2026-12-05, finding 13): the microphone
//! failed while recording, or the recording couldn't be stopped. It used to
//! end like a dictation in which nothing was said, the overlay just gone.
//! Now nothing out of it says so (`RecordingInterrupted`), and what was said
//! before the failure goes in as usual with a warning that the rest is
//! missing (`RecordingCutShort`).

use super::*;
use danywhere_core::dictation_flow::ports::RecordingFault;
use danywhere_core::notices::{NoticeCause, NoticeOrigin};

const FAULTS: [RecordingFault; 3] = [
    RecordingFault::MicrophoneLost,
    RecordingFault::StopFailed,
    RecordingFault::RecorderFailed,
];

/// The notice of a recording that broke off, by why: a microphone that
/// failed is the person's to look at, a recording that couldn't be
/// stopped or that our recorder broke off is ours, and only those offer
/// "Report a Problem".
fn interrupted(fault: RecordingFault) -> Notice {
    let (origin, cause) = match fault {
        RecordingFault::MicrophoneLost => (NoticeOrigin::Microphone, NoticeCause::Person),
        RecordingFault::StopFailed | RecordingFault::RecorderFailed => {
            (NoticeOrigin::Recorder, NoticeCause::App)
        }
    };
    let notice = notice(NoticeCode::RecordingInterrupted).with_origin(origin);
    assert_eq!(notice.cause, cause, "{fault:?}");
    notice
}

#[test]
fn a_recording_that_broke_off_with_nothing_in_it_says_so() {
    for fault in FAULTS {
        let ports = FakePorts::new(Script {
            recording: Some(Recording {
                samples: Vec::new(),
                input_silent: false,
                speech: false,
                timeline: Default::default(),
            }),
            recording_fault: Some(fault),
            ..Script::default()
        });
        finish(&ports, snapshot_with(get_default_settings()));
        assert_eq!(
            after(&ports.take_events(), &Event::StopRecording),
            vec![
                Event::CancelStream,
                Event::Raise(interrupted(fault)),
                Event::Complete(TranscriptionOutcome::Failed, 0),
                Event::Finished,
            ],
            "{fault:?}"
        );
        assert!(ports.entries().is_empty(), "{fault:?}");
    }
}

#[test]
fn a_recording_cut_short_goes_in_and_says_the_rest_is_missing() {
    for fault in FAULTS {
        let ports = FakePorts::new(Script {
            recording_fault: Some(fault),
            ..Script::default()
        });
        finish(&ports, snapshot_with(get_default_settings()));
        let events = ports.take_events();
        assert!(
            events
                .iter()
                .any(|event| matches!(event, Event::Paste { text, .. } if text == "hello")),
            "{fault:?}: what was said before the failure goes in"
        );
        assert_eq!(
            noticed(&events),
            vec![
                Event::Raise(notice(NoticeCode::RecordingCutShort)),
                Event::Complete(TranscriptionOutcome::Typed, SAMPLES),
            ],
            "{fault:?}"
        );
        assert_eq!(ports.entries().len(), 1, "{fault:?}: History keeps it");
    }
}

#[test]
fn a_recording_cut_short_before_any_words_says_it_broke_off() {
    let ports = FakePorts::new(Script {
        recording_fault: Some(RecordingFault::MicrophoneLost),
        transcription: Ok(String::new()),
        ..Script::default()
    });
    finish(&ports, snapshot_with(get_default_settings()));
    assert_eq!(
        after(&ports.take_events(), &Event::Hook(String::new())),
        vec![
            Event::Raise(interrupted(RecordingFault::MicrophoneLost)),
            Event::Complete(TranscriptionOutcome::Failed, SAMPLES),
            Event::Finished,
        ]
    );
}

#[test]
fn a_failed_paste_keeps_its_own_notice_on_a_recording_cut_short() {
    let ports = FakePorts::new(Script {
        recording_fault: Some(RecordingFault::MicrophoneLost),
        paste: Err("the paste failed".into()),
        ..Script::default()
    });
    finish(&ports, snapshot_with(get_default_settings()));
    assert_eq!(
        noticed(&ports.take_events()),
        vec![
            Event::Raise(notice(NoticeCode::PasteFailed)),
            Event::Complete(TranscriptionOutcome::Failed, SAMPLES),
        ]
    );
}

#[test]
fn a_recording_that_ended_as_asked_has_no_notice() {
    let ports = FakePorts::new(Script::default());
    finish(&ports, snapshot_with(get_default_settings()));
    let events = ports.take_events();
    assert!(
        !events.iter().any(|event| matches!(event, Event::Raise(_))),
        "{events:#?}"
    );
}
