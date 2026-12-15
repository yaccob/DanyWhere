//! DanyWhere: a dictation with the selected text, as a whole (sidecar note
//! `qa/2026-11-29_2350_markierung-als-kontext-umsetzung.md`): the text
//! selected when the recording started goes along to post-processing as
//! context, or a spoken instruction alone reworks it; History keeps it; the
//! text goes after it, or replaces it when it was reworked. Fakes as in the
//! other flow tests, real History and real post-processing against a local
//! server.

use super::*;
use danywhere_core::dictation_flow::instruction::{
    begin, sends_context_at_the_cut, Cut, InstructionSlot,
};
use danywhere_core::history_entry::EntrySelection;
use danywhere_core::prompt_frame::{
    frame_text, FRAME_EMPTY_DICTATION_RULE, REWORK_EMPTY_DICTATION_RULE,
    SELECTED_TEXT_CONTEXT_TEXT, SELECTED_TEXT_REWORK_TEXT,
};
use danywhere_core::text_selection::{
    Collapsed, CursorAtEnd, SelectedText, SelectionUse, TextRange, CHAR_LIMIT,
};

const LONG: Duration = Duration::from_secs(10);

/// What was selected in TextEdit when the recording started: the message
/// the dictation answers.
const COFFEE: &str = "Hallo! Hättest du nächste Woche Zeit für einen Kaffee? Ich könnte Dienstag oder Donnerstag am Nachmittag. Liebe Grüße, Ortrun";

/// What is dictated in answer.
const DICTATED: &str = "ja Donnerstag passt mir";

/// A text a spoken instruction alone reworks, and the instruction.
const CURT: &str = "Die Unterlagen fehlen immer noch. Schick sie mir bis morgen, sonst kann ich den Antrag nicht abgeben.";
const POLITER: &str = "mach das höflicher";

/// The provider's answers.
const ANSWER: &str = "Ja, Donnerstag passt mir.";
const ANSWERED: &str = r#"{"choices":[{"message":{"content":"Ja, Donnerstag passt mir."}}]}"#;
const POLITE: &str =
    "Die Unterlagen fehlen leider noch. Könntest du sie mir bitte bis morgen schicken?";
const REWORKED: &str = r#"{"choices":[{"message":{"content":"Die Unterlagen fehlen leider noch. Könntest du sie mir bitte bis morgen schicken?"}}]}"#;

/// The instruction key the tests press.
const KEY: &str = "instruction_1795300000001";

/// Half a second of a spoken instruction.
const SAID: usize = 8_000;

/// `text` selected in TextEdit, all of it, read through Accessibility.
fn selected(text: &str) -> SelectedText {
    SelectedText::for_test(
        text,
        Some(TextRange {
            location: 0,
            length: text.encode_utf16().count(),
        }),
    )
}

/// A dictation of [`DICTATED`] with [`COFFEE`] selected at its start, the
/// cursor `at_end` when its text goes in.
fn answering(at_end: CursorAtEnd) -> Script {
    Script {
        transcription: Ok(DICTATED.to_string()),
        selection: Some(selected(COFFEE)),
        cursor_at_end: at_end,
        ..Script::default()
    }
}

/// Settings that post-process at `url`, whose post-processing end appends
/// " (sent)" and sends context if `send_context`.
fn settings_at(url: &str, send_context: bool) -> AppSettings {
    with_end(
        post_process_settings(url),
        POST_PROCESS_ID,
        " (sent)",
        send_context,
    )
}

/// Ended with the post-processing end of [`settings_at`].
fn ended(settings: AppSettings) -> DictationSnapshot {
    let snapshot = snapshot_of(settings, None, post_processing());
    assert!(snapshot.post_process);
    snapshot
}

/// The flow's steps with the selection: what went along, what the cursor
/// did, and what was inserted.
fn selection_steps(events: &[Event]) -> Vec<Event> {
    events
        .iter()
        .filter(|event| {
            matches!(
                event,
                Event::SelectionSent(_)
                    | Event::CursorLookedAt
                    | Event::SelectionCollapsed(_)
                    | Event::Paste { .. }
                    | Event::LeftOnClipboard(_)
            )
        })
        .cloned()
        .collect()
}

/// The one message a request carried (the tests' provider takes no system
/// prompt).
fn sent(request: &serde_json::Value) -> String {
    let messages = request["messages"].as_array().expect("messages");
    assert_eq!(messages.len(), 1, "{request}");
    messages[0]["content"].as_str().unwrap().to_string()
}

/// `text` selected and sent along at `sent_at`, as History keeps it.
fn kept(text: &str, sent_at: Option<i64>) -> EntrySelection {
    EntrySelection {
        text: text.to_string(),
        chars: text.chars().count() as u32,
        truncated: false,
        app_name: Some("TextEdit".to_string()),
        sent_at,
    }
}

/// The notice of a rework that failed for `reason`: nothing was inserted.
fn rework_failed(reason: &str) -> Notice {
    notice(NoticeCode::PostProcessFailed).with_detail(
        serde_json::json!({
            "reason": reason,
            "providerId": "openai",
            "provider": "OpenAI",
            "model": "model",
            "rework": true,
        })
        .to_string(),
    )
}

// ---- The spoken instruction, as `instruction_flow.rs` drives it ------------

fn slot() -> &'static InstructionSlot {
    Box::leak(Box::new(InstructionSlot::new()))
}

fn tone(len: usize) -> Recording {
    Recording {
        samples: vec![0.1; len],
        input_silent: false,
        speech: len > 0,
    }
}

/// Nothing dictated before the instruction key, then `heard` spoken, with
/// `selection` selected at the start.
fn reworking(selection: &str, heard: &str, at_end: CursorAtEnd) -> Script {
    Script {
        split: Some(tone(0)),
        recording: Some(tone(SAID)),
        instruction: Ok(heard.to_string()),
        selection: Some(selected(selection)),
        cursor_at_end: at_end,
        ..Script::default()
    }
}

/// The instruction key during the recording of session 1; `sends_context`:
/// the dictation would send context if it ended now.
fn press(ports: &FakePorts, slot: &'static InstructionSlot, sends_context: bool) {
    assert!(begin(
        ports,
        slot,
        Cut {
            session: 1,
            binding_id: START,
            key_id: KEY,
            settings: danywhere_core::settings::AppSettings::default(),
            use_streaming_overlay: false,
            sends_context,
            sends_collected: false,
        },
    ));
    assert!(ports.wait_for(
        &Event::Overlay(Overlay::Instruction {
            text_ready: true,
            heard: None,
        }),
        LONG
    ));
}

/// Ends the dictation cut for an instruction, as `stop_transcription` does.
fn end(ports: &FakePorts, slot: &'static InstructionSlot, snapshot: DictationSnapshot) {
    let pending = slot
        .take(snapshot.session, START)
        .expect("the cut waits for the end");
    let snapshot = snapshot.with_spoken_instruction(pending.use_streaming_overlay());
    let held =
        danywhere_core::delivery::begin_input_source(&snapshot.settings, &ports.input_method());
    stopped(&snapshot, ports);
    danywhere_core::runtime::block_on(finish_dictation(
        Dictation {
            snapshot,
            binding_id: START.to_string(),
            stop_time: Instant::now(),
            input_source: held,
            instruction: Some(pending.into_part()),
        },
        ports.clone(),
    ));
}

/// A rework of `selection` with [`POLITER`], answered with `answer`, ended
/// with the post-processing end of [`settings_at`] in `access`; the ports,
/// their events from the end on, and the request.
fn rework(
    selection: &str,
    at_end: CursorAtEnd,
    answer: &'static str,
    access: Access,
) -> (FakePorts, Vec<Event>, Option<serde_json::Value>) {
    let (url, requests) = llm_server(vec![("200 OK", answer)]);
    let ports = FakePorts::new(access.script(reworking(selection, POLITER, at_end)));
    let slot = slot();
    press(&ports, slot, true);
    ports.take_events();
    end(
        &ports,
        slot,
        ended(access.settings(settings_at(&url, true))),
    );
    (
        ports.clone(),
        ports.take_events(),
        requests.recv_timeout(LONG).ok(),
    )
}

// ---- As context ------------------------------------------------------------

#[test]
fn a_selection_with_send_context_goes_to_post_processing_as_context() {
    let (url, requests) = llm_server(vec![("200 OK", ANSWERED)]);
    let ports = FakePorts::new(answering(CursorAtEnd::Caret));
    let snapshot = ended(settings_at(&url, true));
    assert!(snapshot.with_context);
    let values = snapshot.values.clone();
    finish(&ports, snapshot);

    let events = ports.take_events();
    assert_eq!(
        after(
            &events,
            &Event::PostProcess {
                post_process: true,
                with_window: false,
            }
        )[0],
        Event::SelectionSent(SelectionUse::Context)
    );
    // The request: the selection's explanation where the context goes, the
    // selection in its tags before the transcript, the frame's rule kept.
    let message = sent(&requests.recv_timeout(LONG).unwrap());
    assert!(message.contains(SELECTED_TEXT_CONTEXT_TEXT), "{message}");
    assert!(message.contains(FRAME_EMPTY_DICTATION_RULE), "{message}");
    assert!(
        message.ends_with(&format!(
            "<selected_text>\n{COFFEE}\n</selected_text>\n\n<transcript>\n{DICTATED}\n</transcript>"
        )),
        "{message}"
    );
    // The answer goes in with the end's "Append" text.
    assert_eq!(
        selection_steps(&events),
        [
            Event::SelectionSent(SelectionUse::Context),
            Event::CursorLookedAt,
            paste(ANSWER, &values, " (sent)"),
        ]
    );
}

#[test]
fn without_send_context_the_selection_stays_home_and_history_keeps_none() {
    let (url, requests) = llm_server(vec![("200 OK", ANSWERED)]);
    let ports = FakePorts::new(answering(CursorAtEnd::SameSelection));
    let snapshot = ended(settings_at(&url, false));
    assert!(!snapshot.with_context);
    finish(&ports, snapshot);

    let events = ports.take_events();
    assert!(!events.contains(&Event::SelectionSent(SelectionUse::Context)));
    let message = sent(&requests.recv_timeout(LONG).unwrap());
    assert!(!message.contains("Ortrun"), "{message}");
    assert!(!message.contains("<selected_text>"), "{message}");
    assert_eq!(ports.entries()[0].selection, None);
}

#[test]
fn without_post_processing_the_selection_never_goes_along() {
    // The end would send context, but the dictation doesn't post-process.
    let snapshot = snapshot_with(with_end(get_default_settings(), PLAIN, "", true));
    assert!(!snapshot.post_process);
    assert!(!snapshot.with_context);
    let ports = FakePorts::new(Script {
        selection: Some(selected(COFFEE)),
        cursor_at_end: CursorAtEnd::SameSelection,
        ..Script::default()
    });
    let values = snapshot.values.clone();
    finish(&ports, snapshot);

    let events = ports.take_events();
    assert_eq!(selection_steps(&events), [paste("hello", &values, "")]);
    assert_eq!(ports.entries()[0].selection, None);
}

#[test]
fn the_text_goes_after_the_start_selection_still_selected() {
    let (url, _requests) = llm_server(vec![("200 OK", ANSWERED)]);
    let ports = FakePorts::new(answering(CursorAtEnd::SameSelection));
    let snapshot = ended(settings_at(&url, true));
    let values = snapshot.values.clone();
    finish(&ports, snapshot);

    // Collapsed to its end right before the paste, once.
    assert_eq!(
        after(&ports.take_events(), &Event::SpawnPaste)[..4],
        [
            Event::RedoLookedAt(1),
            Event::CursorLookedAt,
            Event::SelectionCollapsed(Collapsed::ByRange),
            paste(ANSWER, &values, " (sent)"),
        ]
    );
}

#[test]
fn a_moved_cursor_gets_the_text_where_it_is() {
    // Nothing selected in the selection's application, or another
    // application in front where the cursor can't be told.
    for (at_end, same_app) in [(CursorAtEnd::Caret, true), (CursorAtEnd::Unknown, false)] {
        let (url, _requests) = llm_server(vec![("200 OK", ANSWERED)]);
        let ports = FakePorts::new(Script {
            selection_app_in_front: same_app,
            ..answering(at_end)
        });
        let snapshot = ended(settings_at(&url, true));
        let values = snapshot.values.clone();
        finish(&ports, snapshot);
        assert_eq!(
            after(&ports.take_events(), &Event::SpawnPaste)[..3],
            [
                Event::RedoLookedAt(1),
                Event::CursorLookedAt,
                paste(ANSWER, &values, " (sent)"),
            ],
            "{at_end:?}"
        );
    }
    // Another text selected meanwhile: after it too, never replaced.
    let (url, _requests) = llm_server(vec![("200 OK", ANSWERED)]);
    let ports = FakePorts::new(answering(CursorAtEnd::OtherSelection));
    finish(&ports, ended(settings_at(&url, true)));
    assert!(ports
        .take_events()
        .contains(&Event::SelectionCollapsed(Collapsed::ByRange)));
}

#[test]
fn an_end_without_context_replaces_a_selection_as_before() {
    let (url, _requests) = llm_server(vec![("200 OK", ANSWERED)]);
    let ports = FakePorts::new(answering(CursorAtEnd::SameSelection));
    let snapshot = ended(settings_at(&url, false));
    let values = snapshot.values.clone();
    finish(&ports, snapshot);

    // Not a look at the cursor: the paste replaces the selection, as it did.
    assert_eq!(
        after(&ports.take_events(), &Event::SpawnPaste)[..2],
        [Event::RedoLookedAt(1), paste(ANSWER, &values, " (sent)")]
    );
}

#[test]
fn a_text_that_waits_for_the_service_moves_no_cursor() {
    for access in [Access::WithoutForService, Access::WithoutOnClipboard] {
        let (url, _requests) = llm_server(vec![("200 OK", ANSWERED)]);
        let ports = FakePorts::new(access.script(answering(CursorAtEnd::SameSelection)));
        finish(&ports, ended(access.settings(settings_at(&url, true))));
        let events = ports.take_events();
        assert!(
            events.contains(&Event::SelectionSent(SelectionUse::Context)),
            "{access:?}"
        );
        assert!(!events.contains(&Event::CursorLookedAt), "{access:?}");
        assert!(
            !events
                .iter()
                .any(|event| matches!(event, Event::SelectionCollapsed(_))),
            "{access:?}"
        );
    }
}

// ---- Never over the selection that went along (coordinator, 2026-11-30) ----

#[test]
fn a_selection_that_may_still_be_selected_and_cant_be_collapsed_stays() {
    let kept = danywhere_core::append_text::text_to_paste(ANSWER.to_string(), " (sent)");
    for (at_end, collapsed) in [
        (CursorAtEnd::SameSelection, Collapsed::NotPossible),
        (CursorAtEnd::OtherSelection, Collapsed::NotPossible),
        // Can't be told in its application: not tried, kept.
        (CursorAtEnd::Unknown, Collapsed::ByRange),
    ] {
        let (url, _requests) = llm_server(vec![("200 OK", ANSWERED)]);
        let ports = FakePorts::new(Script {
            collapsed,
            ..answering(at_end)
        });
        finish(&ports, ended(settings_at(&url, true)));
        let events = ports.take_events();
        assert!(
            !events
                .iter()
                .any(|event| matches!(event, Event::Paste { .. } | Event::PressKeys(_))),
            "{at_end:?}: {events:#?}"
        );
        assert!(
            events.contains(&Event::LeftOnClipboard(kept.clone())),
            "{at_end:?}: {events:#?}"
        );
        assert!(
            events.contains(&Event::Overlay(Overlay::OnClipboard(
                ClipboardReason::SelectionKept
            ))),
            "{at_end:?}: {events:#?}"
        );
        assert!(events.contains(&Event::SelectionDiscarded));
        assert!(events.contains(&Event::Complete(TranscriptionOutcome::Typed, SAMPLES)));
    }
}

#[test]
fn another_application_in_front_gets_the_text_as_before() {
    for (at_end, collapsed) in [
        (CursorAtEnd::Unknown, Collapsed::ByRange),
        (CursorAtEnd::OtherSelection, Collapsed::NotPossible),
    ] {
        let (url, _requests) = llm_server(vec![("200 OK", ANSWERED)]);
        let ports = FakePorts::new(Script {
            collapsed,
            selection_app_in_front: false,
            ..answering(at_end)
        });
        let snapshot = ended(settings_at(&url, true));
        let values = snapshot.values.clone();
        finish(&ports, snapshot);
        let events = ports.take_events();
        assert!(
            events.contains(&paste(ANSWER, &values, " (sent)")),
            "{at_end:?}: {events:#?}"
        );
    }
}

// ---- A rework of a selection the model saw only part of -------------------
//
// Review of 2026-12-05, finding 3: a selection longer than `CHAR_LIMIT` goes
// out cut, so the answer covers only its beginning. It goes in only where
// it replaces nothing: after the selection once that collapsed, or at a
// caret; otherwise it waits on the clipboard and the notice says why.

/// A selection one character longer than the limit, and one exactly at it.
fn over_the_limit() -> String {
    format!("{}x", "Wort ".repeat(CHAR_LIMIT / 5))
}

fn at_the_limit() -> String {
    "Wort ".repeat(CHAR_LIMIT / 5)
}

/// A rework of `selection` with [`POLITER`], answered with [`REWORKED`],
/// with the cursor `at_end`, collapsing giving `collapsed`, the selection's
/// application in front or not; the ports and their events from the end on.
fn rework_with(
    selection: &str,
    at_end: CursorAtEnd,
    collapsed: Collapsed,
    selection_app_in_front: bool,
) -> (FakePorts, Vec<Event>) {
    let (url, _requests) = llm_server(vec![("200 OK", REWORKED)]);
    let ports = FakePorts::new(Script {
        collapsed,
        selection_app_in_front,
        ..reworking(selection, POLITER, at_end)
    });
    let slot = slot();
    press(&ports, slot, true);
    ports.take_events();
    end(&ports, slot, ended(settings_at(&url, true)));
    (ports.clone(), ports.take_events())
}

/// The notice of a cut rework whose result waits on the clipboard.
fn cut_selection_kept() -> Notice {
    notice(NoticeCode::CutSelectionKept).with_detail(CHAR_LIMIT.to_string())
}

fn pasted_polite(events: &[Event]) -> bool {
    events.iter().any(|event| {
        matches!(
            event,
            Event::Paste { text, append_text, .. } if text == POLITE && append_text.is_empty()
        )
    })
}

#[test]
fn the_limit_cuts_a_selection_one_character_over_it() {
    assert_eq!(at_the_limit().chars().count(), CHAR_LIMIT);
    assert!(!selected(&at_the_limit()).truncated);
    assert_eq!(over_the_limit().chars().count(), CHAR_LIMIT + 1);
    assert!(selected(&over_the_limit()).truncated);
}

#[test]
fn a_cut_rework_that_may_still_replace_the_selection_waits_on_the_clipboard_and_says_why() {
    let long = over_the_limit();
    for (case, at_end, collapsed, same_app) in [
        // Couldn't be collapsed (a web page, a terminal on macOS).
        (
            "still selected",
            CursorAtEnd::SameSelection,
            Collapsed::NotPossible,
            true,
        ),
        (
            "other text selected",
            CursorAtEnd::OtherSelection,
            Collapsed::NotPossible,
            true,
        ),
        // Can't be told: Linux and Windows always, macOS where the
        // application gives no answer.
        (
            "can't be told",
            CursorAtEnd::Unknown,
            Collapsed::NotPossible,
            true,
        ),
        (
            "can't be told, no app known",
            CursorAtEnd::Unknown,
            Collapsed::NotPossible,
            false,
        ),
        (
            "can't be told, collapsing would work",
            CursorAtEnd::Unknown,
            Collapsed::ByRange,
            true,
        ),
        // Another application in front with a selection that stays.
        (
            "another app's selection",
            CursorAtEnd::OtherSelection,
            Collapsed::NotPossible,
            false,
        ),
    ] {
        let (ports, events) = rework_with(&long, at_end, collapsed, same_app);
        assert!(
            !pasted_polite(&events)
                && !events
                    .iter()
                    .any(|event| matches!(event, Event::Paste { .. } | Event::PressKeys(_))),
            "{case}: {events:#?}"
        );
        // The result exactly, without the end's "Append" text.
        assert!(
            events.contains(&Event::LeftOnClipboard(POLITE.to_string())),
            "{case}: {events:#?}"
        );
        assert!(
            events.contains(&Event::Raise(cut_selection_kept())),
            "{case}: {events:#?}"
        );
        assert!(events.contains(&Event::SelectionDiscarded), "{case}");
        assert!(
            events.contains(&Event::Complete(TranscriptionOutcome::Typed, SAID)),
            "{case}: {events:#?}"
        );
        // History keeps the result, to insert it from there too.
        assert_eq!(
            ports.entries()[0].post_processed_text.as_deref(),
            Some(POLITE),
            "{case}"
        );
    }
}

#[test]
fn a_cut_rework_goes_in_after_the_selection_once_collapsed() {
    for (at_end, same_app) in [
        (CursorAtEnd::SameSelection, true),
        (CursorAtEnd::OtherSelection, true),
        (CursorAtEnd::OtherSelection, false),
    ] {
        let (_, events) = rework_with(&over_the_limit(), at_end, Collapsed::ByRange, same_app);
        let steps = selection_steps(&events);
        assert_eq!(steps.len(), 4, "{at_end:?}: {steps:#?}");
        assert_eq!(
            steps[..3],
            [
                Event::SelectionSent(SelectionUse::Rework),
                Event::CursorLookedAt,
                Event::SelectionCollapsed(Collapsed::ByRange),
            ],
            "{at_end:?}"
        );
        assert!(pasted_polite(&steps[3..]), "{at_end:?}: {steps:#?}");
        assert!(!events.contains(&Event::Raise(cut_selection_kept())));
    }
}

#[test]
fn a_cut_rework_goes_to_a_caret_where_nothing_is_selected_any_more() {
    for same_app in [true, false] {
        let (_, events) = rework_with(
            &over_the_limit(),
            CursorAtEnd::Caret,
            Collapsed::NotPossible,
            same_app,
        );
        let steps = selection_steps(&events);
        assert_eq!(
            steps[..2],
            [
                Event::SelectionSent(SelectionUse::Rework),
                Event::CursorLookedAt,
            ],
            "{same_app}"
        );
        assert!(pasted_polite(&steps[2..]), "{same_app}: {steps:#?}");
        assert!(!events.contains(&Event::Raise(cut_selection_kept())));
    }
}

#[test]
fn a_rework_of_a_selection_at_the_limit_replaces_it_as_before() {
    // The model saw all of it: no look at the cursor, no collapse, also
    // where collapsing wouldn't work.
    for at_end in [CursorAtEnd::SameSelection, CursorAtEnd::Unknown] {
        let (_, events) = rework_with(&at_the_limit(), at_end, Collapsed::NotPossible, true);
        let steps = selection_steps(&events);
        assert_eq!(steps.len(), 2, "{at_end:?}: {steps:#?}");
        assert_eq!(steps[0], Event::SelectionSent(SelectionUse::Rework));
        assert!(pasted_polite(&steps[1..]), "{at_end:?}: {steps:#?}");
        assert!(!events.contains(&Event::Raise(cut_selection_kept())));
    }
}

#[test]
fn a_cut_selection_sent_as_context_is_treated_as_before() {
    // Context never replaces the selection, cut or not: after it once
    // collapsed, else on the clipboard with the "On the clipboard" notice.
    let long = over_the_limit();
    let script = |at_end, collapsed| Script {
        selection: Some(selected(&long)),
        collapsed,
        ..answering(at_end)
    };
    let (url, _requests) = llm_server(vec![("200 OK", ANSWERED)]);
    let ports = FakePorts::new(script(CursorAtEnd::SameSelection, Collapsed::ByRange));
    let snapshot = ended(settings_at(&url, true));
    let values = snapshot.values.clone();
    finish(&ports, snapshot);
    let events = ports.take_events();
    assert!(events.contains(&Event::SelectionCollapsed(Collapsed::ByRange)));
    assert!(
        events.contains(&paste(ANSWER, &values, " (sent)")),
        "{events:#?}"
    );

    let (url, _requests) = llm_server(vec![("200 OK", ANSWERED)]);
    let ports = FakePorts::new(script(CursorAtEnd::SameSelection, Collapsed::NotPossible));
    finish(&ports, ended(settings_at(&url, true)));
    let events = ports.take_events();
    assert!(
        !events
            .iter()
            .any(|event| matches!(event, Event::Paste { .. })),
        "{events:#?}"
    );
    assert!(events.contains(&Event::Overlay(Overlay::OnClipboard(
        ClipboardReason::SelectionKept
    ))));
    assert!(!events.contains(&Event::Raise(cut_selection_kept())));
}

// ---- History -----------------------------------------------------------------

#[test]
fn history_keeps_the_selection_and_marks_it_sent() {
    let (url, _requests) = llm_server(vec![("200 OK", ANSWERED)]);
    let ports = FakePorts::new(answering(CursorAtEnd::Caret));
    let before = chrono::Utc::now().timestamp();
    finish(&ports, ended(settings_at(&url, true)));

    let entry = &ports.entries()[0];
    let selection = entry
        .selection
        .clone()
        .expect("the selection that went along");
    let sent_at = selection.sent_at.expect("sent");
    assert!(sent_at >= before && sent_at <= chrono::Utc::now().timestamp());
    assert_eq!(selection, kept(COFFEE, Some(sent_at)));
    // Its ✨ step says it ran with the selection as context.
    let steps: Vec<_> = entry
        .versions
        .iter()
        .flat_map(|version| &version.steps)
        .filter(|step| step.by == danywhere_core::history_versions::VersionAuthor::Ai)
        .map(|step| step.selection)
        .collect();
    assert_eq!(steps, [Some(SelectionUse::Context)]);
    // The frontend heard of it.
    assert!(ports.take_events().contains(&Event::HistoryUpdated(1)));
}

#[test]
fn a_failed_post_processing_keeps_the_selection_unsent() {
    // Not set up: nothing leaves the computer.
    let (url, requests) = llm_server(vec![("200 OK", ANSWERED)]);
    let mut settings = settings_at(&url, true);
    settings.post_process_setup.finished = false;
    settings.post_process_api_keys.clear();
    let ports = FakePorts::new(answering(CursorAtEnd::SameSelection));
    let snapshot = ended(settings);
    let values = snapshot.values.clone();
    finish(&ports, snapshot);

    let events = ports.take_events();
    assert!(requests.recv_timeout(Duration::from_millis(300)).is_err());
    // The transcript goes in as heard, after the selection.
    assert_eq!(
        selection_steps(&events)[1..],
        [
            Event::CursorLookedAt,
            Event::SelectionCollapsed(Collapsed::ByRange),
            paste(DICTATED, &values, " (sent)"),
        ]
    );
    assert_eq!(ports.entries()[0].selection, Some(kept(COFFEE, None)));
}

// ---- Plausibility --------------------------------------------------------

#[test]
fn an_answer_that_is_no_text_goes_in_as_heard_and_says_why() {
    // ERNIE's "naepsa" for "ja Donnerstag passt mir" (measurement, A4).
    let (url, _requests) = llm_server(vec![(
        "200 OK",
        r#"{"choices":[{"message":{"content":"naepsa"}}]}"#,
    )]);
    let ports = FakePorts::new(answering(CursorAtEnd::Caret));
    let snapshot = ended(settings_at(&url, true));
    let values = snapshot.values.clone();
    finish(&ports, snapshot);

    let events = ports.take_events();
    assert!(
        events.contains(&paste(DICTATED, &values, " (sent)")),
        "{events:#?}"
    );
    assert!(
        events.contains(&Event::Raise(post_process_failed("implausible-reply"))),
        "{events:#?}"
    );
    let entry = &ports.entries()[0];
    assert_eq!(entry.post_processed_text, None);
    assert_eq!(entry.transcription_text, DICTATED);
}

// ---- Reworked --------------------------------------------------------------

#[test]
fn an_instruction_alone_reworks_the_selection_and_the_result_replaces_it() {
    let (ports, events, request) = rework(CURT, CursorAtEnd::SameSelection, REWORKED, Access::With);

    // The request: the rework's frame and block, the selection in its tags
    // before an empty transcript.
    let message = sent(&request.expect("a request"));
    assert!(message.starts_with(&frame_text(true)), "{message}");
    assert!(message.contains(REWORK_EMPTY_DICTATION_RULE), "{message}");
    assert!(!message.contains(FRAME_EMPTY_DICTATION_RULE), "{message}");
    assert!(message.contains(SELECTED_TEXT_REWORK_TEXT), "{message}");
    assert!(
        message.ends_with(&format!(
            "</spoken_instruction>\n\n<selected_text>\n{CURT}\n</selected_text>\n\n<transcript>\n\n</transcript>"
        )),
        "{message}"
    );
    // The result replaces the selection: no look at the cursor, no collapse.
    assert_eq!(ports.entries().len(), 1);
    let steps = selection_steps(&events);
    assert_eq!(steps.len(), 2, "{steps:?}");
    assert_eq!(steps[0], Event::SelectionSent(SelectionUse::Rework));
    assert!(
        matches!(&steps[1], Event::Paste { text, .. } if text == POLITE),
        "{steps:?}"
    );
    // History: nothing dictated, the result, the selection sent.
    let entry = &ports.entries()[0];
    assert_eq!(entry.transcription_text, "");
    assert_eq!(entry.post_processed_text.as_deref(), Some(POLITE));
    assert_eq!(entry.spoken_instruction.as_deref(), Some(POLITER));
    let selection = entry.selection.clone().expect("the reworked selection");
    assert_eq!(selection, kept(CURT, selection.sent_at));
    assert!(selection.sent_at.is_some());
}

#[test]
fn a_rework_appends_no_text() {
    // The end appends " (sent)"; the result replaces the selection exactly.
    let (ports, events, _) = rework(CURT, CursorAtEnd::SameSelection, REWORKED, Access::With);
    assert_eq!(ports.entries()[0].id, 1);
    assert!(
        events.iter().any(|event| matches!(
            event,
            Event::Paste { text, append_text, .. } if text == POLITE && append_text.is_empty()
        )),
        "{events:#?}"
    );
    // Also where it goes on the clipboard.
    let (_, events, _) = rework(
        CURT,
        CursorAtEnd::SameSelection,
        REWORKED,
        Access::WithoutOnClipboard,
    );
    assert!(
        events.contains(&Event::LeftOnClipboard(POLITE.to_string())),
        "{events:#?}"
    );
}

#[test]
fn a_rework_whose_answer_is_no_text_inserts_nothing_and_leaves_the_selection() {
    // ERNIE's "placeholder" for a rework (measurement, B3 korrigieren).
    let (ports, events, _) = rework(
        CURT,
        CursorAtEnd::SameSelection,
        r#"{"choices":[{"message":{"content":"placeholder"}}]}"#,
        Access::With,
    );
    assert_eq!(
        selection_steps(&events),
        [Event::SelectionSent(SelectionUse::Rework)]
    );
    assert!(!events.contains(&Event::SpawnPaste), "{events:#?}");
    assert_eq!(
        events[events.len() - 4..],
        [
            Event::Raise(rework_failed("implausible-reply")),
            Event::Tray(TrayIconState::Idle),
            Event::Complete(TranscriptionOutcome::Failed, SAID),
            Event::Finished,
        ]
    );
    // History keeps the dictation, with its selection, sent.
    let entry = &ports.entries()[0];
    assert_eq!(entry.post_processed_text, None);
    assert!(entry.selection.as_ref().and_then(|s| s.sent_at).is_some());
}

#[test]
fn a_rework_redone_for_another_applications_profile_that_fails_inserts_nothing() {
    // The review of 2026-11-30: the redo for the profile of the application
    // in front skipped the guard of a failed rework, so its empty text
    // replaced the selection.
    let (url, _requests) = llm_server(vec![("200 OK", REWORKED)]);
    let settings = settings_at(&url, true);
    let snapshot = ended(settings.clone());
    let failure = danywhere_core::post_process_failure::PostProcessFailure::new(
        &settings,
        danywhere_core::post_process_failure::FailureReason::Unreachable,
    );
    let ports = FakePorts::new(Script {
        redo: Some(redo_into_other(&snapshot.values, Some(""), Some(failure))),
        ..reworking(CURT, POLITER, CursorAtEnd::SameSelection)
    });
    let slot = slot();
    press(&ports, slot, true);
    ports.take_events();
    end(&ports, slot, snapshot);
    let events = ports.take_events();
    assert!(events.contains(&Event::RedoLookedAt(1)), "{events:#?}");
    assert!(
        !events
            .iter()
            .any(|event| matches!(event, Event::Paste { .. } | Event::LeftOnClipboard(_))),
        "{events:#?}"
    );
    assert!(
        events.contains(&Event::Raise(rework_failed("unreachable"))),
        "{events:#?}"
    );
    assert!(
        events.contains(&Event::Complete(TranscriptionOutcome::Failed, SAID)),
        "{events:#?}"
    );
    assert!(events.contains(&Event::SelectionDiscarded), "{events:#?}");
}

#[test]
fn a_failed_rework_inserts_nothing_and_says_the_selection_stays() {
    let ports = FakePorts::new(reworking(CURT, POLITER, CursorAtEnd::SameSelection));
    let slot = slot();
    press(&ports, slot, true);
    ports.take_events();
    end(&ports, slot, ended(settings_at(&no_server(), true)));
    let events = ports.take_events();
    assert!(!events.contains(&Event::SpawnPaste), "{events:#?}");
    assert!(
        events.contains(&Event::Raise(rework_failed("unreachable"))),
        "{events:#?}"
    );
}

// ---- Done with the selection -------------------------------------------------
//
// The review of 2026-11-30: a read nobody takes stayed waited for, so a late
// ⌘C could still come after the dictation ended. Every end that takes no
// selection is done with it at once; the others once the text is in.

/// Where the flow was done with the selection among `events`.
fn discarded(events: &[Event]) -> Vec<usize> {
    events
        .iter()
        .enumerate()
        .filter(|(_, event)| **event == Event::SelectionDiscarded)
        .map(|(at, _)| at)
        .collect()
}

#[test]
fn an_end_that_takes_no_selection_is_done_with_it_at_once() {
    let silence = Recording {
        samples: Vec::new(),
        input_silent: false,
        speech: false,
    };
    for (case, script) in [
        (
            "nothing recorded",
            Script {
                recording: Some(silence),
                ..Script::default()
            },
        ),
        (
            "no recording",
            Script {
                recording: None,
                ..Script::default()
            },
        ),
        (
            "Escape",
            Script {
                cancel_at: Some(CancelAt::Recording),
                ..Script::default()
            },
        ),
        (
            "History's instruction field",
            Script {
                field_waiting: true,
                ..Script::default()
            },
        ),
        (
            "the transcription failed",
            Script {
                transcription: Err("the model failed".to_string()),
                ..Script::default()
            },
        ),
    ] {
        let ports = FakePorts::new(Script {
            selection: Some(selected(COFFEE)),
            ..script
        });
        finish(&ports, snapshot_with(get_default_settings()));
        let events = ports.take_events();
        let done = discarded(&events);
        assert!(!done.is_empty(), "{case}: {events:#?}");
        // Before anything is transcribed, where nothing could take it.
        if case != "the transcription failed" {
            assert!(
                !events[..done[0]]
                    .iter()
                    .any(|event| matches!(event, Event::Transcribe { .. })),
                "{case}: {events:#?}"
            );
        }
    }
}

#[test]
fn an_instruction_with_nothing_heard_is_done_with_the_selection() {
    let ports = FakePorts::new(Script {
        recording: Some(tone(0)),
        ..reworking(CURT, POLITER, CursorAtEnd::SameSelection)
    });
    let slot = slot();
    press(&ports, slot, true);
    ports.take_events();
    end(&ports, slot, ended(settings_at(&no_server(), true)));
    let events = ports.take_events();
    assert!(!discarded(&events).is_empty(), "{events:#?}");
}

#[test]
fn a_dictation_is_done_with_its_selection_once_its_text_is_in() {
    let (url, _requests) = llm_server(vec![("200 OK", ANSWERED)]);
    let ports = FakePorts::new(answering(CursorAtEnd::SameSelection));
    let snapshot = ended(settings_at(&url, true));
    let values = snapshot.values.clone();
    finish(&ports, snapshot);
    let events = ports.take_events();
    let pasted = events
        .iter()
        .position(|event| *event == paste(ANSWER, &values, " (sent)"))
        .expect("pasted");
    assert_eq!(discarded(&events), [pasted + 1], "{events:#?}");
}

#[test]
fn a_failed_rework_is_done_with_the_selection() {
    let ports = FakePorts::new(reworking(CURT, POLITER, CursorAtEnd::SameSelection));
    let slot = slot();
    press(&ports, slot, true);
    ports.take_events();
    end(&ports, slot, ended(settings_at(&no_server(), true)));
    let events = ports.take_events();
    let raised = events
        .iter()
        .position(|event| *event == Event::Raise(rework_failed("unreachable")))
        .expect("the rework's notice");
    assert_eq!(discarded(&events), [raised - 1], "{events:#?}");
}

// ---- An instruction alone without a selection ------------------------------
//
// Sidecar note `qa/2026-12-01_1125_auftrag-markierung-ohne-bedienungshilfen.md`,
// way D: where no selection went along (an end without context, Windows,
// Linux, macOS without Accessibility, or nothing selected), an instruction
// alone still asks for a text of its own (F5 i); when nothing comes back, a
// notice says why instead of silence.

/// What a model answered for an instruction alone without its selection:
/// nothing, or no text (`reply_check`).
const NOTHING: &str = r#"{"choices":[{"message":{"content":""}}]}"#;
const NO_TEXT: &str = r#"{"choices":[{"message":{"content":"placeholder"}}]}"#;

/// [`POLITER`] spoken alone with `selection` read at the start (`None`:
/// nothing selected, or nothing read), ended with the post-processing end
/// of [`settings_at`] in `access`, sending context if `send_context`,
/// answered with `answer` (`None`: no provider to reach); the ports and
/// their events from the end on.
fn instruction_alone(
    selection: Option<SelectedText>,
    send_context: bool,
    access: Access,
    answer: Option<&'static str>,
) -> (FakePorts, Vec<Event>) {
    let url = match answer {
        Some(answer) => llm_server(vec![("200 OK", answer)]).0,
        None => no_server(),
    };
    let ports = FakePorts::new(access.script(Script {
        selection,
        ..reworking(CURT, POLITER, CursorAtEnd::Unknown)
    }));
    let slot = slot();
    press(&ports, slot, send_context);
    ports.take_events();
    end(
        &ports,
        slot,
        ended(access.settings(settings_at(&url, send_context))),
    );
    (ports.clone(), ports.take_events())
}

/// The notice of an instruction alone that got no text back, without a
/// selection for `why`.
fn gave_no_text(why: &str) -> Notice {
    notice(NoticeCode::InstructionGaveNoText).with_detail(why.to_string())
}

/// Whether `events` raised the notice of a missing selection.
fn raised_gave_no_text(events: &[Event]) -> bool {
    events.iter().any(
        |event| matches!(event, Event::Raise(notice) if notice.code == NoticeCode::InstructionGaveNoText),
    )
}

#[test]
fn an_instruction_alone_without_a_selection_that_gets_nothing_says_why() {
    // Only macOS reads the selection; the test runs on every system.
    let (with, without) = if cfg!(target_os = "macos") {
        ("nothing-selected", "without-accessibility")
    } else {
        ("not-read-here", "not-read-here")
    };
    for (case, selection, send_context, access, answer, why) in [
        ("nothing back", None, true, Access::With, NOTHING, with),
        ("no text back", None, true, Access::With, NO_TEXT, with),
        (
            "without Accessibility",
            None,
            true,
            Access::WithoutForService,
            NOTHING,
            without,
        ),
        // Read at the start, since another end sends context, but this
        // one doesn't.
        (
            "an end without context",
            Some(selected(CURT)),
            false,
            Access::With,
            NOTHING,
            "end-sends-no-context",
        ),
    ] {
        let read = selection.is_some();
        let (ports, events) = instruction_alone(selection, send_context, access, Some(answer));
        assert!(!events.contains(&Event::SpawnPaste), "{case}: {events:#?}");
        assert_eq!(
            events[events.len() - 4..],
            [
                Event::Raise(gave_no_text(why)),
                Event::Tray(TrayIconState::Idle),
                Event::Complete(TranscriptionOutcome::Empty, SAID),
                Event::Finished,
            ],
            "{case}: {events:#?}"
        );
        // Done with a selection that was read, before the notice.
        if read {
            let raised = events.len() - 4;
            assert_eq!(discarded(&events), [raised - 1], "{case}: {events:#?}");
        }
        // History keeps it as it keeps every recorded dictation that ends
        // without text: the instruction with its audio, to redo it there.
        let entry = &ports.entries()[0];
        assert_eq!(entry.transcription_text, "", "{case}");
        assert_eq!(entry.post_processed_text, None, "{case}");
        assert_eq!(entry.spoken_instruction.as_deref(), Some(POLITER), "{case}");
        assert!(entry.spoken_instruction_file.is_some(), "{case}");
        assert_eq!(entry.selection, None, "{case}");
    }
}

#[test]
fn the_reason_follows_the_tests_answer_for_accessibility_not_the_macs() {
    // The fakes take macOS's answer from the test (`with_system_trusted`),
    // never from the system itself: a CI runner without Accessibility and
    // a Mac with it give the same results.
    use danywhere_core::accessibility_choice::testing::with_system_trusted;
    let why = |trusted| {
        with_system_trusted(trusted, || {
            let (_, events) = instruction_alone(None, true, Access::With, Some(NOTHING));
            events.into_iter().find_map(|event| match event {
                Event::Raise(notice) if notice.code == NoticeCode::InstructionGaveNoText => {
                    notice.detail
                }
                _ => None,
            })
        })
    };
    let (granted, not_granted) = if cfg!(target_os = "macos") {
        ("nothing-selected", "without-accessibility")
    } else {
        ("not-read-here", "not-read-here")
    };
    assert_eq!(why(true).as_deref(), Some(granted), "granted");
    assert_eq!(why(false).as_deref(), Some(not_granted), "not granted");
}

#[test]
fn an_instruction_alone_that_asks_for_a_text_of_its_own_still_gets_it() {
    // F5 i (user, 2026-11-26): "write a polite no", nothing dictated and
    // nothing selected, with an end that sends context.
    let (ports, events) = instruction_alone(None, true, Access::With, Some(ANSWERED));
    assert!(
        events
            .iter()
            .any(|event| matches!(event, Event::Paste { text, .. } if text == ANSWER)),
        "{events:#?}"
    );
    assert!(!raised_gave_no_text(&events), "{events:#?}");
    assert_eq!(
        ports.entries()[0].post_processed_text.as_deref(),
        Some(ANSWER)
    );
}

#[test]
fn a_failed_post_processing_is_not_blamed_on_the_selection() {
    // The provider can't be reached: the selection isn't why nothing came.
    let (_, events) = instruction_alone(None, true, Access::With, None);
    assert!(!events.contains(&Event::SpawnPaste), "{events:#?}");
    assert!(!raised_gave_no_text(&events), "{events:#?}");
}

#[test]
fn a_dictated_text_without_a_selection_says_nothing_of_it() {
    // Dictated, with an end that sends context and nothing selected: the
    // model's empty answer leaves the transcript, as before.
    let (url, _requests) = llm_server(vec![("200 OK", NOTHING)]);
    let ports = FakePorts::new(Script {
        selection: None,
        ..answering(CursorAtEnd::Caret)
    });
    finish(&ports, ended(settings_at(&url, true)));
    let events = ports.take_events();
    assert!(!raised_gave_no_text(&events), "{events:#?}");
}

// ---- The overlay -----------------------------------------------------------

#[test]
fn the_overlay_shows_at_the_cut_whether_the_selection_goes_along() {
    for sends in [true, false] {
        let ports = FakePorts::new(reworking(CURT, POLITER, CursorAtEnd::Unknown));
        press(&ports, slot(), sends);
        assert_eq!(
            ports.take_events()[..4],
            [
                Event::SplitRecording,
                Event::InstructionSound,
                Event::Overlay(Overlay::Instruction {
                    text_ready: false,
                    heard: None,
                }),
                Event::SendsContext(sends),
            ],
            "{sends}"
        );
    }
    // What the app's cut decides: the instruction key's "Send Context",
    // unless the profile never post-processes.
    let mut values = ProfileValues::from_settings(&post_process_settings(""));
    values.instruction_keys = vec![EndKey {
        id: KEY.to_string(),
        name: String::new(),
        shortcut: "tab".to_string(),
        append_text: String::new(),
        send_context: true,
        post_processes: false,
        prompt_id: String::new(),
        send_collected_context: true,
    }];
    assert!(sends_context_at_the_cut(&values, KEY));
    assert!(!sends_context_at_the_cut(
        &values,
        "instruction_1795300000009"
    ));
    let mut never = values.clone();
    never.post_process_mode = danywhere_core::settings::PostProcessMode::Never;
    assert!(!sends_context_at_the_cut(&never, KEY));
    values.instruction_keys[0].send_context = false;
    assert!(!sends_context_at_the_cut(&values, KEY));
}

// ---- Without Accessibility (sidecar note 2026-12-01_1125) ----------------

/// `text` selected in TextEdit, all of it, read through DanyWhere's input
/// method without Accessibility.
fn read_by_input_method(text: &str) -> SelectedText {
    SelectedText::new(
        text,
        danywhere_core::text_selection::SelectionSource::InputMethod,
        ("com.apple.TextEdit", "TextEdit"),
        Some(danywhere_core::text_selection::SelectionAnchor {
            pid: 4242,
            range: Some(TextRange {
                location: 0,
                length: text.encode_utf16().count(),
            }),
            handle: None,
        }),
    )
    .expect("a test selection has text")
}

/// `script` without Accessibility, DanyWhere's input source added and
/// inserting, with `selection` read through it.
fn through_input_method(script: Script, selection: &str) -> Script {
    Access::WithoutForService.script(Script {
        input_method_added: true,
        input_method_insert: danywhere_core::insertion::testing::inserted(),
        selection: Some(read_by_input_method(selection)),
        cursor_at_end: CursorAtEnd::Unknown,
        ..script
    })
}

/// The input method's calls among `events`.
fn input_method_calls(events: &[Event]) -> Vec<danywhere_core::insertion::testing::ImCall> {
    events
        .iter()
        .filter_map(|event| match event {
            Event::InputMethod(call) => Some(call.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn without_accessibility_the_text_goes_in_after_the_selection_through_the_input_method() {
    use danywhere_core::insertion::testing::ImCall;
    let (url, _requests) = llm_server(vec![("200 OK", ANSWERED)]);
    let ports = FakePorts::new(through_input_method(
        answering(CursorAtEnd::Unknown),
        COFFEE,
    ));
    finish(
        &ports,
        ended(Access::WithoutForService.settings(settings_at(&url, true))),
    );

    let events = ports.take_events();
    assert!(events.contains(&Event::SelectionSent(SelectionUse::Context)));
    // No look at the cursor and no collapse: they need Accessibility. The
    // input method puts the text right after the selection, which stays.
    assert!(!events.contains(&Event::CursorLookedAt), "{events:#?}");
    assert!(
        !events.iter().any(|event| matches!(
            event,
            Event::SelectionCollapsed(_) | Event::LeftOnClipboard(_)
        )),
        "{events:#?}"
    );
    let calls = input_method_calls(&events);
    assert!(
        calls.contains(&ImCall::InsertAfterSelection(format!("{ANSWER} (sent)"))),
        "{calls:?}"
    );
    assert!(
        !calls.iter().any(|call| matches!(call, ImCall::Insert(_))),
        "{calls:?}"
    );
}

#[test]
fn without_accessibility_a_reworked_selection_is_replaced_through_the_input_method() {
    use danywhere_core::insertion::testing::ImCall;
    for (selection, after) in [
        (CURT.to_string(), false),
        // Cut to the limit: the model saw only part of it, so it stays.
        ("Wort ".repeat(CHAR_LIMIT / 5 + 1), true),
    ] {
        let (url, _requests) = llm_server(vec![("200 OK", REWORKED)]);
        let ports = FakePorts::new(through_input_method(
            reworking(&selection, POLITER, CursorAtEnd::Unknown),
            &selection,
        ));
        let slot = slot();
        press(&ports, slot, true);
        ports.take_events();
        end(
            &ports,
            slot,
            ended(Access::WithoutForService.settings(settings_at(&url, true))),
        );
        let events = ports.take_events();
        assert!(events.contains(&Event::SelectionSent(SelectionUse::Rework)));
        assert!(!events.contains(&Event::CursorLookedAt), "{events:#?}");
        let expected = if after {
            ImCall::InsertAfterSelection(POLITE.to_string())
        } else {
            ImCall::Insert(POLITE.to_string())
        };
        let calls = input_method_calls(&events);
        assert!(calls.contains(&expected), "{after}: {calls:?}");
    }
}
