//! DanyWhere's input method (user's decision, 2026-11-23), through the
//! dictation's flow: once the user has added DanyWhere's input source, a
//! text that would be pasted with keys goes through it, with Accessibility
//! or without, without the clipboard (`delivery::insertion`).

use super::*;
use danywhere_core::append_text::AppendKey;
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
pub(super) fn with_input_method(script: Script, insert: Result<Inserted, InsertFailure>) -> Script {
    Script {
        input_method_added: true,
        input_method_insert: insert,
        ..script
    }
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

/// An "Append" line break is text, not a Return: through the input method
/// it goes in with the dictation, without Accessibility too, and only a
/// key press after it falls away there.
#[test]
fn without_accessibility_an_appended_line_break_goes_in_as_text_with_the_dictation() {
    let access = Access::WithoutForService;
    for (append, inserted_text) in [
        (r"\n", "hello\n"),
        (r"\n\n", "hello\n\n"),
        (r"\n{Enter}", "hello\n"),
    ] {
        let ports = FakePorts::new(access.script(with_input_method(Script::default(), inserted())));
        finish(&ports, snapshot_with(pasting_with_keys(access, append)));
        assert_eq!(
            after(&ports.take_events(), &Event::SpawnPaste),
            [
                vec![
                    Event::RedoLookedAt(1),
                    im_insert(inserted_text),
                    Event::ClearNotice,
                    im(ImCall::End),
                ],
                inserted_finish(),
            ]
            .concat(),
            "{append}"
        );
    }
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
