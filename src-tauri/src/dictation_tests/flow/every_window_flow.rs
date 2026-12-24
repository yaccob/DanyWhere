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
    use danywhere_platform::window_capture::{begin_capture, take_capture, CaptureSlot};

    let settings = never(get_default_settings());
    let slot = std::sync::Arc::new(CaptureSlot::new());
    begin_capture(
        &slot,
        &settings,
        1,
        FixedOwnApp::in_front("Settings – DanyWhere"),
    );
    let captured = take_capture(&slot, 1);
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
