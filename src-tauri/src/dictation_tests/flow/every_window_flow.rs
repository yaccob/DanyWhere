//! Every dictation keeps the app and the window it was made in, whether or
//! not anything post-processes it (user, 2026-12-23), and one into
//! DanyWhere's own windows keeps DanyWhere. What is kept goes to nobody:
//! who never post-processes still sends nothing.

use super::*;
use danywhere_core::app_profiles::post_processing_reachable;
use danywhere_core::settings::PostProcessMode;

/// `settings` with "Post Processing" at "Never" everywhere.
fn never(mut settings: AppSettings) -> AppSettings {
    settings.post_process_mode = PostProcessMode::Never;
    assert!(!post_processing_reachable(&settings));
    settings
}

/// Two dictations into one window, whose ends ask for post-processing with
/// earlier dictations as context, where the mode is "Never": the provider,
/// set up and reachable, hears of neither.
#[test]
fn what_is_kept_of_the_window_goes_to_no_provider_with_never() {
    let (url, requests) = llm_server(vec![("200 OK", POLISHED)]);
    let settings = never(with_end(
        post_process_settings(&url),
        POST_PROCESS_ID,
        "",
        true,
    ));
    let ports = FakePorts::new(Script {
        window: Some(notes_window().into()),
        ..Script::default()
    });
    for _ in 0..2 {
        finish(
            &ports,
            snapshot_of(settings.clone(), None, post_processing()),
        );
    }

    let entries = ports.entries();
    assert_eq!(entries.len(), 2);
    for entry in &entries {
        assert_eq!(entry.window_context.window(), Some(notes_window()));
        assert_eq!(entry.window_context.sent_as_context_at, None);
        assert!(entry.window_context.context_entry_ids.is_empty());
    }
    assert!(requests.try_recv().is_err(), "a request went out");
    let events = ports.take_events();
    assert!(
        !events.iter().any(|event| matches!(
            event,
            Event::PostProcess {
                post_process: true,
                ..
            }
        )),
        "{events:?}"
    );
}

/// From the capture to History's lists: a dictation into DanyWhere's own
/// settings window, with "Never", is found by its app and by its window.
/// Linux only, which names no other application, so that the test needs no
/// desktop; the other systems' answers are `window_capture`'s own tests.
#[cfg(target_os = "linux")]
#[test]
fn a_dictation_into_danywheres_own_window_is_found_by_app_and_window() {
    use danywhere_core::history_places::{ChosenApp, ChosenWindow};
    use danywhere_core::history_search::HistorySearchQuery;
    use danywhere_core::own_app::testing::{FixedOwnApp, ID};
    use danywhere_platform::window_capture::{begin_capture, CaptureSlot};

    let settings = never(get_default_settings());
    let slot = std::sync::Arc::new(CaptureSlot::new());
    begin_capture(
        &slot,
        &settings,
        1,
        FixedOwnApp::in_front("Settings – DanyWhere"),
    );
    let captured = slot.take(1, std::time::Duration::from_secs(60));
    let ports = FakePorts::new(Script {
        window: captured.app().cloned(),
        ..Script::default()
    });
    finish(&ports, snapshot_with(settings.clone()));
    // One whose window nobody knows, as in another application on Linux.
    ports.set_script(Script::default());
    finish(&ports, snapshot_with(settings));
    assert_eq!(ports.entries().len(), 2);

    let itself = ChosenApp::Id { id: ID.to_string() };
    let apps = danywhere_storage::history_places::history_apps(ports.history()).unwrap();
    assert_eq!(apps.len(), 1);
    assert_eq!(
        (&apps[0].app, apps[0].name.as_str(), apps[0].count),
        (&itself, "DanyWhere", 1)
    );
    let windows = danywhere_storage::history_places::history_windows(ports.history(), &[]).unwrap();
    assert_eq!(windows.len(), 1);
    let settings_window = ChosenWindow::Window {
        app: Some(itself.clone()),
        title: "Settings – DanyWhere".to_string(),
    };
    assert_eq!(windows[0].window, settings_window);
    for query in [
        HistorySearchQuery {
            apps: vec![itself],
            ..Default::default()
        },
        HistorySearchQuery {
            windows: vec![settings_window],
            ..Default::default()
        },
        HistorySearchQuery {
            app: "danywhere".to_string(),
            ..Default::default()
        },
    ] {
        let found =
            danywhere_storage::history_query::search_count(ports.history(), &query).unwrap();
        assert_eq!(found, 1, "{query:?}");
    }
}

/// A dictation whose recording could not be transcribed keeps its app and
/// its window too: its entry waits for "Transcribe Again", and History finds
/// it by them. An application the person excluded stays out of it.
#[test]
fn a_dictation_that_could_not_be_transcribed_keeps_its_window() {
    let failed = || Script {
        transcription: Err("the model crashed".to_string()),
        window: Some(notes_window().into()),
        ..Script::default()
    };
    let ports = FakePorts::new(failed());
    finish(&ports, snapshot_with(never(get_default_settings())));
    ports.set_script(Script {
        front_excluded: true,
        ..failed()
    });
    finish(&ports, snapshot_with(never(get_default_settings())));

    let entries = ports.entries();
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0].transcription_text, "");
    assert_eq!(entries[0].window_context.window(), Some(notes_window()));
    assert_eq!(entries[1].window_context.app(), None);
}

/// The same where the speech model has no files here and the server didn't
/// take the dictation; and the window is asked for once, so the notice of
/// the failure waits for it no longer than `window_capture` waits at most.
#[test]
fn a_dictation_that_needs_the_server_keeps_its_window_and_asks_for_it_once() {
    for reason in danywhere_core::server_dictation::ServerNeeded::ALL {
        let ports = FakePorts::new(Script {
            needs_server: Some(reason),
            window: Some(notes_window().into()),
            ..Script::default()
        });
        finish(&ports, snapshot_with(never(get_default_settings())));
        assert_eq!(
            ports.entries()[0].window_context.window(),
            Some(notes_window()),
            "{reason:?}"
        );
        let asked = ports.checkpoints();
        let asked = asked.iter().filter(|seen| seen.at == "take window");
        assert_eq!(asked.count(), 1, "{reason:?}");
    }
}

/// The note beside the recording of a dictation that could not be
/// transcribed, from which the next start saves the entry where History
/// can't be written: with its window, without an excluded application.
#[test]
fn the_note_of_a_dictation_that_could_not_be_transcribed_has_its_window() {
    for excluded in [false, true] {
        let ports = FakePorts::new(Script {
            transcription: Err("the model crashed".to_string()),
            window: Some(notes_window().into()),
            front_excluded: excluded,
            entry_save_fails: Some("database or disk is full"),
            ..Script::default()
        });
        finish(&ports, snapshot_with(never(get_default_settings())));
        let note = ports.look("after").note.expect("the note stays");
        assert_eq!(
            note.window_app(),
            (!excluded).then_some(notes_window().into()),
            "excluded: {excluded}"
        );
    }
}

/// A dictation whose transcription failed may wait for a window that answers
/// late. Cancelled meanwhile it leaves nothing, as one cancelled while it was
/// transcribed: no entry, no recording, no notice of the failure.
#[test]
fn a_failed_dictation_cancelled_while_its_window_is_waited_for_leaves_nothing() {
    for at in [CancelAt::Transcribing, CancelAt::Window] {
        let ports = FakePorts::new(Script {
            transcription: Err("the model crashed".to_string()),
            window: Some(notes_window().into()),
            cancel_at: Some(at),
            ..Script::default()
        });
        finish(&ports, snapshot_with(never(get_default_settings())));
        assert_eq!(ports.entries().len(), 0, "{at:?}");
        let events = ports.take_events();
        assert!(
            !events.iter().any(|event| matches!(event, Event::Raise(_))),
            "{at:?}: {events:?}"
        );
        assert_eq!(ports.recordings(), Vec::<String>::new(), "{at:?}");
    }
}

/// A dictation into the editor window ends as one into another application
/// does, whatever becomes of it: its text goes in once with its end's keys,
/// and it is one entry of History; without an answer of the language model
/// too. Cancelled it goes in nowhere.
#[test]
fn a_dictation_into_the_editor_ends_as_in_another_application() {
    let editor = CapturedWindow {
        app_id: danywhere_core::own_app::testing::ID.to_string(),
        app_name: "DanyWhere".to_string(),
        title: "Mail to Anna".to_string(),
    };
    let cancels = [
        None,
        Some(CancelAt::Transcribing),
        Some(CancelAt::Window),
        Some(CancelAt::PostProcessing),
        Some(CancelAt::AfterPostProcessing),
    ];
    let run = |window: &CapturedWindow, cancel_at, answer, heard: bool, keys: &str| {
        let (url, _requests) = llm_server(vec![(answer, POLISHED)]);
        let settings = with_end(post_process_settings(&url), POST_PROCESS_ID, keys, true);
        let mut script = Script {
            window: Some(window.clone().into()),
            cancel_at,
            ..Script::default()
        };
        if !heard {
            script.transcription = Err("the model crashed".to_string());
        }
        let ports = FakePorts::new(script);
        finish(&ports, snapshot_of(settings, None, post_processing()));
        let pasted: Vec<_> = ports
            .take_events()
            .into_iter()
            .filter_map(|event| match event {
                Event::Paste {
                    text, append_text, ..
                } => Some((text, append_text)),
                _ => None,
            })
            .collect();
        let entries: Vec<_> = ports
            .entries()
            .into_iter()
            .map(|entry| {
                assert_eq!(entry.window_context.window(), Some(window.clone()));
                (entry.transcription_text, entry.post_processed_text)
            })
            .collect();
        (pasted, entries)
    };
    for cancel_at in cancels {
        for answer in ["200 OK", "401 Unauthorized"] {
            for heard in [true, false] {
                for keys in ["", "{Enter}", "{Shift+Enter}"] {
                    let case = format!("{cancel_at:?}, {answer}, heard: {heard}, {keys}");
                    let (pasted, entries) = run(&editor, cancel_at, answer, heard, keys);
                    let elsewhere = run(&notes_window(), cancel_at, answer, heard, keys);
                    assert_eq!((pasted.clone(), entries.clone()), elsewhere, "{case}");
                    if cancel_at.is_none() {
                        assert_eq!(pasted.len(), usize::from(heard), "{case}");
                        assert!(pasted.iter().all(|(_, append)| append == keys), "{case}");
                        assert_eq!(entries.len(), 1, "{case}");
                    } else if heard {
                        assert_eq!(pasted, [], "{case}");
                    }
                }
            }
        }
    }
}
