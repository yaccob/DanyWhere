//! The word list check: only what it confirms is replaced, and post-processing
//! gets neither the check nor its candidates.

use super::*;

fn pair(heard: &str, term: &str) -> WordListMatch {
    WordListMatch {
        heard: heard.to_string(),
        term: term.to_string(),
    }
}

/// The candidates of [`HEARD`] with `settings`, both pairs among them.
fn candidates_of_heard(settings: &AppSettings) -> Vec<WordListMatch> {
    let found = danywhere_core::word_list_check::candidates(settings, HEARD, false);
    assert!(found.contains(&pair("Deniware", "DanyWhere")), "{found:?}");
    assert!(found.contains(&pair("Bild", "Build")), "{found:?}");
    found
}

#[test]
fn only_what_the_check_confirms_is_replaced_in_history_and_in_the_paste() {
    let snapshot = snapshot_with(word_list_settings("", true));
    assert!(!snapshot.post_process);
    let found = candidates_of_heard(&snapshot.settings);
    let values = snapshot.values.clone();
    let append_text = snapshot.end.append_text.clone();
    let ports = FakePorts::new(Script {
        transcription: Ok(HEARD.to_string()),
        word_list_check: Ok(vec!["Deniware"]),
        ..Script::default()
    });
    finish(&ports, snapshot);

    let corrected = "DanyWhere zeigt das Bild.";
    let mut expected = stop_events(false);
    expected.extend([
        Event::StopRecording,
        Event::Transcribe {
            samples: SAMPLES,
            load_end_model: false,
        },
        // The check shows as post-processing does.
        Event::Overlay(Overlay::Working {
            working: Working::PostProcessing,
            streaming: false,
        }),
        Event::CheckWordList(found),
        Event::PostProcess {
            post_process: false,
            with_window: false,
        },
    ]);
    expected.extend(saved_first(PLAIN));
    expected.extend([
        Event::Hook(corrected.to_string()),
        Event::SpawnPaste,
        Event::RedoLookedAt(1),
        paste(corrected, &values, &append_text),
    ]);
    expected.extend(typed_end(Access::With));
    assert_eq!(ports.take_events(), expected);

    // History keeps the corrected text and what was replaced.
    let entry = &ports.entries()[0];
    assert_eq!(entry.transcription_text, corrected);
    assert_eq!(
        entry.window_context.word_replacements,
        vec![WordReplacement {
            original: "Deniware".to_string(),
            replacement: "DanyWhere".to_string(),
        }]
    );
}

#[test]
fn no_check_without_the_switch_after_a_model_with_vocabulary_or_without_candidates() {
    let cases = [
        ("switched off", word_list_settings("", false), HEARD, false),
        ("vocabulary", word_list_settings("", true), HEARD, true),
        (
            "no candidates",
            word_list_settings("", true),
            "hello",
            false,
        ),
    ];
    for (case, settings, heard, takes_vocabulary) in cases {
        let snapshot = snapshot_with(settings);
        let values = snapshot.values.clone();
        let append_text = snapshot.end.append_text.clone();
        let ports = FakePorts::new(Script {
            transcription: Ok(heard.to_string()),
            takes_vocabulary,
            word_list_check: Ok(vec!["Deniware", "Bild"]),
            ..Script::default()
        });
        finish(&ports, snapshot);
        let events = ports.take_events();
        assert!(!checked(&events), "{case}: {events:#?}");
        assert!(
            !events.contains(&Event::Overlay(Overlay::Working {
                working: Working::PostProcessing,
                streaming: false,
            })),
            "{case}"
        );
        assert!(
            events.contains(&paste(heard, &values, &append_text)),
            "{case}"
        );
        let entry = &ports.entries()[0];
        assert_eq!(entry.transcription_text, heard, "{case}");
        assert!(entry.window_context.word_replacements.is_empty(), "{case}");
    }
}

#[test]
fn a_failed_check_keeps_the_text_as_heard_pastes_and_says_so_once() {
    let snapshot = snapshot_with(word_list_settings("", true));
    let values = snapshot.values.clone();
    let append_text = snapshot.end.append_text.clone();
    let ports = FakePorts::new(Script {
        transcription: Ok(HEARD.to_string()),
        word_list_check: Err("the provider can't be reached".to_string()),
        ..Script::default()
    });
    finish(&ports, snapshot);
    let events = ports.take_events();
    assert!(checked(&events));
    // Delivered as heard, with the notice that the check failed (the kind
    // is the provider's, never a word of the answer).
    assert_eq!(
        after(&events, &Event::SpawnPaste),
        vec![
            Event::RedoLookedAt(1),
            paste(HEARD, &values, &append_text),
            Event::ClearNotice,
            Event::SoundAfterDictation(pasted_end()),
            Event::Raise(
                notice(NoticeCode::WordListCheckFailed).with_detail("provider".to_string())
            ),
            Event::Complete(TranscriptionOutcome::Typed, SAMPLES),
            Event::Finished,
        ]
    );
    let entry = &ports.entries()[0];
    assert_eq!(entry.transcription_text, HEARD);
    assert!(entry.window_context.word_replacements.is_empty());
}

#[test]
fn a_cancel_during_the_check_ends_the_dictation_like_one_during_post_processing() {
    let snapshot = snapshot_with(word_list_settings("", true));
    let found = candidates_of_heard(&snapshot.settings);
    let ports = FakePorts::new(Script {
        transcription: Ok(HEARD.to_string()),
        word_list_check: Ok(vec!["Deniware"]),
        cancel_at: Some(CancelAt::WordListCheck),
        ..Script::default()
    });
    finish(&ports, snapshot);
    assert_eq!(
        after(&ports.take_events(), &Event::StopRecording),
        vec![
            Event::Transcribe {
                samples: SAMPLES,
                load_end_model: false,
            },
            Event::Overlay(Overlay::Working {
                working: Working::PostProcessing,
                streaming: false,
            }),
            Event::CheckWordList(found),
            Event::Overlay(Overlay::Hide),
            Event::Finished,
        ]
    );
    assert!(ports.entries().is_empty());
    assert_eq!(
        ports.recordings(),
        Vec::<String>::new(),
        "no recording stays"
    );
}

/// A post-processed dictation gets no check, switch or not, and its
/// candidates don't go along as a hint either (user, 2026-12-16: the hint
/// pushed a model to write a term in place of a right name): the request
/// carries the known terms alone.
#[test]
fn post_processing_gets_neither_the_check_nor_the_candidates() {
    for takes_vocabulary in [false, true] {
        let (url, requests) = llm_server(vec![("200 OK", POLISHED)]);
        let snapshot = snapshot_of(word_list_settings(&url, true), None, post_processing());
        assert!(snapshot.post_process);
        let ports = FakePorts::new(Script {
            transcription: Ok(HEARD.to_string()),
            takes_vocabulary,
            word_list_check: Ok(vec!["Deniware"]),
            ..Script::default()
        });
        finish(&ports, snapshot);
        let events = ports.take_events();
        assert!(!checked(&events), "{takes_vocabulary}");

        let request = requests.recv_timeout(Duration::from_secs(5)).unwrap();
        let message = request["messages"][0]["content"]
            .as_str()
            .expect("one message")
            .to_string();
        assert!(message.contains(" name=\"known_terms\""), "{message}");
        assert!(message.contains("\nDanyWhere\n"), "{message}");
        for hint in ["(DanyWhere?)", "(Build?)", "may have been misheard"] {
            assert!(!message.contains(hint), "{takes_vocabulary}: {message}");
        }
        // The transcript goes as heard; History keeps it.
        assert_eq!(ports.entries()[0].transcription_text, HEARD);
    }
}
