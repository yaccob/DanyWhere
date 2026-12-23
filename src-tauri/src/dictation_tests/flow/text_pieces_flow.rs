//! DanyWhere: a dictation with text pieces, as a whole, from the
//! collection to the inserted text: the pieces collected with "Add to
//! Text" are put in with what was spoken, go into post-processing's
//! request each as a part of its own beside it, and stay as disabled
//! once the result is in; after a cancel or a failed post-processing they
//! stay new.
//! Fakes as in the other flow tests, real History, a real collection in a
//! folder of its own, and real post-processing against a local server.

use std::path::Path;
use std::sync::Arc;

use super::*;
use danywhere_core::context_collection::{ContextCollection, NewPiece, Outcome, Role};
use danywhere_core::dictation_flow::instruction::{begin, Cut, InstructionSlot};

// DanyWhere: the text of such a dictation in parts, each to the language
// model by itself.
#[path = "text_parts_flow.rs"]
mod text_parts_flow;

// DanyWhere: a pause before the instruction's key, and an instruction with
// nothing to work on.
#[path = "pause_before_instruction_flow.rs"]
mod pause_before_instruction_flow;

// DanyWhere: the log's line before the text goes in.
#[path = "insertion_place_flow.rs"]
mod insertion_place_flow;

// DanyWhere: his two tries of 2026-12-16 as one, and disabled text.
#[path = "disabled_text_flow.rs"]
mod disabled_text_flow;

// DanyWhere: the workflow's rule for the pieces, every combination.
#[path = "piece_rules_flow.rs"]
mod piece_rules_flow;

// DanyWhere: the app's own sounds from the loudspeaker in the sections.
#[path = "own_sound_flow.rs"]
mod own_sound_flow;

// DanyWhere: the instruction's key pressed during or shortly after the
// start sound.
#[path = "start_sound_time_flow.rs"]
mod start_sound_time_flow;

// DanyWhere: a spoken instruction started at rest, nothing dictated before.
#[path = "instruction_from_rest_flow.rs"]
mod instruction_from_rest_flow;

// DanyWhere: the pieces and an instruction from rest at an exit a person
// changed.
#[path = "exit_steps_pieces_flow.rs"]
mod exit_steps_pieces_flow;

// DanyWhere: what the prompt editor names against what the dictations send.
#[path = "prompt_along_flow.rs"]
mod prompt_along_flow;

// DanyWhere: the workflow's own defaults, on each layer.
#[path = "workflow_defaults_flow.rs"]
mod workflow_defaults_flow;

const LONG: Duration = Duration::from_secs(10);

/// When the recordings of these tests begin.
const BEGAN: i64 = 1_797_000_100_000;

/// A mail, selected and added to the text before the recording.
const MAIL: &str = "Können wir das Treffen auf Donnerstag um zehn verschieben?";
/// A paragraph, selected and added to the text before the recording.
const PARAGRAPH: &str = "Der Zug fährt um 7:12 auf Gleis 3.";
/// Context: a mail the answer is about.
const CONTEXT_MAIL: &str = "Bitte schick mir die Zahlen für das dritte Quartal.";

/// What the provider answers to a dictation here, and what goes in then.
const REPLY: &str = r#"{"choices":[{"message":{"content":"Der Zug fährt um 7:12 auf Gleis 3.\n\nIch schicke dir noch zwei Sätze dazu."}}]}"#;
const ANSWERED: &str =
    "Der Zug fährt um 7:12 auf Gleis 3.\n\nIch schicke dir noch zwei Sätze dazu.";
/// An answer without a schema to the three parts of a recording cut
/// between two sentences, each part a paragraph.
const PARAGRAPHS: &str = r#"{"choices":[{"message":{"content":"Der erste Satz.\n\nEinschub\n\nDer zweite Satz. Der dritte Satz."}}]}"#;
const PARAGRAPHS_TEXT: &str = "Der erste Satz.\n\nEinschub\n\nDer zweite Satz. Der dritte Satz.";
/// What it answers to an instruction.
const TRANSLATED: &str = "polished";

/// A collection of a folder of its own with `pieces` (text, role, when),
/// each from the application "Mail".
pub(super) fn collection_with(dir: &Path, pieces: &[(&str, Role, i64)]) -> Arc<ContextCollection> {
    let (collection, _) = danywhere_storage::context_file::open(dir);
    for (text, role, at) in pieces {
        collection
            .add_as(
                NewPiece {
                    text: text.to_string(),
                    app_name: Some("Mail".to_string()),
                    app_id: Some("com.apple.mail".to_string()),
                    window_title: Some("Posteingang".to_string()),
                },
                *role,
                *at,
            )
            .expect("added");
    }
    Arc::new(collection)
}

/// The snapshot of a dictation with `settings`, begun at [`BEGAN`], that
/// ends as `end`, taking from `collection` what it takes when its
/// recording ends.
pub(super) fn taking(
    settings: AppSettings,
    end: EndChoice,
    collection: &dyn danywhere_core::context_collection::CollectedPieces,
) -> DictationSnapshot {
    let mut stored = settings;
    ensure_profiles(&mut stored);
    build(SnapshotInputs {
        recording_began_ms: BEGAN,
        stored: &stored,
        own_profile: None,
        end: &end,
        binding_id: START,
        transcribed_with_end_values: false,
        streaming: false,
        session: 1,
        cancel_generation: 0,
        collected: collection,
    })
}

/// `settings` at the provider `url`.
fn at(url: &str, mut settings: AppSettings) -> AppSettings {
    for provider in settings.post_process_providers.iter_mut() {
        provider.base_url = url.to_string();
    }
    settings
}

/// Every message of a request, each after its role, as one text.
fn messages_of(request: &serde_json::Value) -> String {
    request["messages"]
        .as_array()
        .expect("messages")
        .iter()
        .map(|message| {
            format!(
                "[{}]\n{}",
                message["role"].as_str().unwrap_or_default(),
                message["content"].as_str().unwrap_or_default()
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The texts pasted, in order.
fn pasted(events: &[Event]) -> Vec<String> {
    events
        .iter()
        .filter_map(|event| match event {
            Event::Paste { text, .. } => Some(text.clone()),
            _ => None,
        })
        .collect()
}

/// The notices raised, in order.
fn raised(events: &[Event]) -> Vec<Notice> {
    events
        .iter()
        .filter_map(|event| match event {
            Event::Raise(notice) => Some(notice.clone()),
            _ => None,
        })
        .collect()
}

/// The texts of `role` in `collection`, in order.
fn left(collection: &ContextCollection, role: Role) -> Vec<String> {
    collection
        .pieces()
        .into_iter()
        .filter(|piece| piece.role == role)
        .map(|piece| piece.text)
        .collect()
}

/// Asserts that `collection` holds text, all of it disabled: what a
/// result that went in leaves (`context_collection::disabled`).
fn all_text_disabled(collection: &ContextCollection) {
    let text: Vec<bool> = collection
        .pieces()
        .into_iter()
        .filter(|piece| piece.role == Role::Text)
        .map(|piece| piece.disabled)
        .collect();
    assert!(!text.is_empty(), "the text stays");
    assert!(
        text.iter().all(|disabled| *disabled),
        "and is disabled: {text:?}"
    );
}

/// A dictation of "spoken" with `pieces` in a fresh collection, ended as
/// `end` with `settings` at a provider that answers [`ANSWERED`]; the
/// ports, the collection and the request's messages, if one went out.
fn dictation(
    pieces: &[(&str, Role, i64)],
    spoken: &str,
    settings: AppSettings,
    end: EndChoice,
) -> (FakePorts, Arc<ContextCollection>, Option<String>) {
    let dir = tempfile::tempdir().unwrap();
    let collection = collection_with(dir.path(), pieces);
    let (url, requests) = llm_server(vec![("200 OK", REPLY)]);
    let ports = FakePorts::new(Script {
        transcription: Ok(spoken.to_string()),
        ..Script::default()
    })
    .with_collection(collection.clone());
    finish(&ports, taking(at(&url, settings), end, collection.as_ref()));
    let request = requests
        .recv_timeout(Duration::from_millis(500))
        .ok()
        .map(|request| messages_of(&request));
    // The folder may go: the collection holds what it read.
    drop(dir);
    (ports, collection, request)
}

// ---- Case 2: a paragraph added to the text, two sentences dictated --------

#[test]
fn case_2_with_post_processing_the_paragraph_and_the_sentences_go_out_as_two_parts() {
    let spoken = "und noch zwei Sätze. Der zweite Satz.";
    let joined = format!("{PARAGRAPH}\n\n{spoken}");
    let (ports, collection, request) = dictation(
        &[(PARAGRAPH, Role::Text, BEGAN - 5_000)],
        spoken,
        post_process_settings(""),
        post_processing(),
    );
    // The paragraph and what was spoken, each a part of its own
    // (`text_parts_flow` below has the whole request).
    let request = request.expect("a request");
    assert!(
        request.contains(&format!(
            "<part number=\"1\" kind=\"selected\" from=\"Mail\">\n{PARAGRAPH}\n</part>\n<part number=\"2\" kind=\"spoken\">\n{spoken}\n</part>"
        )),
        "{request}"
    );
    let events = ports.take_events();
    assert_eq!(pasted(&events), [ANSWERED]);
    // Used up, the moment the result was in.
    all_text_disabled(&collection);
    assert_eq!(ports.pieces_over(), [Outcome::Inserted]);
    // History keeps what was spoken as the transcript, the piece beside it.
    let entry = &ports.entries()[0];
    assert_eq!(entry.transcription_text, spoken);
    let kept = ports.history().entry_text_pieces(entry.id).unwrap();
    assert_eq!(kept.pieces.len(), 1);
    assert_eq!(kept.pieces[0].text, PARAGRAPH);
    assert_eq!(kept.pieces[0].app.as_deref(), Some("Mail"));
    assert_eq!(kept.text_with(spoken), joined);
    // Its AI step counts the piece its request carried, for "Sent".
    let step = entry
        .versions
        .last()
        .and_then(|version| version.steps.last());
    assert_eq!(step.map(|step| step.text_pieces), Some(1));
}

#[test]
fn case_2_without_post_processing_the_one_text_goes_through_the_hook_and_in() {
    let spoken = "und noch zwei Sätze.";
    // One collected before the recording, one while it ran.
    let (ports, collection, request) = {
        let dir = tempfile::tempdir().unwrap();
        let collection = collection_with(
            dir.path(),
            &[
                (PARAGRAPH, Role::Text, BEGAN - 5_000),
                ("Nachsatz", Role::Text, BEGAN + 500),
            ],
        );
        let ports = FakePorts::new(Script {
            transcription: Ok(spoken.to_string()),
            hook: Some(|text| format!("[{text}]")),
            ..Script::default()
        })
        .with_collection(collection.clone());
        finish(
            &ports,
            taking(
                post_process_settings(&no_server()),
                EndChoice::Start(FACTORY_START_ID.to_string()),
                collection.as_ref(),
            ),
        );
        (ports, collection, ())
    };
    let () = request;
    let events = ports.take_events();
    assert_eq!(
        pasted(&events),
        [format!("[{PARAGRAPH}\n\n{spoken}\n\nNachsatz]")]
    );
    all_text_disabled(&collection);
}

// ---- Case 1: a mail added to the text, "translate that" ------------------

/// A slot of the test's own, as the app's dictation state's.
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

/// `dictated` (nothing when empty) then "übersetz das" spoken after the
/// instruction key, with `pieces`, at a provider that answers `answer`.
/// The ports, the collection and the request's messages.
fn instruction(
    pieces: &[(&str, Role, i64)],
    dictated: &str,
    answer: &'static str,
) -> (FakePorts, Arc<ContextCollection>, Option<String>) {
    instruction_in(pieces, dictated, answer, None)
}

/// [`instruction`] with the profile it ends with in post-processing's mode
/// `mode`, where one is given.
fn instruction_in(
    pieces: &[(&str, Role, i64)],
    dictated: &str,
    answer: &'static str,
    mode: Option<danywhere_core::settings::PostProcessMode>,
) -> (FakePorts, Arc<ContextCollection>, Option<String>) {
    instruction_heard(pieces, dictated, "übersetz das", answer, mode)
}

/// [`instruction_in`] with `heard` as what was heard after the instruction
/// key.
fn instruction_heard(
    pieces: &[(&str, Role, i64)],
    dictated: &str,
    heard: &str,
    answer: &'static str,
    mode: Option<danywhere_core::settings::PostProcessMode>,
) -> (FakePorts, Arc<ContextCollection>, Option<String>) {
    let split = tone(if dictated.is_empty() { 0 } else { 8_000 });
    instruction_after(pieces, split, dictated, heard, answer, mode)
}

/// [`instruction_heard`] with `split` as the text section before the
/// instruction key, which the model hears as `dictated`.
fn instruction_after(
    pieces: &[(&str, Role, i64)],
    split: Recording,
    dictated: &str,
    heard: &str,
    answer: &'static str,
    mode: Option<danywhere_core::settings::PostProcessMode>,
) -> (FakePorts, Arc<ContextCollection>, Option<String>) {
    let dir = tempfile::tempdir().unwrap();
    let collection = collection_with(dir.path(), pieces);
    let (ports, request) = instruction_on(collection.clone(), split, dictated, heard, answer, mode);
    drop(dir);
    (ports, collection, request)
}

/// [`instruction_after`] on `collection` as it is.
fn instruction_on(
    collection: Arc<ContextCollection>,
    split: Recording,
    dictated: &str,
    heard: &str,
    answer: &'static str,
    mode: Option<danywhere_core::settings::PostProcessMode>,
) -> (FakePorts, Option<String>) {
    instruction_said(
        collection,
        split,
        tone(8_000),
        dictated,
        heard,
        answer,
        mode,
    )
}

/// [`instruction_on`] with `said` as the instruction's recording.
fn instruction_said(
    collection: Arc<ContextCollection>,
    split: Recording,
    said: Recording,
    dictated: &str,
    heard: &str,
    answer: &'static str,
    mode: Option<danywhere_core::settings::PostProcessMode>,
) -> (FakePorts, Option<String>) {
    instruction_beside_own_sounds(
        collection,
        (split, said),
        Vec::new(),
        dictated,
        heard,
        answer,
        mode,
    )
}

/// [`instruction_said`] with `own_sound_voice`: how much of a section's
/// voice the app's own sound accounts for (`Script::own_sound_voice`).
fn instruction_beside_own_sounds(
    collection: Arc<ContextCollection>,
    (split, said): (Recording, Recording),
    own_sound_voice: Vec<(danywhere_core::sound_type::SoundType, usize)>,
    dictated: &str,
    heard: &str,
    answer: &'static str,
    mode: Option<danywhere_core::settings::PostProcessMode>,
) -> (FakePorts, Option<String>) {
    instruction_with(
        collection,
        Script {
            split: Some(split),
            recording: Some(said),
            transcription: Ok(dictated.to_string()),
            instruction: Ok(heard.to_string()),
            own_sound_voice,
            ..Script::default()
        },
        Instant::now(),
        answer,
        mode,
    )
}

/// [`instruction_beside_own_sounds`] with its `script` whole and the
/// instruction's key pressed at `pressed_at`.
fn instruction_with(
    collection: Arc<ContextCollection>,
    script: Script,
    pressed_at: Instant,
    answer: &'static str,
    mode: Option<danywhere_core::settings::PostProcessMode>,
) -> (FakePorts, Option<String>) {
    let (url, requests) = llm_server(vec![("200 OK", answer)]);
    let ports = FakePorts::new(script).with_collection(collection.clone());
    let mut settings = at(&url, post_process_settings(&url));
    if let Some(mode) = mode {
        settings.post_process_mode = mode;
    }
    let snapshot = taking(
        settings,
        EndChoice::Key(PLAIN.to_string()),
        collection.as_ref(),
    );
    let slot = slot();
    assert!(begin(
        &ports,
        slot,
        Cut {
            session: 1,
            binding_id: START,
            key_id: "instruction_1795300000001",
            pressed_at,
            settings: AppSettings::default(),
            use_streaming_overlay: false,
            sends_context: false,
            sends_collected: snapshot.end.send_collected_context,
        },
    ));
    assert!(ports.wait_for(
        &Event::Overlay(Overlay::Instruction {
            text_ready: true,
            heard: None
        }),
        LONG
    ));
    let pending = slot.take(1, START).expect("the cut waits for the end");
    let snapshot = snapshot.with_spoken_instruction(false);
    stopped(&snapshot, &ports);
    danywhere_core::runtime::block_on(finish_dictation(
        Dictation {
            snapshot,
            binding_id: START.to_string(),
            stop_time: Instant::now(),
            input_source: None,
            instruction: Some(pending.into_part()),
        },
        ports.clone(),
    ));
    let request = requests
        .recv_timeout(Duration::from_millis(500))
        .ok()
        .map(|request| messages_of(&request));
    (ports, request)
}

#[test]
fn case_1_translate_that_works_on_the_mail_added_to_the_text_without_anything_dictated() {
    // The same request as an instruction on the mail dictated as the text,
    // with the mail as a part selected in Mail.
    let (_, _, dictated) = instruction(&[], MAIL, POLISHED);
    let dictated = dictated.expect("a request").replace(
        "<part number=\"1\" kind=\"spoken\">",
        "<part number=\"1\" kind=\"selected\" from=\"Mail\">",
    );
    let (ports, collection, request) =
        instruction(&[(MAIL, Role::Text, BEGAN - 5_000)], "", POLISHED);
    assert_eq!(request.as_deref(), Some(dictated.as_str()));
    let events = ports.take_events();
    assert_eq!(pasted(&events), [TRANSLATED]);
    all_text_disabled(&collection);
    let entry = &ports.entries()[0];
    assert_eq!(entry.transcription_text, "");
    let kept = ports.history().entry_text_pieces(entry.id).unwrap();
    assert_eq!(kept.text_with(""), MAIL);
}

#[test]
fn an_instruction_alone_without_text_pieces_stays_as_it_was() {
    // Without pieces the text is empty: no text part goes out.
    let (_, _, request) = instruction(&[], "", POLISHED);
    let request = request.expect("a request");
    assert!(!request.contains(MAIL), "{request}");
}

// ---- Case 3: a mail added to the context, an answer dictated -------------

#[test]
fn case_3_context_goes_along_as_before_and_stays() {
    let spoken = "Ich schicke sie dir morgen.";
    let (ports, collection, request) = dictation(
        &[(CONTEXT_MAIL, Role::Context, BEGAN - 5_000)],
        spoken,
        post_process_settings(""),
        post_processing(),
    );
    let request = request.expect("a request");
    assert!(request.contains(CONTEXT_MAIL), "{request}");
    // Not as the text: the transcript is what was spoken alone.
    let (_, _, plain) = dictation(&[], spoken, post_process_settings(""), post_processing());
    let plain = plain.expect("a request");
    assert_ne!(request, plain);
    assert_eq!(pasted(&ports.take_events()), [ANSWERED]);
    assert_eq!(left(&collection, Role::Context), [CONTEXT_MAIL]);
    assert!(ports.pieces_over().is_empty(), "no text pieces were taken");
}

// ---- A cancel and a failed post-processing ---------------------------------

#[test]
fn after_a_cancel_the_pieces_are_still_there_for_the_next_dictation() {
    for cancel_at in [
        CancelAt::Transcribing,
        CancelAt::PostProcessing,
        CancelAt::Hook,
        CancelAt::PasteThread,
    ] {
        let dir = tempfile::tempdir().unwrap();
        let collection = collection_with(dir.path(), &[(PARAGRAPH, Role::Text, BEGAN - 5_000)]);
        let (url, _requests) = llm_server(vec![("200 OK", POLISHED)]);
        let ports = FakePorts::new(Script {
            cancel_at: Some(cancel_at),
            ..Script::default()
        })
        .with_collection(collection.clone());
        finish(
            &ports,
            taking(
                at(&url, post_process_settings(&url)),
                post_processing(),
                collection.as_ref(),
            ),
        );
        assert!(pasted(&ports.take_events()).is_empty(), "{cancel_at:?}");
        assert_eq!(left(&collection, Role::Text), [PARAGRAPH], "{cancel_at:?}");
        // Given back: the next dictation takes it.
        let next = taking(
            post_process_settings(&no_server()),
            EndChoice::Start(FACTORY_START_ID.to_string()),
            collection.as_ref(),
        );
        assert_eq!(next.text_pieces.pieces().len(), 1, "{cancel_at:?}");
    }
}

#[test]
fn a_failed_post_processing_inserts_what_was_spoken_alone_and_keeps_the_pieces() {
    let spoken = "und noch zwei Sätze.";
    let dir = tempfile::tempdir().unwrap();
    let collection = collection_with(dir.path(), &[(PARAGRAPH, Role::Text, BEGAN - 5_000)]);
    let ports = FakePorts::new(Script {
        transcription: Ok(spoken.to_string()),
        ..Script::default()
    })
    .with_collection(collection.clone());
    finish(
        &ports,
        taking(
            post_process_settings(&no_server()),
            post_processing(),
            collection.as_ref(),
        ),
    );
    let events = ports.take_events();
    assert_eq!(pasted(&events), [spoken]);
    let notices = raised(&events);
    assert_eq!(notices.len(), 1, "{notices:?}");
    let detail: serde_json::Value =
        serde_json::from_str(notices[0].detail.as_deref().expect("a detail")).unwrap();
    assert_eq!(detail["pieces_kept"], "spoken_inserted");
    assert_eq!(detail["reason"], "unreachable");
    assert_eq!(left(&collection, Role::Text), [PARAGRAPH]);
    assert_eq!(ports.pieces_over(), [Outcome::PostProcessingWithoutResult]);
    // "Insert Last" then gives what went in, without the pieces the notice
    // said stay, and uses none up.
    let last = danywhere_storage::latest_dictation::latest_dictation_in(ports.history())
        .expect("the last dictation");
    assert_eq!(last.text, spoken);
    assert!(!last.pieces_in);
}

#[test]
fn a_failed_instruction_alone_inserts_nothing_and_keeps_the_pieces() {
    let (ports, collection, _) = instruction(
        &[(MAIL, Role::Text, BEGAN - 5_000)],
        "",
        r#"{"error":{"message":"down"}}"#,
    );
    let events = ports.take_events();
    assert!(pasted(&events).is_empty(), "{events:?}");
    let notices = raised(&events);
    let detail: serde_json::Value = serde_json::from_str(
        notices
            .last()
            .and_then(|notice| notice.detail.as_deref())
            .expect("a detail"),
    )
    .unwrap();
    assert_eq!(detail["pieces_kept"], "nothing_inserted");
    assert_eq!(left(&collection, Role::Text), [MAIL]);
    // "Insert Last" doesn't put the untranslated mail in.
    let last = danywhere_storage::latest_dictation::latest_dictation_in(ports.history());
    assert!(last.is_none(), "{:?}", last.map(|last| last.text.len()));
}

#[test]
fn an_instruction_key_with_nothing_heard_in_either_part_inserts_no_piece_and_keeps_it() {
    // A noise after the instruction key, and nothing dictated: the piece
    // doesn't go out alone with the prompts.
    let (ports, collection, request) =
        instruction_heard(&[(MAIL, Role::Text, BEGAN - 5_000)], "", "", POLISHED, None);
    assert!(
        !request.as_deref().unwrap_or_default().contains(MAIL),
        "the piece went out"
    );
    let events = ports.take_events();
    assert!(
        !pasted(&events).iter().any(|text| text.contains(MAIL)),
        "{:?}",
        pasted(&events)
    );
    assert_eq!(left(&collection, Role::Text), [MAIL]);
    assert!(!ports.pieces_over().iter().any(|outcome| outcome.disables()));
}

// ---- Two dictations one right after the other ------------------------------

#[test]
fn the_second_of_two_dictations_gets_none_of_the_firsts_pieces() {
    let dir = tempfile::tempdir().unwrap();
    let collection = collection_with(dir.path(), &[(PARAGRAPH, Role::Text, BEGAN - 5_000)]);
    let settings = post_process_settings(&no_server());
    let start = || EndChoice::Start(FACTORY_START_ID.to_string());
    // Both recordings end before the first is put in.
    let first = taking(settings.clone(), start(), collection.as_ref());
    let second = taking(settings, start(), collection.as_ref());
    assert_eq!(first.text_pieces.pieces().len(), 1);
    assert!(second.text_pieces.is_empty());
    let ports = FakePorts::new(Script {
        transcription: Ok("eins".to_string()),
        ..Script::default()
    })
    .with_collection(collection.clone());
    finish(&ports, first);
    ports.set_script(Script {
        transcription: Ok("zwei".to_string()),
        ..Script::default()
    });
    finish(&ports, second);
    assert_eq!(
        pasted(&ports.take_events()),
        [format!("{PARAGRAPH}\n\neins"), "zwei".to_string()]
    );
    all_text_disabled(&collection);
}

// ---- Over a server -----------------------------------------------------------

#[test]
fn a_server_gets_the_whole_text_as_the_jobs_text() {
    let spoken = "und noch zwei Sätze.";
    let dir = tempfile::tempdir().unwrap();
    let collection = collection_with(dir.path(), &[(PARAGRAPH, Role::Text, BEGAN - 5_000)]);
    let (url, _requests) = llm_server(vec![("200 OK", POLISHED)]);
    let server = server_with_a_session();
    server.answers(Ok(danywhere_core::post_process_job::JobDone {
        text: "vom Server".to_string(),
        ..Default::default()
    }));
    let ports = FakePorts::new(Script {
        transcription: Ok(spoken.to_string()),
        server_session: Some(server.clone()),
        ..Script::default()
    })
    .with_collection(collection.clone());
    finish(
        &ports,
        taking(
            server_model_settings(&url),
            post_processing(),
            collection.as_ref(),
        ),
    );
    let ran = server.ran();
    assert_eq!(ran.len(), 1);
    assert_eq!(ran[0].1.text, format!("{PARAGRAPH}\n\n{spoken}"));
    assert_eq!(pasted(&ports.take_events()), ["vom Server"]);
    all_text_disabled(&collection);
}

#[test]
fn a_server_that_fails_leaves_what_was_spoken_and_keeps_the_pieces() {
    let spoken = "und noch zwei Sätze.";
    let dir = tempfile::tempdir().unwrap();
    let collection = collection_with(dir.path(), &[(PARAGRAPH, Role::Text, BEGAN - 5_000)]);
    let (url, _requests) = llm_server(vec![("200 OK", POLISHED)]);
    let server = server_with_a_session();
    server.answers(Err(
        danywhere_core::post_process_place::ServerJobError::Refused(
            danywhere_core::server_protocol::ErrorCode::UnmetRequirement,
        ),
    ));
    let ports = FakePorts::new(Script {
        transcription: Ok(spoken.to_string()),
        server_session: Some(server.clone()),
        ..Script::default()
    })
    .with_collection(collection.clone());
    finish(
        &ports,
        taking(
            server_model_settings(&url),
            post_processing(),
            collection.as_ref(),
        ),
    );
    assert_eq!(server.ran()[0].1.text, format!("{PARAGRAPH}\n\n{spoken}"));
    assert_eq!(pasted(&ports.take_events()), [spoken]);
    assert_eq!(left(&collection, Role::Text), [PARAGRAPH]);
}

// ---- What the log holds --------------------------------------------------------

#[test]
fn no_text_piece_reaches_a_notice_or_history_s_debug_output() {
    let (ports, _, _) = dictation(
        &[(PARAGRAPH, Role::Text, BEGAN - 5_000)],
        "zwei Sätze",
        post_process_settings(&no_server()),
        post_processing(),
    );
    for notice in raised(&ports.take_events()) {
        let said = format!("{notice:?}");
        assert!(!said.contains("Gleis"), "{said}");
    }
    let kept = ports
        .history()
        .entry_text_pieces(ports.entries()[0].id)
        .unwrap();
    assert!(!format!("{kept:?}").contains("Gleis"));
}

// ---- Nothing heard -------------------------------------------------------------

#[test]
fn a_dictation_in_which_nothing_was_heard_inserts_no_piece_keeps_it_and_says_what_it_says_today() {
    for post_process in [false, true] {
        for (input_silent, spoken) in [(true, ""), (false, ""), (false, "  ")] {
            let case = format!("post-processing {post_process}, silent {input_silent}, {spoken:?}");
            let dir = tempfile::tempdir().unwrap();
            let collection = collection_with(dir.path(), &[(PARAGRAPH, Role::Text, BEGAN - 5_000)]);
            let ports = FakePorts::new(Script {
                recording: Some(Recording {
                    samples: vec![0.0; 8_000],
                    input_silent,
                    speech: !input_silent,
                    timeline: Default::default(),
                }),
                transcription: Ok(spoken.to_string()),
                ..Script::default()
            })
            .with_collection(collection.clone());
            let end = if post_process {
                post_processing()
            } else {
                EndChoice::Start(FACTORY_START_ID.to_string())
            };
            finish(
                &ports,
                taking(
                    post_process_settings(&no_server()),
                    end,
                    collection.as_ref(),
                ),
            );
            let events = ports.take_events();
            // No piece goes in; what was heard goes as without pieces
            // (white space alone, as today, nothing at all).
            let went_in = pasted(&events);
            assert!(
                !went_in.iter().any(|text| text.contains(PARAGRAPH)),
                "{case}: {went_in:?}"
            );
            if spoken.is_empty() {
                assert!(went_in.is_empty(), "{case}: {went_in:?}");
            }
            let codes: Vec<NoticeCode> = raised(&events).iter().map(|n| n.code).collect();
            if input_silent {
                assert_eq!(codes, [NoticeCode::MicrophoneSilent], "{case}");
            } else {
                assert!(codes.is_empty(), "{case}: {codes:?}");
            }
            assert_eq!(left(&collection, Role::Text), [PARAGRAPH], "{case}");
            assert!(
                !ports.pieces_over().iter().any(|outcome| outcome.disables()),
                "{case}"
            );
        }
    }
}

// ---- A cancel once the text is going in -----------------------------------------

#[test]
fn a_cancel_while_the_text_goes_in_uses_the_pieces_up_all_the_same() {
    let spoken = "und noch zwei Sätze.";
    let dir = tempfile::tempdir().unwrap();
    let collection = collection_with(dir.path(), &[(PARAGRAPH, Role::Text, BEGAN - 5_000)]);
    let ports = FakePorts::new(Script {
        transcription: Ok(spoken.to_string()),
        cancel_at: Some(CancelAt::Pasting),
        ..Script::default()
    })
    .with_collection(collection.clone());
    finish(
        &ports,
        taking(
            post_process_settings(&no_server()),
            EndChoice::Start(FACTORY_START_ID.to_string()),
            collection.as_ref(),
        ),
    );
    assert_eq!(
        pasted(&ports.take_events()),
        [format!("{PARAGRAPH}\n\n{spoken}")]
    );
    all_text_disabled(&collection);
    assert_eq!(ports.pieces_over(), [Outcome::Inserted]);
    // The next dictation doesn't get it again.
    let next = taking(
        post_process_settings(&no_server()),
        EndChoice::Start(FACTORY_START_ID.to_string()),
        collection.as_ref(),
    );
    assert!(next.text_pieces.is_empty());
}

// ---- "End Without Inserting" ------------------------------------------------------

#[test]
fn end_without_inserting_uses_the_pieces_up_only_where_the_copy_was_made() {
    for (copied, disabled) in [(Some(ClipboardReason::CopyLast), true), (None, false)] {
        let dir = tempfile::tempdir().unwrap();
        let collection = collection_with(dir.path(), &[(PARAGRAPH, Role::Text, BEGAN - 5_000)]);
        let ports = FakePorts::new(Script {
            transcription: Ok("zwei Sätze".to_string()),
            copy_requested: true,
            clipboard_reason: copied.clone(),
            ..Script::default()
        })
        .with_collection(collection.clone());
        finish(
            &ports,
            taking(
                post_process_settings(&no_server()),
                EndChoice::Start(FACTORY_START_ID.to_string()),
                collection.as_ref(),
            ),
        );
        let text: Vec<(String, bool)> = collection
            .pieces()
            .into_iter()
            .map(|piece| (piece.text, piece.disabled))
            .collect();
        assert_eq!(text, [(PARAGRAPH.to_string(), disabled)], "{copied:?}");
    }
}

// ---- An instruction alone in a profile that never post-processes -----------------

#[test]
fn an_instruction_alone_that_isnt_post_processed_inserts_nothing_and_keeps_the_pieces() {
    let (ports, collection, request) = instruction_in(
        &[(MAIL, Role::Text, BEGAN - 5_000)],
        "",
        POLISHED,
        Some(danywhere_core::settings::PostProcessMode::Never),
    );
    assert!(request.is_none(), "nothing goes out: {request:?}");
    let events = ports.take_events();
    assert!(pasted(&events).is_empty(), "{events:?}");
    assert_eq!(left(&collection, Role::Text), [MAIL]);
    let notices = raised(&events);
    let notice = notices.last().expect("a notice");
    assert_eq!(notice.code, NoticeCode::InstructionGaveNoText);
    let detail: serde_json::Value =
        serde_json::from_str(notice.detail.as_deref().expect("a detail")).unwrap();
    assert_eq!(detail["reason"], "not-post-processed");
}

// ---- Pieces given back, and their entry's text put in later ------------------

#[test]
fn pieces_given_back_go_once_their_entrys_text_goes_in_later() {
    let spoken = "und noch zwei Sätze.";
    let dir = tempfile::tempdir().unwrap();
    let collection = collection_with(dir.path(), &[(PARAGRAPH, Role::Text, BEGAN - 5_000)]);
    // The paste fails: the entry keeps the text, the pieces come back.
    let ports = FakePorts::new(Script {
        transcription: Ok(spoken.to_string()),
        paste: Err("the paste failed".into()),
        ..Script::default()
    })
    .with_collection(collection.clone());
    finish(
        &ports,
        taking(
            post_process_settings(&no_server()),
            EndChoice::Start(FACTORY_START_ID.to_string()),
            collection.as_ref(),
        ),
    );
    assert_eq!(left(&collection, Role::Text), [PARAGRAPH]);
    // "Paste Last Transcript" gives the text as it was to go in.
    let (entry, text) =
        danywhere_storage::latest_dictation::latest_entry_and_text_in(ports.history())
            .expect("the last dictation");
    assert_eq!(text, format!("{PARAGRAPH}\n\n{spoken}"));
    // Once it went in, its pieces stay, as disabled.
    let ids = ports
        .history()
        .entry_text_pieces(entry.id)
        .unwrap()
        .piece_ids();
    assert_eq!(ids.len(), 1);
    collection.disable_after_use(&ids).unwrap();
    all_text_disabled(&collection);
}

#[test]
fn insert_last_after_a_dictation_without_post_processing_gives_it_with_its_pieces() {
    let spoken = "und noch zwei Sätze.";
    let (ports, collection, _) = dictation(
        &[(PARAGRAPH, Role::Text, BEGAN - 5_000)],
        spoken,
        post_process_settings(&no_server()),
        EndChoice::Start(FACTORY_START_ID.to_string()),
    );
    all_text_disabled(&collection);
    let (_, text) = danywhere_storage::latest_dictation::latest_entry_and_text_in(ports.history())
        .expect("the last dictation");
    assert_eq!(text, format!("{PARAGRAPH}\n\n{spoken}"));
}

// ---- A piece collected while the recording ran stands where it was spoken --

/// The words of the recordings below: each is a stretch of loud noise whose
/// first sample names it.
fn word_of(code: i32) -> &'static str {
    match code {
        31 => "Ich schicke dir",
        32 => "den Brief",
        33 => "morgen zurück.",
        41 => "Der erste Satz.",
        42 => "Der zweite Satz.",
        43 => "Der dritte Satz.",
        _ => "?",
    }
}

/// Hears the words of [`spoken_recording`] in what it is given; a run that
/// begins inside a word hears "?" for it.
fn ear(samples: &[f32]) -> String {
    let mut words = Vec::new();
    let mut in_word = false;
    for sample in samples {
        let loud = sample.abs() > 0.005;
        if loud && !in_word {
            words.push(word_of((sample * 100.0).round() as i32));
        }
        in_word = loud;
    }
    words.join(" ")
}

/// A recording of `stretches`, `(word, ms)`: a word as loud noise, `None`
/// a pause the sink kept as a soft one; its timeline notes every 100 ms of
/// it from [`BEGAN`] on, as the sink notes its frames, and a voice in each
/// word, as the sink's detector hears one.
fn spoken_recording(stretches: &[(Option<i32>, usize)]) -> Recording {
    spoken_recording_at(stretches, 0.3)
}

/// [`spoken_recording`] with the words after the first `level` loud.
fn spoken_recording_at(stretches: &[(Option<i32>, usize)], level: f32) -> Recording {
    let mut samples = Vec::new();
    let mut seed: u32 = 5;
    let mut timeline = danywhere_core::piece_cuts::Timeline::default();
    for (number, (word, ms)) in stretches.iter().enumerate() {
        let from = samples.len();
        let loud = if number == 0 { 0.3 } else { level };
        for index in 0..ms * 16 {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let noise = f32::from((seed >> 16) as u16) / f32::from(u16::MAX) - 0.5;
            samples.push(match word {
                Some(code) if index == 0 => *code as f32 / 100.0,
                Some(_) => loud + noise * loud / 3.0,
                None => noise * 0.004,
            });
        }
        timeline.note_kept(from..samples.len(), word.is_some());
    }
    for step in 0..=samples.len() / 1_600 {
        timeline.note(BEGAN + step as i64 * 100, step * 1_600);
    }
    Recording {
        samples,
        input_silent: false,
        speech: true,
        timeline,
    }
}

/// "Ich schicke dir" 0–1 s, a pause to 1.4 s, "den Brief" to 2.4 s, a
/// pause to 2.8 s, "morgen zurück." to 3.8 s.
fn three_phrases() -> Recording {
    spoken_recording(&[
        (Some(31), 1_000),
        (None, 400),
        (Some(32), 1_000),
        (None, 400),
        (Some(33), 1_000),
    ])
}

/// Three sentences of 1 s with pauses of 0.4 s.
fn three_sentences() -> Recording {
    spoken_recording(&[
        (Some(41), 1_000),
        (None, 400),
        (Some(42), 1_000),
        (None, 400),
        (Some(43), 1_000),
    ])
}

/// A dictation of `recording` with the text pieces `pieces` (text, when),
/// without post-processing; the ports and the collection.
fn placed_dictation(
    recording: Recording,
    pieces: &[(&str, i64)],
    cancel_at: Option<CancelAt>,
) -> (FakePorts, Arc<ContextCollection>) {
    let dir = tempfile::tempdir().unwrap();
    let pieces: Vec<(&str, Role, i64)> = pieces
        .iter()
        .map(|(text, at)| (*text, Role::Text, *at))
        .collect();
    let collection = collection_with(dir.path(), &pieces);
    let ports = FakePorts::new(Script {
        recording: Some(recording),
        ear: Some(ear),
        cancel_at,
        ..Script::default()
    })
    .with_collection(collection.clone());
    finish(
        &ports,
        taking(
            post_process_settings(&no_server()),
            EndChoice::Start(FACTORY_START_ID.to_string()),
            collection.as_ref(),
        ),
    );
    drop(dir);
    (ports, collection)
}

/// The runs of the speech model: the whole recording's length, or each
/// part's.
fn runs(events: &[Event]) -> Vec<Vec<usize>> {
    events
        .iter()
        .filter_map(|event| match event {
            Event::Transcribe { samples, .. } => Some(vec![*samples]),
            Event::TranscribeParts { samples, .. } => Some(samples.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn a_dictation_without_a_text_piece_is_one_run_of_the_whole_recording_as_before() {
    let recording = three_sentences();
    let len = recording.samples.len();
    let (ports, _) = placed_dictation(recording, &[], None);
    let events = ports.take_events();
    assert_eq!(runs(&events), vec![vec![len]]);
    assert_eq!(
        pasted(&events),
        ["Der erste Satz. Der zweite Satz. Der dritte Satz."]
    );
}

#[test]
fn a_piece_collected_before_the_recording_goes_before_what_was_spoken_in_one_run() {
    let recording = three_sentences();
    let len = recording.samples.len();
    let (ports, collection) = placed_dictation(recording, &[("Vorweg", BEGAN - 5_000)], None);
    let events = ports.take_events();
    assert_eq!(runs(&events), vec![vec![len]]);
    assert_eq!(
        pasted(&events),
        ["Vorweg\n\nDer erste Satz. Der zweite Satz. Der dritte Satz."]
    );
    all_text_disabled(&collection);
}

#[test]
fn a_piece_in_the_middle_of_a_sentence_stands_where_it_was_spoken() {
    // Pressed at 1.2 s, in the pause after "Ich schicke dir".
    let (ports, collection) = placed_dictation(
        three_phrases(),
        &[("den Vertrag vom 3. März", BEGAN + 1_200)],
        None,
    );
    let events = ports.take_events();
    let runs = runs(&events);
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].len(), 2, "{runs:?}");
    assert_eq!(
        pasted(&events),
        ["Ich schicke dir den Vertrag vom 3. März den Brief morgen zurück."]
    );
    all_text_disabled(&collection);
    // History: what was spoken as the transcript, the piece at its place.
    let entry = &ports.entries()[0];
    assert_eq!(
        entry.transcription_text,
        "Ich schicke dir den Brief morgen zurück."
    );
    let kept = ports.history().entry_text_pieces(entry.id).unwrap();
    assert_eq!(kept.pieces[0].recording_place, Some(12 * 1_600));
}

#[test]
fn a_piece_between_two_sentences_stands_between_them_with_empty_lines() {
    let (ports, _) = placed_dictation(three_sentences(), &[("Einschub", BEGAN + 1_200)], None);
    assert_eq!(
        pasted(&ports.take_events()),
        ["Der erste Satz.\n\nEinschub\n\nDer zweite Satz. Der dritte Satz."]
    );
}

#[test]
fn two_pieces_at_two_places_and_two_in_a_row_each_stand_where_they_came() {
    // One after the first sentence, two in a row after the second.
    let (ports, _) = placed_dictation(
        three_sentences(),
        &[
            ("Eins", BEGAN + 1_100),
            ("Zwei", BEGAN + 2_500),
            ("Drei", BEGAN + 2_600),
        ],
        None,
    );
    let events = ports.take_events();
    // Three parts: "Zwei" and "Drei" were pressed in one pause and share
    // its cut.
    assert_eq!(runs(&events)[0].len(), 3, "{:?}", runs(&events));
    assert_eq!(
        pasted(&events),
        ["Der erste Satz.\n\nEins\n\nDer zweite Satz.\n\nZwei\n\nDrei\n\nDer dritte Satz."]
    );
}

#[test]
fn a_piece_at_the_very_end_goes_behind_in_one_run() {
    let recording = three_sentences();
    let len = recording.samples.len();
    // Pressed once the last word was spoken.
    let (ports, _) = placed_dictation(recording, &[("Grüße", BEGAN + 60_000)], None);
    let events = ports.take_events();
    assert_eq!(runs(&events), vec![vec![len]]);
    assert_eq!(
        pasted(&events),
        ["Der erste Satz. Der zweite Satz. Der dritte Satz.\n\nGrüße"]
    );
}

#[test]
fn a_press_in_the_middle_of_a_word_cuts_in_the_pause_nearest_to_it() {
    // Pressed at 2.2 s, near the end of "den Brief": the cut moves to the
    // pause after it, and no run begins inside a word.
    let recording = three_phrases();
    let len = recording.samples.len();
    let (ports, _) = placed_dictation(recording, &[("X", BEGAN + 2_200)], None);
    let events = ports.take_events();
    let runs = runs(&events);
    assert_eq!(runs[0].iter().sum::<usize>(), len, "every sample once");
    assert!((38_400..44_800).contains(&runs[0][0]), "{runs:?}");
    assert_eq!(
        pasted(&events),
        ["Ich schicke dir den Brief X morgen zurück."]
    );
}

#[test]
fn a_press_before_anything_was_spoken_puts_the_piece_first() {
    // The recording began, the piece was pressed before a word was kept.
    let mut recording = three_sentences();
    let mut timeline = danywhere_core::piece_cuts::Timeline::default();
    timeline.note(BEGAN, 0);
    timeline.note(BEGAN + 3_000, 0);
    for step in 1..=recording.samples.len() / 1_600 {
        timeline.note(BEGAN + 3_000 + step as i64 * 100, step * 1_600);
    }
    recording.timeline = timeline;
    let len = recording.samples.len();
    let (ports, _) = placed_dictation(recording, &[("Liebe Frau Okafor", BEGAN + 1_000)], None);
    let events = ports.take_events();
    assert_eq!(runs(&events), vec![vec![len]]);
    assert_eq!(
        pasted(&events),
        ["Liebe Frau Okafor\n\nDer erste Satz. Der zweite Satz. Der dritte Satz."]
    );
}

#[test]
fn a_cancel_while_the_parts_are_transcribed_inserts_nothing_and_keeps_the_piece() {
    let (ports, collection) = placed_dictation(
        three_sentences(),
        &[("Einschub", BEGAN + 1_200)],
        Some(CancelAt::Transcribing),
    );
    let events = ports.take_events();
    assert_eq!(runs(&events)[0].len(), 2);
    assert!(pasted(&events).is_empty());
    assert_eq!(left(&collection, Role::Text), ["Einschub"]);
}

#[test]
fn with_post_processing_each_part_goes_out_by_itself_with_the_piece_in_place() {
    let dir = tempfile::tempdir().unwrap();
    let collection = collection_with(dir.path(), &[("Einschub", Role::Text, BEGAN + 1_200)]);
    // A model without a schema gives the parts back as paragraphs.
    let (url, requests) = llm_server(vec![("200 OK", PARAGRAPHS)]);
    let ports = FakePorts::new(Script {
        recording: Some(three_sentences()),
        ear: Some(ear),
        ..Script::default()
    })
    .with_collection(collection.clone());
    finish(
        &ports,
        taking(
            at(&url, post_process_settings("")),
            post_processing(),
            collection.as_ref(),
        ),
    );
    let request = messages_of(&requests.recv_timeout(LONG).expect("a request"));
    assert!(
        request.contains("<part number=\"1\" kind=\"spoken\">\nDer erste Satz.\n</part>\n<part number=\"2\" kind=\"selected\" from=\"Mail\">\nEinschub\n</part>\n<part number=\"3\" kind=\"spoken\">\nDer zweite Satz. Der dritte Satz.\n</part>"),
        "{request}"
    );
    assert_eq!(pasted(&ports.take_events()), [PARAGRAPHS_TEXT]);
    drop(dir);
}

#[test]
fn a_piece_collected_before_the_instruction_key_stands_where_it_was_spoken() {
    let dir = tempfile::tempdir().unwrap();
    let collection = collection_with(dir.path(), &[("Einschub", Role::Text, BEGAN + 1_200)]);
    let (url, requests) = llm_server(vec![("200 OK", POLISHED)]);
    let ports = FakePorts::new(Script {
        split: Some(three_sentences()),
        recording: Some(tone(8_000)),
        ear: Some(ear),
        instruction: Ok("übersetz das".to_string()),
        ..Script::default()
    })
    .with_collection(collection.clone());
    let snapshot = taking(
        at(&url, post_process_settings(&url)),
        EndChoice::Key(PLAIN.to_string()),
        collection.as_ref(),
    );
    let slot = slot();
    assert!(begin(
        &ports,
        slot,
        Cut {
            session: 1,
            binding_id: START,
            key_id: "instruction_1795300000001",
            pressed_at: Instant::now(),
            settings: AppSettings::default(),
            use_streaming_overlay: false,
            sends_context: false,
            sends_collected: snapshot.end.send_collected_context,
        },
    ));
    let pending = slot.take(1, START).expect("the cut waits for the end");
    let snapshot = snapshot.with_spoken_instruction(false);
    stopped(&snapshot, &ports);
    danywhere_core::runtime::block_on(finish_dictation(
        Dictation {
            snapshot,
            binding_id: START.to_string(),
            stop_time: Instant::now(),
            input_source: None,
            instruction: Some(pending.into_part()),
        },
        ports.clone(),
    ));
    let request = messages_of(&requests.recv_timeout(LONG).expect("a request"));
    assert!(
        request.contains("<part number=\"1\" kind=\"spoken\">\nDer erste Satz.\n</part>\n<part number=\"2\" kind=\"selected\" from=\"Mail\">\nEinschub\n</part>\n<part number=\"3\" kind=\"spoken\">\nDer zweite Satz. Der dritte Satz.\n</part>"),
        "{request}"
    );
    assert!(request.contains("übersetz das"), "{request}");
    let events = ports.take_events();
    assert_eq!(pasted(&events), [TRANSLATED]);
    assert!(
        events.iter().any(
            |event| matches!(event, Event::TranscribeParts { samples, .. } if samples.len() == 2)
        ),
        "the text section was transcribed in its parts"
    );
    drop(dir);
}

// ---- What the review of 2026-12-16 found ------------------------------------

#[test]
fn a_quiet_part_after_a_loud_one_is_transcribed_and_goes_in() {
    // "Der zweite Satz." and "Der dritte Satz." spoken much more quietly
    // than the first; the piece pressed in the pause after the first.
    let recording = spoken_recording_at(
        &[
            (Some(41), 1_000),
            (None, 400),
            (Some(42), 1_000),
            (None, 400),
            (Some(43), 1_000),
        ],
        0.02,
    );
    let len = recording.samples.len();
    let (ports, _) = placed_dictation(recording, &[("Einschub", BEGAN + 1_200)], None);
    let events = ports.take_events();
    let runs = runs(&events);
    assert_eq!(runs[0].iter().sum::<usize>(), len, "every sample: {runs:?}");
    assert_eq!(
        pasted(&events),
        ["Der erste Satz.\n\nEinschub\n\nDer zweite Satz. Der dritte Satz."]
    );
}

#[test]
fn a_dictation_cut_for_its_pieces_lets_go_of_the_model_once_its_parts_are_heard() {
    let (ports, _) = placed_dictation(three_sentences(), &[("Einschub", BEGAN + 1_200)], None);
    let events = ports.take_events();
    let parts = events
        .iter()
        .position(|event| matches!(event, Event::TranscribeParts { .. }))
        .expect("the parts");
    let released = events
        .iter()
        .position(|event| matches!(event, Event::ReleaseModel))
        .expect("the model let go of");
    assert!(parts < released, "{events:?}");
}

#[test]
fn with_an_instruction_the_model_is_let_go_of_only_after_the_instruction() {
    let dir = tempfile::tempdir().unwrap();
    let collection = collection_with(dir.path(), &[("Einschub", Role::Text, BEGAN + 1_200)]);
    let (url, _requests) = llm_server(vec![("200 OK", POLISHED)]);
    let ports = FakePorts::new(Script {
        split: Some(three_sentences()),
        recording: Some(tone(8_000)),
        ear: Some(ear),
        instruction: Ok("übersetz das".to_string()),
        ..Script::default()
    })
    .with_collection(collection.clone());
    let snapshot = taking(
        at(&url, post_process_settings(&url)),
        EndChoice::Key(PLAIN.to_string()),
        collection.as_ref(),
    );
    let slot = slot();
    assert!(begin(
        &ports,
        slot,
        Cut {
            session: 1,
            binding_id: START,
            key_id: "instruction_1795300000001",
            pressed_at: Instant::now(),
            settings: AppSettings::default(),
            use_streaming_overlay: false,
            sends_context: false,
            sends_collected: snapshot.end.send_collected_context,
        },
    ));
    assert!(ports.wait_for(
        &Event::Overlay(Overlay::Instruction {
            text_ready: true,
            heard: None
        }),
        LONG
    ));
    // The app's end finds the text before the cut (`dictation_flow::at_exit`),
    // and the dictation's own end still does.
    assert!(slot.text_audio().is_some_and(|text| !text.is_empty()));
    let pending = slot.take(1, START).expect("the cut waits for the end");
    let snapshot = snapshot.with_spoken_instruction(false);
    stopped(&snapshot, &ports);
    danywhere_core::runtime::block_on(finish_dictation(
        Dictation {
            snapshot,
            binding_id: START.to_string(),
            stop_time: Instant::now(),
            input_source: None,
            instruction: Some(pending.into_part()),
        },
        ports.clone(),
    ));
    let events = ports.take_events();
    let order: Vec<&str> = events
        .iter()
        .filter_map(|event| match event {
            Event::TranscribeParts { .. } => Some("parts"),
            Event::TranscribeInstruction { .. } => Some("instruction"),
            Event::ReleaseModel => Some("release"),
            _ => None,
        })
        .collect();
    assert_eq!(order, ["parts", "instruction", "release"]);
    // The instruction loads the model, whatever the parts left.
    assert!(
        events.iter().any(|event| matches!(
            event,
            Event::TranscribeInstruction {
                load_end_model: true,
                ..
            }
        )),
        "{events:?}"
    );
    drop(dir);
}

#[test]
fn insert_last_puts_a_piece_collected_during_the_recording_where_it_was_spoken() {
    let (ports, _) = placed_dictation(
        three_phrases(),
        &[("den Vertrag vom 3. März", BEGAN + 1_200)],
        None,
    );
    let pasted = pasted(&ports.take_events());
    let entry = &ports.entries()[0];
    let kept = ports.history().entry_text_pieces(entry.id).unwrap();
    assert_eq!(
        [danywhere_core::history_versions::entry_text_with_pieces(entry, &kept).text],
        pasted.as_slice()
    );
    assert_eq!(
        kept.text_with(&entry.transcription_text),
        "Ich schicke dir den Vertrag vom 3. März den Brief morgen zurück."
    );
}

#[test]
fn a_press_right_after_the_last_word_of_the_text_puts_the_piece_behind_it() {
    // The text section's timeline as the sink leaves it at the cut: its
    // last mark holds all it kept, so a press after it is behind it.
    let recording = three_sentences();
    let len = recording.samples.len();
    let (ports, _) = placed_dictation(recording, &[("Grüße", BEGAN + 3_850)], None);
    let events = ports.take_events();
    assert_eq!(runs(&events), vec![vec![len]]);
    assert_eq!(
        pasted(&events),
        ["Der erste Satz. Der zweite Satz. Der dritte Satz.\n\nGrüße"]
    );
}

#[test]
fn a_waiting_service_call_that_takes_the_text_during_end_without_inserting_uses_the_pieces_up() {
    // "End Without Inserting" asked for a copy, but a waiting call of
    // "Insert Last Dictation" took the text first: it is in, with the piece.
    let access = Access::WithoutForService;
    let dir = tempfile::tempdir().unwrap();
    let collection = collection_with(dir.path(), &[(PARAGRAPH, Role::Text, BEGAN - 5_000)]);
    let ports = FakePorts::new(access.script(Script {
        transcription: Ok("zwei Sätze".to_string()),
        copy_requested: true,
        clipboard_reason: None,
        call_waiting: true,
        service_takes: true,
        ..Script::default()
    }))
    .with_collection(collection.clone());
    finish(
        &ports,
        taking(
            access.settings(post_process_settings(&no_server())),
            EndChoice::Start(FACTORY_START_ID.to_string()),
            collection.as_ref(),
        ),
    );
    let events = ports.take_events();
    assert!(
        events
            .iter()
            .any(|event| matches!(event, Event::ServiceInserted(text) if text.contains(PARAGRAPH))),
        "the service didn't take the text"
    );
    all_text_disabled(&collection);
}
