//! The context of earlier dictations: what goes along, and what History keeps
//! of it.

use super::*;

/// Dictates "the first one" in the notes window without post-processing,
/// then "hello" there with `settings`, ended with post-processing.
/// Returns the ports and the request the provider got.
fn two_dictations_in_one_window(settings: AppSettings) -> (FakePorts, serde_json::Value) {
    let (url, requests) = llm_server(vec![("200 OK", POLISHED)]);
    let mut settings = settings;
    for provider in settings.post_process_providers.iter_mut() {
        provider.base_url = url.clone();
    }
    let ports = FakePorts::new(Script {
        transcription: Ok("the first one".to_string()),
        window: Some(notes_window().into()),
        ..Script::default()
    });
    finish(&ports, snapshot_with(settings.clone()));
    ports.take_events();

    ports.set_script(Script {
        window: Some(notes_window().into()),
        ..Script::default()
    });
    finish(&ports, snapshot_of(settings, None, post_processing()));
    let request = requests.recv_timeout(Duration::from_secs(5)).unwrap();
    (ports, request)
}

#[test]
fn send_context_sends_the_earlier_dictation_from_the_same_window() {
    let settings = with_end(post_process_settings(""), POST_PROCESS_ID, "", true);
    assert!(snapshot_of(settings.clone(), None, post_processing()).with_context);
    let (ports, request) = two_dictations_in_one_window(settings);

    let events = ports.take_events();
    assert_eq!(events[..4], stop_events(true)[..]);
    assert!(events.contains(&Event::PostProcess {
        post_process: true,
        with_window: true,
    }));
    // The provider saw the earlier dictation.
    assert!(request.to_string().contains("the first one"), "{request}");
    // History keeps which entry went along, and when it was sent.
    let entries = ports.entries();
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[1].window_context.window(), Some(notes_window()));
    assert!(entries[1].window_context.context_requested);
    assert_eq!(
        entries[1].window_context.context_entry_ids,
        vec![entries[0].id]
    );
    assert!(entries[0].window_context.sent_as_context_at.is_some());
    // ...and told the frontend about both: the earlier one as the request
    // took it, which the provider answered (`SentAsContext`), the new one
    // once it is saved.
    let added = events
        .iter()
        .position(|event| *event == Event::HistoryAdded(2))
        .expect("the new entry");
    assert!(
        events[..added].contains(&Event::HistoryUpdated(1)),
        "{events:?}"
    );
    // It is told with its context, which is stored in the same write.
    assert_eq!(
        after(&events, &Event::HistoryAdded(2))[0],
        Event::Remember {
            entry_id: 2,
            profile_id: DEFAULT_PROFILE_ID.to_string(),
            end_id: POST_PROCESS_ID.to_string(),
        }
    );
    assert!(!events.contains(&Event::HistoryUpdated(2)), "{events:?}");
}

#[test]
fn without_send_context_no_earlier_dictation_goes_along() {
    let settings = with_end(post_process_settings(""), POST_PROCESS_ID, "", false);
    let (ports, request) = two_dictations_in_one_window(settings);

    let events = ports.take_events();
    assert_eq!(events[..4], stop_events(false)[..]);
    assert!(events.contains(&Event::PostProcess {
        post_process: true,
        with_window: false,
    }));
    assert!(!request.to_string().contains("the first one"), "{request}");
    let entries = ports.entries();
    // Every dictation keeps its window.
    assert_eq!(entries[1].window_context.window(), Some(notes_window()));
    assert!(!entries[1].window_context.context_requested);
    assert!(entries[1].window_context.context_entry_ids.is_empty());
    assert_eq!(entries[0].window_context.sent_as_context_at, None);
}

/// Signal and WhatsApp call every window just "Signal" and "WhatsApp"
/// (2026-11-29), so the capture has the app without a title.
fn signal_without_a_title() -> CapturedApp {
    CapturedApp {
        app_id: "org.whispersystems.signal-desktop".to_string(),
        app_name: "Signal".to_string(),
        title: None,
    }
}

#[test]
fn an_app_without_a_title_is_kept_in_history_but_sends_no_context() {
    let settings = with_end(post_process_settings(""), POST_PROCESS_ID, "", true);
    let (url, requests) = llm_server(vec![("200 OK", POLISHED)]);
    let mut settings = settings;
    for provider in settings.post_process_providers.iter_mut() {
        provider.base_url = url.clone();
    }
    let ports = FakePorts::new(Script {
        transcription: Ok("the first one".to_string()),
        window: Some(signal_without_a_title()),
        ..Script::default()
    });
    finish(&ports, snapshot_with(settings.clone()));
    ports.take_events();
    ports.set_script(Script {
        window: Some(signal_without_a_title()),
        ..Script::default()
    });
    finish(&ports, snapshot_of(settings, None, post_processing()));
    let request = requests.recv_timeout(Duration::from_secs(5)).unwrap();

    let events = ports.take_events();
    assert!(events.contains(&Event::PostProcess {
        post_process: true,
        with_window: false,
    }));
    // Another chat's dictation never goes along.
    assert!(!request.to_string().contains("the first one"), "{request}");
    let entries = ports.entries();
    assert_eq!(entries.len(), 2);
    for entry in &entries {
        let window = &entry.window_context;
        assert_eq!(
            window.window_app_id.as_deref(),
            Some("org.whispersystems.signal-desktop")
        );
        assert_eq!(window.window_app_name.as_deref(), Some("Signal"));
        assert_eq!(window.window_title, None);
    }
    assert!(entries[1].window_context.context_requested);
    assert!(entries[1].window_context.context_entry_ids.is_empty());
    assert_eq!(entries[0].window_context.sent_as_context_at, None);
}

// DanyWhere: History keeps with each post-processed dictation what became of
// its context: how many earlier dictations went along and from where, or why
// none did (`dictation_context::EntryContextOutcome`).

/// [`two_dictations_in_one_window`] where both dictations end as `front`
/// makes their scripts say: the window, or that the app in front is
/// excluded from context.
fn two_dictations_ending(
    settings: AppSettings,
    front: impl Fn(Script) -> Script,
) -> (FakePorts, serde_json::Value) {
    let (url, requests) = llm_server(vec![("200 OK", POLISHED)]);
    let mut settings = settings;
    for provider in settings.post_process_providers.iter_mut() {
        provider.base_url = url.clone();
    }
    let ports = FakePorts::new(front(Script {
        transcription: Ok("the first one".to_string()),
        ..Script::default()
    }));
    finish(&ports, snapshot_with(settings.clone()));
    ports.take_events();

    ports.set_script(front(Script::default()));
    finish(&ports, snapshot_of(settings, None, post_processing()));
    let request = requests.recv_timeout(Duration::from_secs(5)).unwrap();
    (ports, request)
}

#[test]
fn history_keeps_how_many_earlier_dictations_went_along_and_from_where() {
    let settings = with_end(post_process_settings(""), POST_PROCESS_ID, "", true);
    let (ports, _request) = two_dictations_in_one_window(settings);

    let entries = ports.entries();
    let sent = EntryContextOutcome::Sent {
        scope: ContextScope::Window,
        count: 1,
        oldest_at: Some(entries[0].timestamp),
    };
    assert_eq!(
        entries[1].window_context.context_outcome,
        Some(sent.clone())
    );
    // The first one wasn't post-processed: no context was looked for.
    assert_eq!(entries[0].window_context.context_outcome, None);
    // The flow stored for each dictation what its post-processing said.
    assert_eq!(
        ports.context_outcomes(),
        vec![(entries[0].id, None), (entries[1].id, Some(sent))]
    );
    // Only the second one asked for context, and it named its app.
    assert_eq!(ports.asked_without_app(), vec![Some(NoApp::NotAsked), None]);
}

#[test]
fn history_keeps_that_a_dictation_did_not_ask_for_context() {
    let settings = with_end(post_process_settings(""), POST_PROCESS_ID, "", false);
    let (ports, _request) = two_dictations_in_one_window(settings);

    let entries = ports.entries();
    assert_eq!(
        entries[1].window_context.context_outcome,
        Some(EntryContextOutcome::NotAsked)
    );
    // It keeps its window all the same.
    assert_eq!(entries[1].window_context.window(), Some(notes_window()));
    assert_eq!(
        ports.asked_without_app(),
        vec![Some(NoApp::NotAsked), Some(NoApp::NotAsked)]
    );
}

#[test]
fn history_keeps_why_a_window_without_a_title_took_no_context_along() {
    let settings = with_end(post_process_settings(""), POST_PROCESS_ID, "", true);
    let in_signal = |script: Script| Script {
        window: Some(signal_without_a_title()),
        ..script
    };
    let (ports, request) = two_dictations_ending(settings.clone(), in_signal);
    assert!(!request.to_string().contains("the first one"), "{request}");
    assert_eq!(
        ports.entries()[1].window_context.context_outcome,
        Some(EntryContextOutcome::NoTitle)
    );

    // Where the same app is the place, the earlier dictation goes along.
    let mut by_app = settings;
    by_app.dictation_context.scope = ContextScope::App;
    let (ports, request) = two_dictations_ending(by_app, in_signal);
    assert!(request.to_string().contains("the first one"), "{request}");
    let entries = ports.entries();
    assert_eq!(
        entries[1].window_context.context_outcome,
        Some(EntryContextOutcome::Sent {
            scope: ContextScope::App,
            count: 1,
            oldest_at: Some(entries[0].timestamp),
        })
    );
}

#[test]
fn history_keeps_that_the_app_is_excluded_from_context() {
    let settings = with_end(post_process_settings(""), POST_PROCESS_ID, "", true);
    let excluded = |script: Script| Script {
        front_excluded: true,
        ..script
    };
    let (ports, request) = two_dictations_ending(settings, excluded);
    assert!(!request.to_string().contains("the first one"), "{request}");
    let entries = ports.entries();
    assert_eq!(
        entries[1].window_context.context_outcome,
        Some(EntryContextOutcome::AppExcluded)
    );
    // Nothing of an excluded app is kept with the entry.
    assert_eq!(entries[1].window_context.window_app_id, None);
    // The second one asked for context, and its capture said the app is
    // excluded.
    assert_eq!(
        ports.asked_without_app(),
        vec![Some(NoApp::NotAsked), Some(NoApp::Excluded)]
    );
}

#[test]
fn history_keeps_that_no_app_was_captured() {
    let settings = with_end(post_process_settings(""), POST_PROCESS_ID, "", true);
    let (ports, _request) = two_dictations_ending(settings, |script| script);
    assert_eq!(
        ports.entries()[1].window_context.context_outcome,
        Some(EntryContextOutcome::NoApp)
    );
    assert_eq!(
        ports.asked_without_app(),
        vec![Some(NoApp::NotAsked), Some(NoApp::NotCaptured)]
    );
}

/// The app's post-processing itself says what became of the context
/// (`app_ports::dictation_flow::post_process_dictation`), with the real
/// History: how many earlier dictations went along, or why none did, and
/// nothing where no context was looked for.
#[test]
fn the_post_processing_says_what_became_of_the_context() {
    use crate::app_ports::dictation_flow::post_process_dictation;
    let (url, _requests) = llm_server(vec![("200 OK", POLISHED), ("200 OK", POLISHED)]);
    let settings = post_process_settings(&url);
    // One earlier dictation in the notes window, without post-processing.
    let ports = FakePorts::new(Script {
        transcription: Ok("the first one".to_string()),
        window: Some(notes_window().into()),
        ..Script::default()
    });
    finish(&ports, snapshot_with(settings.clone()));
    let earlier = ports.entries().remove(0);
    let post_process = |post_process: bool, query: &ContextQuery| {
        danywhere_core::runtime::block_on(post_process_dictation(
            None,
            None,
            ports.history(),
            &settings,
            "hello",
            None,
            post_process,
            query,
            None,
        ))
    };

    // Asked for in the same window: the earlier one goes along.
    let in_notes = ContextQuery::for_new_dictation(Some(notes_window().into()), Vec::new());
    let processed = post_process(true, &in_notes);
    assert_eq!(processed.post_processed_text.as_deref(), Some("polished"));
    assert_eq!(processed.context_entry_ids, vec![earlier.id]);
    assert_eq!(
        processed.context_outcome,
        Some(EntryContextOutcome::Sent {
            scope: ContextScope::Window,
            count: 1,
            oldest_at: Some(earlier.timestamp),
        })
    );

    // In another window of the app none was dictated.
    let elsewhere = ContextQuery::for_new_dictation(
        Some(CapturedApp {
            title: Some("Other.txt".to_string()),
            ..notes_window().into()
        }),
        Vec::new(),
    );
    let processed = post_process(true, &elsewhere);
    assert_eq!(processed.post_processed_text.as_deref(), Some("polished"));
    assert!(processed.context_entry_ids.is_empty());
    assert_eq!(
        processed.context_outcome,
        Some(EntryContextOutcome::NoneEarlier {
            scope: ContextScope::Window
        })
    );

    // Without post-processing no context is looked for.
    let processed = post_process(false, &in_notes);
    assert_eq!(processed.post_processed_text, None);
    assert_eq!(processed.context_outcome, None);
}

/// The editor (`danywhere_core::editor_sheet`) is a window like any other
/// application's: its title says which earlier dictations go along, and goes
/// nowhere itself.
#[test]
fn from_the_editor_go_the_dictations_under_its_title_and_never_the_title() {
    let (url, requests) = llm_server(vec![("200 OK", POLISHED), ("200 OK", POLISHED)]);
    let settings = with_end(post_process_settings(&url), POST_PROCESS_ID, "", true);
    let editor = |title: &str| {
        Some(CapturedApp {
            app_id: danywhere_core::own_app::testing::ID.to_string(),
            app_name: "DanyWhere".to_string(),
            title: Some(title.to_string()),
        })
    };
    let ports = FakePorts::new(Script {
        transcription: Ok("the first one".to_string()),
        window: editor("Mail an Anna"),
        ..Script::default()
    });
    finish(&ports, snapshot_with(settings.clone()));

    let request_under = |title: &str| {
        ports.set_script(Script {
            window: editor(title),
            ..Script::default()
        });
        finish(
            &ports,
            snapshot_of(settings.clone(), None, post_processing()),
        );
        let request = requests.recv_timeout(Duration::from_secs(5)).unwrap();
        request.to_string()
    };
    let same = request_under("Mail an Anna");
    assert!(same.contains("the first one"), "{same}");
    assert!(!same.contains("Mail an Anna"), "{same}");
    let another = request_under("Zweites Blatt");
    assert!(!another.contains("the first one"), "{another}");
    assert!(!another.contains("Zweites Blatt"), "{another}");
}
