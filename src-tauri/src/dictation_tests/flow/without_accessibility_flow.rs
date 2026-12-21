//! Without Accessibility: where a dictation's text waits, and the paste
//! with another profile's redo.

use super::*;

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
