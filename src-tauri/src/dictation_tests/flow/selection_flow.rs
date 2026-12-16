//! DanyWhere: a dictation and a spoken instruction no longer look at what
//! is selected (user, 2026-12-16: "während des Diktats oder einer Anweisung
//! sollte die Markierung nicht beachtet werden"); "Add to Context" and "Add to Text" are
//! the ways a selection goes along, as a piece. The fake platform here
//! still has a selection in the field, read as it was read before: the flow
//! never asks for it, the request is the one without it, and the text goes
//! in with the same calls. An instruction alone that comes to nothing says
//! so without speaking of a selection. Fakes as in the other flow tests,
//! real History and real post-processing against a local server.

use super::collected_context_flow::{collection_in, taking, with_boxes};
use super::*;
use crate::dictation_tests::fakes::CancelAt;
use danywhere_core::context_collection::{CollectedPieces, NoCollection};
use danywhere_core::context_keys::ADD_TEXT_BINDING;
use danywhere_core::dictation_flow::instruction::{begin, Cut, InstructionSlot};
use danywhere_core::text_selection::{
    Collapsed, CursorAtEnd, SelectedText, SelectionAnchor, SelectionSource, TextRange,
};

const LONG: Duration = Duration::from_secs(10);

/// What is selected in TextEdit when the recording starts.
const COFFEE: &str = "Hallo! Hättest du nächste Woche Zeit für einen Kaffee? Ich könnte Dienstag oder Donnerstag am Nachmittag. Liebe Grüße, Ortrun";

/// What is dictated.
const DICTATED: &str = "ja Donnerstag passt mir";

/// A spoken instruction alone.
const POLITER: &str = "mach das höflicher";

/// The provider's answers: a text, nothing, and no text (`reply_check`).
const ANSWERED: &str = r#"{"choices":[{"message":{"content":"Ja, Donnerstag passt mir."}}]}"#;
const NOTHING: &str = r#"{"choices":[{"message":{"content":""}}]}"#;
const NO_TEXT: &str = r#"{"choices":[{"message":{"content":"placeholder"}}]}"#;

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

/// `text` selected, read through DanyWhere's input method without
/// Accessibility.
fn read_by_input_method(text: &str) -> SelectedText {
    SelectedText::new(
        text,
        SelectionSource::InputMethod,
        ("com.apple.TextEdit", "TextEdit"),
        Some(SelectionAnchor {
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

fn slot() -> &'static InstructionSlot {
    Box::leak(Box::new(InstructionSlot::new()))
}

fn tone(len: usize) -> Recording {
    Recording {
        samples: vec![0.1; len],
        input_silent: false,
        speech: len > 0,
        timeline: Default::default(),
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
            settings: AppSettings::default(),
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

/// What a dictation did, to compare a run with a selection in the field
/// with one without.
#[derive(Debug)]
struct Run {
    /// Every request the provider got.
    requests: Vec<serde_json::Value>,
    /// What the person would notice of the text going in, and the notices.
    delivered: Vec<Event>,
    /// The flow's calls that ask for a selection.
    selection_calls: Vec<&'static str>,
    /// History's entries' selection.
    kept: Vec<Option<danywhere_core::history_entry::EntrySelection>>,
}

/// The events of `events` that say where the text went and how, and what
/// was said: what the selection decided before.
fn delivered(events: &[Event]) -> Vec<Event> {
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
                    | Event::PutOnClipboard(_)
                    | Event::ServiceInserted(_)
                    | Event::InputMethod(_)
                    | Event::KeyWindow
                    | Event::PressKeys(_)
                    | Event::Raise(_)
                    | Event::RaiseWithoutOverlay(_)
                    | Event::Complete(..)
            )
        })
        .map(|event| match event {
            // The provider's address in the values is the stub's, a port of
            // its own in each run: the values themselves are the same.
            Event::Paste {
                text, append_text, ..
            } => Event::Paste {
                text: text.clone(),
                values: None,
                append_text: append_text.clone(),
            },
            other => other.clone(),
        })
        .collect()
}

/// A dictation of [`DICTATED`] (or, with `instruction`, nothing dictated
/// and [`POLITER`] spoken after the instruction key), with `selection` in
/// the field, played in `access` with the cursor `at_end`, post-processed
/// at a provider that answers `answer`, its end sending context if
/// `send_context`, with DanyWhere's input source added if `input_method`.
fn run(
    selection: Option<SelectedText>,
    input_method: bool,
    instruction: bool,
    access: Access,
    at_end: CursorAtEnd,
    send_context: bool,
    answer: &'static str,
) -> Run {
    let (url, requests) = llm_server(vec![("200 OK", answer)]);
    let mut script = Script {
        transcription: Ok(DICTATED.to_string()),
        selection,
        cursor_at_end: at_end,
        collapsed: Collapsed::ByRange,
        ..Script::default()
    };
    if instruction {
        // DanyWhere: the text dictated before the instruction's key, which
        // it works on; with nothing at all to work on nothing would go out
        // (`nothing_back::nothing_to_work_on`).
        script = Script {
            split: Some(tone(SAID)),
            recording: Some(tone(SAID)),
            instruction: Ok(POLITER.to_string()),
            ..script
        };
    }
    if input_method {
        script = Script {
            input_method_added: true,
            input_method_insert: danywhere_core::insertion::testing::inserted(),
            ..script
        };
    }
    let ports = FakePorts::new(access.script(script));
    let snapshot = ended(access.settings(settings_at(&url, send_context)));
    if instruction {
        let slot = slot();
        press(&ports, slot, send_context);
        end(&ports, slot, snapshot);
    } else {
        finish(&ports, snapshot);
    }
    let events = ports.take_events();
    Run {
        requests: requests.try_iter().collect(),
        delivered: delivered(&events),
        selection_calls: ports.selection_calls(),
        kept: ports
            .entries()
            .into_iter()
            .map(|entry| entry.selection)
            .collect(),
    }
}

/// Runs each case with the selection `in_field` and without one, and
/// expects the same of both, and no call for a selection.
fn same_with_and_without(in_field: fn(&str) -> SelectedText, access: Access) {
    let input_method = in_field(COFFEE).source == SelectionSource::InputMethod;
    for instruction in [false, true] {
        for send_context in [true, false] {
            for at_end in [
                CursorAtEnd::SameSelection,
                CursorAtEnd::OtherSelection,
                CursorAtEnd::Caret,
            ] {
                let case = format!(
                    "{access:?}, instruction {instruction}, context {send_context}, {at_end:?}"
                );
                let with = run(
                    Some(in_field(COFFEE)),
                    input_method,
                    instruction,
                    access,
                    at_end,
                    send_context,
                    ANSWERED,
                );
                let without = run(
                    None,
                    input_method,
                    instruction,
                    access,
                    at_end,
                    send_context,
                    ANSWERED,
                );
                assert_eq!(with.selection_calls, Vec::<&str>::new(), "{case}");
                assert_eq!(without.selection_calls, Vec::<&str>::new(), "{case}");
                assert_eq!(with.requests.len(), 1, "{case}: {with:#?}");
                assert_eq!(with.requests, without.requests, "{case}");
                assert!(
                    !with.requests[0].to_string().contains("Kaffee"),
                    "{case}: {}",
                    with.requests[0]
                );
                assert_eq!(with.delivered, without.delivered, "{case}");
                // Without Accessibility and without the input source, the
                // text waits for the service: nothing goes in by itself.
                let waits = access == Access::WithoutForService && !input_method;
                assert!(
                    waits
                        || with.delivered.iter().any(|event| matches!(
                            event,
                            Event::Paste { .. }
                                | Event::LeftOnClipboard(_)
                                | Event::ServiceInserted(_)
                                | Event::InputMethod(_)
                        )),
                    "{case}: the text went somewhere: {:#?}",
                    with.delivered
                );
                assert_eq!(with.kept, vec![None], "{case}");
            }
        }
    }
}

#[test]
fn a_selection_in_the_field_changes_neither_the_request_nor_the_insertion() {
    for access in ACCESS {
        same_with_and_without(selected, access);
    }
}

#[test]
fn a_selection_the_input_method_would_read_changes_nothing_either() {
    same_with_and_without(read_by_input_method, Access::WithoutForService);
}

#[test]
fn a_dictation_without_post_processing_asks_for_no_selection() {
    let ports = FakePorts::new(Script {
        selection: Some(selected(COFFEE)),
        cursor_at_end: CursorAtEnd::SameSelection,
        ..Script::default()
    });
    finish(&ports, snapshot_with(get_default_settings()));
    let events = ports.take_events();
    assert_eq!(ports.selection_calls(), Vec::<&str>::new(), "{events:#?}");
    assert!(
        events
            .iter()
            .any(|event| matches!(event, Event::Paste { text, .. } if text == "hello")),
        "{events:#?}"
    );
}

#[test]
fn a_cancelled_dictation_asks_for_no_selection() {
    for at in [
        CancelAt::Recording,
        CancelAt::Transcribing,
        CancelAt::PostProcessing,
        CancelAt::AfterPostProcessing,
        CancelAt::Hook,
        CancelAt::PasteThread,
    ] {
        let (url, _requests) = llm_server(vec![("200 OK", ANSWERED)]);
        let ports = FakePorts::new(Script {
            transcription: Ok(DICTATED.to_string()),
            selection: Some(selected(COFFEE)),
            cursor_at_end: CursorAtEnd::SameSelection,
            cancel_at: Some(at),
            ..Script::default()
        });
        finish(&ports, ended(settings_at(&url, true)));
        assert_eq!(ports.selection_calls(), Vec::<&str>::new(), "{at:?}");
    }
}

// ---- An instruction alone that comes to nothing ---------------------------

/// [`POLITER`] spoken alone, nothing dictated, with a selection in the
/// field, ended with `snapshot` (made from settings at `url`); the ports
/// and their events from the end on.
fn instruction_alone(snapshot: DictationSnapshot) -> (FakePorts, Vec<Event>) {
    let ports = FakePorts::new(Script {
        split: Some(tone(0)),
        recording: Some(tone(SAID)),
        instruction: Ok(POLITER.to_string()),
        selection: Some(selected(COFFEE)),
        cursor_at_end: CursorAtEnd::SameSelection,
        ..Script::default()
    });
    let slot = slot();
    press(&ports, slot, snapshot.with_context);
    ports.take_events();
    end(&ports, slot, snapshot);
    (ports.clone(), ports.take_events())
}

/// The snapshot of an instruction alone whose end sends the pieces of
/// `collected` along, post-processed at `url`, with "Add to Text" on
/// `add_key`.
fn ending_with_pieces(
    url: &str,
    collected: &dyn CollectedPieces,
    add_key: &str,
) -> DictationSnapshot {
    let mut settings = with_boxes(settings_at(url, true), true, true);
    if let Some(binding) = settings.bindings.get_mut(ADD_TEXT_BINDING) {
        binding.current_binding = add_key.to_string();
    }
    let snapshot = taking(settings, post_processing(), collected);
    assert!(snapshot.post_process);
    snapshot
}

/// The notice of an instruction alone that came to nothing, with `detail`.
fn gave_no_text(detail: serde_json::Value) -> Notice {
    notice(NoticeCode::InstructionGaveNoText).with_detail(detail.to_string())
}

/// The notices raised among `events`.
fn raised(events: &[Event]) -> Vec<Notice> {
    events
        .iter()
        .filter_map(|event| match event {
            Event::Raise(notice) | Event::RaiseWithoutOverlay(notice) => Some(notice.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn an_instruction_alone_with_nothing_to_work_on_says_so_and_names_the_key_that_adds_a_piece() {
    for answer in [NOTHING, NO_TEXT] {
        for add_key in ["ctrl+shift+c", "option+shift+KeyV", ""] {
            let (url, _requests) = llm_server(vec![("200 OK", answer)]);
            let (ports, events) =
                instruction_alone(ending_with_pieces(&url, &NoCollection, add_key));
            assert!(!events.contains(&Event::SpawnPaste), "{events:#?}");
            assert_eq!(
                events[events.len() - 3..],
                [
                    Event::Raise(gave_no_text(serde_json::json!({
                        "reason": "nothing-to-work-on",
                        "key": add_key,
                    }))),
                    Event::Complete(TranscriptionOutcome::Empty, SAID),
                    Event::Finished,
                ],
                "{add_key:?}: {events:#?}"
            );
            assert_eq!(ports.selection_calls(), Vec::<&str>::new());
            // History keeps it, as every recorded dictation without text.
            let entry = &ports.entries()[0];
            assert_eq!(entry.spoken_instruction.as_deref(), Some(POLITER));
            assert_eq!(entry.selection, None);
        }
    }
}

#[test]
fn an_instruction_alone_whose_pieces_got_an_empty_answer_or_no_text_says_exactly_that() {
    let dir = tempfile::tempdir().unwrap();
    let collection = collection_in(dir.path());
    for (answer, reason) in [
        (NOTHING, "pieces-gave-nothing"),
        (NO_TEXT, "pieces-no-usable-text"),
    ] {
        let (url, requests) = llm_server(vec![("200 OK", answer)]);
        let (ports, events) =
            instruction_alone(ending_with_pieces(&url, &collection, "ctrl+shift+c"));
        assert_eq!(
            raised(&events),
            vec![gave_no_text(serde_json::json!({ "reason": reason }))],
            "{events:#?}"
        );
        assert!(!events.contains(&Event::SpawnPaste), "{events:#?}");
        // The pieces went along; the selection didn't.
        let request = requests.recv_timeout(LONG).expect("a request").to_string();
        assert!(request.contains("Kranichzug"), "{request}");
        assert!(!request.contains("Kaffee"), "{request}");
        assert_eq!(ports.selection_calls(), Vec::<&str>::new());
    }
}

#[test]
fn pieces_the_end_does_not_send_leave_nothing_to_work_on() {
    let dir = tempfile::tempdir().unwrap();
    let collection = collection_in(dir.path());
    let (url, _requests) = llm_server(vec![("200 OK", NOTHING)]);
    let mut settings = with_boxes(settings_at(&url, true), true, false);
    if let Some(binding) = settings.bindings.get_mut(ADD_TEXT_BINDING) {
        binding.current_binding = "ctrl+shift+c".to_string();
    }
    let snapshot = taking(settings, post_processing(), &collection);
    assert!(snapshot.pieces_to_send().is_empty());
    let (_, events) = instruction_alone(snapshot);
    assert_eq!(
        raised(&events),
        vec![gave_no_text(serde_json::json!({
            "reason": "nothing-to-work-on",
            "key": "ctrl+shift+c",
        }))],
        "{events:#?}"
    );
}

#[test]
fn an_instruction_alone_with_nothing_to_work_on_sends_nothing_and_says_so() {
    // Before (F5 i, user, 2026-11-26): "write a polite no", nothing
    // dictated and nothing collected, got a text of its own. Now nothing
    // goes out and the notice says there is no text (user, 2026-12-16).
    let (url, requests) = llm_server(vec![("200 OK", ANSWERED)]);
    let (ports, events) =
        instruction_alone(ending_with_pieces(&url, &NoCollection, "ctrl+shift+c"));
    assert!(
        !events
            .iter()
            .any(|event| matches!(event, Event::Paste { .. })),
        "{events:#?}"
    );
    assert_eq!(
        raised(&events),
        vec![gave_no_text(serde_json::json!({
            "reason": "nothing-to-work-on",
            "key": "ctrl+shift+c",
        }))],
        "{events:#?}"
    );
    assert!(requests.try_iter().next().is_none(), "no request");
    assert_eq!(ports.entries()[0].post_processed_text, None);
}

#[test]
fn a_failed_post_processing_keeps_its_own_notice() {
    // The provider can't be reached: that is why nothing came. Pieces
    // collected as context are what the instruction works on.
    let dir = tempfile::tempdir().unwrap();
    let collection = collection_in(dir.path());
    let (_, events) = instruction_alone(ending_with_pieces(
        &no_server(),
        &collection,
        "ctrl+shift+c",
    ));
    assert!(!events.contains(&Event::SpawnPaste), "{events:#?}");
    let codes: Vec<NoticeCode> = raised(&events)
        .into_iter()
        .map(|notice| notice.code)
        .collect();
    assert_eq!(codes, vec![NoticeCode::PostProcessFailed], "{events:#?}");
}

#[test]
fn a_dictated_text_whose_answer_is_empty_says_nothing_of_an_instruction() {
    let (url, _requests) = llm_server(vec![("200 OK", NOTHING)]);
    let ports = FakePorts::new(Script {
        transcription: Ok(DICTATED.to_string()),
        selection: Some(selected(COFFEE)),
        ..Script::default()
    });
    finish(&ports, ended(settings_at(&url, true)));
    let events = ports.take_events();
    assert!(
        !raised(&events)
            .iter()
            .any(|notice| notice.code == NoticeCode::InstructionGaveNoText),
        "{events:#?}"
    );
}
