//! DanyWhere: a dictation with text pieces, as a whole, from the
//! collection to the inserted text: the pieces collected with "Add to
//! Text" are put in with what was spoken, go into post-processing's
//! request where the transcript alone went, and are used up once the
//! result is in; after a cancel or a failed post-processing they stay.
//! Fakes as in the other flow tests, real History, a real collection in a
//! folder of its own, and real post-processing against a local server.

use std::path::Path;
use std::sync::Arc;

use super::*;
use danywhere_core::context_collection::{ContextCollection, NewPiece, Outcome, Role};
use danywhere_core::dictation_flow::instruction::{begin, Cut, InstructionSlot};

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
const REPLY: &str = r#"{"choices":[{"message":{"content":"Der Zug fährt um 7:12 auf Gleis 3. Ich schicke dir noch zwei Sätze dazu."}}]}"#;
const ANSWERED: &str = "Der Zug fährt um 7:12 auf Gleis 3. Ich schicke dir noch zwei Sätze dazu.";
/// What it answers to an instruction.
const TRANSLATED: &str = "polished";

/// A collection of a folder of its own with `pieces` (text, role, when),
/// each from the application "Mail".
fn collection_with(dir: &Path, pieces: &[(&str, Role, i64)]) -> Arc<ContextCollection> {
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
fn taking(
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
fn case_2_with_post_processing_the_paragraph_and_the_sentences_go_out_as_the_one_text() {
    let spoken = "und noch zwei Sätze. Der zweite Satz.";
    let joined = format!("{PARAGRAPH}\n\n{spoken}");
    // The request of a dictation whose transcript was the joined text,
    // without pieces: what the transcript alone sent before.
    let (_, _, plain) = dictation(&[], &joined, post_process_settings(""), post_processing());
    let plain = plain.expect("a request");
    let (ports, collection, request) = dictation(
        &[(PARAGRAPH, Role::Text, BEGAN - 5_000)],
        spoken,
        post_process_settings(""),
        post_processing(),
    );
    assert_eq!(request.as_deref(), Some(plain.as_str()));
    let events = ports.take_events();
    assert_eq!(pasted(&events), [ANSWERED]);
    // Used up, the moment the result was in.
    assert!(left(&collection, Role::Text).is_empty());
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
    assert!(left(&collection, Role::Text).is_empty());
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
    let dir = tempfile::tempdir().unwrap();
    let collection = collection_with(dir.path(), pieces);
    let (url, requests) = llm_server(vec![("200 OK", answer)]);
    let ports = FakePorts::new(Script {
        split: Some(tone(if dictated.is_empty() { 0 } else { 8_000 })),
        recording: Some(tone(8_000)),
        transcription: Ok(dictated.to_string()),
        instruction: Ok(heard.to_string()),
        ..Script::default()
    })
    .with_collection(collection.clone());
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
    drop(dir);
    (ports, collection, request)
}

#[test]
fn case_1_translate_that_works_on_the_mail_added_to_the_text_without_anything_dictated() {
    // The same request as an instruction on the mail dictated as the text.
    let (_, _, dictated) = instruction(&[], MAIL, POLISHED);
    let dictated = dictated.expect("a request");
    let (ports, collection, request) =
        instruction(&[(MAIL, Role::Text, BEGAN - 5_000)], "", POLISHED);
    assert_eq!(request.as_deref(), Some(dictated.as_str()));
    let events = ports.take_events();
    assert_eq!(pasted(&events), [TRANSLATED]);
    assert!(left(&collection, Role::Text).is_empty());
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
    assert!(!ports.pieces_over().iter().any(|outcome| outcome.uses_up()));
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
    assert!(left(&collection, Role::Text).is_empty());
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
    assert!(left(&collection, Role::Text).is_empty());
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
                !ports.pieces_over().iter().any(|outcome| outcome.uses_up()),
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
    assert!(left(&collection, Role::Text).is_empty());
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
    for (copied, expected) in [
        (Some(ClipboardReason::CopyLast), Vec::<String>::new()),
        (None, vec![PARAGRAPH.to_string()]),
    ] {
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
        assert_eq!(left(&collection, Role::Text), expected, "{copied:?}");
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
        paste: Err("the paste failed".to_string()),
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
    // Once it went in, its pieces go from the collection.
    let ids = ports
        .history()
        .entry_text_pieces(entry.id)
        .unwrap()
        .piece_ids();
    assert_eq!(ids.len(), 1);
    collection.use_up(&ids).unwrap();
    assert!(left(&collection, Role::Text).is_empty());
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
    assert!(left(&collection, Role::Text).is_empty());
    let (_, text) = danywhere_storage::latest_dictation::latest_entry_and_text_in(ports.history())
        .expect("the last dictation");
    assert_eq!(text, format!("{PARAGRAPH}\n\n{spoken}"));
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
    assert!(left(&collection, Role::Text).is_empty());
}
