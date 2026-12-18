//! DanyWhere: the end of a dictation as a whole (`dictation_flow`), with
//! fakes, real History in a folder of its own and real post-processing
//! against a local server. Moved here from `dictation_flow`'s tests in step
//! 1g of the backend rework, unchanged but for their paths.

use super::fakes::{CancelAt, Event, FakePorts, Script, MODEL, SAMPLES};
use danywhere_audio::audio_toolkit::WordListMatch;
use danywhere_core::delivery::{DictationEnd, DictationNotice};
use danywhere_core::dictation_context::{
    CapturedApp, CapturedWindow, ContextQuery, ContextScope, EntryContextOutcome, NoApp,
    WordReplacement,
};
use danywhere_core::dictation_flow::ports::{Overlay, Recording};
use danywhere_core::dictation_flow::TranscriptionOutcome;
use danywhere_core::dictation_flow::{
    finish_dictation, pasted_dictation_notice, stopped, Dictation,
};
use danywhere_core::dictation_key_inserts::ClipboardReason;
use danywhere_core::dictation_snapshot::{build, DictationSnapshot, SnapshotInputs};
use danywhere_core::end_keys::{EndChoice, EndKey, POST_PROCESS_ID};
use danywhere_core::llm_test_server::{llm_server, no_server, POLISHED};
use danywhere_core::start_keys::FACTORY_START_ID;

/// The factory start shortcut as registered (`start_keys`).
const START: &str = "start_key:start";
use danywhere_core::insertion::PasteOutcome;
use danywhere_core::notices::{Notice, NoticeCode, NoticeSource};
use danywhere_core::post_process_failure::{FailureReason, PostProcessFailure};
use danywhere_core::profile_redo::{ForInsert, Working};
use danywhere_core::profiles::{ensure_profiles, ProfileValues, DEFAULT_PROFILE_ID};
use danywhere_core::settings::{AppSettings, ClipboardHandling, PasteMethod};
use std::time::{Duration, Instant};

/// A new installation's settings with the two built-in ends these tests
/// are written against (`end_keys::with_builtin_ends`): macOS has other
/// factory ends since 2026-11-24.
fn get_default_settings() -> AppSettings {
    danywhere_core::end_keys::with_builtin_ends(danywhere_core::settings::get_default_settings())
}

/// [`get_default_settings`] as onboarding's "Continue without
/// Accessibility" leaves them.
fn settings_without_accessibility() -> AppSettings {
    danywhere_core::end_keys::with_builtin_ends(
        danywhere_core::accessibility_choice::testing::settings_without_accessibility(),
    )
}

/// The id of the end shortcut a press of the first start shortcut ends
/// with in the default profile.
const PLAIN: &str = "plain";

/// The snapshot of a dictation with `settings`, in the profile in use,
/// ended with the start shortcut that started it.
fn snapshot_with(settings: AppSettings) -> DictationSnapshot {
    snapshot_of(
        settings,
        None,
        EndChoice::Start(FACTORY_START_ID.to_string()),
    )
}

/// The snapshot of a dictation with `settings` that ends as `end`, in
/// its profile of its own `own` (`None`: the one in use).
fn snapshot_of(
    settings: AppSettings,
    own: Option<(String, ProfileValues)>,
    end: EndChoice,
) -> DictationSnapshot {
    let mut stored = settings;
    ensure_profiles(&mut stored);
    build(SnapshotInputs {
        recording_began_ms: 0,
        stored: &stored,
        own_profile: own
            .map(|(id, values)| danywhere_core::app_profiles::DictationProfile { id, values }),
        end: &end,
        binding_id: START,
        transcribed_with_end_values: false,
        streaming: false,
        session: 1,
        cancel_generation: 0,
        collected: &danywhere_core::context_collection::NoCollection,
    })
}

/// Ended with the end shortcut `post_process` after an instruction key,
/// so the dictation post-processes (variant b, 2026-11-26).
fn post_processing() -> EndChoice {
    EndChoice::Key(POST_PROCESS_ID.to_string()).with_instruction_key()
}

/// `settings` with end shortcut `id` appending `append_text` and
/// sending context if `send_context`.
fn with_end(
    mut settings: AppSettings,
    id: &str,
    append_text: &str,
    send_context: bool,
) -> AppSettings {
    let end = settings
        .end_keys
        .iter_mut()
        .find(|end| end.id == id)
        .expect("a default end shortcut");
    end.append_text = append_text.to_string();
    end.send_context = send_context;
    settings
}

/// Settings that post-process with the library's first prompt at
/// `base_url`, without structured output, after an instruction key.
fn post_process_settings(base_url: &str) -> AppSettings {
    let mut settings = get_default_settings();
    settings.post_process_mode = danywhere_core::settings::PostProcessMode::WithInstructionKey;
    let provider = settings
        .post_process_providers
        .iter_mut()
        .find(|provider| provider.id == settings.post_process_provider_id)
        .expect("the default provider exists");
    provider.base_url = base_url.to_string();
    provider.supports_structured_output = false;
    let provider_id = provider.id.clone();
    settings
        .post_process_models
        .insert(provider_id.clone(), "model".to_string());
    // The provider needs a key (`post_process_setup`).
    settings
        .post_process_api_keys
        .insert(provider_id, "sk-test".to_string());
    settings.post_process_prompt_order =
        danywhere_core::prompt_library::default_order(&settings.post_process_prompts);
    if let Some(first) = settings.post_process_prompt_order.first_mut() {
        first.active = true;
    }
    // Set up through the setup (`post_process_setup::missing_reason`).
    settings.post_process_setup.finished = true;
    settings
}

/// The window both dictations of a context test end in.
fn notes_window() -> CapturedWindow {
    CapturedWindow {
        app_id: "com.apple.TextEdit".to_string(),
        app_name: "TextEdit".to_string(),
        title: "Notes.txt".to_string(),
    }
}

/// What shows and sounds when the recording stops, without a stream.
fn stop_events(sends_context: bool) -> Vec<Event> {
    vec![
        Event::Overlay(Overlay::Working {
            working: Working::Transcribing,
            streaming: false,
        }),
        Event::StopSound,
        Event::SendsContext(sends_context),
        Event::BeginWindowCapture,
    ]
}

/// The events after the first `event`.
fn after(events: &[Event], event: &Event) -> Vec<Event> {
    let at = events
        .iter()
        .position(|e| e == event)
        .unwrap_or_else(|| panic!("no {event:?} in {events:#?}"));
    events[at + 1..].to_vec()
}

/// The sound of a dictation of this session that was pasted.
fn pasted_end() -> DictationEnd {
    DictationEnd {
        outcome: TranscriptionOutcome::Typed,
        cancelled: false,
        inserted_by_service: false,
        inserted_by_input_method: false,
        put_on_clipboard: false,
        owns_ui: true,
    }
}

fn notice(code: NoticeCode) -> Notice {
    Notice::new(code, NoticeSource::Dictation)
}

/// The notice of a post-processing with [`post_process_settings`] that
/// failed for `reason`: its detail names the reason, the provider and
/// the model (`post_process_failure`).
fn post_process_failed(reason: &str) -> Notice {
    notice(NoticeCode::PostProcessFailed).with_detail(
        serde_json::json!({
            "reason": reason,
            "providerId": "openai",
            "provider": "OpenAI",
            "model": "model",
        })
        .to_string(),
    )
}

fn paste(text: &str, values: &ProfileValues, append_text: &str) -> Event {
    Event::Paste {
        text: text.to_string(),
        values: Some(values.clone()),
        append_text: append_text.to_string(),
    }
}

/// What the first entry was saved with, before the paste: saved, its
/// profile and end remembered, its window and context stored.
fn saved_first(end_id: &str) -> Vec<Event> {
    vec![
        Event::HistoryAdded(1),
        Event::Remember {
            entry_id: 1,
            profile_id: DEFAULT_PROFILE_ID.to_string(),
            end_id: end_id.to_string(),
        },
        Event::HistoryUpdated(1),
    ]
}

/// Runs the end of a dictation with `snapshot` through `ports`, from the
/// moment its recording stops; its recording's start held DanyWhere's
/// input source when its text is to go through it, as `dictation_start`
/// does (`delivery::begin_input_source`).
fn finish(ports: &FakePorts, snapshot: DictationSnapshot) {
    let held =
        danywhere_core::delivery::begin_input_source(&snapshot.settings, &ports.input_method());
    finish_with(ports, snapshot, held);
}

/// [`finish`] with the hold its recording's start took, if any.
fn finish_with(
    ports: &FakePorts,
    snapshot: DictationSnapshot,
    input_source: Option<danywhere_core::delivery::InputSourceHold>,
) {
    stopped(&snapshot, ports);
    danywhere_core::runtime::block_on(finish_dictation(
        Dictation {
            snapshot,
            binding_id: START.to_string(),
            stop_time: Instant::now(),
            input_source,
            instruction: None,
        },
        ports.clone(),
    ));
}

// ---- The Accessibility states ------------------------------------------
//
// The tests where the state matters run in each of them, all with the
// default profile's paste method (⌘V): without Accessibility it doesn't
// count (`deliver_text`).

/// The states a dictation is delivered in (`delivery::dictation_target`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Access {
    /// With Accessibility: pasted into the application in front.
    With,
    /// Without, on macOS: it waits for the "Insert Last Dictation"
    /// service.
    WithoutForService,
    /// Without, where there is no such service: on the clipboard.
    WithoutOnClipboard,
}

const ACCESS: [Access; 3] = [
    Access::With,
    Access::WithoutForService,
    Access::WithoutOnClipboard,
];

impl Access {
    /// `settings` in this state: without Accessibility as onboarding's
    /// "Continue without Accessibility" leaves them, but with the paste
    /// method of `settings`.
    fn settings(self, mut settings: AppSettings) -> AppSettings {
        if self != Access::With {
            let paste_method = settings.paste_method;
            danywhere_core::accessibility_choice::apply_no_accessibility_mode(&mut settings);
            settings.paste_method = paste_method;
        }
        settings
    }

    /// `script` as the app plays it in this state: Enigo only with
    /// Accessibility, the service only on macOS, and no service call
    /// where there is no service.
    fn script(self, script: Script) -> Script {
        let service_available = self != Access::WithoutOnClipboard;
        Script {
            input_simulation: self == Access::With,
            service_available,
            call_waiting: script.call_waiting && service_available,
            service_takes: script.service_takes && service_available,
            ..script
        }
    }

    /// How `text` with the "Append" value `append_text` and the profile
    /// `values` is delivered when no service call waits: pasted, after
    /// a look at the application in front; nothing yet, it waits for
    /// the service; or on the clipboard with its "Append" text.
    fn delivered(self, text: &str, values: &ProfileValues, append_text: &str) -> Vec<Event> {
        match self {
            Access::With => vec![Event::RedoLookedAt(1), paste(text, values, append_text)],
            Access::WithoutForService => Vec::new(),
            Access::WithoutOnClipboard => vec![Event::LeftOnClipboard(
                danywhere_core::append_text::text_to_paste(text.to_string(), append_text),
            )],
        }
    }

    /// What the overlay says after a delivered dictation.
    fn after_dictation(self) -> Overlay {
        Overlay::AfterDictation(match self {
            Access::With => None,
            Access::WithoutForService => Some((DictationNotice::ReadyToInsert, NOTICE_TIME)),
            Access::WithoutOnClipboard => Some((DictationNotice::OnClipboard, NOTICE_TIME)),
        })
    }
}

/// How the paste thread ends a dictation delivered in `access`.
fn typed_end(access: Access) -> Vec<Event> {
    vec![
        Event::ClearNotice,
        Event::SoundAfterDictation(pasted_end()),
        Event::Overlay(access.after_dictation()),
        Event::Complete(TranscriptionOutcome::Typed, SAMPLES),
        Event::Finished,
    ]
}

/// How the paste thread ends a dictation whose delivery failed.
fn failed_end(code: NoticeCode) -> Vec<Event> {
    vec![
        Event::SoundAfterDictation(DictationEnd {
            outcome: TranscriptionOutcome::Failed,
            ..pasted_end()
        }),
        Event::Raise(notice(code)),
        Event::Complete(TranscriptionOutcome::Failed, SAMPLES),
        Event::Finished,
    ]
}

/// Step 1b of the backend rework: a dictation is transcribed with the
/// settings of its snapshot, its own profile's values over the stored
/// ones, not with whatever the app holds meanwhile.
#[test]
fn a_dictation_is_transcribed_with_the_settings_of_its_snapshot() {
    let ports = FakePorts::new(Access::With.script(Script::default()));
    let settings = get_default_settings();
    let mut own = ProfileValues::from_settings(&settings);
    own.selected_model = "whisper-own".to_string();
    let snapshot = snapshot_of(
        settings,
        Some(("mail".to_string(), own)),
        EndChoice::Start(FACTORY_START_ID.to_string()),
    );
    assert_eq!(snapshot.settings.selected_model, "whisper-own");
    finish(&ports, snapshot);
    assert_eq!(ports.transcribed_with(), ["whisper-own"]);
}

#[test]
fn a_dictation_without_post_processing_is_saved_and_delivered() {
    for access in ACCESS {
        let ports = FakePorts::new(access.script(Script::default()));
        let snapshot = snapshot_with(access.settings(get_default_settings()));
        assert!(!snapshot.post_process);
        let values = snapshot.values.clone();
        let append_text = snapshot.end.append_text.clone();
        let end_id = snapshot.end.id.clone();
        let session = snapshot.session;
        finish(&ports, snapshot);
        // The end takes ➤ away: the text isn't post-processed.
        assert_eq!(ports.text_told(), vec![(session, false)]);

        let mut expected = vec![
            // The recording stops.
            Event::Overlay(Overlay::Working {
                working: Working::Transcribing,
                streaming: false,
            }),
            Event::StopSound,
            Event::SendsContext(false),
            Event::BeginWindowCapture,
            // It is transcribed and saved.
            Event::StopRecording,
            Event::Transcribe {
                samples: SAMPLES,
                load_end_model: false,
            },
            Event::PostProcess {
                post_process: false,
                with_window: false,
            },
            Event::HistoryAdded(1),
            Event::Remember {
                entry_id: 1,
                profile_id: DEFAULT_PROFILE_ID.to_string(),
                end_id,
            },
            Event::HistoryUpdated(1),
            Event::Hook("hello".to_string()),
            Event::SpawnPaste,
        ];
        // It is pasted with Accessibility; without, it waits for the
        // service, or on the clipboard where there is none.
        expected.extend(access.delivered("hello", &values, &append_text));
        expected.extend(typed_end(access));
        assert_eq!(ports.take_events(), expected, "{access:?}");
        let entries = ports.entries();
        assert_eq!(entries.len(), 1);
        let entry = &entries[0];
        assert_eq!(entry.transcription_text, "hello");
        assert!(!entry.post_process_requested);
        assert_eq!(entry.post_processed_text, None);
        assert_eq!(entry.transcription_model.as_deref(), Some(MODEL));
        assert!(
            ports
                .history()
                .recordings_dir()
                .join(&entry.file_name)
                .is_file(),
            "the recording is kept next to History"
        );
    }
}

// ---- Into History's instruction field (user, 2026-11-29) -------------

/// Whether `events` hold anything a dictation does with its text beyond
/// handing it to the field.
fn went_elsewhere(events: &[Event]) -> Vec<Event> {
    events
        .iter()
        .filter(|event| {
            matches!(
                event,
                Event::PostProcess { .. }
                    | Event::HistoryAdded(_)
                    | Event::HistoryUpdated(_)
                    | Event::Remember { .. }
                    | Event::Hook(_)
                    | Event::SpawnPaste
                    | Event::Paste { .. }
                    | Event::ServiceInserted(_)
                    | Event::PutOnClipboard(_)
                    | Event::LeftOnClipboard(_)
                    | Event::InputMethod(_)
                    | Event::PressKeys(_)
            )
        })
        .cloned()
        .collect()
}

#[test]
fn a_dictation_into_the_instruction_field_goes_there_as_heard() {
    // An end that post-processes and appends: neither happens.
    let (url, requests) = llm_server(vec![("200 OK", POLISHED)]);
    let settings = with_end(
        post_process_settings(&url),
        POST_PROCESS_ID,
        " (sent)",
        false,
    );
    let snapshot = snapshot_of(settings, None, post_processing());
    let ports = FakePorts::new(Script {
        field_waiting: true,
        ..Script::default()
    });
    finish(&ports, snapshot);

    let events = ports.take_events();
    assert!(
        events.contains(&Event::Field(Some("hello".to_string()))),
        "{events:?}"
    );
    assert!(events.contains(&Event::Transcribe {
        samples: SAMPLES,
        load_end_model: false,
    }));
    assert_eq!(went_elsewhere(&events), Vec::<Event>::new());
    assert!(
        events.contains(&Event::Overlay(Overlay::Hide)),
        "{events:?}"
    );
    assert!(ports.entries().is_empty(), "no History entry");
    let kept = std::fs::read_dir(ports.history().recordings_dir())
        .unwrap()
        .count();
    assert_eq!(kept, 0, "no recording kept");
    assert!(requests.try_recv().is_err(), "nothing went to the provider");
}

#[test]
fn a_dictation_into_the_field_that_hears_nothing_tells_it_so() {
    let ports = FakePorts::new(Script {
        field_waiting: true,
        transcription: Ok("   ".to_string()),
        ..Script::default()
    });
    finish(&ports, snapshot_with(get_default_settings()));
    let events = ports.take_events();
    assert!(events.contains(&Event::Field(None)), "{events:?}");
    assert_eq!(went_elsewhere(&events), Vec::<Event>::new());

    let failed = FakePorts::new(Script {
        field_waiting: true,
        transcription: Err("the model failed".to_string()),
        ..Script::default()
    });
    finish(&failed, snapshot_with(get_default_settings()));
    let events = failed.take_events();
    assert!(events.contains(&Event::Field(None)), "{events:?}");
    assert_eq!(went_elsewhere(&events), Vec::<Event>::new());
    assert!(failed.entries().is_empty());

    let silent = FakePorts::new(Script {
        field_waiting: true,
        recording: Some(Recording {
            input_silent: true,
            ..Recording::default()
        }),
        ..Script::default()
    });
    finish(&silent, snapshot_with(get_default_settings()));
    assert!(silent.take_events().contains(&Event::Field(None)));
}

#[test]
fn without_a_waiting_field_a_dictation_never_goes_there() {
    let ports = FakePorts::new(Script::default());
    finish(&ports, snapshot_with(get_default_settings()));
    let events = ports.take_events();
    assert!(
        !events.iter().any(|event| matches!(event, Event::Field(_))),
        "{events:?}"
    );
    assert_eq!(ports.entries().len(), 1);
}

// ---- Post-processing ---------------------------------------------------

#[test]
fn a_post_processed_dictation_keeps_both_versions_and_pastes_with_its_append_text() {
    let (url, requests) = llm_server(vec![("200 OK", POLISHED)]);
    let settings = with_end(
        post_process_settings(&url),
        POST_PROCESS_ID,
        " (sent)",
        false,
    );
    let snapshot = snapshot_of(settings, None, post_processing());
    assert!(snapshot.post_process);
    assert!(!snapshot.with_context);
    let values = snapshot.values.clone();
    let prompt_name = danywhere_core::prompt_library::request_names(
        &danywhere_core::prompt_library::requested(&snapshot.settings),
    );
    assert!(prompt_name.is_some());
    let ports = FakePorts::new(Script::default());
    finish(&ports, snapshot);

    let mut expected = stop_events(false);
    expected.extend([
        Event::StopRecording,
        Event::Transcribe {
            samples: SAMPLES,
            load_end_model: false,
        },
        Event::Overlay(Overlay::Working {
            working: Working::PostProcessing,
            streaming: false,
        }),
        Event::PostProcess {
            post_process: true,
            with_window: false,
        },
    ]);
    expected.extend(saved_first(POST_PROCESS_ID));
    expected.extend([
        Event::Hook("polished".to_string()),
        Event::SpawnPaste,
        Event::RedoLookedAt(1),
        paste("polished", &values, " (sent)"),
        Event::ClearNotice,
        Event::SoundAfterDictation(pasted_end()),
        Event::Overlay(Overlay::AfterDictation(None)),
        Event::Complete(TranscriptionOutcome::Typed, SAMPLES),
        Event::Finished,
    ]);
    assert_eq!(ports.take_events(), expected);

    // The provider got the transcript.
    let request = requests.recv_timeout(Duration::from_secs(5)).unwrap();
    assert!(request.to_string().contains("hello"), "{request}");
    // History has both versions and the prompt that made the second.
    let entry = &ports.entries()[0];
    assert_eq!(entry.transcription_text, "hello");
    assert!(entry.post_process_requested);
    assert_eq!(entry.post_processed_text.as_deref(), Some("polished"));
    assert!(entry
        .post_process_prompt
        .as_deref()
        .is_some_and(|prompt| !prompt.trim().is_empty()));
    assert_eq!(
        danywhere_core::history_versions::entry_text(entry),
        "polished"
    );
    assert!(danywhere_core::history_versions::has_ai_step(
        &entry.versions
    ));
    // Its ✨ step names the prompt, as History's tooltip shows it.
    let ai_steps: Vec<_> = entry
        .versions
        .iter()
        .flat_map(|version| &version.steps)
        .filter(|step| step.by == danywhere_core::history_versions::VersionAuthor::Ai)
        .map(|step| step.prompt_name.clone())
        .collect();
    assert_eq!(ai_steps, vec![prompt_name]);
    assert!(entry
        .versions
        .iter()
        .flat_map(|version| &version.steps)
        .any(|step| step.model.as_deref() == Some(MODEL)));
}

#[test]
fn a_failed_post_processing_delivers_the_transcript_and_says_so() {
    for access in ACCESS {
        let settings = with_end(
            access.settings(post_process_settings(&no_server())),
            POST_PROCESS_ID,
            " (sent)",
            false,
        );
        let snapshot = snapshot_of(settings, None, post_processing());
        let values = snapshot.values.clone();
        let ports = FakePorts::new(access.script(Script::default()));
        finish(&ports, snapshot);

        // Delivered as each state does; the notice takes the overlay's
        // place, also where the overlay would say where the text waits.
        let events = ports.take_events();
        assert_eq!(
            after(&events, &Event::SpawnPaste),
            [
                access.delivered("hello", &values, " (sent)"),
                vec![
                    Event::ClearNotice,
                    Event::SoundAfterDictation(pasted_end()),
                    // DanyWhere: naming why (nothing listens there).
                    Event::Raise(post_process_failed("unreachable")),
                    Event::Complete(TranscriptionOutcome::Typed, SAMPLES),
                    Event::Finished,
                ],
            ]
            .concat(),
            "{access:?}"
        );
        let entry = &ports.entries()[0];
        assert!(entry.post_process_requested);
        assert_eq!(entry.post_processed_text, None);
        assert_eq!(entry.transcription_text, "hello");
    }
}

/// DanyWhere: the case the user met on 2026-11-23: Ollama no longer has
/// the model the profile post-processes with, and the notice says so.
#[test]
fn a_failed_post_processing_names_its_reason() {
    let (url, _requests) = llm_server(vec![(
        "404 Not Found",
        r#"{"error":{"message":"model 'model' not found","type":"not_found_error","param":null,"code":null}}"#,
    )]);
    let snapshot = snapshot_of(post_process_settings(&url), None, post_processing());
    let ports = FakePorts::new(Script::default());
    finish(&ports, snapshot);
    let raised: Vec<Event> = noticed(&ports.take_events())
        .into_iter()
        .filter(|event| matches!(event, Event::Raise(_)))
        .collect();
    assert_eq!(
        raised,
        vec![Event::Raise(post_process_failed("model-not-found"))]
    );
}

/// How a dictation that ended with `end_id` and wasn't post-processed
/// goes from its stopped recording on, pasted with `values` and
/// `append_text` (with Accessibility).
fn delivered_unprocessed(end_id: &str, values: &ProfileValues, append_text: &str) -> Vec<Event> {
    let mut expected = stop_events(false);
    expected.extend([
        Event::StopRecording,
        Event::Transcribe {
            samples: SAMPLES,
            load_end_model: false,
        },
        Event::PostProcess {
            post_process: false,
            with_window: false,
        },
    ]);
    expected.extend(saved_first(end_id));
    expected.extend([
        Event::Hook("hello".to_string()),
        Event::SpawnPaste,
        Event::RedoLookedAt(1),
        paste("hello", values, append_text),
    ]);
    expected.extend(typed_end(Access::With));
    expected
}

#[test]
fn with_post_processing_off_the_post_processing_end_delivers_the_transcript() {
    // A profile that never post-processes, as it comes otherwise: even
    // after an instruction key the end (with context) gives the
    // transcript with its "Append" text, no notice, and an entry that
    // wasn't post-processed.
    let mut factory = with_end(get_default_settings(), POST_PROCESS_ID, " (sent)", true);
    factory.post_process_mode = danywhere_core::settings::PostProcessMode::Never;
    // Set up, never post-processing: nothing goes to the provider.
    let (url, requests) = llm_server(vec![("200 OK", POLISHED)]);
    let mut set_up = with_end(
        post_process_settings(&url),
        POST_PROCESS_ID,
        " (sent)",
        true,
    );
    set_up.post_process_mode = danywhere_core::settings::PostProcessMode::Never;
    for (case, settings) in [("factory", factory), ("set up", set_up)] {
        let snapshot = snapshot_of(settings, None, post_processing());
        let values = snapshot.values.clone();
        let ports = FakePorts::new(Script::default());
        finish(&ports, snapshot);
        assert_eq!(
            ports.take_events(),
            delivered_unprocessed(POST_PROCESS_ID, &values, " (sent)"),
            "{case}"
        );
        let entry = &ports.entries()[0];
        assert_eq!(entry.transcription_text, "hello", "{case}");
        assert!(!entry.post_process_requested, "{case}");
        assert_eq!(entry.post_processed_text, None, "{case}");
        assert!(
            !danywhere_core::history_versions::has_ai_step(&entry.versions),
            "{case}"
        );
    }
    assert!(
        requests.try_recv().is_err(),
        "a request went to the provider"
    );
}

#[test]
fn a_refused_effort_still_pastes_the_text_and_names_the_model() {
    let (url, _requests) = llm_server(vec![
        (
            "400 Bad Request",
            r#"{"error":"unsupported reasoning_effort"}"#,
        ),
        ("200 OK", POLISHED),
    ]);
    let mut settings = post_process_settings(&url);
    let provider_id = settings.post_process_provider_id.clone();
    settings
        .post_process_efforts
        .insert(provider_id, "xhigh".to_string());
    let snapshot = snapshot_of(settings, None, post_processing());
    let values = snapshot.values.clone();
    let append_text = snapshot.end.append_text.clone();
    let ports = FakePorts::new(Script::default());
    finish(&ports, snapshot);

    let events = ports.take_events();
    assert_eq!(
        after(&events, &Event::SpawnPaste),
        vec![
            Event::RedoLookedAt(1),
            paste("polished", &values, &append_text),
            Event::ClearNotice,
            Event::SoundAfterDictation(pasted_end()),
            Event::Raise(
                notice(NoticeCode::PostProcessEffortRefused).with_detail("model".to_string())
            ),
            Event::Complete(TranscriptionOutcome::Typed, SAMPLES),
            Event::Finished,
        ]
    );
}

// ---- A DanyWhere server's part in a dictation ----------------------------

/// DanyWhere: what the transcription says a DanyWhere server had to do with
/// the transcript (it wrote it, or why this computer did, and whether it got
/// the audio) is what the dictation's entry keeps at its transcription;
/// without a server set the entry says nothing of one.
#[test]
fn a_dictations_entry_keeps_what_a_server_had_to_do_with_its_transcription() {
    use danywhere_core::history_versions::{ServerPart, StepServer};
    let name = || Some("trooper-frankfurt".to_string());
    for server in [
        None,
        Some(StepServer::ran(name())),
        Some(StepServer::here(name(), ServerPart::Failed, true)),
        Some(StepServer::here(name(), ServerPart::NotOffered, false)),
    ] {
        let ports = FakePorts::new(Script {
            transcription: Ok("hello".to_string()),
            server: server.clone(),
            ..Access::With.script(Script::default())
        });
        finish(&ports, snapshot_with(get_default_settings()));

        let entries = ports.entries();
        assert_eq!(entries.len(), 1, "{server:?}");
        assert_eq!(entries[0].transcription_text, "hello", "{server:?}");
        assert_eq!(entries[0].versions[0].steps[0].server, server, "{server:?}");
    }
}

// ---- The word list check -----------------------------------------------

/// What a model without vocabulary heard: "DanyWhere" as "Deniware",
/// and the right word "Bild", which sounds like "Build".
const HEARD: &str = "Deniware zeigt das Bild.";

/// [`post_process_settings`] at `base_url` with "DanyWhere" and "Build"
/// in the global word list and the word list check as `check` says.
fn word_list_settings(base_url: &str, check: bool) -> AppSettings {
    let mut settings = post_process_settings(base_url);
    settings.custom_words = vec!["DanyWhere".to_string(), "Build".to_string()];
    settings.word_list_llm_check = check;
    settings
}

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

/// Whether `events` hold a word list check.
fn checked(events: &[Event]) -> bool {
    events
        .iter()
        .any(|event| matches!(event, Event::CheckWordList(_)))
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
fn a_failed_check_keeps_the_text_as_heard_and_still_pastes() {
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
    // Delivered without a notice, as heard.
    assert_eq!(
        after(&events, &Event::SpawnPaste),
        [
            vec![Event::RedoLookedAt(1), paste(HEARD, &values, &append_text)],
            typed_end(Access::With),
        ]
        .concat()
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

// ---- Context -----------------------------------------------------------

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
    assert_eq!(
        after(&events, &Event::HistoryAdded(2))[..2],
        [
            Event::Remember {
                entry_id: 2,
                profile_id: DEFAULT_PROFILE_ID.to_string(),
                end_id: POST_PROCESS_ID.to_string(),
            },
            Event::HistoryUpdated(2),
        ]
    );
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

// ---- Cancelled, empty, silent, failed ----------------------------------

#[test]
fn a_cancel_ends_the_dictation_at_every_check_without_a_result() {
    let transcribed = Event::Transcribe {
        samples: SAMPLES,
        load_end_model: false,
    };
    let post_processed = Event::PostProcess {
        post_process: false,
        with_window: false,
    };
    let mut saved = vec![transcribed.clone(), post_processed.clone()];
    saved.extend(saved_first(PLAIN));
    saved.push(Event::Hook("hello".to_string()));
    let gone = [Event::Overlay(Overlay::Hide), Event::Finished];
    let cases = [
        (CancelAt::Recording, vec![Event::CancelStream], 0),
        (CancelAt::Transcribing, vec![transcribed.clone()], 0),
        (
            CancelAt::PostProcessing,
            vec![transcribed.clone(), post_processed.clone()],
            0,
        ),
        // Cancelled before it was saved.
        (
            CancelAt::AfterPostProcessing,
            vec![transcribed.clone(), post_processed.clone()],
            0,
        ),
        (CancelAt::Hook, saved.clone(), 1),
        (
            CancelAt::PasteThread,
            [saved.clone(), vec![Event::SpawnPaste]].concat(),
            1,
        ),
    ];
    for (at, before, entries) in cases {
        let ports = FakePorts::new(Script {
            cancel_at: Some(at),
            ..Script::default()
        });
        finish(&ports, snapshot_with(get_default_settings()));
        let events = ports.take_events();
        assert_eq!(
            after(&events, &Event::StopRecording),
            [before, gone.to_vec()].concat(),
            "cancelled at {at:?}"
        );
        assert_eq!(ports.entries().len(), entries, "cancelled at {at:?}");
        // DanyWhere (review of 2026-12-05, finding 12): a cancelled
        // dictation keeps a recording only where a History entry names it.
        let named: Vec<String> = ports
            .entries()
            .into_iter()
            .map(|entry| entry.file_name)
            .collect();
        assert_eq!(ports.recordings(), named, "cancelled at {at:?}");
    }
}

/// DanyWhere (review of 2026-12-05, findings 12 and 24): a recording that
/// read back otherwise leaves its History entry without it, and its file
/// goes (`History::recording_not_saved`); cancelled after that, while the
/// hook runs or when the paste thread starts, the entry stays without a
/// recording, and nothing of the file stays.
#[test]
fn a_cancel_after_a_recording_that_failed_its_check_keeps_no_recording() {
    for at in [CancelAt::Hook, CancelAt::PasteThread] {
        let ports = FakePorts::new(Script {
            cancel_at: Some(at),
            recording_check_fails: true,
            ..Script::default()
        });
        finish(&ports, snapshot_with(get_default_settings()));
        let entries = ports.entries();
        assert_eq!(entries.len(), 1, "cancelled at {at:?}");
        assert!(entries[0].recording_removed, "cancelled at {at:?}");
        assert_eq!(
            ports.recordings(),
            Vec::<String>::new(),
            "cancelled at {at:?}"
        );
    }
}

#[test]
fn an_empty_recording_types_nothing_and_keeps_nothing() {
    for recording in [
        None,
        Some(Recording {
            ..Recording::default()
        }),
    ] {
        let ports = FakePorts::new(Script {
            recording: recording.clone(),
            ..Script::default()
        });
        finish(&ports, snapshot_with(get_default_settings()));
        assert_eq!(
            after(&ports.take_events(), &Event::StopRecording),
            vec![
                Event::CancelStream,
                Event::Overlay(Overlay::Hide),
                Event::Complete(TranscriptionOutcome::Empty, 0),
                Event::Finished,
            ],
            "{recording:?}"
        );
        assert!(ports.entries().is_empty());
    }
}

#[test]
fn a_silent_microphone_says_so_instead_of_typing_nothing() {
    // Zeros only: the model hears nothing.
    let ports = FakePorts::new(Script {
        recording: Some(Recording {
            samples: vec![0.0; SAMPLES],
            input_silent: true,
            speech: false,
            timeline: Default::default(),
        }),
        transcription: Ok(String::new()),
        ..Script::default()
    });
    finish(&ports, snapshot_with(get_default_settings()));
    assert_eq!(
        after(&ports.take_events(), &Event::Hook(String::new())),
        vec![
            Event::Raise(notice(NoticeCode::MicrophoneSilent)),
            Event::Complete(TranscriptionOutcome::Silent, SAMPLES),
            Event::Finished,
        ]
    );

    // A muted microphone that took nothing at all.
    let ports = FakePorts::new(Script {
        recording: Some(Recording {
            input_silent: true,
            ..Recording::default()
        }),
        ..Script::default()
    });
    finish(&ports, snapshot_with(get_default_settings()));
    assert_eq!(
        after(&ports.take_events(), &Event::StopRecording),
        vec![
            Event::CancelStream,
            Event::Raise(notice(NoticeCode::MicrophoneSilent)),
            Event::Complete(TranscriptionOutcome::Silent, 0),
            Event::Finished,
        ]
    );
}

#[test]
fn a_failed_transcription_says_so_and_keeps_an_empty_entry_to_retry() {
    let ports = FakePorts::new(Script {
        transcription: Err("the model crashed".to_string()),
        ..Script::default()
    });
    finish(&ports, snapshot_with(get_default_settings()));
    assert_eq!(
        after(&ports.take_events(), &Event::StopRecording),
        vec![
            Event::Transcribe {
                samples: SAMPLES,
                load_end_model: false,
            },
            Event::HistoryAdded(1),
            Event::Raise(
                notice(NoticeCode::TranscriptionFailed)
                    .with_detail("the model crashed".to_string())
            ),
            Event::Complete(TranscriptionOutcome::Failed, SAMPLES),
            Event::Finished,
        ]
    );
    let entries = ports.entries();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].transcription_text, "");
}

#[test]
fn a_failed_transcription_keeps_that_the_server_got_its_recording() {
    use danywhere_core::failed_request::FailedRequest;
    use danywhere_core::history_versions::{ServerPart, StepServer};
    // The server got the recording and failed it, and this computer failed
    // it too: the entry says the recording went to the server, and that
    // its post-processing, asked for, sent nothing, since it never began.
    let got_it = StepServer::here(Some("Büro".to_string()), ServerPart::Failed, true);
    let ports = FakePorts::new(Script {
        transcription: Err("the model crashed".to_string()),
        server: Some(got_it.clone()),
        ..Script::default()
    });
    let mut snapshot = snapshot_with(get_default_settings());
    snapshot.post_process = true;
    finish(&ports, snapshot);
    let events = ports.take_events();
    // The notice is the one the error gives, as without a server.
    assert!(
        events.contains(&Event::Raise(
            notice(NoticeCode::TranscriptionFailed).with_detail("the model crashed".to_string())
        )),
        "{events:?}"
    );
    let entries = ports.entries();
    assert_eq!(entries.len(), 1);
    let servers: Vec<_> = entries[0]
        .versions
        .iter()
        .flat_map(|version| version.steps.iter())
        .filter_map(|step| step.server.clone())
        .collect();
    assert_eq!(servers, vec![got_it]);
    let requests = entries[0]
        .dictation
        .as_ref()
        .map(|record| record.failed_requests.clone())
        .unwrap_or_default();
    assert_eq!(requests.len(), 1, "{requests:?}");
    assert!(!requests[0].left_this_computer());
    assert_eq!(
        FailedRequest {
            at: 0,
            ..requests[0].clone()
        },
        FailedRequest::new(0)
    );
}

// ---- Where the text goes -----------------------------------------------

#[test]
fn a_waiting_service_call_inserts_the_text_and_closes_the_overlay() {
    // Only where the service exists.
    for access in [Access::With, Access::WithoutForService] {
        let snapshot = snapshot_with(access.settings(with_end(
            get_default_settings(),
            PLAIN,
            " (sent)",
            false,
        )));
        let values = snapshot.values.clone();
        let ports = FakePorts::new(access.script(Script {
            call_waiting: true,
            service_takes: true,
            ..Script::default()
        }));
        finish(&ports, snapshot);
        let pasted = match access {
            // Pasted, and inserted by the call too.
            Access::With => vec![paste("hello", &values, " (sent)")],
            // Not pasted: only the call inserts it.
            _ => Vec::new(),
        };
        assert_eq!(
            after(&ports.take_events(), &Event::SpawnPaste),
            [
                // It goes into the application in front: redone for it
                // if needed.
                vec![Event::RedoLookedAt(1)],
                pasted,
                vec![
                    Event::ClearNotice,
                    Event::ServiceInserted("hello (sent)".to_string()),
                    Event::SoundAfterDictation(DictationEnd {
                        inserted_by_service: true,
                        ..pasted_end()
                    }),
                    Event::Overlay(Overlay::Hide),
                    Event::Complete(TranscriptionOutcome::Typed, SAMPLES),
                    Event::Finished,
                ],
            ]
            .concat(),
            "{access:?}"
        );
    }
}

#[test]
fn copy_last_transcript_during_the_dictation_puts_it_on_the_clipboard_instead() {
    // The same in every state: the request decides before the state does.
    for access in ACCESS {
        let snapshot = snapshot_with(access.settings(with_end(
            get_default_settings(),
            PLAIN,
            " (sent)",
            false,
        )));
        let ports = FakePorts::new(access.script(Script {
            copy_requested: true,
            clipboard_reason: Some(ClipboardReason::CopyLast),
            ..Script::default()
        }));
        finish(&ports, snapshot);
        // Neither redone for the app in front nor pasted.
        assert_eq!(
            after(&ports.take_events(), &Event::SpawnPaste),
            vec![
                Event::ClearNotice,
                Event::PutOnClipboard("hello (sent)".to_string()),
                Event::SoundAfterDictation(DictationEnd {
                    put_on_clipboard: true,
                    ..pasted_end()
                }),
                Event::Overlay(Overlay::OnClipboard(ClipboardReason::CopyLast)),
                Event::Complete(TranscriptionOutcome::Typed, SAMPLES),
                Event::Finished,
            ],
            "{access:?}"
        );
    }
}

#[test]
fn an_append_texts_key_press_goes_with_the_paste_and_nowhere_else() {
    // A space, then Enter once the text is in.
    let append_text = r"\s{Enter}";
    for access in ACCESS {
        let snapshot = snapshot_with(access.settings(with_end(
            get_default_settings(),
            PLAIN,
            append_text,
            false,
        )));
        let values = snapshot.values.clone();
        let ports = FakePorts::new(access.script(Script::default()));
        finish(&ports, snapshot);
        let delivered = match access {
            // The paste gets the whole value and presses Enter after
            // the text (`clipboard::paste_as_configured`).
            Access::With => vec![Event::RedoLookedAt(1), paste("hello", &values, append_text)],
            // Nothing to press it in: the text waits with its space.
            Access::WithoutForService => Vec::new(),
            Access::WithoutOnClipboard => vec![Event::LeftOnClipboard("hello ".to_string())],
        };
        assert_eq!(
            after(&ports.take_events(), &Event::SpawnPaste),
            [delivered, typed_end(access)].concat(),
            "{access:?}"
        );
    }
}

#[test]
fn a_delivery_that_is_blocked_or_fails_says_so() {
    for access in ACCESS {
        for (pasted, code) in [
            (Ok(PasteOutcome::Blocked), NoticeCode::PasteBlockedElevated),
            (Err("no keyboard".to_string()), NoticeCode::PasteFailed),
        ] {
            let snapshot = snapshot_with(access.settings(get_default_settings()));
            let values = snapshot.values.clone();
            let append_text = snapshot.end.append_text.clone();
            let ports = FakePorts::new(access.script(Script {
                paste: pasted,
                clipboard: Err("the clipboard is locked".to_string()),
                // Not even a waiting service call gets a failed text.
                call_waiting: true,
                service_takes: true,
                ..Script::default()
            }));
            finish(&ports, snapshot);
            let expected = match access {
                // The paste fails as scripted.
                Access::With => [
                    vec![
                        Event::RedoLookedAt(1),
                        paste("hello", &values, &append_text),
                    ],
                    failed_end(code),
                ]
                .concat(),
                // Nothing is pasted or copied, so nothing fails: the
                // call inserts it.
                Access::WithoutForService => vec![
                    Event::RedoLookedAt(1),
                    Event::ClearNotice,
                    Event::ServiceInserted(danywhere_core::append_text::text_to_paste(
                        "hello".to_string(),
                        &append_text,
                    )),
                    Event::SoundAfterDictation(DictationEnd {
                        inserted_by_service: true,
                        ..pasted_end()
                    }),
                    Event::Overlay(Overlay::Hide),
                    Event::Complete(TranscriptionOutcome::Typed, SAMPLES),
                    Event::Finished,
                ],
                // Only the clipboard can fail, and says so as a paste
                // that failed.
                Access::WithoutOnClipboard => [
                    access.delivered("hello", &values, &append_text),
                    failed_end(NoticeCode::PasteFailed),
                ]
                .concat(),
            };
            assert_eq!(
                after(&ports.take_events(), &Event::SpawnPaste),
                expected,
                "{access:?}, a paste would give {code:?}"
            );
        }
    }
}

// ---- Without Accessibility ---------------------------------------------

/// How long the overlay says where a waiting text is, by default.
const NOTICE_TIME: Duration = Duration::from_millis(2500);

/// What the user notices of the end of a dictation from the paste thread
/// on: the notices, the overlay and the outcome.
fn noticed(events: &[Event]) -> Vec<Event> {
    after(events, &Event::SpawnPaste)
        .into_iter()
        .filter(|event| {
            matches!(
                event,
                Event::Raise(_)
                    | Event::RaiseWithoutOverlay(_)
                    | Event::Overlay(_)
                    | Event::Complete(..)
            )
        })
        .collect()
}

/// Where a text waits without Accessibility: for the "Insert Last
/// Dictation" service, or on the clipboard where there is none.
fn waits_without_accessibility(service_available: bool) -> DictationNotice {
    if service_available {
        DictationNotice::ReadyToInsert
    } else {
        DictationNotice::OnClipboard
    }
}

// Onboarding's "Continue without Accessibility" sets the paste method
// to "None", and only that kept a dictation from pasting. Since profiles
// the paste method is a profile value, and a profile can set ⌘V again.
#[test]
fn without_accessibility_a_paste_method_that_sends_keys_does_not_fail_the_dictation() {
    let mut differ = Vec::new();
    let mut cases = 0;
    for service_available in [true, false] {
        // As with "None": typed, and the overlay says where it waits.
        let expected = vec![
            Event::Overlay(Overlay::AfterDictation(Some((
                waits_without_accessibility(service_available),
                NOTICE_TIME,
            )))),
            Event::Complete(TranscriptionOutcome::Typed, SAMPLES),
        ];
        for paste_method in [
            PasteMethod::None,
            PasteMethod::CtrlV,
            PasteMethod::Direct,
            PasteMethod::CtrlShiftV,
            PasteMethod::ShiftInsert,
        ] {
            cases += 1;
            let mut settings = settings_without_accessibility();
            settings.paste_method = paste_method;
            let ports = FakePorts::new(Script {
                input_simulation: false,
                service_available,
                ..Script::default()
            });
            finish(&ports, snapshot_with(settings));
            let got = noticed(&ports.take_events());
            if got != expected {
                differ.push(format!(
                    "{paste_method:?}, service {service_available}: {got:?}"
                ));
            }
        }
    }
    assert!(
        differ.is_empty(),
        "{} of {cases} cases end otherwise:\n{}",
        differ.len(),
        differ.join("\n")
    );
}

#[test]
fn without_accessibility_the_text_waits_where_pasting_off_leaves_it() {
    for service_available in [true, false] {
        let left = if service_available {
            // The service inserts it; the clipboard stays as it was.
            Vec::new()
        } else {
            // With its "Append" text, as the service would insert it.
            vec![Event::LeftOnClipboard("hello (sent)".to_string())]
        };
        let expected = [
            left,
            vec![
                Event::ClearNotice,
                Event::SoundAfterDictation(pasted_end()),
                Event::Overlay(Overlay::AfterDictation(Some((
                    waits_without_accessibility(service_available),
                    NOTICE_TIME,
                )))),
                Event::Complete(TranscriptionOutcome::Typed, SAMPLES),
                Event::Finished,
            ],
        ]
        .concat();
        for paste_method in [PasteMethod::None, PasteMethod::CtrlV] {
            let mut settings = with_end(settings_without_accessibility(), PLAIN, " (sent)", false);
            settings.paste_method = paste_method;
            let ports = FakePorts::new(Script {
                input_simulation: false,
                service_available,
                ..Script::default()
            });
            finish(&ports, snapshot_with(settings));
            // Neither redone for the app in front nor pasted.
            assert_eq!(
                after(&ports.take_events(), &Event::SpawnPaste),
                expected,
                "{paste_method:?}, service {service_available}"
            );
        }
    }
}

#[test]
fn a_newer_session_keeps_the_overlay_and_the_tray() {
    // With a notice: it goes to the tray and footer only.
    let settings = post_process_settings(&no_server());
    let snapshot = snapshot_of(settings, None, post_processing());
    let values = snapshot.values.clone();
    let append_text = snapshot.end.append_text.clone();
    let ports = FakePorts::new(Script {
        owns_ui: false,
        ..Script::default()
    });
    finish(&ports, snapshot);
    let newer = DictationEnd {
        owns_ui: false,
        ..pasted_end()
    };
    assert_eq!(
        after(&ports.take_events(), &Event::SpawnPaste),
        vec![
            Event::RedoLookedAt(1),
            paste("hello", &values, &append_text),
            Event::SoundAfterDictation(newer),
            Event::RaiseWithoutOverlay(post_process_failed("unreachable")),
            Event::Complete(TranscriptionOutcome::Typed, SAMPLES),
            Event::Finished,
        ]
    );

    // Without one: nothing on screen changes.
    let ports = FakePorts::new(Script {
        owns_ui: false,
        ..Script::default()
    });
    finish(&ports, snapshot_with(get_default_settings()));
    let events = ports.take_events();
    assert_eq!(
        after(&events, &Event::SpawnPaste)[2..],
        [
            Event::SoundAfterDictation(newer),
            Event::Complete(TranscriptionOutcome::Typed, SAMPLES),
            Event::Finished,
        ]
    );
}

#[test]
fn the_users_hook_changes_only_what_is_pasted() {
    let snapshot = snapshot_with(get_default_settings());
    let values = snapshot.values.clone();
    let append_text = snapshot.end.append_text.clone();
    let ports = FakePorts::new(Script {
        hook: Some(|text| text.to_uppercase()),
        ..Script::default()
    });
    finish(&ports, snapshot);
    assert!(ports
        .take_events()
        .contains(&paste("HELLO", &values, &append_text)));
    assert_eq!(ports.entries()[0].transcription_text, "hello");

    // A hook that leaves nothing: nothing is typed.
    let ports = FakePorts::new(Script {
        hook: Some(|_| String::new()),
        ..Script::default()
    });
    finish(&ports, snapshot_with(get_default_settings()));
    assert_eq!(
        after(&ports.take_events(), &Event::Hook("hello".to_string())),
        vec![
            Event::Overlay(Overlay::Hide),
            Event::Complete(TranscriptionOutcome::Empty, SAMPLES),
            Event::Finished,
        ]
    );
    assert_eq!(ports.entries()[0].transcription_text, "hello");
}

/// The redo for the application in front, whose profile has the
/// dictation profile's `values` but pastes with ⌃⇧V, and whose end
/// appends " (other)".
fn redo_into_other(
    values: &ProfileValues,
    text: Option<&str>,
    post_process_failure: Option<PostProcessFailure>,
) -> ForInsert {
    let mut other = values.clone();
    other.paste_method = PasteMethod::CtrlShiftV;
    ForInsert {
        text: text.map(str::to_string),
        values: other,
        end: EndKey {
            id: "send".to_string(),
            append_text: " (other)".to_string(),
            ..EndKey::default()
        },
        post_process_failure,
    }
}

#[test]
fn the_application_in_front_with_another_profile_gets_its_redo_and_append_text() {
    // Redone there: its text, through the hook, with its values and
    // append text. Without Accessibility the text goes into the
    // application in front only for a service call waiting there, and
    // never where there is no service.
    for access in ACCESS {
        let snapshot = snapshot_with(access.settings(get_default_settings()));
        let values = snapshot.values.clone();
        let append_text = snapshot.end.append_text.clone();
        let insert = redo_into_other(&values, Some("redone"), None);
        let other = insert.values.clone();
        let for_service = access == Access::WithoutForService;
        let ports = FakePorts::new(access.script(Script {
            redo: Some(insert),
            redo_shows: vec![Working::PostProcessing],
            call_waiting: for_service,
            service_takes: for_service,
            ..Script::default()
        }));
        finish(&ports, snapshot);
        let redone = vec![
            Event::RedoLookedAt(1),
            Event::Overlay(Overlay::Working {
                working: Working::PostProcessing,
                streaming: false,
            }),
            Event::Hook("redone".to_string()),
        ];
        let expected = match access {
            Access::With => [
                redone,
                vec![paste("redone", &other, " (other)")],
                typed_end(access),
            ]
            .concat(),
            // Not pasted: the call inserts the redone text.
            Access::WithoutForService => [
                redone,
                vec![
                    Event::ClearNotice,
                    Event::ServiceInserted("redone (other)".to_string()),
                    Event::SoundAfterDictation(DictationEnd {
                        inserted_by_service: true,
                        ..pasted_end()
                    }),
                    Event::Overlay(Overlay::Hide),
                    Event::Complete(TranscriptionOutcome::Typed, SAMPLES),
                    Event::Finished,
                ],
            ]
            .concat(),
            // Never into the application in front: the text as it was,
            // with its own profile's append text.
            Access::WithoutOnClipboard => [
                access.delivered("hello", &values, &append_text),
                typed_end(access),
            ]
            .concat(),
        };
        assert_eq!(
            after(&ports.take_events(), &Event::SpawnPaste),
            expected,
            "{access:?}"
        );
    }

    // With Accessibility, where the text goes there anyway:
    let snapshot = snapshot_with(get_default_settings());
    let redo = |text: Option<&str>, post_process_failure: Option<PostProcessFailure>| {
        redo_into_other(&snapshot.values, text, post_process_failure)
    };
    let other = redo(None, None).values;

    // Nothing to redo: the text as it is, with that profile's values
    // and append text.
    let ports = FakePorts::new(Script {
        redo: Some(redo(None, None)),
        ..Script::default()
    });
    finish(&ports, snapshot.clone());
    assert!(ports
        .take_events()
        .contains(&paste("hello", &other, " (other)")));

    // Its post-processing failed: the notice says so, and why.
    let failure = PostProcessFailure::new(
        &post_process_settings(&no_server()),
        FailureReason::ModelNotFound,
    );
    let ports = FakePorts::new(Script {
        redo: Some(redo(Some("hello"), Some(failure))),
        ..Script::default()
    });
    finish(&ports, snapshot.clone());
    assert!(ports
        .take_events()
        .contains(&Event::Raise(post_process_failed("model-not-found"))));

    // That profile doesn't paste but copies: the text goes as it says,
    // and the overlay says where it waits.
    let mut copying = other.clone();
    copying.paste_method = PasteMethod::None;
    copying.clipboard_handling = ClipboardHandling::CopyToClipboard;
    let ports = FakePorts::new(Script {
        redo: Some(ForInsert {
            values: copying,
            ..redo(None, None)
        }),
        ..Script::default()
    });
    finish(&ports, snapshot.clone());
    let events = ports.take_events();
    assert!(events.contains(&Event::LeftOnClipboard("hello (other)".to_string())));
    assert!(!events
        .iter()
        .any(|event| matches!(event, Event::Paste { .. })));
    assert_eq!(
        noticed(&events),
        vec![
            Event::Overlay(Overlay::AfterDictation(Some((
                DictationNotice::OnClipboard,
                NOTICE_TIME
            )))),
            Event::Complete(TranscriptionOutcome::Typed, SAMPLES),
        ]
    );
}

#[test]
fn the_dictations_own_profile_decides_how_it_is_pasted_not_the_one_in_use() {
    // The profile in use pastes with ⌘V, copies nothing and appends
    // nothing; the dictation's own "mail" doesn't paste, copies and
    // appends " (mail)".
    // Set, not taken from the defaults: Linux pastes with ⇧Insert.
    let mut stored = get_default_settings();
    stored.paste_method = PasteMethod::CtrlV;
    stored.clipboard_handling = ClipboardHandling::DontModify;
    ensure_profiles(&mut stored);
    let mut mail = ProfileValues::from_settings(&stored);
    mail.paste_method = PasteMethod::None;
    mail.clipboard_handling = ClipboardHandling::CopyToClipboard;
    mail.end_keys
        .iter_mut()
        .find(|end| end.id == PLAIN)
        .expect("plain end")
        .append_text = " (mail)".to_string();
    let snapshot = snapshot_of(
        stored,
        Some(("mail".to_string(), mail.clone())),
        EndChoice::Start(FACTORY_START_ID.to_string()),
    );
    let ports = FakePorts::new(Script::default());
    finish(&ports, snapshot);

    let events = ports.take_events();
    assert!(events.contains(&Event::Remember {
        entry_id: 1,
        profile_id: "mail".to_string(),
        end_id: PLAIN.to_string(),
    }));
    // Not pasted into the application in front, so not redone for it:
    // on the clipboard with mail's append text, and the overlay says so.
    assert_eq!(
        after(&events, &Event::SpawnPaste),
        vec![
            Event::LeftOnClipboard("hello (mail)".to_string()),
            Event::ClearNotice,
            Event::SoundAfterDictation(pasted_end()),
            Event::Overlay(Overlay::AfterDictation(Some((
                DictationNotice::OnClipboard,
                NOTICE_TIME
            )))),
            Event::Complete(TranscriptionOutcome::Typed, SAMPLES),
            Event::Finished,
        ]
    );
}

#[test]
fn a_paste_thread_that_cannot_start_ends_the_dictation_as_failed() {
    let ports = FakePorts::new(Script {
        spawn_fails: true,
        ..Script::default()
    });
    finish(&ports, snapshot_with(get_default_settings()));
    assert_eq!(
        after(&ports.take_events(), &Event::SpawnPaste),
        vec![
            Event::Overlay(Overlay::Hide),
            Event::Complete(TranscriptionOutcome::Failed, SAMPLES),
            Event::Finished,
        ]
    );
}

#[test]
fn the_live_overlay_and_the_end_profiles_model_follow_the_snapshot() {
    // Set, not taken from the defaults: Linux hides the overlay.
    let mut stored = post_process_settings(&no_server());
    stored.overlay_style = danywhere_core::settings::OverlayStyle::Live;
    ensure_profiles(&mut stored);
    let snapshot = build(SnapshotInputs {
        recording_began_ms: 0,
        stored: &stored,
        own_profile: None,
        end: &post_processing(),
        binding_id: START,
        transcribed_with_end_values: true,
        streaming: true,
        session: 1,
        cancel_generation: 0,
        collected: &danywhere_core::context_collection::NoCollection,
    });
    assert!(snapshot.use_streaming_overlay);
    let ports = FakePorts::new(Script::default());
    finish(&ports, snapshot);
    let events = ports.take_events();
    assert_eq!(
        events[0],
        Event::Overlay(Overlay::Working {
            working: Working::Transcribing,
            streaming: true,
        })
    );
    // DanyWhere: the live text is complete once transcribed
    // (`live_text_end`), before post-processing begins.
    assert_eq!(
        after(&events, &Event::StopRecording)[..3],
        [
            Event::Transcribe {
                samples: SAMPLES,
                load_end_model: true,
            },
            Event::Overlay(Overlay::TextComplete),
            Event::Overlay(Overlay::Working {
                working: Working::PostProcessing,
                streaming: true,
            }),
        ]
    );
}

// ---- From the key press ------------------------------------------------
//
// The real coordinator thread, its debounce and states included, with an
// executor that ends a recording as `actions::stop_transcription` does
// once the profile is settled: snapshot, `stopped`, `finish_dictation`
// on the async runtime.

use danywhere_core::transcription_coordinator::{
    EffectRunner, RecordingPhase, TranscriptionCoordinator,
};

/// Ends each recording through the flow with `ports`, `settings` as
/// stored.
struct FlowRunner {
    ports: FakePorts,
    settings: AppSettings,
    /// The running recording's hold on DanyWhere's input source, as the
    /// app keeps it (`delivery::RecordingHold::keep`).
    hold: Option<danywhere_core::delivery::InputSourceHold>,
}

impl EffectRunner for FlowRunner {
    /// Selects the input source as `dictation_start` does once the
    /// recording runs, and keeps the hold.
    fn start(&mut self, _binding_id: &str, _hotkey: &str) -> bool {
        self.hold = danywhere_core::delivery::begin_input_source(
            &self.settings,
            &self.ports.input_method(),
        );
        true
    }

    fn stop(&mut self, binding_id: &str, _hotkey: &str, end: &EndChoice) {
        let snapshot = build(SnapshotInputs {
            recording_began_ms: 0,
            stored: &self.settings,
            own_profile: None,
            end,
            binding_id,
            transcribed_with_end_values: false,
            streaming: false,
            session: 1,
            cancel_generation: 0,
            collected: &danywhere_core::context_collection::NoCollection,
        });
        stopped(&snapshot, &self.ports);
        danywhere_core::runtime::spawn(finish_dictation(
            Dictation {
                snapshot,
                binding_id: binding_id.to_string(),
                stop_time: Instant::now(),
                // As `actions::stop_transcription` takes it.
                input_source: self.hold.take(),
                instruction: None,
            },
            self.ports.clone(),
        ));
    }

    fn phase(&mut self, _phase: RecordingPhase) {}

    fn phase_changed(
        &mut self,
        _from: danywhere_core::transcription_coordinator::DictationPhase,
        _to: danywhere_core::transcription_coordinator::DictationPhase,
    ) {
    }

    /// The cancel's clean-up of the app's recorder, which these tests
    /// leave out; the coordinator still ends what the recording held
    /// (`recording_cancelled`).
    fn cancel(&mut self, _cancelling: &danywhere_core::transcription_coordinator::Cancelling) {}

    fn discard(&mut self, _binding_id: &str) {}

    /// The combination's roles, as a start shortcut alone: these tests
    /// press it as a toggle.
    fn roles(&mut self, binding_id: &str) -> danywhere_core::start_keys::Roles {
        let values = ProfileValues::from_settings(&self.settings);
        let taken = danywhere_core::instruction_keys::taken(&self.settings);
        danywhere_core::start_keys::Roles {
            hold: None,
            ..danywhere_core::start_keys::roles_of(&values, binding_id, taken)
        }
    }

    /// Drops the recording's own hold, as the app does.
    fn recording_cancelled(&mut self) {
        drop(self.hold.take());
    }
}

/// The coordinator thread ending recordings through the flow.
fn coordinator_with(ports: &FakePorts, settings: AppSettings) -> TranscriptionCoordinator {
    let mut settings = settings;
    ensure_profiles(&mut settings);
    TranscriptionCoordinator::with_runner(FlowRunner {
        ports: ports.clone(),
        settings,
        hold: None,
    })
}

fn toggle_press(coordinator: &TranscriptionCoordinator) {
    coordinator.send_input(
        START,
        "ctrl+space",
        true,
        Duration::ZERO,
        std::time::Instant::now(),
    );
}

#[test]
fn two_presses_of_the_shortcut_dictate_and_deliver() {
    for access in ACCESS {
        let ports = FakePorts::new(access.script(Script::default()));
        let settings = access.settings(with_end(get_default_settings(), PLAIN, " (sent)", false));
        let coordinator = coordinator_with(&ports, settings);
        toggle_press(&coordinator);
        // Longer than the coordinator's debounce, so the second press counts.
        std::thread::sleep(Duration::from_millis(60));
        toggle_press(&coordinator);
        ports.expect_finished(Duration::from_secs(10), &format!("{access:?}"));

        let events = ports.take_events();
        assert_eq!(events[..4], stop_events(false)[..], "{access:?}");
        assert!(events.contains(&Event::Remember {
            entry_id: 1,
            profile_id: DEFAULT_PROFILE_ID.to_string(),
            end_id: PLAIN.to_string(),
        }));
        // Pasted only with Accessibility; on the clipboard only where
        // there is no service to wait for.
        assert_eq!(
            events.iter().any(|event| matches!(
                event,
                Event::Paste { text, append_text, .. } if text == "hello" && append_text == " (sent)"
            )),
            access == Access::With,
            "{access:?}"
        );
        assert_eq!(
            events.contains(&Event::LeftOnClipboard("hello (sent)".to_string())),
            access == Access::WithoutOnClipboard,
            "{access:?}"
        );
        assert_eq!(
            events[events.len() - 3..],
            [
                Event::Overlay(access.after_dictation()),
                Event::Complete(TranscriptionOutcome::Typed, SAMPLES),
                Event::Finished,
            ],
            "{access:?}"
        );
    }
}

#[test]
fn a_dictation_that_does_not_finish_in_time_says_how_far_it_came() {
    // A test that waits in vain names what happened by then and what the
    // provider's servers saw, so a failure on a busy machine says where
    // the time went. Here the provider takes the request and never
    // answers, so the dictation waits for its time limit.
    let silent = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let mut settings = post_process_settings(&format!("http://{}", silent.local_addr().unwrap()));
    settings.post_process_timeout_secs = danywhere_core::llm_timeouts::MIN_SECS;
    settings
        .end_keys
        .iter_mut()
        .find(|end| end.id == POST_PROCESS_ID)
        .expect("a default end shortcut")
        .post_processes = true;
    let ports = FakePorts::new(Script::default());
    let coordinator = coordinator_with(&ports, settings);
    toggle_press(&coordinator);
    coordinator.finish_with_end_key(POST_PROCESS_ID);
    let failure = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        ports.expect_finished(Duration::from_millis(500), "the test's own words");
    }))
    .expect_err("no dictation finished");
    let message = failure
        .downcast_ref::<String>()
        .cloned()
        .unwrap_or_default();
    assert!(
        message.starts_with("the test's own words: no dictation finished within"),
        "{message}"
    );
    assert!(message.contains("StopRecording"), "{message}");
    assert!(message.contains("told the coordinator:"), "{message}");
    assert!(
        message.contains("provider's servers:\nno provider's server started on this thread"),
        "{message}"
    );
    // Let go of the dictation.
    drop(silent);
    ports.expect_finished(Duration::from_secs(10), "after the provider went");
}

#[test]
fn an_end_shortcuts_prompt_goes_to_the_post_processing_as_its_instruction() {
    // Stage 1 of the workflows (user, 2026-12-11, 271 a and 272 a): ⌃E ends
    // and post-processes with "Auf Englisch" of the library, in a spoken
    // instruction's place, beside the profile's prompts.
    let (url, requests) = llm_server(vec![("200 OK", POLISHED)]);
    let ports = FakePorts::new(Script::default());
    let mut settings = post_process_settings(&url);
    settings
        .post_process_prompts
        .push(danywhere_core::settings::LLMPrompt {
            id: "prompt_1797000000001".to_string(),
            name: "Auf Englisch".to_string(),
            prompt: "Translate into English.".to_string(),
        });
    let end = settings
        .end_keys
        .iter_mut()
        .find(|end| end.id == POST_PROCESS_ID)
        .expect("a default end shortcut");
    end.post_processes = true;
    end.prompt_id = "prompt_1797000000001".to_string();
    let coordinator = coordinator_with(&ports, settings);
    toggle_press(&coordinator);
    coordinator.finish_with_end_key(POST_PROCESS_ID);
    ports.expect_finished(Duration::from_secs(10), "");

    let events = ports.take_events();
    assert!(
        events.contains(&Event::SpokenInstruction(
            "Translate into English.".to_string()
        )),
        "{events:?}"
    );
    let request = requests
        .recv_timeout(Duration::from_secs(5))
        .unwrap()
        .to_string();
    assert!(request.contains("Translate into English."), "{request}");
    assert!(request.contains("hello"), "{request}");
    // History keeps what was spoken: nothing.
    assert_eq!(
        ports.entries()[0].post_processed_text.as_deref(),
        Some("polished")
    );
}

#[test]
fn a_profile_that_always_post_processes_post_processes_an_end_shortcuts_dictation() {
    let (url, requests) = llm_server(vec![("200 OK", POLISHED)]);
    let ports = FakePorts::new(Script::default());
    let mut settings = with_end(
        post_process_settings(&url),
        POST_PROCESS_ID,
        " (sent)",
        false,
    );
    settings.post_process_mode = danywhere_core::settings::PostProcessMode::Always;
    let coordinator = coordinator_with(&ports, settings);
    toggle_press(&coordinator);
    coordinator.finish_with_end_key(POST_PROCESS_ID);
    ports.expect_finished(Duration::from_secs(10), "");

    let events = ports.take_events();
    assert!(events.contains(&Event::PostProcess {
        post_process: true,
        with_window: false,
    }));
    assert!(events.iter().any(|event| matches!(
        event,
        Event::Paste { text, append_text, .. } if text == "polished" && append_text == " (sent)"
    )));
    assert!(requests
        .recv_timeout(Duration::from_secs(5))
        .unwrap()
        .to_string()
        .contains("hello"));
    assert_eq!(
        ports.entries()[0].post_processed_text.as_deref(),
        Some("polished")
    );
}

#[test]
fn never_post_processing_no_shortcut_post_processes() {
    // Post-processing is set up but the profile never post-processes:
    // neither an end shortcut nor the toggle from outside
    // (`--toggle-post-process`, as after an instruction key) sends the
    // text to the provider.
    let (url, requests) = llm_server(vec![("200 OK", POLISHED), ("200 OK", POLISHED)]);
    let mut settings = with_end(
        with_end(
            post_process_settings(&url),
            POST_PROCESS_ID,
            " (sent)",
            false,
        ),
        danywhere_core::end_keys::PLAIN_ID,
        " (sent)",
        false,
    );
    settings.post_process_mode = danywhere_core::settings::PostProcessMode::Never;
    // `--toggle-post-process` ends as a press of the first start
    // shortcut (`start_keys::remote_toggle`): the end with its
    // combination, which appends the same.
    let (remote_binding, remote_end) =
        danywhere_core::start_keys::remote_toggle(&ProfileValues::from_settings(&settings), true)
            .expect("a start shortcut");
    assert!(remote_end.after_instruction_key());

    let ports = FakePorts::new(Script::default());
    let coordinator = coordinator_with(&ports, settings.clone());
    toggle_press(&coordinator);
    coordinator.finish_with_end_key(POST_PROCESS_ID);
    ports.expect_finished(Duration::from_secs(10), "");
    let by_end_key = ports.take_events();

    let ports = FakePorts::new(Script::default());
    let coordinator = coordinator_with(&ports, settings);
    coordinator.send_external_input(&remote_binding, "--toggle-post-process", remote_end.clone());
    // Longer than the coordinator's debounce, so the second one counts.
    std::thread::sleep(Duration::from_millis(60));
    coordinator.send_external_input(&remote_binding, "--toggle-post-process", remote_end);
    ports.expect_finished(Duration::from_secs(10), "");
    let toggled = ports.take_events();

    for (case, events) in [("end shortcut", by_end_key), ("toggled", toggled)] {
        assert!(
            events.contains(&Event::PostProcess {
                post_process: false,
                with_window: false,
            }),
            "{case}: {events:#?}"
        );
        assert!(
            events.iter().any(|event| matches!(
                event,
                Event::Paste { text, append_text, .. } if text == "hello" && append_text == " (sent)"
            )),
            "{case}: {events:#?}"
        );
        assert!(
            !events.iter().any(|event| matches!(event, Event::Raise(_))),
            "{case}: {events:#?}"
        );
    }
    assert!(
        requests.try_recv().is_err(),
        "a request went to the provider"
    );
}

#[test]
fn a_refused_effort_is_a_warning_unless_post_processing_failed() {
    assert_eq!(pasted_dictation_notice(None, false, None), None);
    assert_eq!(
        pasted_dictation_notice(None, false, Some("claude-sonnet-4-6")),
        Some(
            Notice::new(
                NoticeCode::PostProcessEffortRefused,
                NoticeSource::Dictation
            )
            .with_detail("claude-sonnet-4-6".to_string())
        )
    );
    // DanyWhere: the failure's notice names its reason.
    let failure = PostProcessFailure::new(
        &post_process_settings(&no_server()),
        FailureReason::Unreachable,
    );
    assert_eq!(
        pasted_dictation_notice(Some(&failure), false, Some("claude-sonnet-4-6")),
        Some(post_process_failed("unreachable"))
    );
}

// ---- A DanyWhere server that post-processes (`post_process_place`) -----

/// A server's own model the tests' server offers.
const SERVER_MODEL: &str = "gemma-4-12b";

/// Settings that post-process against `url` from this computer, with a
/// DanyWhere server set whose model [`SERVER_MODEL`] is to post-process.
fn server_model_settings(url: &str) -> AppSettings {
    let mut settings = post_process_settings(url);
    settings.server_address = "wss://server.example:8443".to_string();
    settings.server_post_processing =
        danywhere_core::post_process_place::ServerPostProcessing::Model {
            id: SERVER_MODEL.to_string(),
        };
    settings
}

/// A DanyWhere server with an open session that offers [`SERVER_MODEL`].
fn server_with_a_session() -> danywhere_core::post_process_place::testing::FakeServer {
    let server = danywhere_core::post_process_place::testing::FakeServer::default();
    server.connected(
        "trooper-frankfurt",
        danywhere_core::server_protocol::PostProcessOffer {
            models: vec![danywhere_core::server_protocol::OfferedLlm {
                id: SERVER_MODEL.to_string(),
            }],
            ..Default::default()
        },
    );
    server
}

#[test]
fn a_server_that_did_not_post_process_is_said_after_a_failure_and_before_a_refused_effort() {
    let fell_back = notice(NoticeCode::ServerDidNotPostProcess);
    assert_eq!(
        pasted_dictation_notice(None, true, None),
        Some(fell_back.clone())
    );
    // The dictation went to another provider: that weighs more than the
    // effort that provider refused.
    assert_eq!(
        pasted_dictation_notice(None, true, Some("claude-sonnet-4-6")),
        Some(fell_back)
    );
    // A post-processing that failed all the same says why.
    let failure = PostProcessFailure::new(
        &post_process_settings(&no_server()),
        FailureReason::Unreachable,
    );
    assert_eq!(
        pasted_dictation_notice(Some(&failure), true, None),
        Some(post_process_failed("unreachable"))
    );
}

#[test]
fn a_dictation_the_server_post_processed_pastes_the_server_s_text_without_a_notice() {
    // The profile's provider is never asked.
    let settings = server_model_settings(&no_server());
    let snapshot = snapshot_of(settings, None, post_processing());
    let values = snapshot.values.clone();
    let append_text = snapshot.end.append_text.clone();
    let server = server_with_a_session();
    server.answers(Ok(danywhere_core::post_process_job::JobDone {
        text: "Server text.".to_string(),
        ..Default::default()
    }));
    let ports = FakePorts::new(Script {
        server_session: Some(server.clone()),
        ..Script::default()
    });
    finish(&ports, snapshot);

    let events = ports.take_events();
    assert_eq!(
        after(&events, &Event::SpawnPaste),
        [
            Access::With.delivered("Server text.", &values, &append_text),
            typed_end(Access::With),
        ]
        .concat()
    );
    assert_eq!(server.ran().len(), 1);
}

#[test]
fn a_server_that_did_not_post_process_leaves_the_dictated_text_and_says_so() {
    // As it comes: no session, so nothing is post-processed, and nothing
    // goes to the profile's provider.
    let (url, requests) = llm_server(vec![("200 OK", POLISHED)]);
    let settings = server_model_settings(&url);
    let snapshot = snapshot_of(settings, None, post_processing());
    let values = snapshot.values.clone();
    let append_text = snapshot.end.append_text.clone();
    let ports = FakePorts::new(Script {
        server_session: Some(danywhere_core::post_process_place::testing::FakeServer::default()),
        ..Script::default()
    });
    finish(&ports, snapshot);

    let events = ports.take_events();
    assert_eq!(
        after(&events, &Event::SpawnPaste),
        vec![
            Event::RedoLookedAt(1),
            paste("hello", &values, &append_text),
            Event::ClearNotice,
            Event::SoundAfterDictation(pasted_end()),
            // Why, without a provider: none was asked.
            Event::Raise(notice(NoticeCode::PostProcessFailed).with_detail(
                serde_json::json!({"reason": "server-did-not-post-process"}).to_string()
            )),
            Event::Complete(TranscriptionOutcome::Typed, SAMPLES),
            Event::Finished,
        ]
    );
    assert!(
        requests.try_recv().is_err(),
        "a request went to the provider"
    );
    // The overlay's ➤ hears of no way back.
    assert_eq!(ports.ways_back(), 0);
}

#[test]
fn with_the_way_back_on_the_provider_s_text_is_pasted_with_a_warning() {
    let (url, _requests) = llm_server(vec![("200 OK", POLISHED)]);
    let mut settings = server_model_settings(&url);
    settings.server_post_processing_fallback =
        danywhere_core::post_process_place::ServerFallback::ProfileProvider;
    let snapshot = snapshot_of(settings, None, post_processing());
    let values = snapshot.values.clone();
    let append_text = snapshot.end.append_text.clone();
    let session = snapshot.session;
    let ports = FakePorts::new(Script {
        server_session: Some(danywhere_core::post_process_place::testing::FakeServer::default()),
        ..Script::default()
    });
    finish(&ports, snapshot);

    let events = ports.take_events();
    assert_eq!(
        after(&events, &Event::SpawnPaste),
        vec![
            Event::RedoLookedAt(1),
            paste("polished", &values, &append_text),
            Event::ClearNotice,
            Event::SoundAfterDictation(pasted_end()),
            Event::Raise(notice(NoticeCode::ServerDidNotPostProcess)),
            Event::Complete(TranscriptionOutcome::Typed, SAMPLES),
            Event::Finished,
        ]
    );
    // The overlay's ➤ heard that the dictation post-processes, and the
    // moment the profile's provider took over.
    assert_eq!(ports.text_told(), vec![(session, true)]);
    assert_eq!(ports.ways_back(), 1);
}

// ---- DanyWhere's input method (user's decision, 2026-11-23) -----------
//
// Once the user has added DanyWhere's input source, a text that would be
// pasted with keys goes through it, with Accessibility or without,
// without the clipboard (`delivery::insertion`).

use danywhere_core::append_text::AppendKey;
use danywhere_core::dictation_flow::ports::Deliver;
use danywhere_core::insertion::testing::{inserted, ImCall};
use danywhere_core::insertion::{InsertFailure, Inserted};

fn im(call: ImCall) -> Event {
    Event::InputMethod(call)
}

fn im_insert(text: &str) -> Event {
    im(ImCall::Insert(text.to_string()))
}

/// The input method's calls among `events`.
fn input_method_calls(events: &[Event]) -> Vec<ImCall> {
    events
        .iter()
        .filter_map(|event| match event {
            Event::InputMethod(call) => Some(call.clone()),
            _ => None,
        })
        .collect()
}

/// `script` with DanyWhere's input source added; inserting through it
/// gives `insert`.
fn with_input_method(script: Script, insert: Result<Inserted, InsertFailure>) -> Script {
    Script {
        input_method_added: true,
        input_method_insert: insert,
        ..script
    }
}

/// Settings in `access` that paste with ⌘V, their plain end appending
/// `append_text`.
fn pasting_with_keys(access: Access, append_text: &str) -> AppSettings {
    let mut settings = with_end(get_default_settings(), PLAIN, append_text, false);
    settings.paste_method = PasteMethod::CtrlV;
    access.settings(settings)
}

/// The sound of a dictation the input method inserted.
fn inserted_end() -> DictationEnd {
    DictationEnd {
        inserted_by_input_method: true,
        ..pasted_end()
    }
}

/// How the paste thread ends a dictation the input method inserted:
/// nothing waits, the overlay just hides.
fn inserted_finish() -> Vec<Event> {
    vec![
        Event::SoundAfterDictation(inserted_end()),
        Event::Overlay(Overlay::AfterDictation(None)),
        Event::Complete(TranscriptionOutcome::Typed, SAMPLES),
        Event::Finished,
    ]
}

#[test]
fn without_accessibility_an_added_source_inserts_the_dictation_without_the_clipboard() {
    let access = Access::WithoutForService;
    let settings = pasting_with_keys(access, " (sent)");
    // As onboarding leaves it: a copy that never happens without
    // Accessibility (user, 2026-11-11).
    assert_eq!(
        settings.clipboard_handling,
        ClipboardHandling::CopyToClipboard
    );
    let ports = FakePorts::new(access.script(with_input_method(Script::default(), inserted())));
    finish(&ports, snapshot_with(settings));
    assert_eq!(
        after(&ports.take_events(), &Event::SpawnPaste),
        [
            vec![
                // It goes into the application in front now.
                Event::RedoLookedAt(1),
                im_insert("hello (sent)"),
                Event::ClearNotice,
                im(ImCall::End),
            ],
            inserted_finish(),
        ]
        .concat()
    );
}

#[test]
fn without_accessibility_the_mode_s_own_settings_insert_through_an_added_source() {
    // As "Continue without Accessibility" leaves them, paste method
    // "None" included (Access::settings keeps a paste method of its own).
    let settings = with_end(
        danywhere_core::end_keys::with_builtin_ends(
            danywhere_core::accessibility_choice::testing::settings_without_accessibility(),
        ),
        PLAIN,
        " (sent)",
        false,
    );
    assert_eq!(settings.paste_method, PasteMethod::None);
    let access = Access::WithoutForService;
    let ports = FakePorts::new(access.script(with_input_method(Script::default(), inserted())));
    finish(&ports, snapshot_with(settings));
    assert_eq!(
        after(&ports.take_events(), &Event::SpawnPaste),
        [
            vec![
                Event::RedoLookedAt(1),
                im_insert("hello (sent)"),
                Event::ClearNotice,
                im(ImCall::End),
            ],
            inserted_finish(),
        ]
        .concat()
    );
}

#[test]
fn with_accessibility_an_added_source_inserts_and_the_append_keys_follow() {
    for clipboard in [
        ClipboardHandling::DontModify,
        ClipboardHandling::CopyToClipboard,
    ] {
        let mut settings = pasting_with_keys(Access::With, r"\s{Enter}");
        settings.clipboard_handling = clipboard;
        let ports = FakePorts::new(with_input_method(Script::default(), inserted()));
        finish(&ports, snapshot_with(settings));
        let copied = if clipboard == ClipboardHandling::CopyToClipboard {
            vec![Event::LeftOnClipboard("hello ".to_string())]
        } else {
            Vec::new()
        };
        assert_eq!(
            after(&ports.take_events(), &Event::SpawnPaste),
            [
                vec![
                    Event::RedoLookedAt(1),
                    // The place the keys go to, taken before the text.
                    Event::KeyWindow,
                    // The text with its space, then Enter.
                    im_insert("hello "),
                    Event::PressKeys(vec![AppendKey::Enter]),
                ],
                copied,
                vec![Event::ClearNotice, im(ImCall::End)],
                inserted_finish(),
            ]
            .concat(),
            "{clipboard:?}"
        );
    }
}

#[test]
fn without_accessibility_the_append_keys_are_dropped_after_the_input_method() {
    let access = Access::WithoutForService;
    let ports = FakePorts::new(access.script(with_input_method(Script::default(), inserted())));
    finish(
        &ports,
        snapshot_with(pasting_with_keys(access, r"\s{Enter}")),
    );
    assert_eq!(
        after(&ports.take_events(), &Event::SpawnPaste),
        [
            vec![
                Event::RedoLookedAt(1),
                im_insert("hello "),
                Event::ClearNotice,
                im(ImCall::End),
            ],
            inserted_finish(),
        ]
        .concat()
    );
}

#[test]
fn a_failed_insertion_with_accessibility_is_pasted_as_before() {
    for failure in [
        InsertFailure::NoClient,
        InsertFailure::NotConnected,
        InsertFailure::NotSelected,
        InsertFailure::Failed("no answer".to_string()),
    ] {
        let snapshot = snapshot_with(pasting_with_keys(Access::With, " (sent)"));
        let values = snapshot.values.clone();
        let ports = FakePorts::new(with_input_method(Script::default(), Err(failure.clone())));
        finish(&ports, snapshot);
        // No notice: the paste did the job.
        assert_eq!(
            after(&ports.take_events(), &Event::SpawnPaste),
            vec![
                Event::RedoLookedAt(1),
                im_insert("hello (sent)"),
                paste("hello", &values, " (sent)"),
                Event::ClearNotice,
                im(ImCall::End),
                Event::SoundAfterDictation(pasted_end()),
                Event::Overlay(Overlay::AfterDictation(None)),
                Event::Complete(TranscriptionOutcome::Typed, SAMPLES),
                Event::Finished,
            ],
            "{failure:?}"
        );
    }
}

#[test]
fn a_failed_insertion_without_accessibility_waits_for_the_service_without_a_notice() {
    let access = Access::WithoutForService;
    for failure in [InsertFailure::NoClient, InsertFailure::NotConnected] {
        let ports = FakePorts::new(
            access.script(with_input_method(Script::default(), Err(failure.clone()))),
        );
        finish(&ports, snapshot_with(pasting_with_keys(access, " (sent)")));
        // Exactly as without the input method: it waits, and the
        // clipboard stays as it was.
        assert_eq!(
            after(&ports.take_events(), &Event::SpawnPaste),
            vec![
                Event::RedoLookedAt(1),
                im_insert("hello (sent)"),
                Event::ClearNotice,
                im(ImCall::End),
                Event::SoundAfterDictation(pasted_end()),
                Event::Overlay(access.after_dictation()),
                Event::Complete(TranscriptionOutcome::Typed, SAMPLES),
                Event::Finished,
            ],
            "{failure:?}"
        );
    }
}

// ---- An app that ignores the input source until it restarts
// (user, 2026-11-29) ----

/// The notice for a dictation that waits because `app` ignores
/// DanyWhere's input source until it restarts.
fn restart_notice(app: &str) -> Notice {
    Notice::new(
        NoticeCode::RestartAppForInputMethod,
        NoticeSource::Dictation,
    )
    .with_detail(app.to_string())
}

/// `script` in which inserting through the added input source gives
/// `insert`, and TextEdit, in front, ignores the source until it
/// restarts.
fn into_app_to_restart(insert: Result<Inserted, InsertFailure>) -> Script {
    Script {
        app_to_restart: Some("TextEdit".to_string()),
        ..with_input_method(Script::default(), insert)
    }
}

#[test]
fn a_text_that_waits_because_the_app_needs_a_restart_names_the_app() {
    let access = Access::WithoutForService;
    for failure in [InsertFailure::NoClient, InsertFailure::NotConnected] {
        let ports = FakePorts::new(access.script(into_app_to_restart(Err(failure.clone()))));
        finish(&ports, snapshot_with(pasting_with_keys(access, " (sent)")));
        // It waits as before, but the notice says why and what to do
        // instead of "Ready – ⌃⇧V to insert".
        assert_eq!(
            after(&ports.take_events(), &Event::SpawnPaste),
            vec![
                Event::RedoLookedAt(1),
                im_insert("hello (sent)"),
                Event::ClearNotice,
                im(ImCall::End),
                Event::SoundAfterDictation(pasted_end()),
                Event::Raise(restart_notice("TextEdit")),
                Event::Complete(TranscriptionOutcome::Typed, SAMPLES),
                Event::Finished,
            ],
            "{failure:?}"
        );
        assert_eq!(ports.restart_asks(), 1, "{failure:?}");
    }
}

#[test]
fn other_failures_of_the_input_method_ask_about_no_restart() {
    let access = Access::WithoutForService;
    for failure in [
        InsertFailure::NotSelected,
        InsertFailure::Failed("error".to_string()),
        InsertFailure::Unanswered,
    ] {
        let ports = FakePorts::new(access.script(into_app_to_restart(Err(failure.clone()))));
        finish(&ports, snapshot_with(pasting_with_keys(access, " (sent)")));
        let events = ports.take_events();
        assert_eq!(ports.restart_asks(), 0, "{failure:?}");
        assert!(
            !events
                .iter()
                .any(|event| matches!(event, Event::Raise(_) | Event::RaiseWithoutOverlay(_))),
            "{failure:?}: {events:?}"
        );
    }
    // Nor an insertion that went through.
    let ports = FakePorts::new(access.script(into_app_to_restart(inserted())));
    finish(&ports, snapshot_with(pasting_with_keys(access, " (sent)")));
    assert_eq!(ports.restart_asks(), 0);
}

#[test]
fn a_text_that_doesnt_wait_after_a_failed_insertion_gets_no_restart_notice() {
    // With Accessibility it is pasted; without the service it goes on
    // the clipboard. Either way the app in front isn't asked about.
    for access in [Access::With, Access::WithoutOnClipboard] {
        let run = |app_to_restart: Option<String>| {
            let ports = FakePorts::new(access.script(Script {
                app_to_restart,
                ..into_app_to_restart(Err(InsertFailure::NoClient))
            }));
            finish(&ports, snapshot_with(pasting_with_keys(access, " (sent)")));
            (ports.take_events(), ports.restart_asks())
        };
        let (without, _) = run(None);
        let (with, asks) = run(Some("TextEdit".to_string()));
        assert_eq!(with, without, "{access:?}");
        assert_eq!(asks, 0, "{access:?}");
    }
}

#[test]
fn a_service_call_that_takes_the_text_leaves_no_restart_notice() {
    // ⌃⇧V pressed while the input method tried: the text is in.
    let access = Access::WithoutForService;
    let ports = FakePorts::new(access.script(Script {
        service_takes: true,
        ..into_app_to_restart(Err(InsertFailure::NoClient))
    }));
    finish(&ports, snapshot_with(pasting_with_keys(access, " (sent)")));
    let events = ports.take_events();
    assert!(
        events.contains(&Event::ServiceInserted("hello (sent)".to_string())),
        "{events:?}"
    );
    assert!(
        events.contains(&Event::Overlay(Overlay::Hide)),
        "{events:?}"
    );
    assert!(
        !events
            .iter()
            .any(|event| matches!(event, Event::Raise(_) | Event::RaiseWithoutOverlay(_))),
        "{events:?}"
    );
}

#[test]
fn a_newer_session_gets_the_restart_notice_without_the_overlay() {
    let access = Access::WithoutForService;
    let ports = FakePorts::new(access.script(Script {
        owns_ui: false,
        ..into_app_to_restart(Err(InsertFailure::NoClient))
    }));
    finish(&ports, snapshot_with(pasting_with_keys(access, " (sent)")));
    let events = ports.take_events();
    assert!(
        events.contains(&Event::RaiseWithoutOverlay(restart_notice("TextEdit"))),
        "{events:?}"
    );
    assert!(
        !events.iter().any(|event| matches!(event, Event::Raise(_))),
        "{events:?}"
    );
}

#[test]
fn a_post_processing_failure_keeps_its_notice_over_the_restart_notice() {
    // The failure is what the user set up going wrong; the restart
    // notice comes with the next dictation into that app.
    let access = Access::WithoutForService;
    let mut settings = post_process_settings(&no_server());
    settings.paste_method = PasteMethod::CtrlV;
    let snapshot = snapshot_of(access.settings(settings), None, post_processing());
    let ports = FakePorts::new(access.script(into_app_to_restart(Err(InsertFailure::NoClient))));
    finish(&ports, snapshot);
    let events = ports.take_events();
    assert!(
        events.contains(&Event::Raise(post_process_failed("unreachable"))),
        "{events:?}"
    );
    assert!(
        !events.contains(&Event::Raise(restart_notice("TextEdit"))),
        "{events:?}"
    );
}

#[test]
fn an_insertion_the_input_method_may_have_done_is_not_done_again() {
    // Sent, but not confirmed in time: a ⌘V could put it in twice, and
    // the Enter could send what isn't there.
    for access in [Access::With, Access::WithoutForService] {
        let ports = FakePorts::new(access.script(with_input_method(
            Script::default(),
            Err(InsertFailure::Unanswered),
        )));
        finish(
            &ports,
            snapshot_with(pasting_with_keys(access, r"\s{Enter}")),
        );
        // With Accessibility the place for the keys is asked before the
        // text, and goes unused.
        let place = if access == Access::With {
            vec![Event::KeyWindow]
        } else {
            Vec::new()
        };
        assert_eq!(
            after(&ports.take_events(), &Event::SpawnPaste),
            [
                vec![Event::RedoLookedAt(1)],
                place,
                vec![im_insert("hello "), Event::ClearNotice, im(ImCall::End),],
                inserted_finish(),
            ]
            .concat(),
            "{access:?}"
        );
    }
}

#[test]
fn a_waiting_service_call_gets_the_text_and_the_input_method_inserts_nothing() {
    let access = Access::WithoutForService;
    let ports = FakePorts::new(access.script(with_input_method(
        Script {
            call_waiting: true,
            service_takes: true,
            ..Script::default()
        },
        inserted(),
    )));
    finish(&ports, snapshot_with(pasting_with_keys(access, " (sent)")));
    assert_eq!(
        after(&ports.take_events(), &Event::SpawnPaste),
        vec![
            Event::RedoLookedAt(1),
            Event::ClearNotice,
            Event::ServiceInserted("hello (sent)".to_string()),
            im(ImCall::End),
            Event::SoundAfterDictation(DictationEnd {
                inserted_by_service: true,
                ..pasted_end()
            }),
            Event::Overlay(Overlay::Hide),
            Event::Complete(TranscriptionOutcome::Typed, SAMPLES),
            Event::Finished,
        ]
    );
}

// --- after the text is in, macOS may be asked about the window title
// (user's choice "A", 2026-11-24) ---

#[test]
fn a_dictation_the_input_method_inserted_may_ask_about_the_window_title() {
    let access = Access::WithoutForService;
    let ports = FakePorts::new(access.script(with_input_method(Script::default(), inserted())));
    finish(&ports, snapshot_with(pasting_with_keys(access, " (sent)")));
    assert_eq!(ports.texts_inserted(), 1);
}

#[test]
fn a_dictation_a_waiting_service_call_inserted_may_ask_too() {
    let access = Access::WithoutForService;
    let ports = FakePorts::new(access.script(Script {
        call_waiting: true,
        service_takes: true,
        ..Script::default()
    }));
    finish(&ports, snapshot_with(pasting_with_keys(access, " (sent)")));
    assert_eq!(ports.texts_inserted(), 1);
}

#[test]
fn a_dictation_that_waits_for_the_service_asks_nothing_yet() {
    // Its text isn't in: a dialog now would take the focus from the
    // field where ⌃⇧V is to insert it.
    let access = Access::WithoutForService;
    let ports = FakePorts::new(access.script(Script::default()));
    finish(&ports, snapshot_with(pasting_with_keys(access, " (sent)")));
    assert_eq!(ports.texts_inserted(), 0);
}

#[test]
fn a_service_call_after_the_input_method_inserted_the_text_gets_nothing() {
    // The call came once the text was on its way: it would arrive twice.
    let access = Access::WithoutForService;
    let ports = FakePorts::new(access.script(with_input_method(
        Script {
            call_waiting: false,
            service_takes: true,
            ..Script::default()
        },
        inserted(),
    )));
    finish(&ports, snapshot_with(pasting_with_keys(access, " (sent)")));
    let events = ports.take_events();
    assert!(events.contains(&im_insert("hello (sent)")), "{events:#?}");
    assert!(
        !events
            .iter()
            .any(|event| matches!(event, Event::ServiceInserted(_))),
        "{events:#?}"
    );
}

#[test]
fn a_text_the_input_method_inserted_goes_on_no_clipboard_for_an_app_that_missed_the_shortcut() {
    // The app in front didn't know the dictation shortcut, but the input
    // method put the text in (or may have): as after a service call,
    // nothing goes on the clipboard and no notice names the app. Without
    // Accessibility a dictation never replaces the clipboard.
    for access in [Access::WithoutForService, Access::With] {
        for insert in [inserted(), Err(InsertFailure::Unanswered)] {
            let ports = FakePorts::new(access.script(with_input_method(
                Script {
                    clipboard_reason: Some(ClipboardReason::AppMissedShortcut {
                        app: "iTerm2".to_string(),
                    }),
                    ..Script::default()
                },
                insert.clone(),
            )));
            finish(&ports, snapshot_with(pasting_with_keys(access, " (sent)")));
            let events = after(&ports.take_events(), &Event::SpawnPaste);
            let case = format!("{access:?}, {insert:?}: {events:#?}");
            assert!(events.contains(&im_insert("hello (sent)")), "{case}");
            assert!(
                !events
                    .iter()
                    .any(|event| matches!(event, Event::PutOnClipboard(_))),
                "{case}"
            );
            assert_eq!(
                events[events.len() - inserted_finish().len()..],
                inserted_finish()[..],
                "{case}"
            );
        }
    }
}

#[test]
fn copy_last_transcript_during_the_dictation_still_copies_with_the_input_method() {
    // It decides before inserting: nothing goes through the input
    // method, the text goes on the clipboard as before.
    for access in [Access::With, Access::WithoutForService] {
        let ports = FakePorts::new(access.script(with_input_method(
            Script {
                copy_requested: true,
                clipboard_reason: Some(ClipboardReason::CopyLast),
                ..Script::default()
            },
            inserted(),
        )));
        finish(&ports, snapshot_with(pasting_with_keys(access, " (sent)")));
        let events = after(&ports.take_events(), &Event::SpawnPaste);
        assert!(
            events.contains(&Event::PutOnClipboard("hello (sent)".to_string())),
            "{access:?}: {events:#?}"
        );
        assert!(
            events.contains(&Event::Overlay(Overlay::OnClipboard(
                ClipboardReason::CopyLast
            ))),
            "{access:?}: {events:#?}"
        );
        assert!(
            !events
                .iter()
                .any(|event| matches!(event, Event::InputMethod(ImCall::Insert(_)))),
            "{access:?}: {events:#?}"
        );
    }
}

#[test]
fn without_accessibility_the_app_in_front_s_profile_redoes_a_text_for_the_input_method() {
    let access = Access::WithoutForService;
    let snapshot = snapshot_with(pasting_with_keys(access, " (sent)"));
    let insert = redo_into_other(&snapshot.values, Some("redone"), None);
    let ports = FakePorts::new(access.script(with_input_method(
        Script {
            redo: Some(insert),
            redo_shows: vec![Working::PostProcessing],
            ..Script::default()
        },
        inserted(),
    )));
    finish(&ports, snapshot);
    assert_eq!(
        after(&ports.take_events(), &Event::SpawnPaste),
        [
            vec![
                Event::RedoLookedAt(1),
                Event::Overlay(Overlay::Working {
                    working: Working::PostProcessing,
                    streaming: false,
                }),
                Event::Hook("redone".to_string()),
                im_insert("redone (other)"),
                Event::ClearNotice,
                im(ImCall::End),
            ],
            inserted_finish(),
        ]
        .concat()
    );
}

#[test]
fn every_end_of_a_dictation_restores_the_input_source_once_after_its_last_insertion() {
    let silent = Script {
        recording: Some(Recording {
            samples: vec![0.0; SAMPLES],
            input_silent: true,
            speech: false,
            timeline: Default::default(),
        }),
        transcription: Ok(String::new()),
        ..Script::default()
    };
    let mut ends: Vec<(String, Script)> = [
        CancelAt::Recording,
        CancelAt::Transcribing,
        CancelAt::PostProcessing,
        CancelAt::AfterPostProcessing,
        CancelAt::Hook,
        CancelAt::PasteThread,
    ]
    .into_iter()
    .map(|at| {
        (
            format!("Escape, {at:?}"),
            Script {
                cancel_at: Some(at),
                ..Script::default()
            },
        )
    })
    .collect();
    ends.extend([
        (
            "no recording".to_string(),
            Script {
                recording: None,
                ..Script::default()
            },
        ),
        (
            "an empty recording".to_string(),
            Script {
                recording: Some(Recording {
                    ..Recording::default()
                }),
                ..Script::default()
            },
        ),
        ("a silent microphone".to_string(), silent),
        (
            "a failed transcription".to_string(),
            Script {
                transcription: Err("the model crashed".to_string()),
                ..Script::default()
            },
        ),
        (
            "a hook that leaves nothing".to_string(),
            Script {
                hook: Some(|_| String::new()),
                ..Script::default()
            },
        ),
        (
            "no paste thread".to_string(),
            Script {
                spawn_fails: true,
                ..Script::default()
            },
        ),
        (
            "a newer dictation took over".to_string(),
            Script {
                owns_ui: false,
                ..Script::default()
            },
        ),
        (
            "Copy Last Transcript".to_string(),
            Script {
                copy_requested: true,
                clipboard_reason: Some(ClipboardReason::CopyLast),
                ..Script::default()
            },
        ),
        ("inserted".to_string(), Script::default()),
    ]);
    let mut wrong = Vec::new();
    let mut cases = 0;
    for access in [Access::With, Access::WithoutForService] {
        for failing in [false, true] {
            for start_held in [true, false] {
                for (case, script) in &ends {
                    cases += 1;
                    let insert = if failing {
                        Err(InsertFailure::NoClient)
                    } else {
                        inserted()
                    };
                    let ports =
                        FakePorts::new(access.script(with_input_method(script.clone(), insert)));
                    let snapshot = snapshot_with(pasting_with_keys(access, " (sent)"));
                    if start_held {
                        finish(&ports, snapshot);
                    } else {
                        // Its start profile didn't insert through the
                        // input method.
                        finish_with(&ports, snapshot, None);
                    }
                    let calls = input_method_calls(&ports.take_events());
                    let count = |wanted: &ImCall| calls.iter().filter(|c| *c == wanted).count();
                    let inserts = calls
                        .iter()
                        .filter(|call| matches!(call, ImCall::Insert(_)))
                        .count();
                    // One hold, begun at the start or right before the
                    // first insertion, ended once after the last; none
                    // where nothing held it and nothing was inserted.
                    let held = start_held || inserts > 0;
                    let ok = if held {
                        count(&ImCall::Begin) == 1
                            && count(&ImCall::End) == 1
                            && calls.first() == Some(&ImCall::Begin)
                            && calls.last() == Some(&ImCall::End)
                    } else {
                        calls.is_empty()
                    }
                    // "Copy Last Transcript" inserts nothing.
                    && (case != "Copy Last Transcript" || inserts == 0);
                    if !ok {
                        wrong.push(format!(
                            "{access:?}, failing {failing}, start held {start_held}, {case}: {calls:?}"
                        ));
                    }
                }
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "{} of {cases} ends hold the source otherwise:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

#[test]
fn a_dictation_whose_start_held_nothing_holds_the_source_right_before_inserting() {
    // Its start profile didn't insert through the input method, the end
    // profile does: a hold of its own, ended once its text is in, also
    // when the input method may have inserted it or failed.
    for insert in [
        inserted(),
        Err(InsertFailure::Unanswered),
        Err(InsertFailure::NoClient),
    ] {
        let access = Access::WithoutForService;
        let ports =
            FakePorts::new(access.script(with_input_method(Script::default(), insert.clone())));
        finish_with(
            &ports,
            snapshot_with(pasting_with_keys(access, " (sent)")),
            None,
        );
        let events = after(&ports.take_events(), &Event::SpawnPaste);
        assert_eq!(
            events[..4],
            [
                Event::RedoLookedAt(1),
                im(ImCall::Begin),
                im_insert("hello (sent)"),
                Event::ClearNotice,
            ],
            "{insert:?}"
        );
        assert_eq!(
            input_method_calls(&events),
            vec![
                ImCall::Begin,
                ImCall::Insert("hello (sent)".to_string()),
                ImCall::End
            ],
            "{insert:?}"
        );
    }
}

#[test]
fn a_dictation_hands_the_hold_its_start_took_to_its_end() {
    // Begun once, at the start; ended once, after the insertion.
    let access = Access::With;
    let ports = FakePorts::new(access.script(with_input_method(Script::default(), inserted())));
    finish(&ports, snapshot_with(pasting_with_keys(access, " (sent)")));
    assert_eq!(
        input_method_calls(&ports.take_events()),
        vec![
            ImCall::Begin,
            ImCall::Insert("hello (sent)".to_string()),
            ImCall::End
        ]
    );
}

#[test]
fn the_source_is_selected_when_the_recording_starts_and_restored_after_the_insertion() {
    for access in [Access::With, Access::WithoutForService] {
        let ports = FakePorts::new(access.script(with_input_method(Script::default(), inserted())));
        let coordinator = coordinator_with(&ports, pasting_with_keys(access, " (sent)"));
        toggle_press(&coordinator);
        // Longer than the coordinator's debounce, so the second press counts.
        std::thread::sleep(Duration::from_millis(60));
        toggle_press(&coordinator);
        ports.expect_finished(Duration::from_secs(10), &format!("{access:?}"));
        assert_eq!(
            input_method_calls(&ports.take_events()),
            vec![
                ImCall::Begin,
                ImCall::Insert("hello (sent)".to_string()),
                ImCall::End
            ],
            "{access:?}"
        );
    }
}

#[test]
fn escape_while_recording_restores_the_source_once() {
    let ports = FakePorts::new(with_input_method(Script::default(), inserted()));
    let coordinator = coordinator_with(&ports, pasting_with_keys(Access::With, ""));
    toggle_press(&coordinator);
    coordinator.cancel();
    assert!(ports.wait_for(&im(ImCall::End), Duration::from_secs(5)));
    // Nothing else ends it: no dictation runs.
    std::thread::sleep(Duration::from_millis(150));
    let events = ports.take_events();
    assert_eq!(
        input_method_calls(&events),
        vec![ImCall::Begin, ImCall::End]
    );
    assert!(!events.contains(&Event::Finished), "{events:#?}");
}

#[test]
fn escape_on_a_recording_that_held_nothing_ends_no_hold() {
    // Its text doesn't go through the input method (pasting is off), so
    // its start held nothing: its cancel ends no other operation's hold.
    let ports = FakePorts::new(with_input_method(Script::default(), inserted()));
    let mut settings = pasting_with_keys(Access::With, "");
    settings.paste_method = PasteMethod::None;
    let coordinator = coordinator_with(&ports, settings);
    toggle_press(&coordinator);
    coordinator.cancel();
    std::thread::sleep(Duration::from_millis(150));
    assert_eq!(input_method_calls(&ports.take_events()), Vec::new());
}

/// Review finding 12: the transcript is kept next to the recording from
/// when the dictation is transcribed until its entry is saved, so the app
/// ending meanwhile (during the word list check or post-processing) leaves
/// the text for the next start; saved, nothing of it is left.
#[test]
fn the_transcript_is_kept_with_the_recording_until_the_entry_is_saved() {
    let ports = FakePorts::new(Script::default());
    finish(&ports, snapshot_with(pasting_with_keys(Access::With, "")));
    let events = ports.take_events();
    let post_processed = events
        .iter()
        .position(|event| matches!(event, Event::PostProcess { .. }))
        .unwrap_or_else(|| panic!("{events:#?}"));
    let kept = ports.notes_kept();
    assert_eq!(kept.len(), 1, "{kept:?}");
    assert_eq!(kept[0].0.text.as_deref(), Some("hello"));
    assert!(kept[0].1 <= post_processed, "{kept:?} {events:#?}");
    let entries = ports.entries();
    assert_eq!(entries.len(), 1);
    assert_eq!(ports.recordings(), vec![entries[0].file_name.clone()]);
}

/// A cancelled dictation leaves neither its recording nor its transcript.
#[test]
fn a_cancel_during_post_processing_leaves_no_transcript() {
    let ports = FakePorts::new(Script {
        cancel_at: Some(CancelAt::PostProcessing),
        ..Script::default()
    });
    finish(&ports, snapshot_with(pasting_with_keys(Access::With, "")));
    assert_eq!(ports.notes_kept().len(), 1);
    assert!(ports.entries().is_empty());
    assert_eq!(ports.recordings(), Vec::<String>::new());
}

#[test]
fn escape_while_transcribing_leaves_restoring_the_source_to_the_dictation() {
    let ports = FakePorts::new(with_input_method(Script::default(), inserted()));
    let coordinator = coordinator_with(&ports, pasting_with_keys(Access::With, ""));
    toggle_press(&coordinator);
    std::thread::sleep(Duration::from_millis(60));
    toggle_press(&coordinator);
    ports.expect_finished(Duration::from_secs(10), "");
    // The coordinator still counts the dictation as processing.
    coordinator.cancel();
    std::thread::sleep(Duration::from_millis(150));
    assert_eq!(
        input_method_calls(&ports.take_events()),
        vec![
            ImCall::Begin,
            ImCall::Insert("hello".to_string()),
            ImCall::End
        ]
    );
}

// DanyWhere: a dictation with a spoken instruction, as a whole.
mod instruction_flow;

// DanyWhere: a dictation with the selected text, as a whole.
mod selection_flow;

// DanyWhere: a dictation with collected context, as a whole.
mod collected_context_flow;

// DanyWhere: text pieces, from the collection to the inserted text.
mod text_pieces_flow;
// DanyWhere: a dictation's language on its way to post-processing (`tests/language_flow.rs`).
mod language_flow;

// DanyWhere: a dictation whose recording broke off before the user ended
// it (`flow/broken_recording_flow.rs`).
mod broken_recording_flow;

// DanyWhere: a dictation whose History entry or recording can't be saved
// (`flow/history_write_flow.rs`).
mod history_write_flow;

// DanyWhere: what a dictation's entry keeps of its making and delivery
// (`flow/record_flow.rs`, V6).
mod record_flow;

// DanyWhere: a dictation whose model has no files here and that the server
// didn't take (`flow/server_needed_flow.rs`).
mod server_needed_flow;

// DanyWhere: a dictation between the end of its recording and its entry
// (`flow/in_progress_flow.rs`).
mod in_progress_flow;

// DanyWhere: the word lists' names alike on every way to a transcript
// (`word_list_check::Names`).
mod names_flow;

// DanyWhere: the coordinator as the one place that knows how far a
// dictation is, with the flow telling it (`flow/one_state_flow.rs`).
mod one_state_flow;

// DanyWhere: a dictation's live text complete, and nothing waiting for
// the overlay (`flow/live_text_flow.rs`, `danywhere_core::live_text_end`).
mod live_text_flow;

// DanyWhere: what the app says of where a dictation's text goes against
// what the dictation does (`flow/words_go_flow.rs`,
// `danywhere_core::words_go`).
mod words_go_flow;

// DanyWhere: the overlay's ➤ at every request that carries a dictation's
// text, through the dictation's flow (`flow/sign_flow.rs`,
// `danywhere_core::server_sign::told`).
mod sign_flow;

// DanyWhere: a new installation's dictation, pressed and held, with and without a setup.
mod new_installation_flow;

// DanyWhere: every end of the settings reaches the ports as in 0.11.0.
mod end_steps_flow;
