//! DanyWhere: a dictation whose History entry or recording can't be saved
//! (review of 2026-12-05, finding 24), say on a full disk. It used to leave
//! only a log line: a recording that wasn't saved and checked kept no entry
//! at all, and a failed entry said nothing, so "Paste Last Transcript" gave
//! the dictation before. Now the entry is kept without its recording, and a
//! warning says what couldn't be saved and why; the text goes where it goes
//! either way.

use super::*;

/// What saving the entry fails with in these tests.
const DISK_FULL: &str = "database or disk is full";
/// What saving the recording fails with in these tests.
const NO_SPACE: &str = "No space left on device (os error 28)";

fn warned(code: NoticeCode, reason: &str) -> Event {
    Event::Raise(notice(code).with_detail(reason.to_string()))
}

/// The files in History's recordings folder, by name.
fn recordings(ports: &FakePorts) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(ports.history().recordings_dir())
        .expect("the recordings folder")
        .map(|entry| {
            entry
                .expect("a file in the recordings folder")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    names.sort();
    names
}

/// How the paste thread ends a dictation delivered with the warning
/// `warning` in the overlay's place.
fn typed_end_warning(warning: Event) -> Vec<Event> {
    vec![
        Event::ClearNotice,
        Event::SoundAfterDictation(pasted_end()),
        warning,
        Event::Tray(TrayIconState::Idle),
        Event::Complete(TranscriptionOutcome::Typed, SAMPLES),
        Event::Finished,
    ]
}

/// How `access` delivers "hello" with `snapshot`'s values when no History
/// entry was saved: no look at the application in front, which needs one.
fn delivered_without_entry(access: Access, snapshot: &DictationSnapshot) -> Vec<Event> {
    access
        .delivered("hello", &snapshot.values, &snapshot.end.append_text)
        .into_iter()
        .filter(|event| !matches!(event, Event::RedoLookedAt(_)))
        .collect()
}

/// The recording couldn't be saved: the entry is kept without it, so its
/// text is the one "Paste Last Transcript" reaches, nothing of the file
/// stays behind, and the overlay warns with the reason.
#[test]
fn a_recording_that_could_not_be_saved_leaves_its_entry_without_it_and_warns() {
    for access in ACCESS {
        let ports = FakePorts::new(access.script(Script {
            recording_save_fails: Some(NO_SPACE),
            ..Script::default()
        }));
        let snapshot = snapshot_with(access.settings(get_default_settings()));
        let delivered = access.delivered("hello", &snapshot.values, &snapshot.end.append_text);
        finish(&ports, snapshot);

        let events = ports.take_events();
        assert_eq!(
            after(&events, &Event::SpawnPaste),
            [
                delivered,
                typed_end_warning(warned(NoticeCode::RecordingNotSaved, NO_SPACE)),
            ]
            .concat(),
            "{access:?}"
        );
        let entries = ports.entries();
        assert_eq!(entries.len(), 1, "{access:?}: History keeps the dictation");
        assert_eq!(entries[0].transcription_text, "hello", "{access:?}");
        assert!(
            entries[0].recording_removed,
            "{access:?}: the entry says it has no recording"
        );
        assert_eq!(
            recordings(&ports),
            Vec::<String>::new(),
            "{access:?}: nothing of the recording stays behind"
        );
        let (last, text) =
            danywhere_storage::latest_dictation::latest_entry_and_text_in(ports.history())
                .expect("a last transcript");
        assert_eq!(
            (last.id, text.as_str()),
            (entries[0].id, "hello"),
            "{access:?}: Paste Last Transcript reaches it"
        );
    }
}

/// The entry couldn't be saved: the text goes where it goes all the same,
/// and the overlay warns with the reason instead of staying silent.
#[test]
fn a_dictation_whose_entry_could_not_be_saved_goes_in_and_warns() {
    for access in ACCESS {
        let ports = FakePorts::new(access.script(Script {
            entry_save_fails: Some(DISK_FULL),
            ..Script::default()
        }));
        let snapshot = snapshot_with(access.settings(get_default_settings()));
        let delivered = delivered_without_entry(access, &snapshot);
        finish(&ports, snapshot);

        let events = ports.take_events();
        assert_eq!(
            after(&events, &Event::SpawnPaste),
            [
                delivered,
                typed_end_warning(warned(NoticeCode::HistoryNotSaved, DISK_FULL)),
            ]
            .concat(),
            "{access:?}"
        );
        assert!(ports.entries().is_empty(), "{access:?}");
    }
}

/// Neither could be saved: the warning is about the entry, which weighs
/// more (the recording would have gone with it).
#[test]
fn when_neither_could_be_saved_the_warning_is_about_the_entry() {
    let ports = FakePorts::new(Script {
        recording_save_fails: Some(NO_SPACE),
        entry_save_fails: Some(DISK_FULL),
        ..Script::default()
    });
    let snapshot = snapshot_with(get_default_settings());
    let delivered = delivered_without_entry(Access::With, &snapshot);
    finish(&ports, snapshot);

    assert_eq!(
        after(&ports.take_events(), &Event::SpawnPaste),
        [
            delivered,
            typed_end_warning(warned(NoticeCode::HistoryNotSaved, DISK_FULL)),
        ]
        .concat()
    );
    assert!(ports.entries().is_empty());
}

/// The dictation's own notice keeps the overlay: a failed post-processing
/// says what happened to the text, which weighs more than History.
#[test]
fn a_dictations_own_notice_comes_before_the_history_warning() {
    let settings = with_end(
        post_process_settings(&no_server()),
        POST_PROCESS_ID,
        "",
        false,
    );
    let snapshot = snapshot_of(settings, None, post_processing());
    let ports = FakePorts::new(Script {
        entry_save_fails: Some(DISK_FULL),
        ..Script::default()
    });
    finish(&ports, snapshot);

    let raised: Vec<Event> = noticed(&ports.take_events())
        .into_iter()
        .filter(|event| matches!(event, Event::Raise(_)))
        .collect();
    assert_eq!(
        raised,
        vec![Event::Raise(post_process_failed("unreachable"))]
    );
}

/// Nothing goes wrong: no warning, the overlay says where the text went,
/// and the entry keeps its recording.
#[test]
fn a_dictation_saved_as_usual_warns_of_nothing() {
    for access in ACCESS {
        let ports = FakePorts::new(access.script(Script::default()));
        let snapshot = snapshot_with(access.settings(get_default_settings()));
        let delivered = access.delivered("hello", &snapshot.values, &snapshot.end.append_text);
        finish(&ports, snapshot);

        assert_eq!(
            after(&ports.take_events(), &Event::SpawnPaste),
            [delivered, typed_end(access)].concat(),
            "{access:?}"
        );
        let entries = ports.entries();
        assert_eq!(entries.len(), 1, "{access:?}");
        assert!(!entries[0].recording_removed, "{access:?}");
        assert_eq!(
            recordings(&ports),
            vec![entries[0].file_name.clone()],
            "{access:?}"
        );
    }
}
