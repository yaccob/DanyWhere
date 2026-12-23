//! DanyWhere: a dictation between the end of its recording and its History
//! entry (`dictation_flow::in_progress`): the note beside its recording
//! says what is known of it, for a next start after a quit or a crash, and
//! the row History's page shows says how far it is. At each point the
//! fakes look at it ([`Checkpoint`]) the tests check the note, the row and
//! how many entries History has.

use super::*;
use crate::dictation_tests::fakes::{Checkpoint, Gate};
use danywhere_core::dictation_flow::in_progress::{
    DictationInProgress, DictationNote, InProgressStage, NoteWindow,
};
use danywhere_core::dictation_record::{DictationRecord, RecordedEnd};
use danywhere_core::history_versions::StepProfile;

/// The note when the recording of `snapshot`'s dictation ends: whether it
/// post-processes, its profile and its end, as its entry would keep them.
pub(super) fn first_note(snapshot: &DictationSnapshot) -> DictationNote {
    DictationNote {
        text: None,
        post_process_requested: snapshot.post_process,
        record: Some(DictationRecord {
            profile: Some(StepProfile {
                id: snapshot.profile_id.clone(),
                name: snapshot
                    .settings
                    .profiles
                    .iter()
                    .find(|profile| profile.id == snapshot.profile_id)
                    .map(|profile| profile.name.clone())
                    .unwrap_or_default(),
            }),
            end: Some(RecordedEnd::of(&snapshot.end)),
            post_process_failure: None,
            delivered: None,
            failed_requests: Vec::new(),
            server_needed: None,
            failed_step: None,
            not_transcribed: false,
        }),
        window: None,
        instruction: None,
        // No server in the tests' settings: the recording stays here.
        server_in_use: Some(false),
        not_transcribed: true,
        ..Default::default()
    }
}

/// `note` with `text`, once it is transcribed.
pub(super) fn with_text(note: &DictationNote, text: &str) -> DictationNote {
    DictationNote {
        text: Some(text.to_string()),
        not_transcribed: false,
        ..note.clone()
    }
}

/// The window the dictations of these tests end in.
pub(super) fn textedit() -> CapturedApp {
    CapturedApp {
        app_id: "com.apple.TextEdit".to_string(),
        app_name: "TextEdit".to_string(),
        title: Some("Notes.txt".to_string()),
    }
}

/// `note` with the window [`textedit`].
pub(super) fn in_textedit(note: &DictationNote) -> DictationNote {
    DictationNote {
        window: Some(NoteWindow {
            app_id: "com.apple.TextEdit".to_string(),
            app_name: "TextEdit".to_string(),
            title: Some("Notes.txt".to_string()),
        }),
        ..note.clone()
    }
}

/// The rows of the dictation `ports` ran: its row at `stage` with `text`.
pub(super) struct Rows {
    file_name: String,
    recorded_at: i64,
}

impl Rows {
    /// The first row the dictation showed, which names its recording and
    /// its time; that time lies between `before` and `after`.
    pub(super) fn of(ports: &FakePorts, before: i64, after: i64) -> Self {
        let first = ports
            .rows()
            .into_iter()
            .flatten()
            .next()
            .expect("the dictation showed a row");
        assert!(
            (before..=after).contains(&first.recorded_at),
            "recorded at {} between {before} and {after}",
            first.recorded_at
        );
        Self {
            file_name: first.file_name,
            recorded_at: first.recorded_at,
        }
    }

    pub(super) fn at(&self, stage: InProgressStage, text: Option<&str>) -> DictationInProgress {
        DictationInProgress {
            file_name: self.file_name.clone(),
            recorded_at: self.recorded_at,
            stage,
            text: text.map(str::to_string),
        }
    }
}

pub(super) fn point(
    at: &'static str,
    note: &DictationNote,
    row: DictationInProgress,
    entries: usize,
) -> Checkpoint {
    Checkpoint {
        at,
        note: Some(note.clone()),
        row: Some(row),
        entries,
    }
}

/// Once the entry is saved: no note, no row, the entry.
pub(super) fn saved_point() -> Checkpoint {
    Checkpoint {
        at: "saved",
        note: None,
        row: None,
        entries: 1,
    }
}

/// Now, in Unix seconds.
pub(super) fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

/// Runs `snapshot`'s dictation through `ports`; the time before and after.
fn finished(ports: &FakePorts, snapshot: DictationSnapshot) -> (i64, i64) {
    let before = now();
    finish(ports, snapshot);
    (before, now())
}

/// Checks that the row ended once, when the entry was there, and that the
/// entry names the row's recording.
pub(super) fn row_gave_way_to_the_entry(ports: &FakePorts, rows: &Rows) {
    assert_eq!(
        ports.row_ends(),
        [1],
        "the row ended once the entry was there"
    );
    assert_eq!(ports.entries()[0].file_name, rows.file_name);
}

// ---- Criterion 1: the order --------------------------------------------

#[test]
fn without_post_processing_the_note_and_the_row_follow_the_dictation_until_its_entry() {
    note_and_row_without_post_processing(false);
}

/// DanyWhere: the same where the flow's thread starts the row only after
/// the recording is written, as a busy machine may leave it: the point
/// `recorded` waits for the row, never for a time.
#[test]
fn the_points_are_the_same_where_the_row_comes_after_the_recordings_save() {
    note_and_row_without_post_processing(true);
}

fn note_and_row_without_post_processing(row_after_save: bool) {
    let ports = FakePorts::new(Script {
        window: Some(textedit()),
        row_after_save,
        ..Script::default()
    });
    let snapshot = snapshot_with(pasting_with_keys(Access::With, ""));
    let first = first_note(&snapshot);
    assert!(!first.post_process_requested);
    let (before, after) = finished(&ports, snapshot);
    let rows = Rows::of(&ports, before, after);
    let heard = with_text(&first, "hello");
    use InProgressStage::{Transcribed, Transcribing};

    assert_eq!(
        ports.checkpoints(),
        [
            point("recorded", &first, rows.at(Transcribing, None), 0),
            point(
                "take window",
                &heard,
                rows.at(Transcribed, Some("hello")),
                0
            ),
            point(
                "post processing",
                &in_textedit(&heard),
                rows.at(Transcribed, Some("hello")),
                0
            ),
            point(
                "saving",
                &in_textedit(&heard),
                rows.at(Transcribed, Some("hello")),
                0
            ),
        ]
    );
    assert_eq!(ports.look("saved"), saved_point());
    row_gave_way_to_the_entry(&ports, &rows);
    assert_eq!(ports.recordings(), std::slice::from_ref(&rows.file_name));
}

#[test]
fn with_post_processing_the_row_says_so_once_the_text_is_there() {
    let (url, _requests) = llm_server(vec![("200 OK", POLISHED)]);
    let settings = with_end(post_process_settings(&url), POST_PROCESS_ID, "", false);
    let snapshot = snapshot_of(settings, None, post_processing());
    let first = first_note(&snapshot);
    assert!(first.post_process_requested);
    let ports = FakePorts::new(Script {
        window: Some(textedit()),
        ..Script::default()
    });
    let (before, after) = finished(&ports, snapshot);
    let rows = Rows::of(&ports, before, after);
    let heard = with_text(&first, "hello");
    use InProgressStage::{PostProcessing, Transcribing};

    assert_eq!(
        ports.checkpoints(),
        [
            point("recorded", &first, rows.at(Transcribing, None), 0),
            point(
                "take window",
                &heard,
                rows.at(PostProcessing, Some("hello")),
                0
            ),
            point(
                "post processing",
                &in_textedit(&heard),
                rows.at(PostProcessing, Some("hello")),
                0
            ),
            point(
                "saving",
                &in_textedit(&heard),
                rows.at(PostProcessing, Some("hello")),
                0
            ),
        ]
    );
    assert_eq!(ports.look("saved"), saved_point());
    row_gave_way_to_the_entry(&ports, &rows);
    assert_eq!(
        ports.entries()[0].post_processed_text.as_deref(),
        Some("polished")
    );
}

#[test]
fn a_word_the_check_replaced_goes_into_the_note_and_the_row() {
    let snapshot = snapshot_with(word_list_settings("", true));
    assert!(!snapshot.post_process);
    let first = first_note(&snapshot);
    let ports = FakePorts::new(Script {
        transcription: Ok(HEARD.to_string()),
        word_list_check: Ok(vec!["Deniware"]),
        window: Some(textedit()),
        ..Script::default()
    });
    let (before, after) = finished(&ports, snapshot);
    let rows = Rows::of(&ports, before, after);
    let corrected = "DanyWhere zeigt das Bild.";
    // DanyWhere: the note says that the check's request may have gone out
    // before it goes, and that it reached the provider once it answered
    // (`word_list_check::request_kept`), at the times the flow took.
    let checks: Vec<_> = ports
        .checkpoints()
        .iter()
        .filter_map(|point| point.note.as_ref().and_then(|note| note.word_check.clone()))
        .collect();
    let sent = |reached, at| {
        Some(danywhere_core::failed_request::FailedRequest {
            kind: danywhere_core::failed_request::RequestKind::WordCheck,
            provider: Some(danywhere_core::failed_request::ProviderReached {
                id: "openai".to_string(),
                model: Some("model".to_string()),
                reached,
                through_server: false,
            }),
            ..danywhere_core::failed_request::FailedRequest::new(at)
        })
    };
    let out = DictationNote {
        word_check: sent(
            danywhere_core::failed_request::Reached::Maybe,
            checks.first().map_or(0, |check| check.at),
        ),
        ..with_text(&first, HEARD)
    };
    let checked = DictationNote {
        word_check: sent(
            danywhere_core::failed_request::Reached::Yes,
            checks.last().map_or(0, |check| check.at),
        ),
        ..with_text(&first, corrected)
    };
    use InProgressStage::{PostProcessing, Transcribed, Transcribing};

    assert_eq!(
        ports.checkpoints(),
        [
            point("recorded", &first, rows.at(Transcribing, None), 0),
            point(
                "word list check",
                &out,
                rows.at(PostProcessing, Some(HEARD)),
                0
            ),
            point(
                "take window",
                &checked,
                rows.at(Transcribed, Some(corrected)),
                0
            ),
            point(
                "post processing",
                &in_textedit(&checked),
                rows.at(Transcribed, Some(corrected)),
                0
            ),
            point(
                "saving",
                &in_textedit(&checked),
                rows.at(Transcribed, Some(corrected)),
                0
            ),
        ]
    );
    assert_eq!(ports.look("saved"), saved_point());
    row_gave_way_to_the_entry(&ports, &rows);
}

#[test]
fn a_dictation_without_samples_keeps_no_note_and_shows_no_row() {
    let ports = FakePorts::new(Script {
        recording: Some(Recording {
            samples: Vec::new(),
            input_silent: false,
            speech: false,
            timeline: Default::default(),
        }),
        ..Script::default()
    });
    finish(&ports, snapshot_with(pasting_with_keys(Access::With, "")));
    assert_eq!(ports.rows(), Vec::<Option<DictationInProgress>>::new());
    assert_eq!(ports.recordings(), Vec::<String>::new());
}

#[test]
fn a_dictation_into_historys_instruction_field_keeps_nothing_and_shows_nowhere() {
    let ports = FakePorts::new(Script {
        field_waiting: true,
        ..Script::default()
    });
    finish(&ports, snapshot_with(pasting_with_keys(Access::With, "")));
    assert_eq!(ports.rows(), Vec::<Option<DictationInProgress>>::new());
    assert_eq!(ports.recordings(), Vec::<String>::new());
    assert!(ports.entries().is_empty());
}

// ---- Criterion 2: a cancel ---------------------------------------------

/// Nothing of a cancelled dictation is left: no note, no recording, no
/// entry, no row.
pub(super) fn nothing_left(ports: &FakePorts, case: &str) {
    assert_eq!(ports.recordings(), Vec::<String>::new(), "{case}");
    assert!(ports.entries().is_empty(), "{case}");
    assert_eq!(ports.row(), None, "{case}");
    assert_eq!(ports.look("after").note, None, "{case}");
}

#[test]
fn a_cancel_at_any_point_before_the_entry_leaves_nothing() {
    for (cancel_at, settings, transcription) in [
        (
            CancelAt::Recording,
            pasting_with_keys(Access::With, ""),
            "hello",
        ),
        (
            CancelAt::Transcribing,
            pasting_with_keys(Access::With, ""),
            "hello",
        ),
        (CancelAt::WordListCheck, word_list_settings("", true), HEARD),
        (
            CancelAt::PostProcessing,
            pasting_with_keys(Access::With, ""),
            "hello",
        ),
    ] {
        let ports = FakePorts::new(Script {
            cancel_at: Some(cancel_at),
            transcription: Ok(transcription.to_string()),
            word_list_check: Ok(vec!["Deniware"]),
            window: Some(textedit()),
            ..Script::default()
        });
        finish(&ports, snapshot_with(settings));
        let case = format!("{cancel_at:?}");
        nothing_left(&ports, &case);
        if cancel_at != CancelAt::Recording {
            assert_eq!(ports.row_ends(), [0], "{case}: the row ended");
        }
    }
}

#[test]
fn a_cancel_while_the_recording_is_still_saved_leaves_nothing() {
    let gate = Gate::default();
    let ports = FakePorts::new(Script {
        cancel_at: Some(CancelAt::Transcribing),
        hold_recording_save: Some(gate.clone()),
        ..Script::default()
    });
    let ending = {
        let ports = ports.clone();
        std::thread::spawn(move || {
            finish(&ports, snapshot_with(pasting_with_keys(Access::With, "")))
        })
    };
    assert!(ports.wait_for(
        &Event::Transcribe {
            samples: SAMPLES,
            load_end_model: false,
        },
        Duration::from_secs(10)
    ));
    std::thread::sleep(Duration::from_millis(100));
    assert!(!ending.is_finished(), "the end waits for the save");
    gate.open();
    ending.join().expect("the end");
    nothing_left(&ports, "cancelled while saved");
}

// ---- Criterion 3: failures ---------------------------------------------

#[test]
fn a_failed_transcription_ends_the_row_and_keeps_its_entry_as_before() {
    let ports = FakePorts::new(Script {
        transcription: Err("the model failed".to_string()),
        ..Script::default()
    });
    let (before, after) = finished(&ports, snapshot_with(pasting_with_keys(Access::With, "")));
    let rows = Rows::of(&ports, before, after);
    assert_eq!(ports.row(), None);
    row_gave_way_to_the_entry(&ports, &rows);
    assert_eq!(ports.entries()[0].transcription_text, "");
    assert_eq!(ports.look("after").note, None);
}

#[test]
fn a_failed_post_processing_ends_the_row_and_keeps_its_entry_as_before() {
    let settings = with_end(
        post_process_settings(&no_server()),
        POST_PROCESS_ID,
        "",
        false,
    );
    let ports = FakePorts::new(Script::default());
    let (before, after) = finished(&ports, snapshot_of(settings, None, post_processing()));
    let rows = Rows::of(&ports, before, after);
    assert_eq!(ports.row(), None);
    row_gave_way_to_the_entry(&ports, &rows);
    let entry = &ports.entries()[0];
    assert_eq!(entry.transcription_text, "hello");
    assert!(entry
        .dictation
        .as_ref()
        .is_some_and(|record| record.post_process_failure.is_some()));
}

#[test]
fn an_entry_that_cant_be_saved_ends_the_row_and_leaves_the_note_for_the_next_start() {
    let ports = FakePorts::new(Script {
        entry_save_fails: Some("database or disk is full"),
        window: Some(textedit()),
        ..Script::default()
    });
    let snapshot = snapshot_with(pasting_with_keys(Access::With, ""));
    let first = first_note(&snapshot);
    let (before, after) = finished(&ports, snapshot);
    let rows = Rows::of(&ports, before, after);
    assert_eq!(ports.row(), None);
    assert_eq!(ports.row_ends(), [0]);
    assert!(ports.entries().is_empty());
    assert_eq!(
        ports.look("after").note,
        Some(in_textedit(&with_text(&first, "hello")))
    );
    assert!(ports.recordings().contains(&rows.file_name));
}

// ---- Criterion 5: privacy ----------------------------------------------

/// What the log holds, from every thread, from the first call on: the test
/// binary's one logger (`danywhere_core::log_capture`), which another
/// logger set first would leave without a line.
mod log_lines {
    use danywhere_core::log_capture;

    /// Starts the capture and makes sure that it is this binary's logger.
    pub fn start() {
        log_capture::start();
        const PROBE: &str = "in_progress_flow: the log is captured";
        log::info!("{PROBE}");
        assert!(holding(PROBE).len() == 1, "the log is captured");
    }

    pub fn holding(marker: &str) -> Vec<String> {
        log_capture::all()
            .into_iter()
            .filter(|line| line.contains(marker))
            .collect()
    }
}

#[test]
fn an_excluded_application_is_named_neither_in_the_note_nor_the_row_nor_the_log() {
    log_lines::start();
    const TEXT: &str = "Geheimtext 987654321";
    let ports = FakePorts::new(Script {
        transcription: Ok(TEXT.to_string()),
        // The capture saw it, and the settings exclude it.
        window: Some(CapturedApp {
            app_id: "org.example.geheimapp".to_string(),
            app_name: "Geheimapp987654321".to_string(),
            title: Some("Geheimtitel 987654321".to_string()),
        }),
        front_excluded: true,
        entry_save_fails: Some("database or disk is full"),
        ..Script::default()
    });
    finish(&ports, snapshot_with(pasting_with_keys(Access::With, "")));

    let notes: Vec<Option<DictationNote>> = ports
        .checkpoints()
        .into_iter()
        .map(|seen| seen.note)
        .chain([ports.look("after").note])
        .collect();
    assert!(notes.iter().flatten().all(|note| note.window.is_none()));
    let kept = ports.look("after").note.expect("the note stays");
    let written = serde_json::to_string(&kept).expect("the note as written");
    for secret in ["geheimapp", "Geheimapp987654321", "Geheimtitel"] {
        assert!(!written.contains(secret), "{written}");
        for row in ports.rows().into_iter().flatten() {
            assert!(!format!("{row:?}").contains(secret), "{row:?}");
        }
        assert_eq!(log_lines::holding(secret), Vec::<String>::new());
    }
    // The one line that holds the text is the transcription's own, which
    // `redact_text` keeps in a development build like this test's and
    // redacts in a release.
    if !cfg!(debug_assertions) {
        assert_eq!(log_lines::holding("987654321"), Vec::<String>::new());
    }
    assert_eq!(
        log_lines::holding("987654321")
            .into_iter()
            .filter(|line| !line.starts_with("Transcription completed in "))
            .collect::<Vec<_>>(),
        Vec::<String>::new()
    );
}
