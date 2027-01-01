//! DanyWhere: the end of a dictation as a whole (`dictation_flow`), with
//! fakes, real History in a folder of its own and real post-processing
//! against a local server. Moved here from `dictation_flow`'s tests in step
//! 1g of the backend rework, unchanged but for their paths.

use super::fakes::{CancelAt, Event, FakePorts, Gate, Script, MODEL, SAMPLES};
use danywhere_audio::audio_toolkit::WordListMatch;
use danywhere_core::delivery::{DictationEnd, DictationNotice};
use danywhere_core::dictation_context::{
    CapturedApp, CapturedWindow, ContextQuery, ContextScope, EntryContextOutcome, NoApp,
    WordReplacement,
};
use danywhere_core::dictation_flow::ports::{Deliver, Overlay, Recording};
use danywhere_core::dictation_flow::TranscriptionOutcome;
use danywhere_core::dictation_flow::{
    finish_dictation, pasted_dictation_notice, stopped, Dictation,
};
use danywhere_core::dictation_key_inserts::ClipboardReason;
use danywhere_core::dictation_snapshot::{build, DictationSnapshot, SnapshotInputs};
use danywhere_core::end_keys::{with_two_ends, EndChoice, EndKey, POST_PROCESS_ID};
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

/// What the first entry was saved with, before the paste: saved with its
/// window and context, its profile and end remembered.
fn saved_first(end_id: &str) -> Vec<Event> {
    vec![
        Event::HistoryAdded(1),
        Event::Remember {
            entry_id: 1,
            profile_id: DEFAULT_PROFILE_ID.to_string(),
            end_id: end_id.to_string(),
        },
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

/// Whether `events` hold a word list check.
fn checked(events: &[Event]) -> bool {
    events
        .iter()
        .any(|event| matches!(event, Event::CheckWordList(_)))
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
/// goes (`HistoryManager::recording_not_saved`); cancelled after that, while the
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
            (Err("no keyboard".into()), NoticeCode::PasteFailed),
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
        other_profile: true,
        carried: None,
    }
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
    /// What a dictation takes its pieces from when its recording ends.
    collected:
        std::sync::Arc<dyn danywhere_core::context_collection::CollectedPieces + Send + Sync>,
    /// Another app holds the keys and an end shortcut doesn't get through,
    /// so the start shortcut, which no end shortcut shares its combination
    /// with, ends the recording (`key_lock::way_out`).
    way_out: bool,
    /// The workflow the keys follow, which the app always hands over.
    kept: std::sync::Arc<danywhere_core::workflow::Kept>,
}

/// The workflow the keys of `settings` make, or the one they hold.
fn kept_of(settings: &AppSettings) -> std::sync::Arc<danywhere_core::workflow::Kept> {
    let kept = danywhere_core::workflow::make(
        &ProfileValues::from_settings(settings),
        settings.hold_threshold_ms,
        danywhere_core::append_text::KeyPlatform::current(),
        settings.keyboard_implementation,
    );
    assert!(kept.runs);
    std::sync::Arc::new(kept)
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
            collected: self.collected.as_ref(),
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
        let roles = danywhere_core::start_keys::Roles {
            hold: None,
            ..danywhere_core::start_keys::roles_of(&values, binding_id, taken)
        };
        if self.way_out {
            danywhere_core::start_keys::Roles {
                end: None,
                way_out: true,
                ..roles
            }
        } else {
            roles
        }
    }

    fn workflow(&mut self) -> Option<std::sync::Arc<danywhere_core::workflow::Kept>> {
        Some(std::sync::Arc::clone(&self.kept))
    }

    /// Drops the recording's own hold, as the app does.
    fn recording_cancelled(&mut self) {
        drop(self.hold.take());
    }
}

/// The coordinator thread ending recordings through the flow.
fn coordinator_with(ports: &FakePorts, settings: AppSettings) -> TranscriptionCoordinator {
    coordinator_taking(
        ports,
        settings,
        std::sync::Arc::new(danywhere_core::context_collection::NoCollection),
        false,
    )
}

/// [`coordinator_with`], its dictations taking their pieces from
/// `collected`, while another app holds the keys where `way_out`.
fn coordinator_taking(
    ports: &FakePorts,
    settings: AppSettings,
    collected: std::sync::Arc<
        dyn danywhere_core::context_collection::CollectedPieces + Send + Sync,
    >,
    way_out: bool,
) -> TranscriptionCoordinator {
    let mut settings = settings;
    ensure_profiles(&mut settings);
    let mut keys = settings.clone();
    if way_out {
        // No end shortcut shares the start shortcut's combination, and one
        // is left: a recording no key ends doesn't begin.
        let start = keys.start_keys[0].shortcut.clone();
        for end in &mut keys.end_keys {
            if end.shortcut == start {
                end.shortcut = "ctrl+f9".to_string();
            }
        }
        (keys.workflow, keys.default_values) = (None, None);
    }
    TranscriptionCoordinator::with_runner(FlowRunner {
        ports: ports.clone(),
        kept: kept_of(&keys),
        settings,
        hold: None,
        collected,
        way_out,
    })
}

/// Taps the factory's start shortcut.
fn toggle_press(coordinator: &TranscriptionCoordinator) {
    let platform = danywhere_core::append_text::KeyPlatform::current();
    let (keys, _) = danywhere_core::start_keys::factory_combinations_on(platform);
    for pressed in [true, false] {
        coordinator.send_input(
            START,
            keys,
            pressed,
            Duration::ZERO,
            std::time::Instant::now(),
        );
    }
}

/// Taps the second end shortcut ([`POST_PROCESS_ID`]) of settings with
/// `end_keys::with_two_ends`, under which it ends on every system.
fn second_end_press(coordinator: &TranscriptionCoordinator) {
    let platform = danywhere_core::append_text::KeyPlatform::current();
    let (_, keys) = danywhere_core::start_keys::factory_combinations_on(platform);
    // It has the start shortcut's own key: pressed within the grace after
    // that one's release it would be that key still down.
    std::thread::sleep(Duration::from_millis(60));
    for pressed in [true, false] {
        let now = std::time::Instant::now();
        coordinator.send_end_key(POST_PROCESS_ID, keys, pressed, Duration::ZERO, now);
    }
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

/// Settings in `access` that paste with ⌘V, their plain end appending
/// `append_text`.
fn pasting_with_keys(access: Access, append_text: &str) -> AppSettings {
    let mut settings = with_end(get_default_settings(), PLAIN, append_text, false);
    settings.paste_method = PasteMethod::CtrlV;
    access.settings(settings)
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

// DanyWhere: a dictation whose text goes through DanyWhere's input method
// (`flow/input_method_flow.rs`).
mod input_method_flow;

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

// DanyWhere: a dictation whose paste failed, and whose fault that was
// (`flow/paste_failed_flow.rs`).
mod paste_failed_flow;

// DanyWhere: a dictation whose History entry or recording can't be saved
// (`flow/history_write_flow.rs`).
mod history_write_flow;

// DanyWhere: a dictation while a clearing holds History's database
// (`flow/history_held_flow.rs`).
mod history_held_flow;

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

// DanyWhere: a dictation's end carries out the steps of its exit
// (`flow/exit_steps_flow.rs`).
mod exit_steps_flow;

// DanyWhere: the overlay's button "Insert" while another app holds the keys
// (`flow/insert_button_flow.rs`).
mod insert_button_flow;

// DanyWhere: "Insert" while no key ends the recording with its text
// (`flow/offered_recording_flow.rs`).
mod offered_recording_flow;

// DanyWhere: a recording added in the workflow with an end of its own
// (`flow/own_end_flow.rs`).
mod own_end_flow;

// DanyWhere: a spoken instruction ended in an application whose profile
// doesn't have its key (`flow/instruction_elsewhere_flow.rs`).
mod instruction_elsewhere_flow;

// DanyWhere: "Insert" while a language model's answer is waited for
// (`flow/insert_now_flow.rs`).
mod insert_now_flow;

// DanyWhere: settings whose workflow a person changed on the page.
mod changed_workflow;

// DanyWhere: "Copy Last Transcript" during a recording and the service that
// ends a dictation (`flow/ends_without_exit_flow.rs`).
mod ends_without_exit_flow;

// DanyWhere: each step of the work tells what it may take
// (`Session::work_step`).
mod work_steps_flow;

// DanyWhere: the word list check (`flow/word_list_check_flow.rs`).
mod word_list_check_flow;

// DanyWhere: the app and the window of every dictation
// (`flow/every_window_flow.rs`).
mod every_window_flow;

// DanyWhere: the context of earlier dictations
// (`flow/earlier_dictations_flow.rs`).
mod earlier_dictations_flow;

// DanyWhere: a dictation without Accessibility
// (`flow/without_accessibility_flow.rs`).
mod without_accessibility_flow;

// DanyWhere: a dictation from the key press on (`flow/key_press_flow.rs`).
mod key_press_flow;
// DanyWhere: the next dictation's key held while the last one's text goes in,
// at a real X server.
#[cfg(target_os = "linux")]
mod next_key_on_x11;
